use crate::external::ExternalTool;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

/// Run a command through the SubprocessRegistry if available, otherwise fall back to .output().
/// `label` is used as a human-readable operation ID prefix for cancellation tracking.
pub(crate) fn run_cancellable(label: &str, mut cmd: std::process::Command) -> Result<std::process::Output> {
    crate::operations::check_current_cancelled()?;
    let output = if let Some(registry) = crate::get_subprocess_registry() {
        let op_id = format!("qpdf:{label}:{}", std::process::id());
        registry
            .spawn_and_wait(&op_id, cmd)
            .with_context(|| format!("执行 qpdf {label} 失败"))?
    } else {
        cmd.output()
            .with_context(|| format!("执行 qpdf {label} 失败"))?
    };
    // Cancel can land while qpdf is running; do not treat that as success.
    crate::operations::check_current_cancelled()?;
    Ok(output)
}

pub(crate) fn status_is_success(status: &ExitStatus) -> bool {
    status.success() || status.code() == Some(3)
}

pub struct InspectResult {
    pub encrypted: bool,
    pub pages: Option<u32>,
}

pub struct UnlockResult {
    pub output_path: String,
    pub skipped: bool,
}

pub struct PdfOutputResult {
    pub output_path: String,
    pub input_size: u64,
    pub output_size: u64,
}

pub struct OptimizeResult {
    pub output_path: String,
    pub input_size: u64,
    pub output_size: u64,
    pub changed: bool,
}

pub fn inspect(path: &str) -> Result<InspectResult> {
    let encrypted = is_encrypted(path)?;
    let pages = page_count(path).ok();

    Ok(InspectResult { encrypted, pages })
}

const MAX_NATIVE_QPDF_READ_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) fn within_native_read_budget(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.len() <= MAX_NATIVE_QPDF_READ_BYTES)
        .unwrap_or(false)
}

fn is_encrypted(path: &str) -> Result<bool> {
    if within_native_read_budget(Path::new(path)) {
        if let Ok(bytes) = std::fs::read(path) {
            match pdfcraft_cos::Document::open(std::sync::Arc::new(bytes)) {
                Ok(doc) => return Ok(doc.security().is_some()),
                Err(
                    pdfcraft_cos::CosError::NeedsPassword
                    | pdfcraft_cos::CosError::WrongPassword
                    | pdfcraft_cos::CosError::Security(_),
                ) => return Ok(true),
                Err(_) => {}
            }
        }
    }

    let qpdf = crate::external::QpdfTool;
    let bin = qpdf.binary_path()?;
    let mut cmd = crate::external::hidden_command(&bin);
    cmd.arg("--is-encrypted").arg(path);
    let output = run_cancellable("加密检测", cmd)?;
    parse_is_encrypted_status(output.status, &output.stderr)
}

fn parse_is_encrypted_status(status: ExitStatus, stderr: &[u8]) -> Result<bool> {
    match status.code() {
        Some(0) => Ok(true),
        Some(2) if !looks_like_qpdf_hard_error(stderr) => Ok(false),
        _ => {
            let message = String::from_utf8_lossy(stderr);
            anyhow::bail!("qpdf 加密检测失败: {}", message.trim())
        }
    }
}

fn looks_like_qpdf_hard_error(stderr: &[u8]) -> bool {
    let message = String::from_utf8_lossy(stderr).to_lowercase();
    message.contains("error")
        || message.contains("invalid")
        || message.contains("not a pdf")
        || message.contains("password")
        || message.contains("missing")
}

