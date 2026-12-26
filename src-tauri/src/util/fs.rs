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
    set_private_permissions(path)?;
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

/// Atomically create a new file with private (`0o600` on Unix) permissions from the start.
pub fn open_private_new_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(path)?;
    let _ = set_private_permissions(path);
    Ok(file)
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
    let seq = TEMP_PATH_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    if ext.is_empty() {
        dir.join(format!("{stem}-{stamp}-{seq}"))
    } else {
        dir.join(format!("{stem}-{stamp}-{seq}.{ext}"))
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
                let mut fallback_opts = std::fs::OpenOptions::new();
                fallback_opts.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    fallback_opts.mode(0o600);
                }
                let mut output = match fallback_opts.open(&path) {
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

/// Strictly validate a `.tar.gz` archive by streaming its raw binary USTAR/PAX/GNU tar headers
/// via `flate2` BEFORE extraction. Rejects:
/// - absolute paths, `..` traversal, backslashes, NUL bytes, Windows drive prefixes
/// - special device nodes (char/block) and FIFOs
/// - symlinks/hardlinks escaping the archive root (including multi-stage chained symlinks)
/// - decompression bombs exceeding `max_uncompressed_bytes`
pub fn validate_tar_gz_archive(
    archive_path: &Path,
    max_uncompressed_bytes: u64,
) -> anyhow::Result<()> {
    use anyhow::{bail, Context};
    use std::collections::HashMap;
    use std::io::{BufReader, Read};

    const MAX_META_PAYLOAD: u64 = 1024 * 1024;
    const MAX_SYMLINK_HOPS: usize = 32;

    fn read_exact_or_eof<R: Read>(reader: &mut R, buf: &mut [u8]) -> anyhow::Result<bool> {
        let mut filled = 0;
        while filled < buf.len() {
            let n = reader.read(&mut buf[filled..])?;
            if n == 0 {
                if filled == 0 {
                    return Ok(false);
                }
                bail!("tar.gz 归档在块边界处意外截断");
            }
            filled += n;
        }
        Ok(true)
    }

    fn parse_tar_size(field: &[u8]) -> anyhow::Result<u64> {
        if field.is_empty() {
            return Ok(0);
        }
        // GNU base-256 positive integer encoding (MSB set)
        if field[0] & 0x80 != 0 {
            if field[0] & 0x40 != 0 {
                bail!("tar 归档包含不支持的负数大小字段");
            }
            let mut val = 0u64;
            for &b in &field[1..] {
                val = val
                    .checked_shl(8)
                    .ok_or_else(|| anyhow::anyhow!("tar 归档条目大小溢出"))?
                    | u64::from(b);
            }
            return Ok(val);
        }
        let s = std::str::from_utf8(field)
            .unwrap_or("")
            .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
        if s.is_empty() {
            return Ok(0);
        }
        u64::from_str_radix(s, 8).with_context(|| format!("tar 条目大小字段无效: {s}"))
    }

    fn parse_cstr(field: &[u8]) -> String {
        let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
        String::from_utf8_lossy(&field[..end]).into_owned()
    }

    fn parse_pax_records(data: &[u8], out: &mut HashMap<String, String>) {
        let mut cursor = data;
        while !cursor.is_empty() {
            let Some(sp) = cursor.iter().position(|&b| b == b' ') else {
                break;
            };
            let Ok(len_str) = std::str::from_utf8(&cursor[..sp]) else {
                break;
            };
            let Ok(len) = len_str.parse::<usize>() else {
                break;
            };
            if len == 0 || len > cursor.len() || sp + 1 >= len {
                break;
            }
            let record = &cursor[sp + 1..len];
            let trimmed = record.strip_suffix(b"\n").unwrap_or(record);
            if let Some(eq) = trimmed.iter().position(|&b| b == b'=') {
                if let (Ok(k), Ok(v)) = (
                    std::str::from_utf8(&trimmed[..eq]),
                    std::str::from_utf8(&trimmed[eq + 1..]),
                ) {
                    out.insert(k.to_string(), v.to_string());
                }
            }
            cursor = &cursor[len..];
        }
    }

    fn validate_raw_entry_path(raw: &str) -> anyhow::Result<Vec<String>> {
        if raw.contains('\0') || raw.contains('\\') || raw.starts_with('/') {
            bail!("归档包含不安全路径条目: {raw}");
        }
        let trimmed = raw.trim_end_matches('/');
        let mut parts = Vec::new();
        for seg in trimmed.split('/') {
            match seg {
                "" | "." => continue,
                ".." => bail!("归档包含越界目录遍历路径: {raw}"),
                other => {
                    if other.len() >= 2 && other.as_bytes()[1] == b':' {
                        bail!("归档包含盘符路径条目: {raw}");
                    }
                    parts.push(other.to_string());
                }
            }
        }
        Ok(parts)
    }

    fn resolve_virtual_path(
        base: &[String],
        rel: &str,
        symlinks: &HashMap<Vec<String>, Vec<String>>,
        hops: usize,
    ) -> anyhow::Result<Vec<String>> {
        if hops > MAX_SYMLINK_HOPS {
            bail!("归档包含循环或过深符号链接");
        }
        if rel.is_empty() || rel.starts_with('/') || rel.contains('\\') || rel.contains('\0') {
            bail!("归档包含不安全链接目标: {rel}");
        }
        let mut cur = base.to_vec();
        for seg in rel.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    if cur.pop().is_none() {
                        bail!("归档包含越界符号链接目标: {rel}");
                    }
                }
                other => {
                    if other.len() >= 2 && other.as_bytes()[1] == b':' {
                        bail!("归档包含盘符链接目标: {rel}");
                    }
                    cur.push(other.to_string());
                    if let Some(target_parts) = symlinks.get(&cur) {
                        // Follow chained symlink relative to archive root
                        let joined = target_parts.join("/");
                        cur = if joined.is_empty() {
                            Vec::new()
                        } else {
                            resolve_virtual_path(&[], &joined, symlinks, hops + 1)?
                        };
                    }
                }
            }
        }
        Ok(cur)
    }

    let file = std::fs::File::open(archive_path)
        .with_context(|| format!("打开 tar.gz 归档失败: {}", archive_path.display()))?;
    let mut decoder = flate2::read::GzDecoder::new(BufReader::new(file));
    let mut header = [0u8; 512];
    let mut entry_count: usize = 0;
    let mut total_uncompressed: u64 = 0;
    let mut pax_global: HashMap<String, String> = HashMap::new();
    let mut pax_next: HashMap<String, String> = HashMap::new();
    let mut gnu_long_name: Option<String> = None;
    let mut gnu_long_link: Option<String> = None;
    let mut symlinks: HashMap<Vec<String>, Vec<String>> = HashMap::new();

    while read_exact_or_eof(&mut decoder, &mut header)? {
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let typeflag = header[156];
        let raw_size = parse_tar_size(&header[124..136])?;
        let padded_size = (raw_size + 511) & !511;

        match typeflag {
            b'x' | b'g' => {
                if raw_size > MAX_META_PAYLOAD {
                    bail!("tar 归档 PAX 扩展头过大");
                }
                let mut meta = vec![0u8; raw_size as usize];
                decoder.read_exact(&mut meta)?;
                let pad = padded_size - raw_size;
                if pad > 0 {
                    std::io::copy(&mut decoder.by_ref().take(pad), &mut std::io::sink())?;
                }
                if typeflag == b'g' {
                    parse_pax_records(&meta, &mut pax_global);
                } else {
                    parse_pax_records(&meta, &mut pax_next);
                }
                continue;
            }
            b'L' | b'K' => {
                if raw_size > MAX_META_PAYLOAD {
                    bail!("tar 归档 GNU 扩展名过大");
                }
                let mut meta = vec![0u8; raw_size as usize];
                decoder.read_exact(&mut meta)?;
                let pad = padded_size - raw_size;
                if pad > 0 {
                    std::io::copy(&mut decoder.by_ref().take(pad), &mut std::io::sink())?;
                }
                let text = parse_cstr(&meta);
                if typeflag == b'L' {
                    gnu_long_name = Some(text);
                } else {
                    gnu_long_link = Some(text);
                }
                continue;
            }
            _ => {}
        }

        let effective_size = pax_next
            .get("size")
            .or_else(|| pax_global.get("size"))
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(raw_size);
        let effective_padded = (effective_size + 511) & !511;

        let ustar_name = {
            let name = parse_cstr(&header[0..100]);
            let prefix = parse_cstr(&header[345..500]);
            if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            }
        };
        let entry_name = pax_next
            .remove("path")
            .or_else(|| gnu_long_name.take())
            .unwrap_or(ustar_name);
        let link_name = pax_next
            .remove("linkpath")
            .or_else(|| gnu_long_link.take())
            .unwrap_or_else(|| parse_cstr(&header[157..257]));
        pax_next.clear();

        if !matches!(typeflag, b'0' | 0 | b'5' | b'2' | b'1') {
            bail!("归档包含不支持的特殊文件类型 (typeflag={typeflag}): {entry_name}");
        }

        let parts = validate_raw_entry_path(&entry_name)?;
        if !parts.is_empty() {
            entry_count += 1;
            // Verify parent components don't traverse through an escaping symlink
            let parent = &parts[..parts.len() - 1];
            let resolved_parent = if parent.is_empty() {
                Vec::new()
            } else {
                resolve_virtual_path(&[], &parent.join("/"), &symlinks, 0)?
            };
            let mut full_resolved = resolved_parent.clone();
            full_resolved.push(parts[parts.len() - 1].clone());

            if typeflag == b'2' {
                let target_resolved =
                    resolve_virtual_path(&resolved_parent, &link_name, &symlinks, 0)?;
                symlinks.insert(full_resolved, target_resolved);
            } else if typeflag == b'1' {
                // Hardlink targets are archive-root-relative
                let _ = validate_raw_entry_path(&link_name)?;
                let _ = resolve_virtual_path(&[], &link_name, &symlinks, 0)?;
            }
        }

        total_uncompressed = total_uncompressed.saturating_add(effective_size);
        if total_uncompressed > max_uncompressed_bytes {
            bail!("归档解压后体积超过安全上限（{} MB），已拒绝解压", max_uncompressed_bytes / (1024 * 1024));
        }
        if effective_padded > 0 {
            let copied = std::io::copy(
                &mut decoder.by_ref().take(effective_padded),
                &mut std::io::sink(),
            )?;
            if copied < effective_padded {
                bail!("tar.gz 归档条目数据不完整: {entry_name}");
            }
        }
    }

    if entry_count == 0 {
        bail!("tar.gz 归档为空");
    }
    Ok(())
}

