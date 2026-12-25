//! 通用文件系统工具：路径比较、临时路径、唯一输出名、临时文件守卫。
//!
//! 这些实现原散落在 `pdf/mod.rs`、`pdf/qpdf.rs`、`pdf/header_footer.rs`、
//! `docx_template/batch.rs`、`docx_template/engine.rs`、`image_paddler.rs` 中，
//! 已收敛到本模块统一维护。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_PATH_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// 比较两个路径是否指向同一文件。
///
/// 优先 canonicalize（解析符号链接 + 绝对化），失败时回退到手动绝对化 + 规范化。
/// 在 macOS/Windows 等默认大小写不敏感文件系统上，回退比较按小写规范化以防绕过同路径检查。
pub fn same_path(left: &Path, right: &Path) -> bool {
    let l = comparable_path(left);
    let r = comparable_path(right);
    if l == r {
        return true;
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        if let (Some(ls), Some(rs)) = (l.to_str(), r.to_str()) {
            return ls.to_lowercase() == rs.to_lowercase();
        }
    }
    false
}

fn comparable_path(path: &Path) -> PathBuf {
    if let Ok(canon) = path.canonicalize() {
        return canon;
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let normalized = normalize_path_components(&absolute);
    if let Ok(canon) = normalized.canonicalize() {
        return canon;
    }
    if let Some(parent) = normalized.parent() {
        if let Ok(parent_canon) = parent.canonicalize() {
            if let Some(name) = normalized.file_name() {
                return parent_canon.join(name);
            }
        }
    }
    normalized
}

fn normalize_path_components(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

/// 生成进程内和并发任务间都不会碰撞的临时文件路径。
///
/// 注意：只生成路径，不创建文件；文件权限需在后续写入点用
/// [`set_private_permissions`] 收紧。
pub fn temp_named_path(prefix: &str, extension: &str) -> PathBuf {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id();
    let sequence = TEMP_PATH_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    if extension.is_empty() {
        std::env::temp_dir().join(format!("{prefix}_{pid}_{ts}_{sequence}"))
    } else {
        std::env::temp_dir().join(format!("{prefix}_{pid}_{ts}_{sequence}.{extension}"))
    }
}

/// 在目标文件同目录创建进程内和并发任务间都不会碰撞的临时路径。
///
/// 同目录可避免跨卷 `rename` 失败，也不会把未完成内容暴露为目标文件。
pub fn sibling_temp_path(target: &Path, prefix: &str) -> PathBuf {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let extension = target
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = TEMP_PATH_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    unique_output_path(
        parent,
        &format!(".{prefix}-{}-{stamp}-{seq}", std::process::id()),
        extension,
    )
}

/// 将数据以私有权限（Unix 0600）写入指定路径并执行 `sync_all()`。
pub fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    file.sync_all()?;
    Ok(())
}

/// 用同目录临时文件替换目标文件：先对源文件执行 `sync_all()` 再替换。
///
/// Unix 上同目录 `rename` 原子替换；Windows 不允许 `rename` 覆盖已有文件，
/// 先将旧文件移至同目录备份，替换失败时恢复备份并在回滚失败时显式报错。
pub fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "目标路径是目录，不能替换为文件",
        ));
    }
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(from) {
        let _ = file.sync_all();
    } else if let Ok(file) = std::fs::File::open(from) {
        let _ = file.sync_all();
    }
    #[cfg(unix)]
    {
        return std::fs::rename(from, to);
    }
    #[cfg(not(unix))]
    {
        if !to.exists() {
            return std::fs::rename(from, to);
        }
        let backup = sibling_temp_path(to, "docsy-backup");
        std::fs::rename(to, &backup)?;
        match std::fs::rename(from, to) {
            Ok(()) => {
                let _ = std::fs::remove_file(&backup);
                Ok(())
            }
            Err(error) => {
                if let Err(rollback_err) = std::fs::rename(&backup, to) {
                    return Err(std::io::Error::new(
                        error.kind(),
                        format!(
                            "替换目标文件失败 ({error}) 且恢复原文件失败 ({rollback_err})，原文件备份保留于: {}",
                            backup.display()
                        ),
                    ));
                }
                Err(error)
            }
        }
    }
}