pub fn unlock(input: &Path) -> Result<UnlockResult> {
    if !is_encrypted(&input.to_string_lossy())? {
        return Ok(UnlockResult {
            output_path: input.display().to_string(),
            skipped: true,
        });
    }

    // 原生优先：直接移除空用户密码文档的编辑/权限密码（/Encrypt 字典），无需外置 qpdf（超大文件走 qpdf 流式防 OOM）
    if within_native_read_budget(input) {
    if let Ok(bytes) = std::fs::read(input) {
        match pdfcraft_cos::Document::open(std::sync::Arc::new(bytes)) {
            Ok(mut doc) => {
                if pdfcraft_organize::page_count(&doc).is_ok() {
                    doc.remove_encryption();
                    if let Ok(saved) =
                        pdfcraft_cos::write_full(&doc, &pdfcraft_cos::SaveOptions::default())
                    {
                        let target_candidate = unique_output_path(input, "_unlocked");
                        let parent = target_candidate
                            .parent()
                            .unwrap_or_else(|| Path::new("."));
                        let sibling_temp = crate::util::fs::sibling_temp_path(
                            &target_candidate,
                            "pdfcraft-unlock",
                        );
                        let sibling_guard =
                            crate::util::fs::TempPathGuard::new(sibling_temp.clone());
                        if std::fs::write(&sibling_temp, &saved).is_ok() {
                            let stem = target_candidate
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("unlocked");
                            let ext = target_candidate
                                .extension()
                                .and_then(|s| s.to_str())
                                .unwrap_or("pdf");
                            if let Ok(published) = crate::util::fs::copy_unique_with_stem(
                                sibling_guard.path(),
                                parent,
                                stem,
                                ext,
                            ) {
                                return Ok(UnlockResult {
                                    output_path: published.display().to_string(),
                                    skipped: false,
                                });
                            }
                        }
                    }
                }
            }
            Err(
                pdfcraft_cos::CosError::NeedsPassword | pdfcraft_cos::CosError::WrongPassword,
            ) => {
                if crate::external::QpdfTool.binary_path().is_err() {
                    anyhow::bail!("该 PDF 设有打开密码（用户密码），无法在无密码情况下直接移除权限限制");
                }
            }
            Err(_) => {}
        }
    }
    }

    let qpdf = crate::external::QpdfTool;
    let bin = qpdf.binary_path()?;

    let output_path = unique_output_path(input, "_unlocked");
    let mut cmd = crate::external::hidden_command(&bin);
    cmd.arg("--decrypt")
        .arg("--password=")
        .arg(input)
        .arg(&output_path);
    let output = run_cancellable("解锁", cmd)?;

    if !status_is_success(&output.status) {
        anyhow::bail!(
            "qpdf 解锁失败（{}）：{}",
            bin.display(),
            crate::external::command_failure_detail(&output)
        );
    }

    Ok(UnlockResult {
        output_path: output_path.display().to_string(),
        skipped: false,
    })
}

#[cfg(test)]
pub fn merge(inputs: &[String], output: &str, duplex_separate: bool) -> Result<String> {
    let state = std::sync::Arc::new(crate::ConversionState::new());
    merge_with_state(inputs, output, duplex_separate, &state)
}