/// Validates a macOS `NSFileViewer` bundle identifier.
/// Returns `None` when empty, invalid, or pointing to the built-in Apple Finder (`com.apple.finder`).
pub fn parse_macos_file_viewer_bundle_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("com.apple.finder")
        || trimmed.starts_with('-')
        || !trimmed.contains('.')
        || trimmed.len() > 255
    {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Returns `true` for macOS directory-backed package bundles (e.g. `.pages`, `.rtfd`, `.app`)
/// that should be opened by their owning application rather than browsed as a folder.
pub fn is_macos_package_bundle(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "app"
            | "pages"
            | "numbers"
            | "key"
            | "rtfd"
            | "pkg"
            | "mpkg"
            | "framework"
            | "bundle"
            | "kext"
            | "plugin"
            | "xpc"
            | "xcodeproj"
            | "xcworkspace"
            | "playground"
            | "photoslibrary"
            | "musiclibrary"
            | "tvlibrary"
            | "fcpbundle"
            | "band"
            | "logicx"
            | "vmwarevm"
            | "pvm"
            | "sparsebundle"
    )
}

#[cfg(target_os = "macos")]
fn configured_macos_file_viewer() -> Option<String> {
    let mut cmd = crate::external::hidden_command("defaults");
    cmd.args(["read", "-g", "NSFileViewer"]);
    let output = crate::external::command_output_with_timeout(
        &mut cmd,
        std::time::Duration::from_secs(2),
    )
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    parse_macos_file_viewer_bundle_id(&raw)
}