/// 将文件名主干转为文件系统安全字符串。
///
/// - 去除尾部 `.pdf` 后缀
/// - 将 `/\:*?"<>|\0` 及 `.` 替换为 `_`
/// - 去除首尾 `_`、空格、`-`
/// - 空结果回退为 `"output"`
fn is_windows_reserved_device_name(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn truncate_utf8_bytes(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

/// 将任意文本规范化为安全文件名主干：
/// - 大小写不敏感去除尾部 `.pdf` 后缀
/// - 过滤全部 ASCII/Unicode 控制字符与 `/\:*?"<>|.` 及括号
/// - 转义 Windows 保留设备名（CON/PRN/AUX/NUL/COM1-9/LPT1-9）
/// - 按 UTF-8 字符边界截断至 ≤180 字节（预留后缀/哈希避免触发 255B NAME_MAX）
/// - 空结果回退为 `"output"`
pub fn safe_file_stem(input: &str) -> String {
    let stripped = if input.len() >= 4
        && input.as_bytes()[input.len() - 4..].eq_ignore_ascii_case(b".pdf")
    {
        &input[..input.len() - 4]
    } else {
        input
    };
    let mut out = String::new();
    for ch in stripped.chars() {
        if ch.is_control()
            || matches!(
                ch,
                '/' | '\\'
                    | ':'
                    | '*'
                    | '?'
                    | '"'
                    | '<'
                    | '>'
                    | '|'
                    | '.'
                    | '（'
                    | '）'
                    | '('
                    | ')'
            )
        {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches(|c| matches!(c, ' ' | '_' | '-'));
    let bounded = truncate_utf8_bytes(trimmed, 180).trim_matches(|c| matches!(c, ' ' | '_' | '-'));
    if bounded.is_empty() {
        "output".to_string()
    } else if is_windows_reserved_device_name(bounded) {
        format!("_{bounded}")
    } else {
        bounded.to_string()
    }
}

/// 检查路径项是否存在（不跟随符号链接：悬空符号链接也视为已占用，避免与 `create_new(true)` 死循环）。
fn path_entry_exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// 在 `dir` 中生成一个不与已有文件/符号链接冲突的路径：`{dir}/{stem}.{ext}`。
///
/// 若 `stem.{ext}` 已存在，则依次尝试 `stem-2.{ext}`、`stem-3.{ext}` ……；
/// 超过 10 000 次后回退到带纳秒时间戳+计数器的文件名。
pub fn unique_output_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let candidate = if ext.is_empty() {
        dir.join(stem)
    } else {
        dir.join(format!("{stem}.{ext}"))
    };
    if !path_entry_exists(&candidate) {
        return candidate;
    }
    for i in 2..10_000 {
        let candidate = if ext.is_empty() {
            dir.join(format!("{stem}-{i}"))
        } else {
            dir.join(format!("{stem}-{i}.{ext}"))
        };
        if !path_entry_exists(&candidate) {
            return candidate;
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    if ext.is_empty() {
        dir.join(format!("{stem}-{stamp}"))
    } else {
        dir.join(format!("{stem}-{stamp}.{ext}"))
    }
}

/// 将文件权限收紧为 0600（仅 unix 生效；非 unix 为 no-op）。
///
/// 用于临时文件：内容可能来自用户 PDF，不应被同机其他用户读取。
pub fn set_private_permissions(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

/// RAII 临时文件守卫：drop 时尽力删除文件。
pub struct TempPathGuard {
    path: PathBuf,
}

impl TempPathGuard {
    pub fn new(path: PathBuf) -> Self {
        // 守卫创建时文件通常已存在，尽力收紧权限；
        // 文件尚未创建（稍后写入）时忽略错误，由写入点自行处理。
        let _ = set_private_permissions(&path);
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempPathGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Owns a private temporary directory, including partial results on failure.
pub struct TempDirGuard {
    path: PathBuf,
}
impl TempDirGuard {
    pub fn new(path: PathBuf) -> std::io::Result<Self> {
        let guard = Self { path };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&guard.path, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(guard)
    }

    #[allow(dead_code)]
    pub fn path(&self) -> &Path {
        &self.path
    }
}
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Copy without ever replacing a pre-existing destination, including races.
pub fn copy_unique(source: &Path, directory: &Path) -> std::io::Result<PathBuf> {
    let stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("template");
    let ext = source.extension().and_then(|s| s.to_str()).unwrap_or("");
    copy_unique_with_stem(source, directory, stem, ext)
}

/// Copy to directory with a preferred stem and extension without ever replacing a pre-existing destination,
/// staging in a synced sibling temp file first and publishing atomically via hard_link (falling back to
/// exclusive create_new when hard links are unsupported by the target filesystem).
pub fn copy_unique_with_stem(
    source: &Path,
    directory: &Path,
    stem: &str,
    ext: &str,
) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let stage = sibling_temp_path(&directory.join(format!("{stem}.{ext}")), "docsy-stage");
    let _stage_guard = TempPathGuard::new(stage.clone());
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut staged_file = opts.open(&stage)?;
        let mut input = std::fs::File::open(source)?;
        std::io::copy(&mut input, &mut staged_file)?;
        staged_file.flush()?;
        staged_file.sync_all()?;
    }

    for _attempt in 0..1024 {
        let path = unique_output_path(directory, stem, ext);
        match std::fs::hard_link(&stage, &path) {
            Ok(()) => {
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                // Filesystem may not support hard links (e.g. FAT32/exFAT/some network mounts);
                // fall back to exclusive create_new + full copy + sync_all.
                let mut output = match std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                {
                    Ok(file) => file,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e),
                };
                let result = (|| {
                    let mut input = std::fs::File::open(&stage)?;
                    std::io::copy(&mut input, &mut output)?;
                    output.flush()?;
                    output.sync_all()
                })();
                drop(output);
                if let Err(error) = result {
                    let _ = std::fs::remove_file(&path);
                    return Err(error);
                }
                return Ok(path);
            }
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "无法在目标目录生成不冲突的输出文件（可能存在悬空符号链接或并发命名冲突）",
    ))
}

#[cfg(test)]
mod freeze_tests {
    use super::*;
    #[test]
    fn directory_guard_allows_children_and_cleans_on_failure() {
        let path = temp_named_path("docsy-guard-test", "dir");
        std::fs::create_dir(&path).unwrap();
        {
            let _guard = TempDirGuard::new(path.clone()).unwrap();
            std::fs::write(path.join("partial.pdf"), b"partial").unwrap();
        }
        assert!(!path.exists());
    }
    #[test]
    fn export_copy_keeps_existing_file() {
        let path = temp_named_path("docsy-copy-test", "dir");
        std::fs::create_dir(&path).unwrap();
        let _guard = TempDirGuard::new(path.clone()).unwrap();
        let source = path.join("saved.docsytpl");
        std::fs::write(&source, b"old").unwrap();
        let copied = copy_unique(&source, &path).unwrap();
        assert_ne!(copied, source);
        assert_eq!(std::fs::read(&source).unwrap(), b"old");
        assert_eq!(std::fs::read(copied).unwrap(), b"old");
    }
    #[test]
    fn copy_unique_with_stem_handles_pre_existing_target() {
        let path = temp_named_path("docsy-stem-test", "dir");
        std::fs::create_dir(&path).unwrap();
        let _guard = TempDirGuard::new(path.clone()).unwrap();

        let source = path.join("input.tmp");
        std::fs::write(&source, b"new_data").unwrap();

        // Pre-create report.pdf
        std::fs::write(path.join("report.pdf"), b"initial_data").unwrap();

        let published = copy_unique_with_stem(&source, &path, "report", "pdf").unwrap();
        assert_eq!(published.file_name().unwrap(), "report-2.pdf");
        assert_eq!(std::fs::read(path.join("report.pdf")).unwrap(), b"initial_data");
        assert_eq!(std::fs::read(&published).unwrap(), b"new_data");
    }

    #[test]
    fn concurrent_unique_copies_keep_all_outputs_and_existing_file() {
        let dir = temp_named_path("docsy-concurrent-publish", "dir");
        std::fs::create_dir(&dir).unwrap();
        let _guard = TempDirGuard::new(dir.clone()).unwrap();
        std::fs::write(dir.join("report.pdf"), b"original").unwrap();
        let mut workers = Vec::new();
        for index in 0..8 {
            let source = dir.join(format!("source-{index}.tmp"));
            let bytes = format!("payload-{index}").into_bytes();
            std::fs::write(&source, &bytes).unwrap();
            let output_dir = dir.clone();
            workers.push(std::thread::spawn(move || {
                let output = copy_unique_with_stem(&source, &output_dir, "report", "pdf").unwrap();
                assert_eq!(std::fs::read(&output).unwrap(), bytes);
                output
            }));
        }
        let outputs: std::collections::HashSet<_> =
            workers.into_iter().map(|worker| worker.join().unwrap()).collect();
        assert_eq!(outputs.len(), 8);
        assert_eq!(std::fs::read(dir.join("report.pdf")).unwrap(), b"original");
    }

    #[test]
    fn safe_file_stem_handles_windows_reserved_names_control_chars_and_long_utf8() {
        assert_eq!(safe_file_stem("CON.PDF"), "_CON");
        assert_eq!(safe_file_stem("nul"), "_nul");
        assert_eq!(safe_file_stem("证据1\t\r\n测试.PDF"), "证据1___测试");
        let long_cn = "证".repeat(120); // 360 UTF-8 bytes
        let safe = safe_file_stem(&long_cn);
        assert!(safe.len() <= 180);
        assert!(!safe.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn unique_output_path_avoids_dangling_symlink_without_looping() {
        let dir = temp_named_path("docsy-dangling-link", "dir");
        std::fs::create_dir(&dir).unwrap();
        let _guard = TempDirGuard::new(dir.clone()).unwrap();
        std::os::unix::fs::symlink(dir.join("nonexistent.pdf"), dir.join("out.pdf")).unwrap();
        let next = unique_output_path(&dir, "out", "pdf");
        assert_eq!(next.file_name().unwrap(), "out-2.pdf");
    }
}