pub fn merge_with_state(
    inputs: &[String],
    output: &str,
    duplex_separate: bool,
    conversion_state: &std::sync::Arc<crate::ConversionState>,
) -> Result<String> {
    if inputs.is_empty() {
        anyhow::bail!("没有可合并的文件");
    }

    let qpdf = crate::external::QpdfTool;
    let bin = qpdf.binary_path()?;
    let output_path = Path::new(output);
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("创建合并输出目录失败: {}", parent.display()))?;
        }
    }
    let sibling_temp = crate::util::fs::sibling_temp_path(output_path, "docsy-qpdf-merge");
    let sibling_guard = crate::util::fs::TempPathGuard::new(sibling_temp);

    // Convert Word files to temp PDF guards if present
    let mut temp_converted_guards: Vec<crate::util::fs::TempPathGuard> = Vec::new();
    let mut resolved_inputs: Vec<String> = Vec::with_capacity(inputs.len());

    for input in inputs {
        if super::word_convert::is_word_file(input) {
            let temp_pdf_path = crate::util::fs::temp_named_path("docsy_merged_word", "pdf");
            let converted = super::word_convert::convert_word_to_pdf_file(
                input,
                &temp_pdf_path,
                conversion_state,
            )
            .with_context(|| format!("Word 文件转 PDF 失败: {input}"))?;
            temp_converted_guards.push(crate::util::fs::TempPathGuard::new(temp_pdf_path));
            resolved_inputs.push(converted);
        } else {
            validate_recovery_backup(Path::new(input))?;
            resolved_inputs.push(input.clone());
        }
    }

    let mut cmd = crate::external::hidden_command(&bin);
    // Merging is a print-oriented operation. Flatten annotation appearances
    // before the structural optimization so signature/stamp graphics become
    // reachable page content before unused resources are removed.
    add_merge_args(&mut cmd);
    cmd.arg("--empty").arg("--pages");

    // 双面打印分隔模式：奇数页文件末尾补一页同尺寸空白页，让每份文件
    // 都占满整张纸，避免两份文件拼在同一张纸的正反面。
    // 空白页临时文件由守卫持有，合并命令运行期间保持存在，结束后自动清理。
    let mut blank_guards: Vec<crate::util::fs::TempPathGuard> = Vec::new();
    for input in &resolved_inputs {
        cmd.arg(input);
        if duplex_separate {
            let count = page_count(input)
                .with_context(|| format!("读取文件页数失败（双面打印分隔模式）：{input}"))?;
            if count % 2 == 1 {
                let blank = make_blank_page_for(input)?;
                cmd.arg(blank.path()).arg("1");
                blank_guards.push(blank);
            }
        }
    }
    cmd.arg("--").arg(sibling_guard.path());

    let output = run_cancellable("合并", cmd)?;
    if !status_is_success(&output.status) {
        anyhow::bail!(
            "qpdf 合并失败（{}）：{}",
            bin.display(),
            crate::external::command_failure_detail(&output)
        );
    }

    if let Some(first_input) = resolved_inputs.first() {
        let _ = crate::pdf::metadata::migrate_first_input_metadata(
            Path::new(first_input),
            sibling_guard.path(),
            true,
            true,
        );
    }

    let published = crate::util::fs::copy_unique_with_stem(
        sibling_guard.path(),
        output_path.parent().unwrap_or_else(|| Path::new(".")),
        output_path.file_stem().and_then(|name| name.to_str()).unwrap_or("合并文件"),
        output_path.extension().and_then(|ext| ext.to_str()).unwrap_or("pdf"),
    ).with_context(|| format!("发布合并文件失败: {}", output_path.display()))?;

    Ok(published.display().to_string())
}


/// 生成与 `input` 最后一页同尺寸的空白页，用于双面打印分隔。
fn make_blank_page_for(input: &str) -> Result<crate::util::fs::TempPathGuard> {
    let pages = super::page_info::get_page_infos(input)
        .with_context(|| format!("读取文件页面尺寸失败（双面打印分隔模式）：{input}"))?;
    let last = pages
        .last()
        .with_context(|| format!("文件没有可补空白页的页面（双面打印分隔模式）：{input}"))?;
    super::blank::write_blank_page(last)
}

/// 压缩 PDF，并通过回调报告阶段。回调只用于 UI 反馈，不改变处理策略。
pub fn compress_with_progress<F>(
    input: &str,
    output_dir: Option<&str>,
    level: Option<u8>,
    mut progress: F,
) -> Result<PdfOutputResult>
where
    F: FnMut(super::compress::CompressProgress),
{
    let input_path = Path::new(input);
    if !input_path.exists() {
        anyhow::bail!("PDF 文件不存在: {}", input);
    }

    let input_size = std::fs::metadata(input_path)?.len();

    // 默认只做无损结构整理。图片解码/重编码必须由用户明确开启，
    // 否则大扫描件会进入很长的图片处理流程，和证据处理的快速无损路径不一致。
    let Some(level) = level else {
        progress(super::compress::CompressProgress::phase("无损整理 PDF"));
        let output_path = unique_output_path_in_dir(input_path, output_dir, "_compressed");
        // Retain the original document catalog and recovery metadata.
        rebuild_pages(input_path, &output_path)?;
        let output_size = std::fs::metadata(&output_path)?.len();
        progress(super::compress::CompressProgress::done());
        return Ok(PdfOutputResult {
            output_path: output_path.display().to_string(),
            input_size,
            output_size,
        });
    };

    let options = super::compress::CompressOptions::from_level(level);

    // Step 1: 图片重编码压缩
    let temp_path = unique_output_path_in_dir(input_path, output_dir, "_imgtmp");
    let _temp_guard = crate::util::fs::TempPathGuard::new(temp_path.clone());
    progress(super::compress::CompressProgress::phase(
        "读取 PDF 并分析图片",
    ));
    super::compress::compress_pdf_with_progress(input_path, &temp_path, &options, &mut progress)?;

    // Step 2: qpdf 按页重建 + 结构优化（丢弃不可达对象，收益通常大于单纯重写）
    let output_path = unique_output_path_in_dir(input_path, output_dir, "_compressed");
    progress(super::compress::CompressProgress::phase(
        "保留文档信息并整理结构",
    ));
    rebuild_pages(&temp_path, &output_path)?;

    // 清理临时文件
    let _ = std::fs::remove_file(&temp_path);

    let output_size = std::fs::metadata(&output_path)?.len();
    progress(super::compress::CompressProgress::done());
    Ok(PdfOutputResult {
        output_path: output_path.display().to_string(),
        input_size,
        output_size,
    })
}