#[cfg(target_os = "macos")]
fn ensure_absolute_macos_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

/// Opens a directory in the user's preferred file manager.
///
/// On macOS, `/usr/bin/open <dir>` ignores `-g NSFileViewer` (used by QSpace Pro, Path Finder,
/// ForkLift, Commander One, Bloom, Marta, etc.) and still opens Apple Finder. When a third-party
/// `NSFileViewer` is configured, invoke `open -b <bundle_id> <abs_dir>` and transparently fall
/// back to `open::that` if the configured viewer is unavailable or returns an error.
pub fn open_directory(path: &Path) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let abs = ensure_absolute_macos_path(path);
        if let Some(bundle_id) = configured_macos_file_viewer() {
            let mut cmd = crate::external::hidden_command("open");
            cmd.arg("-b").arg(&bundle_id).arg(&abs);
            if let Ok(output) = crate::external::command_output_with_timeout(
                &mut cmd,
                std::time::Duration::from_secs(5),
            ) {
                if output.status.success() {
                    return Ok(());
                }
            }
        }
        open::that(&abs).map_err(|e| anyhow::anyhow!(e))
    }
    #[cfg(not(target_os = "macos"))]
    {
        open::that(path).map_err(|e| anyhow::anyhow!(e))
    }
}

/// Reveals (highlights) a file in the user's preferred file manager.
///
/// On macOS, `open -R` hardcodes Apple Finder. When a third-party `NSFileViewer` is configured,
/// call AppKit's `NSWorkspace.activateFileViewerSelectingURLs:` (passing the path via `argv[0]`,
/// never interpolated) so QSpace Pro / Path Finder / ForkLift etc. receive the reveal request,
/// falling back to `open -R` on any error.
pub fn reveal_in_file_manager(path: &Path) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use anyhow::Context as _;
        let abs = ensure_absolute_macos_path(path);
        if configured_macos_file_viewer().is_some() {
            let script = r#"ObjC.import("AppKit");
function run(argv) {
  var url = $.NSURL.fileURLWithPath(argv[0]);
  $.NSWorkspace.sharedWorkspace.activateFileViewerSelectingURLs($.NSArray.arrayWithObject(url));
}"#;
            let mut cmd = crate::external::hidden_command("osascript");
            cmd.args(["-l", "JavaScript", "-e", script]).arg(&abs);
            if let Ok(output) = crate::external::command_output_with_timeout(
                &mut cmd,
                std::time::Duration::from_secs(5),
            ) {
                if output.status.success() {
                    return Ok(());
                }
            }
        }
        let status = crate::external::hidden_command("open")
            .arg("-R")
            .arg(&abs)
            .status()
            .context("在访达中定位文件失败")?;
        if !status.success() {
            anyhow::bail!("在访达中定位文件失败（退出码 {:?}）", status.code());
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        use anyhow::Context as _;
        let argument = format!("/select,{}", path.display());
        crate::external::hidden_command("explorer")
            .arg(argument)
            .spawn()
            .context("在资源管理器中定位文件失败")?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        if let Some(parent) = path.parent() {
            open::that(parent).map_err(|e| anyhow::anyhow!(e))?;
        }
        Ok(())
    }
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

    fn build_tar_gz_bytes(entries: &[(&str, u8, &[u8], &str)]) -> Vec<u8> {
        use flate2::{write::GzEncoder, Compression};
        use std::io::Write;
        let mut tar_data = Vec::new();
        for (name, typeflag, payload, linkname) in entries {
            let mut hdr = [0u8; 512];
            let nb = name.as_bytes();
            hdr[..nb.len().min(100)].copy_from_slice(&nb[..nb.len().min(100)]);
            hdr[100..108].copy_from_slice(b"0000755\0");
            hdr[108..116].copy_from_slice(b"0000000\0");
            hdr[116..124].copy_from_slice(b"0000000\0");
            let size_oct = format!("{:011o}\0", payload.len());
            hdr[124..136].copy_from_slice(size_oct.as_bytes());
            hdr[136..148].copy_from_slice(b"00000000000\0");
            hdr[148..156].copy_from_slice(b"        ");
            hdr[156] = *typeflag;
            let lb = linkname.as_bytes();
            hdr[157..157 + lb.len().min(100)].copy_from_slice(&lb[..lb.len().min(100)]);
            hdr[257..263].copy_from_slice(b"ustar\0");
            hdr[263..265].copy_from_slice(b"00");
            let cksum: u32 = hdr.iter().map(|&b| b as u32).sum();
            let cksum_str = format!("{cksum:06o}\0 ");
            hdr[148..156].copy_from_slice(cksum_str.as_bytes());
            tar_data.extend_from_slice(&hdr);
            tar_data.extend_from_slice(payload);
            let rem = payload.len() % 512;
            if rem != 0 {
                tar_data.extend(std::iter::repeat(0u8).take(512 - rem));
            }
        }
        tar_data.extend(std::iter::repeat(0u8).take(1024));
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&tar_data).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn validate_tar_gz_archive_blocks_spaces_traversal_chained_symlinks_devices_and_bombs() {
        let dir = temp_named_path("docsy-tar-validate", "dir");
        std::fs::create_dir(&dir).unwrap();
        let _guard = TempDirGuard::new(dir.clone()).unwrap();

        // 1. Safe archive with spaces in filename passes
        let safe = dir.join("safe.tar.gz");
        std::fs::write(&safe, build_tar_gz_bytes(&[("My App/hello world.txt", b'0', b"ok", "")])).unwrap();
        validate_tar_gz_archive(&safe, 1024 * 1024).unwrap();

        // 2. Spaces-bypass traversal ("../../etc/passwd safe") MUST be rejected
        let space_trav = dir.join("space_trav.tar.gz");
        std::fs::write(&space_trav, build_tar_gz_bytes(&[("../../etc/passwd safe", b'0', b"bad", "")])).unwrap();
        assert!(validate_tar_gz_archive(&space_trav, 1024 * 1024).is_err());

        // 3. Chained symlink escape: a/b -> .. (resolves to a), then a/b/../../escape -> ..
        let chained = dir.join("chained.tar.gz");
        std::fs::write(
            &chained,
            build_tar_gz_bytes(&[
                ("a/sub/link1", b'2', b"", "../.."),
                ("a/sub/link1/out", b'2', b"", ".."),
            ]),
        )
        .unwrap();
        assert!(validate_tar_gz_archive(&chained, 1024 * 1024).is_err());

        // 4. Device / FIFO special node (typeflag '6') MUST be rejected
        let fifo = dir.join("fifo.tar.gz");
        std::fs::write(&fifo, build_tar_gz_bytes(&[("a/pipe", b'6', b"", "")])).unwrap();
        assert!(validate_tar_gz_archive(&fifo, 1024 * 1024).is_err());

        // 5. Decompression bomb exceeding max_uncompressed_bytes MUST be rejected BEFORE extraction
        let bomb = dir.join("bomb.tar.gz");
        std::fs::write(&bomb, build_tar_gz_bytes(&[("big.bin", b'0', &vec![0u8; 4096], "")])).unwrap();
        assert!(validate_tar_gz_archive(&bomb, 1024).is_err());
    }

    #[test]
    fn parse_macos_file_viewer_bundle_id_accepts_third_party_and_rejects_finder_or_unsafe() {
        assert_eq!(
            parse_macos_file_viewer_bundle_id("com.jinghaoshe.qspace.pro\n").as_deref(),
            Some("com.jinghaoshe.qspace.pro")
        );
        assert_eq!(
            parse_macos_file_viewer_bundle_id("  com.cocoatech.PathFinder  ").as_deref(),
            Some("com.cocoatech.PathFinder")
        );
        assert_eq!(
            parse_macos_file_viewer_bundle_id("com.binarynights.ForkLift-3").as_deref(),
            Some("com.binarynights.ForkLift-3")
        );
        assert_eq!(parse_macos_file_viewer_bundle_id("com.apple.finder"), None);
        assert_eq!(parse_macos_file_viewer_bundle_id("COM.APPLE.FINDER\n"), None);
        assert_eq!(parse_macos_file_viewer_bundle_id(""), None);
        assert_eq!(parse_macos_file_viewer_bundle_id("   "), None);
        assert_eq!(parse_macos_file_viewer_bundle_id("singleword"), None);
        assert_eq!(parse_macos_file_viewer_bundle_id("-b.evil"), None);
        assert_eq!(parse_macos_file_viewer_bundle_id("com.foo;rm -rf /"), None);
        assert_eq!(parse_macos_file_viewer_bundle_id("com.foo\ncom.bar"), None);
    }

    #[test]
    fn is_macos_package_bundle_distinguishes_bundles_from_normal_directories() {
        assert!(is_macos_package_bundle(Path::new("/Users/me/Doc.pages")));
        assert!(is_macos_package_bundle(Path::new("/Users/me/Note.RTFD")));
        assert!(is_macos_package_bundle(Path::new("/Applications/QSpace Pro.app")));
        assert!(is_macos_package_bundle(Path::new("/Users/me/App.xcodeproj")));
        assert!(!is_macos_package_bundle(Path::new("/Users/me/Downloads")));
        assert!(!is_macos_package_bundle(Path::new("/Users/me/2026.12.26证据输出")));
        assert!(!is_macos_package_bundle(Path::new("/Users/me/v1.5.2_out")));
    }
}
