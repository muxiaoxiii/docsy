use crate::commands::{run_blocking, run_managed};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};

static PDF_TEXT_LAYER_OP_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_pdf_text_layer_op_id() -> String {
    let seq = PDF_TEXT_LAYER_OP_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("convert_pdf_text_layer:{}:{seq}", std::process::id())
}

/// convert_pdf_text_layer 的返回结果（snake_case JSON，前端按此对接）。
#[derive(Debug, Serialize)]
pub struct PdfTextLayerResult {
    pub output_path: String,
    pub pages_with_text: usize,
    pub empty_pages: Vec<u32>,
    pub input_size: u64,
    pub output_size: u64,
    /// 空文本层页、扫描件提示等用户提示。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// PDF 文本层 → Markdown，支持页段（startPage/endPage，1-based 闭区间）与取消。
#[tauri::command]
pub async fn convert_pdf_text_layer(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    input: String,
    output_dir: Option<String>,
    start_page: Option<u32>,
    end_page: Option<u32>,
    operation_id: Option<String>,
) -> Result<PdfTextLayerResult, String> {
    let op_id = operation_id
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(next_pdf_text_layer_op_id);
    let op_id_for_task = op_id.clone();
    let result = run_managed(
        &manager,
        "convert_pdf_text_layer",
        Some(op_id),
        move |token| {
            if token.is_cancelled() {
                anyhow::bail!("操作已取消");
            }
            crate::markdown::pdf_to_md::convert_pdf_text_layer(
                &input,
                output_dir.as_deref(),
                start_page,
                end_page,
                Some(&op_id_for_task),
                Some(&token),
            )
        },
    )
    .await?;
    Ok(PdfTextLayerResult {
        output_path: result.output_path,
        pages_with_text: result.pages_with_text,
        empty_pages: result.empty_pages,
        input_size: result.input_size,
        output_size: result.output_size,
        warning: result.warning,
    })
}

/// convert_markdown 的返回结果（snake_case JSON，前端按此对接）。
#[derive(Debug, Serialize)]
pub struct ConvertMarkdownResult {
    pub output_path: String,
    pub direction: crate::markdown::Direction,
    pub source_format: String,
    pub output_format: String,
    pub input_size: u64,
    pub output_size: u64,
    /// 旧版 Office 或复杂版式转换时的保真度提示。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// convert_markdown_text 的返回结果（snake_case JSON，前端按此对接）。
#[derive(Debug, Serialize)]
pub struct ConvertMarkdownTextResult {
    pub warning: Option<String>,
    pub output_path: String,
    pub format: String,
    pub input_size: u64,
    pub output_size: u64,
}

/// 粘贴 Markdown 文本直接转换为 docx / xlsx / pptx / html（受 OperationManager 管理，支持取消）。
/// Tauri 参数 camelCase 约定：JS 端传 outputDir / fileStem。
#[tauri::command]
pub async fn convert_markdown_text(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    text: String,
    format: String,
    output_dir: Option<String>,
    file_stem: Option<String>,
    docx_style: Option<String>,
    rendered_media: Option<crate::markdown::media::RenderedMarkdown>,
    operation_id: Option<String>,
) -> Result<ConvertMarkdownTextResult, String> {
    let op_id = operation_id.filter(|id| !id.trim().is_empty());
    let result = run_managed(&manager, "convert_markdown_text", op_id, move |token| {
        if token.is_cancelled() {
            anyhow::bail!("操作已取消");
        }
        crate::markdown::convert_text_with_media(
            &text,
            &format,
            output_dir.as_deref(),
            file_stem.as_deref(),
            docx_style.as_deref(),
            rendered_media.as_ref(),
        )
    })
    .await?;
    Ok(ConvertMarkdownTextResult {
        warning: result.warning,
        output_path: result.output_path,
        format: result.format,
        input_size: result.input_size,
        output_size: result.output_size,
    })
}

#[tauri::command]
pub async fn convert_markdown(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    input: String,
    input_encoding: Option<String>,
    output_dir: Option<String>,
    doc_engine: Option<String>,
    output_format: Option<String>,
    docx_style: Option<String>,
    rendered_media: Option<crate::markdown::media::RenderedMarkdown>,
    operation_id: Option<String>,
) -> Result<ConvertMarkdownResult, String> {
    let op_id = operation_id.filter(|id| !id.trim().is_empty());
    let result = run_managed(&manager, "convert_markdown", op_id, move |token| {
        if token.is_cancelled() {
            anyhow::bail!("操作已取消");
        }
        crate::markdown::convert_with_media(
            &input,
            output_dir.as_deref(),
            doc_engine.as_deref(),
            output_format.as_deref(),
            docx_style.as_deref(),
            rendered_media.as_ref(),
            input_encoding.as_deref(),
        )
    })
    .await?;
    Ok(ConvertMarkdownResult {
        output_path: result.output_path,
        direction: result.direction,
        source_format: result.source_format,
        output_format: result.output_format,
        input_size: result.input_size,
        output_size: result.output_size,
        warning: result.warning,
    })
}

/// 读取用户选定的 Markdown 文件用于复制到剪贴板，复用与转换一致的 16 MB 限额与严格编码解码，
/// 避免 `plugin-fs` 默认作用域拦截拖拽/外部盘路径。
#[tauri::command]
pub async fn read_markdown_for_copy(
    input: String,
    input_encoding: Option<String>,
) -> Result<String, String> {
    run_blocking(move || {
        let path = std::path::Path::new(&input);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(
            ext.as_str(),
            "md" | "markdown" | "mdown" | "mkdn" | "mdwn" | "mdtxt"
        ) {
            anyhow::bail!("仅支持读取 Markdown 文件用于复制");
        }
        crate::markdown::encoding::read_markdown(path, input_encoding.as_deref())
    })
    .await
}

/// Read-only plan: only mathematical/diagram sources are sent to the local renderer.
#[tauri::command]
pub async fn prepare_markdown_media(
    input: Option<String>,
    text: Option<String>,
    input_encoding: Option<String>,
) -> Result<crate::markdown::media::Preparation, String> {
    run_blocking(move || {
        let source = match (input, text) {
            (Some(path), None) => crate::markdown::encoding::read_markdown(
                std::path::Path::new(&path),
                input_encoding.as_deref(),
            )?,
            (None, Some(text)) => text,
            _ => anyhow::bail!("请选择 Markdown 文件或粘贴文本"),
        };
        crate::markdown::media::prepare_checked(&source)
    })
    .await
}