#[cfg(test)]
pub fn extract_pages(
    input: &str,
    pages: &[u32],
    output_dir: Option<&str>,
) -> Result<PdfOutputResult> {
    extract_pages_with_target(input, pages, output_dir, None)
}

pub fn extract_pages_with_target(
    input: &str,
    pages: &[u32],
    output_dir: Option<&str>,
    target_output_path: Option<&Path>,
) -> Result<PdfOutputResult> {
    if pages.is_empty() {
        anyhow::bail!("缺少要提取的页码");
    }
    if pages.contains(&0) {
        anyhow::bail!("页码必须从 1 开始");
    }
    let input_path = Path::new(input);
    if !input_path.exists() {
        anyhow::bail!("PDF 文件不存在: {}", input);
    }
    validate_recovery_backup(input_path)?;
    let total_pages = page_count(input)?;
    if let Some(page) = pages.iter().find(|page| **page > total_pages) {
        anyhow::bail!("页码 {page} 超过 PDF 总页数 {total_pages}");
    }

    let qpdf = crate::external::QpdfTool;
    let bin = qpdf.binary_path()?;
    let (out_parent, out_stem, out_ext) = if let Some(target) = target_output_path {
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let stem = target
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("pages")
            .to_string();
        let ext = target
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("pdf")
            .to_string();
        (parent, stem, ext)
    } else {
        let parent = output_dir
            .filter(|dir| !dir.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                input_path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."))
                    .to_path_buf()
            });
        let stem = format!(
            "{}_pages",
            input_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("output")
        );
        let ext = input_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("pdf")
            .to_string();
        (parent, stem, ext)
    };
    std::fs::create_dir_all(&out_parent)
        .with_context(|| format!("创建提取输出目录失败: {}", out_parent.display()))?;
    let sibling_temp = crate::util::fs::sibling_temp_path(
        &out_parent.join(format!("{out_stem}.{out_ext}")),
        "docsy-qpdf-extract",
    );
    let sibling_guard = crate::util::fs::TempPathGuard::new(sibling_temp);

    let mut command = crate::external::hidden_command(&bin);
    add_optimization_args(&mut command);
    command.arg("--empty").arg("--pages");

    let mut ranges = Vec::new();
    let mut start = pages[0];
    let mut end = pages[0];

    for &page in &pages[1..] {
        if page == end + 1 {
            end = page;
        } else {
            if start == end {
                ranges.push(start.to_string());
            } else {
                ranges.push(format!("{}-{}", start, end));
            }
            start = page;
            end = page;
        }
    }
    if start == end {
        ranges.push(start.to_string());
    } else {
        ranges.push(format!("{}-{}", start, end));
    }

    command.arg(input_path).arg(ranges.join(","));
    command.arg("--").arg(sibling_guard.path());

    let command_output = run_cancellable("页面提取", command)?;
    if !status_is_success(&command_output.status) {
        anyhow::bail!(
            "qpdf 页面提取失败（{}）：{}",
            bin.display(),
            crate::external::command_failure_detail(&command_output)
        );
    }

    let _ = crate::pdf::metadata::migrate_first_input_metadata(
        input_path,
        sibling_guard.path(),
        true,
        true,
    );

    let published = crate::util::fs::copy_unique_with_stem(
        sibling_guard.path(),
        &out_parent,
        &out_stem,
        &out_ext,
    )
    .with_context(|| format!("发布提取文件失败: {}", out_parent.display()))?;

    let input_size = std::fs::metadata(input_path)?.len();
    let output_size = std::fs::metadata(&published)?.len();
    Ok(PdfOutputResult {
        output_path: published.display().to_string(),
        input_size,
        output_size,
    })
}

