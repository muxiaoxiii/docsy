use crate::commands::run_blocking;
use crate::commands::run_managed;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::Emitter;

static NEXT_MANAGED_OP_SEQ: AtomicU64 = AtomicU64::new(1);

fn unique_managed_op_id(prefix: &str) -> String {
    let seq = NEXT_MANAGED_OP_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}:{seq}")
}

#[tauri::command]
pub async fn crop_pdf_pages(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    args: crate::pdf::crop::CropArgs,
) -> Result<String, String> {
    run_managed(&manager, "crop_pdf_pages", None, move |_token| {
        crate::pdf::crop::crop_pdf_pages(&args)
    })
    .await
}

#[tauri::command]
pub async fn detect_pdf_watermarks(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    args: crate::pdf::watermark::WatermarkDetectArgs,
) -> Result<crate::pdf::watermark::WatermarkDetectResult, String> {
    run_managed(&manager, "detect_pdf_watermarks", None, move |_token| {
        crate::pdf::watermark::detect_pdf_watermarks(&args)
    })
    .await
}

#[tauri::command]
pub async fn preview_pdf_watermark_removal(
    args: crate::pdf::watermark::WatermarkPreviewArgs,
) -> Result<crate::pdf::watermark::WatermarkPreviewResult, String> {
    run_blocking(move || crate::pdf::watermark::preview_pdf_watermark_removal(&args)).await
}