/// Create a losslessly rebuilt copy in `output_dir` when supplied. Evidence
/// processing uses this before applying overlays so temporary working copies
/// remain alongside the eventual output instead of next to the source PDF.
pub fn optimize_lossless_to_dir(input: &str, output_dir: Option<&Path>) -> Result<OptimizeResult> {
    let input_path = Path::new(input);
    if !input_path.exists() {
        anyhow::bail!("PDF 文件不存在: {}", input);
    }
    let input_size = std::fs::metadata(input_path)?.len();

    let parent =
        output_dir.unwrap_or_else(|| input_path.parent().unwrap_or_else(|| Path::new(".")));
    std::fs::create_dir_all(parent)
        .with_context(|| format!("创建优化输出目录失败: {}", parent.display()))?;
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let ext = input_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("pdf");
    let output_path =
        crate::util::fs::unique_output_path(parent, &format!("{stem}（已优化）"), ext);

    rebuild_pages(input_path, &output_path)?;

    let output_size = std::fs::metadata(&output_path)?.len();
    if output_size >= input_size {
        // 优化无效：删除输出，回退原路径
        let _ = std::fs::remove_file(&output_path);
        return Ok(OptimizeResult {
            output_path: input.to_string(),
            input_size,
            output_size: input_size,
            changed: false,
        });
    }

    Ok(OptimizeResult {
        output_path: output_path.display().to_string(),
        input_size,
        output_size,
        changed: true,
    })
}

/// 就地无损优化：重建到同目录临时文件，有收益则替换原文件（同一路径），
/// 无收益或失败则保持原文件不动。用于导出结果收尾，不产生副本文件。
pub fn optimize_in_place(input: &str) -> Result<OptimizeResult> {
    let input_path = Path::new(input);
    if !input_path.exists() {
        anyhow::bail!("PDF 文件不存在: {}", input);
    }
    let input_size = std::fs::metadata(input_path)?.len();

    // 临时文件必须与原文件同目录：std::fs::rename 不能跨卷/跨盘移动。
    let temp_path = crate::util::fs::sibling_temp_path(input_path, "docsy-optimizing");
    let guard = crate::util::fs::TempPathGuard::new(temp_path.clone());
    rebuild_pages(input_path, guard.path())?;

    let output_size = std::fs::metadata(guard.path())?.len();
    if output_size >= input_size {
        return Ok(OptimizeResult {
            output_path: input.to_string(),
            input_size,
            output_size: input_size,
            changed: false,
        });
    }

    crate::util::fs::replace_file(guard.path(), input_path).context("替换优化后的文件失败")?;
    Ok(OptimizeResult {
        output_path: input.to_string(),
        input_size,
        output_size,
        changed: true,
    })
}

// Legacy backups used transient object numbers. Refuse to rewrite them until
// restored, rather than retaining bytes which can no longer restore the fonts.
pub(crate) fn validate_recovery_backup(input: &Path) -> Result<()> {
    if within_native_read_budget(input) {
        if let Ok(bytes) = std::fs::read(input) {
            if let Ok(doc) = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes)) {
                if doc.security().is_none() {
                    if let Some(text) = pdfcraft_organize::info(&doc, "DocsyAntiCopyBackup") {
                        let raw = text.strip_prefix("u:").unwrap_or(&text);
                        let backup = serde_json::from_str::<serde_json::Value>(raw).ok();
                        if !backup
                            .as_ref()
                            .and_then(|data| data["version"].as_u64())
                            .is_some_and(|v| v >= 2)
                        {
                            anyhow::bail!("此 PDF 含旧版防复制恢复备份，重写会改变字体编号。请先执行“恢复原始文字映射”，再优化或重新防复制；原文件未修改。");
                        }
                    }
                    return Ok(());
                }
            }
        }
    }

    let trailer = super::chunked::read_qpdf_object(input, "trailer", "trailer")?;
    let info = match trailer.get("/Info") {
        Some(serde_json::Value::String(reference)) => {
            let parts: Vec<_> = reference.split_whitespace().collect();
            if parts.len() != 3 { anyhow::bail!("PDF Info 引用无效"); }
            super::chunked::read_qpdf_object(input, &format!("{},{}", parts[0], parts[1]), &format!("obj:{reference}"))?
        }
        Some(value) => value.clone(),
        None => return Ok(()),
    };
    if let Some(value) = info.get("/DocsyAntiCopyBackup") {
        let backup = value.as_str().and_then(|text| text.strip_prefix("u:"))
            .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok());
        if !backup
            .as_ref()
            .and_then(|data| data["version"].as_u64())
            .is_some_and(|v| v >= 2)
        {
            anyhow::bail!("此 PDF 含旧版防复制恢复备份，重写会改变字体编号。请先执行“恢复原始文字映射”，再优化或重新防复制；原文件未修改。");
        }
    }
    Ok(())
}

fn rebuild_pages_native(input_path: &Path, output_path: &Path) -> Result<()> {
    use pdfcraft_cos::{ObjRef, Object};

    if crate::util::fs::same_path(input_path, output_path) {
        anyhow::bail!("输出路径不能与源 PDF 相同");
    }
    if !within_native_read_budget(input_path) {
        anyhow::bail!("大文件交由 qpdf 流式无损优化以避免内存峰值");
    }
    crate::operations::check_current_cancelled()?;
    let bytes = std::fs::read(input_path)?;
    let mut doc = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes))
        .map_err(|e| anyhow::anyhow!("pdfcraft 解析失败: {e}"))?;
    if doc.security().is_some() {
        anyhow::bail!("受保护的 PDF 交由 qpdf 处理");
    }
    pdfcraft_organize::prune_unused_xobjects(&mut doc)?;
    let references: Vec<_> = pdfcraft_cos::reachable_objects(&doc)?
        .into_iter()
        .map(|number| ObjRef::new(number, doc.generation(number)))
        .collect();
    for reference in &references {
        crate::operations::check_current_cancelled()?;
        let object = doc.get(*reference);
        if let Object::Stream(stream) = object.as_ref() {
            if let Some(compressed) = stream.recompress_flate(64 * 1024 * 1024) {
                doc.set_existing(*reference, Object::Stream(compressed))?;
            }
        }
    }
    pdfcraft_organize::dedupe_resources(&mut doc, &references, false);
    crate::operations::check_current_cancelled()?;
    let out_bytes = pdfcraft_cos::write_full(&doc, &pdfcraft_cos::SaveOptions::default())
        .map_err(|e| anyhow::anyhow!("pdfcraft 无损重写失败: {e}"))?;
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let stage = crate::util::fs::sibling_temp_path(output_path, "docsy-rebuild-native");
    let _stage_guard = crate::util::fs::TempPathGuard::new(stage.clone());
    crate::util::fs::write_private_file(&stage, &out_bytes)?;
    crate::util::fs::replace_file(&stage, output_path)?;
    Ok(())
}