#[tauri::command]
pub async fn remove_pdf_watermarks(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    args: crate::pdf::watermark::WatermarkRemoveArgs,
) -> Result<crate::pdf::watermark::WatermarkRemoveResult, String> {
    run_managed(&manager, "remove_pdf_watermarks", None, move |_token| {
        crate::pdf::watermark::remove_pdf_watermarks(&args)
    })
    .await
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildEvidenceGroupPdfsArgs {
    root: String,
    #[serde(default)]
    groups: Vec<crate::pdf::evidence::GroupConfig>,
    #[serde(default)] output_mode: String,
    #[serde(default)] output_dir: Option<String>,
    #[serde(default)] duplex_files: bool,
    #[serde(default)] duplex_groups: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewOverlayArgs {
    job: crate::pdf::header_footer::HeaderFooterJob,
    #[serde(default)]
    page: Option<u32>,
    #[serde(default)]
    dpi: Option<u32>,
    #[serde(default)]
    annotation_rule: Option<serde_json::Value>,
    // Retained only for warning/diagnostics on unexpected frontend keys.
    #[serde(flatten)]
    extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyEvidencePdfRulesArgs {
    #[serde(default)]
    pub items: Option<Vec<crate::pdf::header_footer::HeaderFooterJob>>,
    #[serde(default)]
    pub jobs: Option<Vec<crate::pdf::header_footer::HeaderFooterJob>>,
    #[serde(default)]
    pub merge: Option<serde_json::Value>,
    #[serde(default)]
    pub session: Option<serde_json::Value>,
    #[serde(default)]
    pub annotation_rule: Option<serde_json::Value>,
    #[serde(default)]
    pub optimize_output: bool,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Serialize)]
pub struct InspectResult {
    pub encrypted: bool,
    pub pages: Option<u32>,
}

#[tauri::command]
pub async fn inspect_pdf(input: String) -> Result<InspectResult, String> {
    let result = run_blocking(move || crate::pdf::qpdf::inspect(&input)).await?;
    Ok(InspectResult {
        encrypted: result.encrypted,
        pages: result.pages,
    })
}

#[derive(Debug, Serialize)]
pub struct UnlockResult {
    pub output_path: String,
    pub skipped: bool,
}

#[derive(Debug, Serialize)]
pub struct PdfOutputResult {
    pub output_path: String,
    pub input_size: u64,
    pub output_size: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<crate::pdf::backend::BackendWarning>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<crate::pdf::backend::FallbackReason>,
}

#[derive(Debug, Serialize)]
pub struct OptimizeResult {
    pub output_path: String,
    pub input_size: u64,
    pub output_size: u64,
    pub changed: bool,
}

fn format_backend_notice_message(
    operation: &str,
    warnings: &[crate::pdf::backend::BackendWarning],
    fallback_reason: Option<&crate::pdf::backend::FallbackReason>,
) -> String {
    use crate::pdf::backend::BackendWarning;
    let mut parts: Vec<String> = Vec::new();
    let mut has_sig = false;
    let mut has_incomplete_form = false;
    let mut has_anticopy = false;
    for w in warnings {
        match w {
            BackendWarning::SignatureValidityInvalidated { .. } => has_sig = true,
            BackendWarning::IncompleteFormAppearances { message, .. } => {
                has_incomplete_form = true;
                if !parts.contains(message) {
                    parts.push(message.clone());
                }
            }
            BackendWarning::AntiCopyBackupDetected { .. } => has_anticopy = true,
            BackendWarning::StructureOmittedOnExtract { item, .. } => {
                let label = match item.as_str() {
                    "Bookmarks" => "书签",
                    "Attachments" => "嵌入式附件",
                    other => other,
                };
                let msg = format!("页面提取未携带原文档{label}");
                if !parts.contains(&msg) {
                    parts.push(msg);
                }
            }
            _ => {}
        }
    }
    if has_sig {
        parts.insert(
            0,
            "源文档包含电子签名/签章，输出副本已压平保留可视外观，但数字签名校验状态不再有效（原文件未修改）"
                .to_string(),
        );
    }
    if has_anticopy {
        parts.push("检测到 Docsy 防复制恢复备份，已启用兼容路径以保护原文件".to_string());
    }
    if !has_incomplete_form {
        if let Some(reason) = fallback_reason {
            parts.push(format!("已自动回退至兼容引擎完成{operation}：{reason}"));
        }
    }
    parts.join("；")
}

#[tauri::command]
pub async fn unlock_pdf(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    input: String,
) -> Result<UnlockResult, String> {
    let result = run_managed(&manager, "unlock_pdf", None, move |_token| {
        crate::pdf::qpdf::unlock(&std::path::PathBuf::from(&input))
    })
    .await?;
    Ok(UnlockResult {
        output_path: result.output_path,
        skipped: result.skipped,
    })
}

#[tauri::command]
pub async fn merge_pdfs(
    app: tauri::AppHandle,
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    inputs: Vec<String>,
    output: String,
    duplex_separate: Option<bool>,
    conversion_state: tauri::State<'_, std::sync::Arc<crate::ConversionState>>,
) -> Result<String, String> {
    let duplex = duplex_separate.unwrap_or(false);
    let state = (*conversion_state).clone();
    let app_handle = app.clone();
    run_managed(&manager, "merge_pdfs", None, move |_token| {
        let req = crate::pdf::backend::MergeRequest {
            inputs,
            output_path: std::path::PathBuf::from(output),
            policy: crate::pdf::backend::OutputPolicy::for_policy(
                crate::pdf::backend::MergePolicy::Print,
                duplex,
            ),
            preferred_backend: None,
            conversion_state: Some(state),
        };
        let res = crate::pdf::backend::dispatch_merge(&req)
            .map_err(anyhow::Error::from)?;
        if !res.warnings.is_empty() || res.fallback_reason.is_some() {
            let message = format_backend_notice_message("合并", &res.warnings, res.fallback_reason.as_ref());
            let _ = app_handle.emit("pdf-backend-notice", serde_json::json!({
                "operation": "merge",
                "backend": res.backend,
                "fallbackReason": res.fallback_reason,
                "warnings": res.warnings,
                "message": message,
            }));
        }
        Ok(res.output_path.to_string_lossy().to_string())
    })
    .await
}

#[tauri::command]
pub async fn convert_image_to_pdf(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    input: String,
) -> Result<String, String> {
    run_managed(&manager, "convert_image_to_pdf", None, move |_token| {
        crate::pdf::image_convert::convert_image_to_pdf(&input)
    }).await
}

#[tauri::command]
pub async fn convert_word_to_pdf(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    input: String,
    output: Option<String>,
    conversion_state: tauri::State<'_, std::sync::Arc<crate::ConversionState>>,
) -> Result<String, String> {
    let state = (*conversion_state).clone();
    run_managed(&manager, "convert_word_to_pdf", None, move |_token| {
        if let Some(out) = output {
            let target_path = std::path::PathBuf::from(out);
            crate::pdf::word_convert::convert_word_to_pdf_file(&input, &target_path, &state)
        } else {
            let path = std::path::Path::new(&input);
            let parent = path.parent().unwrap_or(std::path::Path::new("."));
            crate::pdf::word_convert::convert_word_to_pdf(&input, parent, &state)
        }
    })
    .await
}

#[tauri::command]
pub async fn extract_pdf_pages(
    app: tauri::AppHandle,
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    input: String,
    pages: Vec<u32>,
    output_dir: Option<String>,
) -> Result<PdfOutputResult, String> {
    let app_handle = app.clone();
    let result = run_managed(&manager, "extract_pdf_pages", None, move |_token| {
        let req = crate::pdf::backend::ExtractRequest {
            input_path: std::path::PathBuf::from(input),
            pages,
            output_dir: output_dir.map(std::path::PathBuf::from),
            output_path: None,
            preferred_backend: None,
        };
        let res = crate::pdf::backend::dispatch_extract(&req)
            .map_err(anyhow::Error::from)?;
        if !res.warnings.is_empty() || res.fallback_reason.is_some() {
            let message = format_backend_notice_message("提取页面", &res.warnings, res.fallback_reason.as_ref());
            let _ = app_handle.emit("pdf-backend-notice", serde_json::json!({
                "operation": "extract",
                "backend": res.backend,
                "fallbackReason": res.fallback_reason,
                "warnings": res.warnings,
                "message": message,
            }));
        }
        Ok(PdfOutputResult {
            output_path: res.output_path.to_string_lossy().to_string(),
            input_size: res.input_size,
            output_size: res.output_size,
            warnings: res.warnings,
            fallback_reason: res.fallback_reason,
        })
    })
    .await?;
    Ok(result)
}

#[tauri::command]
pub async fn compress_pdf(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    input: String,
    output_dir: Option<String>,
    level: Option<u8>,
) -> Result<PdfOutputResult, String> {
    let progress_manager = manager.inner().clone();
    let op_id = unique_managed_op_id("compress_pdf");
    let progress_op_id = op_id.clone();
    let result = run_managed(&manager, "compress_pdf", Some(op_id), move |_token| {
        crate::pdf::qpdf::compress_with_progress(&input, output_dir.as_deref(), level, |progress| {
            progress_manager.update(&progress_op_id, progress.label());
        })
    })
    .await?;
    Ok(PdfOutputResult {
        output_path: result.output_path,
        input_size: result.input_size,
        output_size: result.output_size,
        warnings: Vec::new(),
        fallback_reason: None,
    })
}

#[tauri::command]
pub async fn optimize_pdf_lossless(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    input: String,
    output_dir: Option<String>,
) -> Result<OptimizeResult, String> {
    let result = run_managed(&manager, "optimize_pdf_lossless", None, move |_token| {
        crate::pdf::qpdf::optimize_lossless_to_dir(
            &input,
            output_dir.as_deref().map(std::path::Path::new),
        )
    })
    .await?;
    Ok(OptimizeResult {
        output_path: result.output_path,
        input_size: result.input_size,
        output_size: result.output_size,
        changed: result.changed,
    })
}

#[tauri::command]
pub async fn split_merged_evidence_pdf(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    args: crate::pdf::split::SplitMergedArgs,
    conversion_state: tauri::State<'_, std::sync::Arc<crate::ConversionState>>,
) -> Result<crate::pdf::split::SplitMergedResult, String> {
    let state = (*conversion_state).clone();
    run_managed(&manager, "split_merged_evidence_pdf", None, move |_token| {
        crate::pdf::split::split_merged_with_state(&args, Some(state))
    })
    .await
}

#[tauri::command]
pub async fn scan_evidence_folder(root: String) -> Result<serde_json::Value, String> {
    run_blocking(move || crate::pdf::evidence::scan_folder(&root)).await
}

#[tauri::command]
pub async fn build_evidence_group_pdfs(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    args: BuildEvidenceGroupPdfsArgs,
    conversion_state: tauri::State<'_, std::sync::Arc<crate::ConversionState>>,
) -> Result<serde_json::Value, String> {
    let state = (*conversion_state).clone();
    let build_args = crate::pdf::evidence::BuildGroupPdfsArgs {
        root: args.root,
        groups: args.groups,
        output_mode: args.output_mode,
        output_dir: args.output_dir,
        duplex_files: args.duplex_files,
        duplex_groups: args.duplex_groups,
    };
    run_managed(&manager, "build_evidence_group_pdfs", None, move |_token| {
        crate::pdf::evidence::build_group_pdfs(&build_args, &state)
    })
    .await
}

#[tauri::command]
pub async fn apply_evidence_pdf_rules(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    args: ApplyEvidencePdfRulesArgs,
) -> Result<crate::pdf::evidence_session::ApplyRulesResult, String> {
    if !args.extra.is_empty() {
        log::warn!(
            "apply_evidence_pdf_rules 收到未识别字段: {:?}",
            args.extra.keys().collect::<Vec<_>>()
        );
    }
    let progress_manager = manager.inner().clone();
    let op_id = unique_managed_op_id("apply_evidence_pdf_rules");
    let progress_op_id = op_id.clone();
    run_managed(&manager, "apply_evidence_pdf_rules", Some(op_id), move |token| {
        crate::pdf::evidence_session::apply_rules_cancellable(&args, &token, &|label| {
            progress_manager.update(&progress_op_id, label);
        })
    })
    .await
}

#[tauri::command]
pub async fn preview_pdf_header_footer(
    args: PreviewOverlayArgs,
) -> Result<crate::pdf::preview::PreviewResult, String> {
    if !args.extra.is_empty() {
        log::warn!(
            "preview_pdf_header_footer 收到未识别字段: {:?}",
            args.extra.keys().collect::<Vec<_>>()
        );
    }
    let annotation_rule: Option<crate::pdf::header_footer::PreviewAnnotationRule> = args
        .annotation_rule
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| e.to_string())?;
    run_blocking(move || {
        crate::pdf::header_footer::preview_overlay(
            &args.job,
            args.page,
            args.dpi,
            annotation_rule.as_ref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn detect_pdf_header_footer(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    args: crate::pdf::detection::DetectionArgs,
) -> Result<crate::pdf::detection::DetectionResult, String> {
    run_managed(&manager, "detect_pdf_header_footer", None, move |_token| {
        crate::pdf::detection::detect(&args)
    })
    .await
}

#[tauri::command]
pub async fn inspect_merged_evidence_pdf(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    args: crate::pdf::detection::SplitSuggestionArgs,
) -> Result<crate::pdf::detection::SplitSuggestionResult, String> {
    run_managed(&manager, "inspect_merged_evidence_pdf", None, move |_token| {
        crate::pdf::detection::suggest_split_ranges(&args)
    })
    .await
}

#[tauri::command]
pub async fn render_pdf_preview(
    args: crate::pdf::preview::PreviewArgs,
) -> Result<crate::pdf::preview::PreviewResult, String> {
    run_blocking(move || crate::pdf::preview::render_preview(&args)).await
}

/// Read raw PDF bytes for the PDF.js fallback previewer without relying on `@tauri-apps/plugin-fs`
/// directory allowlists (which fail for files on non-standard drives/external disks).
#[tauri::command]
pub async fn read_pdf_preview_bytes(path: String) -> Result<tauri::ipc::Response, String> {
    const MAX_PDFJS_PREVIEW_BYTES: u64 = 128 * 1024 * 1024;
    let bytes = run_blocking(move || {
        let p = std::path::Path::new(&path);
        if !p.is_file() {
            anyhow::bail!("PDF 文件不存在: {}", p.display());
        }
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
            anyhow::bail!("仅支持读取 PDF 文件用于预览");
        }
        let meta = std::fs::metadata(p)?;
        if meta.len() > MAX_PDFJS_PREVIEW_BYTES {
            anyhow::bail!("PDF 文件超过 PDF.js 回退预览上限（128 MB），请使用系统渲染预览");
        }
        Ok(std::fs::read(p)?)
    })
    .await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub async fn get_pdf_page_count(input: String) -> Result<u32, String> {
    run_blocking(move || crate::pdf::qpdf::page_count(&input)).await
}

#[tauri::command]
pub async fn detect_anti_copy(
    input: String,
) -> Result<crate::pdf::anti_ocr::AntiCopyDetection, String> {
    run_blocking(move || crate::pdf::anti_ocr::detect_anti_copy(std::path::Path::new(&input))).await
}

#[tauri::command]
pub async fn apply_anti_copy(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    input: String,
    output: String,
    method: String,
) -> Result<crate::pdf::anti_ocr::AntiCopyOutput, String> {
    let m = crate::pdf::anti_ocr::AntiCopyMethod::parse(&method);
    run_managed(&manager, "apply_anti_copy", None, move |_token| {
        crate::pdf::anti_ocr::process_copy(
            std::path::Path::new(&input),
            std::path::Path::new(&output),
            Some(m),
        )
    })
    .await
}

#[tauri::command]
pub async fn remove_anti_copy(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    input: String,
    output: String,
) -> Result<crate::pdf::anti_ocr::AntiCopyOutput, String> {
    run_managed(&manager, "remove_anti_copy", None, move |_token| {
        crate::pdf::anti_ocr::process_copy(
            std::path::Path::new(&input),
            std::path::Path::new(&output),
            None,
        )
    })
    .await
}

#[tauri::command]
pub async fn has_pdf_bookmarks(input: String) -> Result<bool, String> {
    run_blocking(move || crate::pdf::header_footer::has_pdf_bookmarks(std::path::Path::new(&input)))
        .await
}

#[tauri::command]
pub async fn detect_pdf_signatures(
    input: String,
) -> Result<crate::pdf::signatures::SignatureInspection, String> {
    run_blocking(move || crate::pdf::signatures::inspect_signatures(std::path::Path::new(&input)))
        .await
}

#[tauri::command]
pub async fn remove_pdf_bookmarks(input: String) -> Result<String, String> {
    run_blocking(move || {
        crate::pdf::header_footer::remove_pdf_bookmarks(std::path::Path::new(&input))
            .map(|path| path.to_string_lossy().into_owned())
    })
    .await
}

#[tauri::command]
pub async fn plan_image_pdf(args: crate::pdf::image_convert::ImagePdfArgs) -> Result<crate::pdf::image_convert::ImagePdfPlan, String> {
    run_blocking(move || crate::pdf::image_convert::plan(&args)).await
}
#[tauri::command]
pub async fn export_image_pdf(args: crate::pdf::image_convert::ImagePdfArgs, manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>) -> Result<String, String> {
    run_managed(&manager, "export_image_pdf", None, move |_token| crate::pdf::image_convert::export(&args)).await
}

#[tauri::command]
pub async fn preview_long_slice(
    args: crate::pdf::long_slice::LongSliceArgs,
    preview_page: Option<usize>,
) -> Result<crate::pdf::long_slice::LongSlicePreviewResult, String> {
    run_blocking(move || {
        crate::pdf::long_slice::preview_long_slice(&args, preview_page.unwrap_or(1))
    })
    .await
}

#[tauri::command]
pub async fn process_long_slice(
    args: crate::pdf::long_slice::LongSliceArgs,
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
) -> Result<crate::pdf::long_slice::LongSliceResult, String> {
    run_managed(&manager, "process_long_slice", None, move |_token| {
        crate::pdf::long_slice::process_long_slice(&args)
    })
    .await
}

#[tauri::command]
pub async fn inspect_long_slice_metadata(
    input_path: String,
) -> Result<crate::pdf::long_slice::LongSliceFileMetadata, String> {
    run_blocking(move || {
        crate::pdf::long_slice::inspect_long_slice_metadata(std::path::Path::new(&input_path))
    })
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceCatalogRow {
    pub(crate) number: String,
    pub(crate) name: String,
    pub(crate) page_range: String,
}

#[tauri::command]
pub async fn export_evidence_catalog(output_path: String, rows: Vec<EvidenceCatalogRow>, source_paths: Vec<String>) -> Result<(), String> {
    run_blocking(move || {
        let output = std::path::Path::new(&output_path);
        if output.exists() {
            let canonical_output = std::fs::canonicalize(output)?;
            for source in source_paths {
                if std::fs::canonicalize(source).is_ok_and(|p| p == canonical_output) {
                    anyhow::bail!("不能覆盖已导入的源文件，请选择其他保存位置");
                }
            }
        }
        write_evidence_catalog(&output_path, &rows)
    }).await
}

#[tauri::command]
pub async fn export_merged_evidence_catalog(merged_path: String, rows: Vec<EvidenceCatalogRow>) -> Result<String, String> {
    run_blocking(move || write_merged_evidence_catalog(&merged_path, &rows)).await
}

pub(crate) fn write_merged_evidence_catalog(merged_path: &str, rows: &[EvidenceCatalogRow]) -> anyhow::Result<String> {
    let merged = std::path::Path::new(merged_path);
    if !merged.is_file() { anyhow::bail!("合并 PDF 不存在"); }
    let dir = merged.parent().unwrap_or_else(|| std::path::Path::new("."));
    let stem = format!("{}_证据目录", merged.file_stem().and_then(|s| s.to_str()).unwrap_or("合并证据"));
    for _attempt in 0..1024 {
        let path = crate::util::fs::unique_output_path(dir, &stem, "docx");
        let output = match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        };
        if let Err(error) = write_evidence_catalog_to_file(output, rows) {
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        return Ok(path.to_string_lossy().into_owned());
    }
    anyhow::bail!("无法在输出目录创建不冲突的证据目录文件，请检查目标目录权限或悬空符号链接")
}

pub(crate) fn write_evidence_catalog(output_path: &str, rows: &[EvidenceCatalogRow]) -> anyhow::Result<()> {
    let path = std::path::Path::new(output_path);
    if !path.extension().is_some_and(|s| s.eq_ignore_ascii_case("docx")) { anyhow::bail!("请选择 .docx 文件"); }
    if rows.is_empty() { anyhow::bail!("证据列表为空"); }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    // Atomic write via sibling temp file + sync_all + replace_file so failures never truncate existing .docx.
    let temp = crate::util::fs::sibling_temp_path(path, "docsy-catalog");
    let guard = crate::util::fs::TempPathGuard::new(temp.clone());
    let file = std::fs::File::create(&temp)?;
    write_evidence_catalog_to_file(file, rows)?;
    crate::util::fs::replace_file(&temp, path)?;
    drop(guard);
    Ok(())
}

fn write_evidence_catalog_to_file(mut output: std::fs::File, rows: &[EvidenceCatalogRow]) -> anyhow::Result<()> {
    use docx_rs::{
        AlignmentType, Docx, HeightRule, LineSpacing, PageMargin, PageOrientationType, Paragraph,
        Run, RunFonts, Shading, Table, TableCell, TableCellBorder, TableCellBorderPosition,
        TableCellBorders, TableCellMargins, TableRow, VAlignType, WidthType,
    };
    if rows.is_empty() { anyhow::bail!("证据列表为空"); }
    let widths = [702, 1833, 4033, 4880, 1415, 1040];
    let title_fonts = || RunFonts::new().ascii("Times New Roman").hi_ansi("Times New Roman").east_asia("黑体");
    let body_fonts = || RunFonts::new().ascii("Times New Roman").hi_ansi("Times New Roman").east_asia("仿宋");
    let title_run = |text: &str| Run::new().fonts(title_fonts()).add_text(text);
    let body_run = |text: &str| Run::new().fonts(body_fonts()).add_text(text);
    let cell_borders = || {
        let mut borders = TableCellBorders::with_empty();
        for pos in [
            TableCellBorderPosition::Top,
            TableCellBorderPosition::Left,
            TableCellBorderPosition::Bottom,
            TableCellBorderPosition::Right,
        ] {
            borders = borders.set(TableCellBorder::new(pos).size(4).color("404040"));
        }
        borders
    };
    let make_row = |values: &[&str], header: bool| {
        let cells = values.iter().enumerate().map(|(i, text)| {
            let run = body_run(text).size(24);
            let run = if header { run.bold() } else { run };
            let mut para = Paragraph::new()
                .align(if header || i == 0 || i == 5 { AlignmentType::Center } else { AlignmentType::Left })
                .add_run(run);
            para.property = para.property.line_spacing(LineSpacing::new().line(320).before(40).after(40));
            let cell = TableCell::new()
                .width(widths[i], WidthType::Dxa)
                .vertical_align(VAlignType::Center)
                .set_borders(cell_borders())
                .add_paragraph(para);
            if header { cell.shading(Shading::new().fill("EDEDED")) } else { cell }
        }).collect();
        TableRow::new(cells).row_height(if header { 460.0 } else { 700.0 }).height_rule(HeightRule::AtLeast)
    };
    let mut table_rows = vec![make_row(&["编号", "证据名称", "证据内容", "证明目的", "证据来源", "页码"], true)];
    for row in rows { table_rows.push(make_row(&[&row.number, &row.name, "", "", "", &row.page_range], false)); }
    let mut title_para = Paragraph::new()
        .align(AlignmentType::Center)
        .add_run(title_run("证  据  目  录").size(36).bold());
    title_para.property = title_para.property.line_spacing(LineSpacing::new().before(120).after(220));
    let meta_para = |label: &str| {
        let mut p = Paragraph::new().add_run(body_run(label).size(24));
        p.property = p.property.line_spacing(LineSpacing::new().before(100).after(80));
        p
    };
    let doc = Docx::new()
        .page_size(16838, 11906).page_orient(PageOrientationType::Landscape)
        .page_margin(PageMargin { top: 1800, right: 1440, bottom: 1800, left: 1440, header: 0, footer: 0, gutter: 0 })
        .add_paragraph(title_para)
        .add_paragraph(meta_para("提交人："))
        .add_table(
            Table::new(table_rows)
                .set_grid(widths.to_vec())
                .margins(TableCellMargins::new().margin(80, 108, 80, 108)),
        )
        .add_paragraph(meta_para("提交人："))
        .add_paragraph(meta_para("代理人："))
        .add_paragraph(meta_para("日期："));
    doc.build().pack(&mut output)?;
    Ok(())
}

#[cfg(test)]
mod evidence_catalog_tests {
    use super::*;
    #[test]
    fn automatic_catalog_does_not_replace_existing_file() {
        let root = crate::util::fs::temp_named_path("docsy-catalog-auto-test", "dir");
        std::fs::create_dir_all(&root).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(root.clone()).unwrap();
        let merged = root.join("合并.pdf");
        std::fs::write(&merged, b"placeholder").unwrap();
        let existing = root.join("合并_证据目录.docx");
        std::fs::write(&existing, b"keep").unwrap();
        let rows = vec![EvidenceCatalogRow { number: "1".into(), name: "甲".into(), page_range: "1–2".into() }];
        let output = write_merged_evidence_catalog(merged.to_str().unwrap(), &rows).unwrap();
        assert_ne!(std::path::Path::new(&output), existing);
        assert_eq!(std::fs::read(existing).unwrap(), b"keep");
        assert!(std::path::Path::new(&output).is_file());
    }

    #[test]
    fn writes_editable_catalog() {
        let path = std::env::temp_dir().join("docsy-evidence-catalog-test.docx");
        let rows = vec![EvidenceCatalogRow { number: "1".into(), name: "证据文件名称示例".into(), page_range: "1–3".into() }, EvidenceCatalogRow { number: "2".into(), name: "合同和附件".into(), page_range: "5–6".into() }];
        write_evidence_catalog(path.to_str().unwrap(), &rows).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml).unwrap();
        for text in ["证据文件名称示例", "5–6", "证明目的", "黑体", "仿宋", "w:tcBorders"] {
            assert!(xml.contains(text), "expected {text} in catalog xml");
        }
        if std::env::var_os("DOCSY_KEEP_CATALOG_FIXTURE").is_none() { std::fs::remove_file(path).unwrap(); }
    }
}