/// Rewrite the original document, retaining its catalog, Info and recovery data.
fn rebuild_pages(input_path: &Path, output_path: &Path) -> Result<()> {
    if crate::util::fs::same_path(input_path, output_path) {
        anyhow::bail!("输出路径不能与源 PDF 相同");
    }
    validate_recovery_backup(input_path)?;
    match rebuild_pages_native(input_path, output_path) {
        Ok(()) => return Ok(()),
        Err(err) => {
            if crate::operations::check_current_cancelled().is_err() {
                return Err(err);
            }
        }
    }
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let stage = crate::util::fs::sibling_temp_path(output_path, "docsy-rebuild-qpdf");
    let _stage_guard = crate::util::fs::TempPathGuard::new(stage.clone());
    let qpdf = crate::external::QpdfTool;
    let bin = qpdf.binary_path()?;
    let mut cmd = crate::external::hidden_command(&bin);
    add_optimization_args(&mut cmd);
    cmd.arg(input_path).arg(&stage);
    let output = run_cancellable("无损优化", cmd)?;
    if !status_is_success(&output.status) {
        anyhow::bail!(
            "qpdf 无损优化失败（{}）：{}",
            bin.display(),
            crate::external::command_failure_detail(&output)
        );
    }
    if !stage.exists() {
        anyhow::bail!("qpdf 未生成无损优化输出文件");
    }
    let _ = crate::util::fs::set_private_permissions(&stage);
    crate::util::fs::replace_file(&stage, output_path)?;
    Ok(())
}

pub(crate) fn add_optimization_args(command: &mut std::process::Command) {
    command
        .arg("--object-streams=generate")
        .arg("--compress-streams=y")
        .arg("--recompress-flate")
        .arg("--compression-level=9")
        .arg("--remove-unreferenced-resources=yes");
}

/// Keep page appearance stable for printable outputs.
///
/// qpdf uses each annotation's existing appearance stream, so this preserves
/// vector/text/image quality while making signature and stamp graphics part of
/// the page content. It intentionally gives up annotation interactivity and
/// signature validity, which is the desired boundary for print-only outputs.
pub(crate) fn add_print_preservation_args(command: &mut std::process::Command) {
    command.arg("--flatten-annotations=all");
}

/// Merge with print-safe appearance preservation and the existing lossless
/// structural optimization. Keep flattening first so resources used by a
/// signature/stamp appearance are visible to the resource cleanup pass.
pub(crate) fn add_merge_args(command: &mut std::process::Command) {
    add_print_preservation_args(command);
    add_optimization_args(command);
}

pub fn page_count(input: &str) -> Result<u32> {
    let input_path = Path::new(input);
    if within_native_read_budget(input_path) {
        if let Ok(bytes) = std::fs::read(input_path) {
            if let Ok(doc) = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes)) {
                if let Ok(count) = pdfcraft_organize::page_count(&doc) {
                    if count > 0 {
                        return u32::try_from(count).context("PDF 页数超过支持范围");
                    }
                }
            }
        }

        if let Ok(doc) = lopdf::Document::load(input_path) {
            let count = doc.get_pages().len();
            if count > 0 {
                return u32::try_from(count).context("PDF 页数超过支持范围");
            }
        }
    }

    let qpdf = crate::external::QpdfTool;
    let bin = qpdf.binary_path()?;
    let mut cmd = crate::external::hidden_command(&bin);
    cmd.arg("--show-npages").arg(input);
    let output = run_cancellable("读取页数", cmd)?;
    if status_is_success(&output.status) {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Ok(count) = stdout.trim().parse::<u32>() {
            return Ok(count);
        }
    }

    // Some repaired PDFs return no value for --show-npages even though the
    // richer JSON command can still resolve every page correctly.
    if let Ok(page_infos) = super::page_info::get_page_infos(input) {
        return u32::try_from(page_infos.len()).context("PDF 页数超过支持范围");
    }

    anyhow::bail!(
        "qpdf 读取页数失败（{}）：{}",
        bin.display(),
        crate::external::command_failure_detail(&output)
    )
}

fn unique_output_path(input: &Path, suffix: &str) -> PathBuf {
    unique_output_path_in_dir(input, None, suffix)
}

// 收敛说明：统一委托 crate::util::fs::unique_output_path。与原本地实现的差异仅在
// 撞名场景：原实现从 `-1` 起编号且无上限，现从 `-2` 起、超过 10 000 回退时间戳命名。
fn unique_output_path_in_dir(input: &Path, output_dir: Option<&str>, suffix: &str) -> PathBuf {
    let parent = output_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| input.parent().unwrap_or(Path::new(".")).to_path_buf());
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let ext = input.extension().and_then(|e| e.to_str()).unwrap_or("pdf");
    crate::util::fs::unique_output_path(&parent, &format!("{stem}{suffix}"), ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn exit_status(code: i32) -> ExitStatus {
        use std::os::unix::process::ExitStatusExt;
        ExitStatus::from_raw(code << 8)
    }

    #[cfg(windows)]
    fn exit_status(code: u32) -> ExitStatus {
        use std::os::windows::process::ExitStatusExt;
        ExitStatus::from_raw(code)
    }

    #[test]
    fn parses_qpdf_is_encrypted_exit_status() {
        assert!(parse_is_encrypted_status(exit_status(0), b"").unwrap());
        assert!(!parse_is_encrypted_status(exit_status(2), b"").unwrap());
        assert!(parse_is_encrypted_status(exit_status(2), b"missing file").is_err());
    }

    #[test]
    fn accepts_qpdf_warning_exit_status() {
        assert!(status_is_success(&exit_status(0)));
        assert!(status_is_success(&exit_status(3)));
        assert!(!status_is_success(&exit_status(2)));
    }

    /// 双面打印分隔模式端到端验证：奇数页文件末尾补空白页。
    /// 依赖真实 qpdf 二进制，未安装时静默跳过。
    #[test]
    fn merge_with_duplex_separate_pads_odd_files() {
        let qpdf = crate::external::QpdfTool;
        if qpdf.binary_path().is_err() {
            return;
        }

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("docsy-merge-test-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("测试目录创建失败");

        let size = crate::pdf::page_info::PageSize {
            width_pt: 595.28,
            height_pt: 841.89,
            raw_width_pt: 595.28,
            raw_height_pt: 841.89,
            box_x0: 0.0,
            box_y0: 0.0,
            rotate: 0,
        };
        let blank_guard = crate::pdf::blank::write_blank_page(&size).expect("空白页生成失败");
        let blank = blank_guard.path().display().to_string();

        let one = dir.join("one.pdf");
        let two = dir.join("two.pdf");
        let three = dir.join("three.pdf");
        for (pages, path) in [(1, &one), (2, &two), (3, &three)] {
            let mut cmd = crate::external::hidden_command(qpdf.binary_path().unwrap());
            cmd.arg("--empty").arg("--pages");
            for _ in 0..pages {
                cmd.arg(&blank).arg("1");
            }
            cmd.arg("--").arg(path);
            let output = run_cancellable("测试建页", cmd).expect("qpdf 建页失败");
            assert!(status_is_success(&output.status), "qpdf 建页退出码异常");
        }
        assert_eq!(page_count(one.to_str().unwrap()).unwrap(), 1);
        assert_eq!(page_count(two.to_str().unwrap()).unwrap(), 2);
        assert_eq!(page_count(three.to_str().unwrap()).unwrap(), 3);

        let inputs = vec![
            one.display().to_string(),
            two.display().to_string(),
            three.display().to_string(),
        ];

        // 分隔模式：1+1（空白）、2、3+1（空白）→ 8 页
        let output = dir.join("duplex.pdf");
        let merged = merge(&inputs, output.to_str().unwrap(), true).expect("分隔模式合并失败");
        assert_eq!(
            page_count(&merged).unwrap(),
            8,
            "双面分隔后总页数应为偶数且每文件独立成纸"
        );

        // 普通模式保持原页数：1+2+3 → 6 页
        let output = dir.join("plain.pdf");
        let merged = merge(&inputs, output.to_str().unwrap(), false).expect("普通合并失败");
        assert_eq!(page_count(&merged).unwrap(), 6, "普通模式不应补空白页");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_with_empty_inputs_fails() {
        let res = merge(&[], "/tmp/empty_test.pdf", false);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("没有可合并的文件"));
    }
}
