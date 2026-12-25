//! Markdown ↔ Office 文档转换。
//!
//! - `.md` / `.markdown` → `.docx` / `.xlsx` / `.pptx` / `.html`
//! - Office / OpenDocument / RTF / CSV / EPUB / HTML → `.md`
//! - `.doc` → 默认 `doc2x` 侧车转临时 `.docx` 再提取；可选 `extract`（AnyDoc）
//!   或 `word`（本机 Word/WPS 高保真）。无需用户先手动另存。

mod docx_to_md;
mod html_to_md;
pub(crate) mod encoding;
mod md_to_docx;
pub(crate) mod media;
mod omml;
pub(crate) mod pdf_to_md;

use anyhow::{Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

use crate::util::fs::{
    replace_file, sibling_temp_path, unique_output_path, write_private_file, TempDirGuard,
    TempPathGuard,
};

/// 转换方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    MdToDocx,
    MdToXlsx,
    MdToPptx,
    MdToHtml,
    OfficeToMd,
    PdfToMd,
    HtmlToMd,
}

#[derive(Debug, Serialize)]
pub struct ConvertResult {
    pub output_path: String,
    pub direction: Direction,
    pub source_format: String,
    pub output_format: String,
    pub input_size: u64,
    pub output_size: u64,
    /// 有损语义转换时的用户提示（如宏、精确版式或动画无法写入 Markdown）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// Markdown 能生成的输出格式：三种 Office 格式 + HTML 网页。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfficeOutputFormat {
    Docx,
    Xlsx,
    Pptx,
    Html,
}

impl OfficeOutputFormat {
    fn parse(value: Option<&str>) -> Result<Self> {
        match value.unwrap_or("docx") {
            "docx" => Ok(Self::Docx),
            "xlsx" => Ok(Self::Xlsx),
            "pptx" => Ok(Self::Pptx),
            "html" => Ok(Self::Html),
            other => anyhow::bail!("不支持的 Markdown 输出格式: {other}"),
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::Pptx => "pptx",
            Self::Html => "html",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::Pptx => "pptx",
            Self::Html => "html",
        }
    }

    fn direction(self) -> Direction {
        match self {
            Self::Docx => Direction::MdToDocx,
            Self::Xlsx => Direction::MdToXlsx,
            Self::Pptx => Direction::MdToPptx,
            Self::Html => Direction::MdToHtml,
        }
    }
}

/// .doc 转换引擎：
/// - `doc2x`（默认）：Casy 式侧车 `.doc` → 临时 `.docx`，再走 DOCX 提取
/// - `extract`：AnyDoc 直接提取结构化 Markdown
/// - `word`：本机 Word/WPS 自动化另存临时 `.docx`（高保真）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocEngine {
    Doc2x,
    Extract,
    Word,
}

fn parse_doc_engine(value: Option<&str>) -> Result<DocEngine> {
    match value.unwrap_or("doc2x") {
        "doc2x" => Ok(DocEngine::Doc2x),
        "extract" => Ok(DocEngine::Extract),
        "word" => Ok(DocEngine::Word),
        other => anyhow::bail!("未知的 .doc 转换引擎: {other}"),
    }
}

/// 按扩展名判定转换方向；不支持的类型报错。
fn source_extension(input: &Path) -> String {
    input
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_markdown_input(input: &Path) -> bool {
    matches!(
        source_extension(input).as_str(),
        "md" | "markdown" | "mdown" | "mkdn" | "mdwn" | "mdtxt"
    )
}

fn is_office_input(input: &Path) -> bool {
    matches!(
        source_extension(input).as_str(),
        "doc"
            | "docx"
            | "docm"
            | "xls"
            | "xlsx"
            | "xlsm"
            | "xlsb"
            | "ppt"
            | "pptx"
            | "pptm"
            | "pps"
            | "ppsx"
            | "ppsm"
            | "pot"
            | "potx"
            | "potm"
            | "odt"
            | "ods"
            | "odp"
            | "rtf"
            | "csv"
            | "epub"
    )
}

fn is_pdf_input(input: &Path) -> bool {
    source_extension(input) == "pdf"
}

fn is_html_input(input: &Path) -> bool {
    matches!(source_extension(input).as_str(), "html" | "htm")
}

fn detect_direction(input: &Path) -> Result<Direction> {
    let ext = source_extension(input);
    match ext.as_str() {
        "md" | "markdown" | "mdown" | "mkdn" | "mdwn" | "mdtxt" => Ok(Direction::MdToDocx),
        "pdf" => Ok(Direction::PdfToMd),
        "html" | "htm" => Ok(Direction::HtmlToMd),
        _ if is_office_input(input) => Ok(Direction::OfficeToMd),
        _ => anyhow::bail!("不支持的文件类型: {}", input.display()),
    }
}

/// 生成不会与 `<stem>.md` 或 `<stem>_assets` 冲突的 Markdown 输出路径。
pub(crate) fn unique_markdown_output_path(dir: &Path, stem: &str) -> PathBuf {
    let available = |candidate_stem: &str| {
        let md = dir.join(format!("{candidate_stem}.md"));
        let assets = dir.join(format!("{candidate_stem}_assets"));
        std::fs::symlink_metadata(&md).is_err() && std::fs::symlink_metadata(&assets).is_err()
    };
    if available(stem) {
        return dir.join(format!("{stem}.md"));
    }
    for i in 2..10_000 {
        let candidate_stem = format!("{stem}-{i}");
        if available(&candidate_stem) {
            return dir.join(format!("{candidate_stem}.md"));
        }
    }
    unique_output_path(dir, stem, "md")
}

/// 计算输出路径：默认放输入同目录，文件名同 stem 换后缀，撞名时自动加序号。
pub(crate) fn output_path_for(
    input: &Path,
    output_dir: Option<&str>,
    extension: &str,
) -> Result<PathBuf> {
    let dir = match output_dir {
        Some(d) => {
            let dir = PathBuf::from(d);
            if !dir.is_dir() {
                anyhow::bail!("输出目录不存在: {}", dir.display());
            }
            dir
        }
        None => input
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(".")),
    };
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .context("无法解析输入文件名")?;
    if extension.eq_ignore_ascii_case("md") {
        Ok(unique_markdown_output_path(&dir, stem))
    } else {
        Ok(unique_output_path(&dir, stem, extension))
    }
}

/// 旧版 .doc → 临时 .docx，走 doc2x 侧车（默认路径，无需用户手动另存）。
fn convert_doc_to_temp_docx_with_doc2x(input: &Path) -> Result<TempPathGuard> {
    crate::operations::check_current_cancelled()?;
    let bytes = std::fs::read(input)
        .with_context(|| format!("读取旧版 .doc 文件失败: {}", input.display()))?;
    let converted = crate::doc2docx::convert_doc_to_docx(&bytes)
        .with_context(|| format!("doc2x 转换 .doc → .docx 失败: {}", input.display()))?;
    let guard_path = crate::util::fs::temp_named_path("docsy-doc2docx", "docx");
    let guard = TempPathGuard::new(guard_path.clone());
    write_private_file(&guard_path, &converted)
        .with_context(|| format!("无法写入转换后的 docx: {}", guard_path.display()))?;
    if !guard_path.is_file() {
        anyhow::bail!("doc2x 未生成预期输出: {}", guard_path.display());
    }
    Ok(guard)
}

/// 旧版 .doc → 临时 .docx，走本机 Word/WPS 自动化（可选高保真引擎）。
fn convert_doc_to_temp_docx_with_word(input: &Path) -> Result<TempPathGuard> {
    crate::operations::check_current_cancelled()?;
    let guard_path = crate::util::fs::temp_named_path("docsy-doc2docx-word", "docx");
    let guard = TempPathGuard::new(guard_path.clone());
    word_save_as_docx(input, guard.path()).with_context(|| {
        format!(
            "Word/WPS 自动转换失败: {}。可改用默认 doc2x 引擎，或用 Word/WPS 手动另存为 .docx 后再转换。",
            input.display()
        )
    })?;
    if !guard.path().is_file() {
        anyhow::bail!(
            "Word/WPS 未生成预期输出: {}。可改用默认 doc2x 引擎，或手动另存为 .docx 后再转换。",
            guard.path().display()
        );
    }
    crate::util::fs::set_private_permissions(guard.path()).ok();
    Ok(guard)
}

/// Windows：COM 自动化，先 Word.Application，失败再 KWPS.Application（WPS 文字）。
/// FileFormat 16 = wdFormatXMLDocument (.docx)。
/// 路径通过环境变量传递到静态脚本，彻底杜绝 PowerShell 5.1 弯引号/注入风险。
#[cfg(windows)]
fn word_save_as_docx(input: &Path, output: &Path) -> Result<()> {
    let canonical_input = std::fs::canonicalize(input).context("读取 .doc 文件失败")?;
    let strip_verbatim = |p: &Path| {
        let s = p.to_string_lossy();
        s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
    };
    let input_str = strip_verbatim(&canonical_input);
    let output_str = strip_verbatim(output);
    const SCRIPT: &str = "\
        $ErrorActionPreference='Stop';\
        $inPath=$env:DOCSY_WORD_INPUT;\
        $outPath=$env:DOCSY_WORD_OUTPUT;\
        $app=$null;$doc=$null;\
        try {\
          try { $app=New-Object -ComObject Word.Application } catch { $app=New-Object -ComObject KWPS.Application };\
          $app.Visible=$false;\
          try { $app.DisplayAlerts=0 } catch { };\
          $doc=$app.Documents.Open($inPath, $false, $true);\
          try { $doc.SaveAs2($outPath, 16) } catch { $doc.SaveAs($outPath, 16) };\
        } finally {\
          if ($doc -ne $null) { try { $doc.Close([ref]$false) | Out-Null } catch { } };\
          if ($app -ne $null) { try { $app.Quit() | Out-Null } catch { } };\
          [System.GC]::Collect();\
          [System.GC]::WaitForPendingFinalizers();\
        }";
    let mut cmd = crate::external::hidden_command("powershell");
    cmd.env("DOCSY_WORD_INPUT", &input_str)
        .env("DOCSY_WORD_OUTPUT", &output_str)
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            SCRIPT,
        ]);
    let result =
        crate::external::command_output_with_timeout(&mut cmd, std::time::Duration::from_secs(120))
            .context("执行 Word/WPS 转换进程失败")?;
    if !result.status.success() {
        anyhow::bail!(
            "Word/WPS 进程返回错误: {}",
            crate::external::command_failure_detail(&result)
        );
    }
    Ok(())
}

/// macOS：AppleScript 驱动 Microsoft Word 另存（format document default = .docx）。
/// WPS for Mac 不支持 AppleScript，与证据模块的 doc→pdf 保持一致只走 Word。
#[cfg(target_os = "macos")]
fn word_save_as_docx(input: &Path, output: &Path) -> Result<()> {
    let input = std::fs::canonicalize(input).context("读取 .doc 文件失败")?;
    let script = r#"
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set inputHfsPath to POSIX file inputPath as text
  set outputFile to POSIX file outputPath
  set docRef to missing value
  tell application "Microsoft Word"
    set visible to false
    try
      open file inputHfsPath
      set docRef to active document
      save as docRef file name outputFile file format format document default
    on error errMsg number errNum
      try
        if docRef is not missing value then close docRef saving no
      end try
      error errMsg number errNum
    end try
    close docRef saving no
  end tell
end run
"#;
    let mut command = crate::external::hidden_command("osascript");
    command
        .arg("-e")
        .arg(script)
        .arg(input.display().to_string())
        .arg(output.display().to_string());
    let result = crate::external::command_output_with_timeout(
        &mut command,
        std::time::Duration::from_secs(120),
    )
    .context("执行 Microsoft Word 转换进程失败")?;
    if !result.status.success() {
        anyhow::bail!(
            "Microsoft Word 进程返回错误: {}",
            crate::external::command_failure_detail(&result)
        );
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn word_save_as_docx(_input: &Path, _output: &Path) -> Result<()> {
    anyhow::bail!("当前平台不支持 Word/WPS 自动转换，请手动另存为 .docx")
}

fn markdown_to_office(
    input: &Path,
    output: &Path,
    target: OfficeOutputFormat,
    style: md_to_docx::DocxStylePreset,
    rendered: Option<&media::RenderedMarkdown>,
    input_encoding: Option<&str>,
) -> Result<Option<String>> {
    let markdown = encoding::read_markdown(input, input_encoding)?;
    let rich = media::resolve(&markdown, rendered)?;
    export_rich_markdown(
        &rich,
        output,
        target,
        style,
        Some(input.parent().unwrap_or_else(|| Path::new("."))),
        input.file_stem().and_then(|s| s.to_str()).unwrap_or("文档"),
    )
}

fn export_rich_markdown(
    rich: &media::RichMarkdown,
    output: &Path,
    target: OfficeOutputFormat,
    style: md_to_docx::DocxStylePreset,
    resource_root: Option<&Path>,
    title: &str,
) -> Result<Option<String>> {
    crate::operations::check_current_cancelled()?;
    let staged = sibling_temp_path(output, "docsy-export");
    let staged_guard = TempPathGuard::new(staged.clone());
    match target {
        OfficeOutputFormat::Docx => {
            let bytes = md_to_docx::build_docx_with_resources(
                &rich.text,
                resource_root,
                style,
                Some(&rich.assets),
            )?;
            crate::operations::check_current_cancelled()?;
            std::fs::write(&staged, bytes).context("无法写入 Word 临时文件")?;
        }
        OfficeOutputFormat::Html => {
            std::fs::write(
                &staged,
                wrap_html_fragment(title, &media::html_fragment(rich)),
            )
            .context("无法写入 HTML 临时文件")?;
        }
        OfficeOutputFormat::Xlsx | OfficeOutputFormat::Pptx => {
            let format = if target == OfficeOutputFormat::Xlsx {
                office_oxide::DocumentFormat::Xlsx
            } else {
                office_oxide::DocumentFormat::Pptx
            };
            office_oxide::create::create_from_ir(
                &media::office_ir(rich, format, resource_root),
                format,
                &staged,
            )
            .map_err(|e| anyhow::anyhow!("生成 Office 文件失败: {e}"))?;
        }
    }
    crate::operations::check_current_cancelled()?;
    replace_file(staged_guard.path(), output).context("无法发布输出文件")?;
    Ok(media_warning(rich, target))
}

/// 将 AnyDoc 可识别的 Office 文档提取为 Markdown。
///
/// 此路径只读取内容，绝不执行 Office 宏；导出的 Markdown 保留语义样式而非页面像素布局。
#[derive(Debug, Default)]
struct OfficeImportFacts {
    asset_count: usize,
    note_count: usize,
}

fn office_asset_dir(output: &Path) -> Result<PathBuf> {
    let parent = output.parent().unwrap_or_else(|| Path::new("."));
    let stem = output
        .file_stem()
        .and_then(|value| value.to_str())
        .context("无法解析 Markdown 输出文件名")?;
    Ok(parent.join(format!("{stem}_assets")))
}

fn office_to_markdown(input: &Path, output: &Path) -> Result<OfficeImportFacts> {
    crate::operations::check_current_cancelled()?;
    let asset_dir = office_asset_dir(output)?;
    let asset_dir_name = asset_dir
        .file_name()
        .and_then(|value| value.to_str())
        .context("无法解析 Markdown 资源目录名")?;
    let converted = docsy_anydoc::docsy::extract_office_markdown(input, asset_dir_name)
        .map_err(|error| anyhow::anyhow!("读取 Office 文档失败: {error}"))?;
    if converted.markdown.trim().is_empty() {
        anyhow::bail!("未从文件中提取到可转换的文本内容: {}", input.display());
    }
    crate::operations::check_current_cancelled()?;
    let staged_md = sibling_temp_path(output, "docsy-office-md");
    let staged_md_guard = TempPathGuard::new(staged_md.clone());
    std::fs::write(&staged_md, &converted.markdown)
        .with_context(|| format!("无法写入 Markdown 临时文件: {}", staged_md.display()))?;

    let staged_assets = if !converted.assets.is_empty() {
        let tmp_dir = sibling_temp_path(&asset_dir, "docsy-office-assets");
        std::fs::create_dir_all(&tmp_dir)
            .with_context(|| format!("无法创建临时资源目录: {}", tmp_dir.display()))?;
        let guard = TempDirGuard::new(tmp_dir.clone()).context("设置临时资源目录失败")?;
        for asset in &converted.assets {
            let asset_path = tmp_dir.join(&asset.file_name);
            std::fs::write(&asset_path, &asset.bytes)
                .with_context(|| format!("无法导出资源文件: {}", asset_path.display()))?;
        }
        Some(guard)
    } else {
        None
    };

    crate::operations::check_current_cancelled()?;
    if let Some(assets_guard) = staged_assets {
        if asset_dir.exists() {
            for asset in &converted.assets {
                replace_file(
                    &assets_guard.path().join(&asset.file_name),
                    &asset_dir.join(&asset.file_name),
                )
                .with_context(|| format!("无法发布资源文件: {}", asset.file_name))?;
            }
        } else {
            std::fs::rename(assets_guard.path(), &asset_dir)
                .with_context(|| format!("无法发布资源目录: {}", asset_dir.display()))?;
        }
    }
    replace_file(staged_md_guard.path(), output)
        .with_context(|| format!("无法发布 Markdown 文件: {}", output.display()))?;
    Ok(OfficeImportFacts {
        asset_count: converted.asset_count,
        note_count: converted.note_count,
    })
}

fn office_input_warning(extension: &str, facts: &OfficeImportFacts) -> Option<String> {
    let base = match extension {
        "docm" => Some("文档中的宏不会执行，也不会写入 Markdown 输出。".to_string()),
        "ppt" | "pptx" | "pps" | "ppsx" | "pot" | "potx" => Some(
            "已提取幻灯片文字、列表、表格和讲者备注；动画、精确布局与图形效果无法在 Markdown 中保留。"
                .to_string(),
        ),
        "pptm" | "ppsm" | "potm" => Some(
            "文档中的宏不会执行；已提取幻灯片文字、列表、表格和讲者备注，动画与精确布局无法在 Markdown 中保留。"
                .to_string(),
        ),
        "xls" | "xlsx" | "xlsb" => Some(
            "已提取工作表结构和单元格内容；公式显示结果、图表、条件格式和精确列宽无法完整映射到 Markdown。"
                .to_string(),
        ),
        "xlsm" => Some(
            "文档中的宏不会执行；已提取工作表结构和单元格内容，图表、条件格式和精确列宽无法完整映射到 Markdown。"
                .to_string(),
        ),
        "odt" | "ods" | "odp" | "rtf" => Some(
            "已提取可表达的正文结构和文字样式；精确页面版式可能与源文件不同。".to_string(),
        ),
        "epub" => Some(
            "已提取电子书章节正文结构；内嵌样式、字体和精确排版不会在 Markdown 中保留。"
                .to_string(),
        ),
        _ => None,
    };
    let mut notices = base.into_iter().collect::<Vec<_>>();
    if facts.asset_count > 0 {
        notices.push(format!(
            "已导出 {} 个嵌入资源到同级 assets 目录。",
            facts.asset_count
        ));
    }
    if facts.note_count > 0 {
        notices.push(format!("已保留 {} 条脚注或尾注。", facts.note_count));
    }
    (!notices.is_empty()).then(|| notices.join(" "))
}

#[cfg(test)]
pub fn convert(
    input: &str,
    output_dir: Option<&str>,
    doc_engine: Option<&str>,
    output_format: Option<&str>,
    docx_style: Option<&str>,
) -> Result<ConvertResult> {
    convert_with_media(
        input,
        output_dir,
        doc_engine,
        output_format,
        docx_style,
        None,
        None,
    )
}

pub fn convert_with_media(
    input: &str,
    output_dir: Option<&str>,
    doc_engine: Option<&str>,
    output_format: Option<&str>,
    docx_style: Option<&str>,
    rendered: Option<&media::RenderedMarkdown>,
    input_encoding: Option<&str>,
) -> Result<ConvertResult> {
    let input_path = PathBuf::from(input);
    if !input_path.is_file() {
        anyhow::bail!("输入文件不存在: {input}");
    }
    let ext = source_extension(&input_path);
    let markdown_input = is_markdown_input(&input_path);
    let pdf_input = is_pdf_input(&input_path);
    let detected_direction = detect_direction(&input_path)?;
    // Office → Markdown 不消费 Markdown 输出参数，避免旧调用方传入无关值导致失败。
    let target = if markdown_input {
        OfficeOutputFormat::parse(output_format)?
    } else {
        OfficeOutputFormat::Docx
    };
    let style = if markdown_input {
        md_to_docx::DocxStylePreset::parse(docx_style)?
    } else {
        md_to_docx::DocxStylePreset::Legal
    };
    let output_extension = if markdown_input {
        target.extension()
    } else {
        "md"
    };
    let output_path = output_path_for(&input_path, output_dir, output_extension)?;
    let input_size = std::fs::metadata(&input_path)
        .with_context(|| format!("无法读取输入文件信息: {input}"))?
        .len();
    let mut warning: Option<String> = None;

    let (direction, source_format, output_format) = if markdown_input {
        warning = markdown_to_office(
            &input_path,
            &output_path,
            target,
            style,
            rendered,
            input_encoding,
        )?;
        (
            target.direction(),
            "markdown".to_string(),
            target.label().to_string(),
        )
    } else if pdf_input {
        // 非命令调用同样走流式实现；此路径没有可取消任务时传 None。
        let extracted =
            pdf_to_md::convert_pdf_text_layer(input, output_dir, None, None, None, None)?;
        return Ok(ConvertResult {
            output_path: extracted.output_path,
            direction: Direction::PdfToMd,
            source_format: "pdf".to_string(),
            output_format: "markdown".to_string(),
            input_size: extracted.input_size,
            output_size: extracted.output_size,
            warning: extracted.warning,
        });
    } else if is_html_input(&input_path) {
        let out_path = html_to_md::convert(&input_path, output_dir, input_encoding)?;
        let out_meta = std::fs::metadata(&out_path)
            .with_context(|| format!("输出文件生成失败: {out_path}"))?;
        return Ok(ConvertResult {
            output_path: out_path,
            direction: Direction::HtmlToMd,
            source_format: "html".to_string(),
            output_format: "markdown".to_string(),
            input_size,
            output_size: out_meta.len(),
            warning: Some(
                "已按语义结构提取 HTML 正文；复杂 CSS 布局、脚本交互与精确样式无法保留。"
                    .to_string(),
            ),
        });
    } else {
        match ext.as_str() {
            "docx" | "docm" => {
                if let Err(error) = docx_to_md::convert(&input_path, &output_path) {
                    let facts =
                        office_to_markdown(&input_path, &output_path).with_context(|| {
                            format!("Docsy Word 读取器失败（{error}），AnyDoc 兜底读取也失败")
                        })?;
                    warning = office_input_warning(&ext, &facts).or_else(|| {
                        Some(
                            "已使用兼容读取器导出 Markdown；个别图片或细节格式可能简化。"
                                .to_string(),
                        )
                    });
                }
            }
            "doc" => {
                let engine = parse_doc_engine(doc_engine)?;
                match engine {
                    DocEngine::Doc2x => match convert_doc_to_temp_docx_with_doc2x(&input_path) {
                        Ok(guard) => {
                            if let Err(docx_err) = docx_to_md::convert(guard.path(), &output_path) {
                                log::warn!(
                                    "docx_to_md failed after doc2x for {input}: {docx_err:#}; falling back to AnyDoc"
                                );
                                let facts = office_to_markdown(guard.path(), &output_path)
                                    .or_else(|_| office_to_markdown(&input_path, &output_path))
                                    .with_context(|| {
                                        format!(
                                            "doc2x 转换后的 docx 提取失败（{docx_err:#}），AnyDoc 兜底读取也失败"
                                        )
                                    })?;
                                warning = office_input_warning(&ext, &facts).or_else(|| {
                                    Some(
                                        "已使用兼容读取器导出 Markdown；个别图片或细节格式可能简化。"
                                            .to_string(),
                                    )
                                });
                            }
                        }
                        Err(doc2x_error) => {
                            // 侧车缺失或失败时退回 AnyDoc 直读，仍不打断队列。
                            log::warn!("doc2x path failed for {input}: {doc2x_error:#}");
                            let facts = office_to_markdown(&input_path, &output_path)
                                .with_context(|| {
                                    format!(
                                        "doc2x 转换失败（{doc2x_error:#}），AnyDoc 直读也失败"
                                    )
                                })?;
                            warning = office_input_warning(&ext, &facts).or_else(|| {
                                Some(
                                    "已使用兼容读取器导出 Markdown；个别图片或细节格式可能简化。"
                                        .to_string(),
                                )
                            });
                        }
                    },
                    DocEngine::Word => {
                        let guard = convert_doc_to_temp_docx_with_word(&input_path)?;
                        if let Err(docx_err) = docx_to_md::convert(guard.path(), &output_path) {
                            let facts = office_to_markdown(guard.path(), &output_path)
                                .with_context(|| {
                                    format!(
                                        "Word 另存后的 docx 提取失败（{docx_err:#}），AnyDoc 兜底读取也失败"
                                    )
                                })?;
                            warning = office_input_warning(&ext, &facts).or_else(|| {
                                Some(
                                    "已使用兼容读取器导出 Markdown；个别图片或细节格式可能简化。"
                                        .to_string(),
                                )
                            });
                        }
                    }
                    DocEngine::Extract => {
                        let facts = office_to_markdown(&input_path, &output_path)?;
                        let base =
                            "已直接读取旧版 .doc；复杂图文排版可改用 doc2x 或 Word/WPS 中转以获得更完整的结构。"
                                .to_string();
                        warning = office_input_warning(&ext, &facts)
                            .map(|notice| format!("{base} {notice}"))
                            .or(Some(base));
                    }
                }
            }
            _ => {
                let facts = office_to_markdown(&input_path, &output_path)?;
                warning = office_input_warning(&ext, &facts);
            }
        }
        if warning.is_none() && ext == "docm" {
            warning = office_input_warning(&ext, &OfficeImportFacts::default());
        }
        (detected_direction, ext, "markdown".to_string())
    };

    let output_size = std::fs::metadata(&output_path)
        .with_context(|| format!("输出文件生成失败: {}", output_path.display()))?
        .len();
    Ok(ConvertResult {
        output_path: output_path.display().to_string(),
        direction,
        source_format,
        output_format,
        input_size,
        output_size,
        warning,
    })
}

/// `convert_markdown_text` 的返回结果（snake_case JSON）。
#[derive(Debug, Serialize)]
pub struct ConvertTextResult {
    pub warning: Option<String>,
    pub output_path: String,
    pub format: String,
    pub input_size: u64,
    pub output_size: u64,
}

/// 粘贴即转的输出目录：显式指定 > 用户 Downloads > 系统临时目录。
fn text_output_dir(output_dir: Option<&str>) -> Result<PathBuf> {
    match output_dir {
        Some(d) => {
            let dir = PathBuf::from(d);
            if !dir.is_dir() {
                anyhow::bail!("输出目录不存在: {}", dir.display());
            }
            Ok(dir)
        }
        None => Ok(dirs::download_dir().unwrap_or_else(std::env::temp_dir)),
    }
}

/// 粘贴文本的文件名主干：用户指定（做安全清洗），否则 `文档-<时间戳>`。
fn text_file_stem(file_stem: Option<&str>) -> String {
    match file_stem.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => crate::util::fs::safe_file_stem(s),
        None => format!("文档-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")),
    }
}

/// 最小 HTML 骨架：utf-8 meta + 清晰可读且兼顾打印的排版样式。
fn wrap_html_fragment(title: &str, fragment: &str) -> String {
    let title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;");
    format!(
        "<!DOCTYPE html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\">\n\
<title>{title}</title>\n<style>\n\
body {{ max-width: 820px; margin: 2em auto; padding: 0 1.25em; color: #1f2328; \
font-family: -apple-system, \"Segoe UI\", \"PingFang SC\", \"Microsoft YaHei\", sans-serif; \
line-height: 1.75; word-wrap: break-word; }}\n\
h1, h2, h3, h4 {{ color: #162820; line-height: 1.35; margin-top: 1.4em; margin-bottom: 0.55em; }}\n\
h1 {{ font-size: 1.75em; padding-bottom: 0.35em; border-bottom: 1px solid #d8d2c7; }}\n\
p {{ margin: 0.7em 0; }}\n\
code {{ background: #f3efe6; color: #1f2328; padding: 0.15em 0.38em; border-radius: 4px; \
font-family: Consolas, Menlo, monospace; font-size: 0.92em; }}\n\
pre {{ background: #f3efe6; border-radius: 6px; padding: 0.85em 1em; overflow-x: auto; }}\n\
pre code {{ display: block; padding: 0; background: transparent; }}\n\
table {{ border-collapse: collapse; width: 100%; margin: 1em 0; }}\n\
th, td {{ border: 1px solid #d8d2c7; padding: 0.45em 0.8em; text-align: left; vertical-align: top; }}\n\
th {{ background: #f3efe6; font-weight: 600; }}\n\
tr:nth-child(even) td {{ background: #faf8f4; }}\n\
blockquote {{ margin: 0.9em 0; padding: 0.4em 0.9em; border-left: 4px solid #234236; \
background: #faf8f4; color: #46534e; }}\n\
img {{ max-width: 100%; height: auto; border-radius: 6px; }}\n\
@media print {{ body {{ max-width: none; margin: 0; padding: 0; }} \
pre, blockquote, table, img {{ break-inside: avoid; }} }}\n\
</style>\n</head>\n<body>\n{fragment}</body>\n</html>\n"
    )
}

/// Markdown → 完整 HTML 文档（含骨架样式）。文件队列与粘贴即转共用。
#[cfg(test)]
fn markdown_to_html_document(title: &str, markdown: &str) -> String {
    wrap_html_fragment(title, &safe_html_fragment(markdown))
}

/// Exported for DOCX hyperlinks and HTML destinations. Percent-decodes path
/// segments so `%2e%2e` traversal cannot bypass the `..` check.
pub(crate) fn safe_export_url(url: &str, image: bool) -> bool {
    if url.chars().any(|c| c.is_control() || c == '\\') {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
    {
        return false;
    }
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return true;
    }
    if !image && lower.starts_with("mailto:") {
        return true;
    }
    if url.starts_with('#') {
        return !url.chars().any(|c| c.is_control() || c == '\\');
    }
    if url.contains(':') || url.starts_with('/') {
        return false;
    }
    // Decode the whole path first so `%2e%2e/`, `%5c` (backslash), `%2f` (leading slash),
    // `%3a` (scheme colon), or encoded control characters cannot bypass path safety checks.
    let decoded = percent_decode_path_segment(url);
    if decoded.starts_with('/')
        || decoded.contains('\\')
        || decoded.contains(':')
        || decoded.chars().any(|c| c.is_control())
    {
        return false;
    }
    for part in decoded.split(['/', '?', '#']) {
        if part == ".." || part.contains('\0') {
            return false;
        }
    }
    true
}

pub(crate) fn percent_decode_path_segment(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Raw HTML is displayed as text. Only known navigation protocols are active;
/// locally rendered PNG data URLs are added afterwards by media::html_fragment.
fn safe_html_fragment(markdown: &str) -> String {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    fn safe_url(url: &str, image: bool) -> bool {
        crate::markdown::safe_export_url(url, image)
    }
    let parser = Parser::new_ext(
        markdown,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    )
    .map(|event| match event {
        Event::Html(text) | Event::InlineHtml(text) => Event::Text(text),
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let dest_url = if safe_url(&dest_url, false) {
                dest_url
            } else {
                "".into()
            };
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            })
        }
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let dest_url = if safe_url(&dest_url, true) {
                dest_url
            } else {
                "".into()
            };
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title,
                id,
            })
        }
        other => other,
    });
    let mut fragment = String::new();
    pulldown_cmark::html::push_html(&mut fragment, parser);
    fragment
}

/// 粘贴 Markdown 文本直接转换为 Office / HTML 文件。
#[cfg(test)]
pub fn convert_text(
    text: &str,
    format: &str,
    output_dir: Option<&str>,
    file_stem: Option<&str>,
    docx_style: Option<&str>,
) -> Result<ConvertTextResult> {
    convert_text_with_media(text, format, output_dir, file_stem, docx_style, None)
}

pub fn convert_text_with_media(
    text: &str,
    format: &str,
    output_dir: Option<&str>,
    file_stem: Option<&str>,
    docx_style: Option<&str>,
    rendered: Option<&media::RenderedMarkdown>,
) -> Result<ConvertTextResult> {
    if text.trim().is_empty() {
        anyhow::bail!("粘贴内容为空，无法转换");
    }
    let ext = match format {
        "docx" | "xlsx" | "pptx" | "html" => format,
        other => anyhow::bail!("不支持的输出格式: {other}（支持 docx / xlsx / pptx / html）"),
    };
    let dir = text_output_dir(output_dir)?;
    let stem = text_file_stem(file_stem);
    let output_path = unique_output_path(&dir, &stem, ext);

    let rich = media::resolve(text, rendered)?;
    // Pasted text has no authorized resource directory; never borrow the system tmp directory.
    let warning = export_rich_markdown(
        &rich,
        &output_path,
        OfficeOutputFormat::parse(Some(ext))?,
        md_to_docx::DocxStylePreset::parse(docx_style)?,
        None,
        &stem,
    )?;

    let output_size = std::fs::metadata(&output_path)
        .with_context(|| format!("输出文件生成失败: {}", output_path.display()))?
        .len();
    Ok(ConvertTextResult {
        warning,
        output_path: output_path.display().to_string(),
        format: ext.to_string(),
        input_size: text.len() as u64,
        output_size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_export_url_rejects_encoded_traversal_and_dangerous_protocols() {
        assert!(safe_export_url("https://example.com/a", false));
        assert!(safe_export_url("docs/pic.png", true));
        assert!(safe_export_url("#section", false));
        assert!(!safe_export_url("javascript:alert(1)", false));
        assert!(!safe_export_url("JAVASCRIPT:alert(1)", false));
        assert!(!safe_export_url("file:///etc/passwd", false));
        assert!(!safe_export_url("data:text/html,<script>", false));
        assert!(!safe_export_url("..%2fsecret.png", true));
        assert!(!safe_export_url("%2e%2e/secret.png", true));
        assert!(!safe_export_url("foo/%2e%2e/%2e%2e/etc/passwd", true));
        assert!(!safe_export_url("/absolute/path.png", true));
    }

    #[test]
    fn html_exports_escape_raw_markup_titles_and_unsafe_protocols() {
        let md = r#"Français 日本語 한국어 <script>alert(1)</script>
<img src=x onerror=alert(2)><svg onload=alert(3)></svg>

[bad](javascript:alert%281%29) [bad2](file:///etc/passwd)
[encoded](java&#x73;cript:alert%281%29) ![bad](data:image/svg+xml,test)
[good](https://example.com)"#;
        let html = markdown_to_html_document("</title><script>alert(4)</script>", md);
        assert!(!html.contains("<script"));
        assert!(!html.contains("<img src=x"));
        assert!(!html.contains("<svg"));
        assert!(!html.contains("href=\"javascript:"));
        assert!(!html.contains("href=\"file:"));
        assert!(!html.contains("src=\"data:"));
        assert!(html.contains("href=\"https://example.com\""));
        assert!(html.contains("Français 日本語 한국어"));
        let rich = media::resolve(md, None).unwrap();
        assert_eq!(media::html_fragment(&rich), safe_html_fragment(md));
    }

    #[test]
    fn detect_direction_by_extension() {
        assert_eq!(
            detect_direction(Path::new("/tmp/a.md")).unwrap(),
            Direction::MdToDocx
        );
        assert_eq!(
            detect_direction(Path::new("/tmp/a.markdown")).unwrap(),
            Direction::MdToDocx
        );
        assert_eq!(
            detect_direction(Path::new("/tmp/a.DOCX")).unwrap(),
            Direction::OfficeToMd
        );
        assert_eq!(
            detect_direction(Path::new("/tmp/a.doc")).unwrap(),
            Direction::OfficeToMd
        );
        assert_eq!(
            detect_direction(Path::new("/tmp/a.xlsm")).unwrap(),
            Direction::OfficeToMd
        );
        assert_eq!(
            detect_direction(Path::new("/tmp/a.odp")).unwrap(),
            Direction::OfficeToMd
        );
        assert_eq!(
            detect_direction(Path::new("/tmp/a.pdf")).unwrap(),
            Direction::PdfToMd
        );
        assert_eq!(
            detect_direction(Path::new("/tmp/a.html")).unwrap(),
            Direction::HtmlToMd
        );
        assert_eq!(
            detect_direction(Path::new("/tmp/a.HTM")).unwrap(),
            Direction::HtmlToMd
        );
        assert!(detect_direction(Path::new("/tmp/a.txt")).is_err());
        assert!(detect_direction(Path::new("/tmp/noext")).is_err());
    }

    #[test]
    fn output_path_uses_input_dir_and_swapped_ext() {
        let path = output_path_for(
            Path::new("/tmp/docsy-nonexistent-dir-xyz/合同.md"),
            None,
            "docx",
        )
        .unwrap();
        assert_eq!(
            path,
            PathBuf::from("/tmp/docsy-nonexistent-dir-xyz/合同.docx")
        );

        let path = output_path_for(
            Path::new("/tmp/docsy-nonexistent-dir-xyz/合同.doc"),
            None,
            "md",
        )
        .unwrap();
        assert_eq!(
            path,
            PathBuf::from("/tmp/docsy-nonexistent-dir-xyz/合同.md")
        );
    }

    #[test]
    fn output_dir_must_exist() {
        assert!(output_path_for(
            Path::new("/tmp/a.md"),
            Some("/tmp/docsy-nonexistent-dir-xyz"),
            "docx",
        )
        .is_err());
    }

    #[test]
    fn parse_doc_engine_values() {
        assert_eq!(parse_doc_engine(None).unwrap(), DocEngine::Doc2x);
        assert_eq!(
            parse_doc_engine(Some("doc2x")).unwrap(),
            DocEngine::Doc2x
        );
        assert_eq!(
            parse_doc_engine(Some("extract")).unwrap(),
            DocEngine::Extract
        );
        assert_eq!(parse_doc_engine(Some("word")).unwrap(), DocEngine::Word);
        assert!(parse_doc_engine(Some("libreoffice")).is_err());
    }

    #[test]
    fn convert_rejects_missing_input() {
        assert!(convert("/tmp/docsy-nonexistent-file-xyz.md", None, None, None, None).is_err());
    }

    /// 手动 QA：评估 AnyDoc 对 .doc 的提取质量。
    /// 用法：DOCSY_DOC_FIXTURE=/path/to/文件.doc cargo test -- --ignored --nocapture
    #[test]
    #[ignore = "manual QA: set DOCSY_DOC_FIXTURE to a .doc path"]
    fn doc_extract_manual_quality_probe() {
        let path = std::env::var("DOCSY_DOC_FIXTURE").expect("set DOCSY_DOC_FIXTURE");
        let result =
            docsy_anydoc::docsy::extract_office_markdown(Path::new(&path), "probe_assets").unwrap();
        println!(
            "--- format: {:?}, assets: {}, notes: {} ---\n{}",
            result.format, result.asset_count, result.note_count, result.markdown
        );
        assert!(!result.markdown.trim().is_empty());
    }

    #[test]
    fn convert_text_rejects_empty_and_bad_format() {
        assert!(convert_text("  ", "docx", None, None, None).is_err());
        assert!(convert_text("# 标题", "pdf", None, None, None).is_err());
    }

    #[test]
    fn convert_text_to_docx_end_to_end() {
        let dir = std::env::temp_dir().join(format!("docsy-paste-docx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let result = convert_text(
            "# 粘贴标题\n\n正文 **加粗**\n",
            "docx",
            Some(dir.to_str().unwrap()),
            Some("粘贴文档"),
            Some("professional"),
        )
        .unwrap();
        assert_eq!(result.format, "docx");
        assert!(result.output_path.ends_with("粘贴文档.docx"));
        assert!(result.input_size > 0 && result.output_size > 0);
        // 输出能被 docx-rs 读回且包含关键内容
        let bytes = std::fs::read(&result.output_path).unwrap();
        let md = crate::markdown::docx_to_md::docx_bytes_to_md(&bytes).unwrap();
        assert!(md.contains("# 粘贴标题"), "md:\n{md}");
        assert!(md.contains("**加粗**"), "md:\n{md}");
        // serde 字段为契约约定的 snake_case
        let json = serde_json::to_value(&result).unwrap();
        assert!(json.get("output_path").is_some());
        assert_eq!(json["format"], "docx");
        assert!(json.get("output_size").is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_text_to_excel_and_powerpoint_end_to_end() {
        let dir = std::env::temp_dir().join(format!("docsy-paste-office-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let markdown = "# 标题\n\n正文 **加粗**\n\n| 项目 | 金额 |\n| --- | ---: |\n| A | 100 |\n";

        for format in ["xlsx", "pptx"] {
            let result = convert_text(markdown, format, Some(dir.to_str().unwrap()), None, None)
                .unwrap_or_else(|error| panic!("{format} 生成失败: {error}"));
            assert_eq!(result.format, format);
            assert!(result.output_size > 0, "{format} 输出为空");
            office_oxide::Document::open(&result.output_path)
                .unwrap_or_else(|error| panic!("{format} 输出包无法读回: {error}"));

            let back = convert(&result.output_path, None, None, None, None)
                .unwrap_or_else(|error| panic!("{format} → Markdown 失败: {error}"));
            let back_markdown = std::fs::read_to_string(back.output_path).unwrap();
            assert!(
                !back_markdown.trim().is_empty(),
                "{format} → Markdown 结果为空"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_text_to_html_end_to_end() {
        let dir = std::env::temp_dir().join(format!("docsy-paste-html-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        // 不指定文件名：回退到 文档-<时间戳>
        let result = convert_text(
            "# 标题\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n",
            "html",
            Some(dir.to_str().unwrap()),
            None,
            None,
        )
        .unwrap();
        assert_eq!(result.format, "html");
        assert!(result.output_path.ends_with(".html"));
        let html = std::fs::read_to_string(&result.output_path).unwrap();
        assert!(html.contains("<meta charset=\"utf-8\">"), "html:\n{html}");
        assert!(html.contains("<h1>标题</h1>"), "html:\n{html}");
        assert!(html.contains("<table>"), "html:\n{html}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_md_file_to_html_end_to_end() {
        let dir = std::env::temp_dir().join(format!("docsy-md-html-e2e-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("网页.md");
        std::fs::write(&input, "# 标题\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n").unwrap();

        let result = convert(input.to_str().unwrap(), None, None, Some("html"), None).unwrap();
        assert_eq!(result.direction, Direction::MdToHtml);
        assert_eq!(result.output_format, "html");
        assert!(result.output_path.ends_with("网页.html"));
        let html = std::fs::read_to_string(&result.output_path).unwrap();
        assert!(html.contains("<h1>标题</h1>"), "html:\n{html}");
        assert!(html.contains("<table>"), "html:\n{html}");
        // serde 输出为契约约定的 snake_case
        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(json["direction"], "md_to_html");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unique_markdown_output_path_avoids_existing_assets_dir_collision() {
        let dir = crate::util::fs::temp_named_path("docsy-md-assets-collision", "dir");
        std::fs::create_dir_all(dir.join("report_assets")).unwrap();
        let _guard = TempDirGuard::new(dir.clone()).unwrap();
        // Even though report.md does not exist, report_assets/ exists -> must pick report-2.md.
        let picked = unique_markdown_output_path(&dir, "report");
        assert_eq!(picked, dir.join("report-2.md"));
    }

    #[test]
    fn real_sample_doc_docx_md_convert_cleanly_without_touching_source() {
        let test_pdf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test-pdf");
        let doc = test_pdf.join("无效授权委托书-模板.doc");
        let docx = test_pdf.join("无效授权委托书-模板.docx");
        let md_src = test_pdf.join("无效授权委托书-模板.md");
        if !doc.is_file() || !docx.is_file() || !md_src.is_file() {
            return;
        }
        let out_dir = crate::util::fs::temp_named_path("docsy-real-md-verify", "dir");
        std::fs::create_dir_all(&out_dir).unwrap();
        let _guard = TempDirGuard::new(out_dir.clone()).unwrap();

        let r_doc = convert(
            doc.to_str().unwrap(),
            Some(out_dir.to_str().unwrap()),
            Some("extract"),
            None,
            None,
        )
        .unwrap();
        let doc_md = std::fs::read_to_string(&r_doc.output_path).unwrap();
        assert!(doc_md.contains("委托") && doc_md.chars().count() > 50, "doc_md:\n{doc_md}");

        let r_docx = convert(
            docx.to_str().unwrap(),
            Some(out_dir.to_str().unwrap()),
            None,
            None,
            None,
        )
        .unwrap();
        let docx_md = std::fs::read_to_string(&r_docx.output_path).unwrap();
        assert!(docx_md.contains("委托") && docx_md.chars().count() > 50, "docx_md:\n{docx_md}");

        let r_md = convert(
            md_src.to_str().unwrap(),
            Some(out_dir.to_str().unwrap()),
            None,
            Some("docx"),
            Some("legal"),
        )
        .unwrap();
        assert!(Path::new(&r_md.output_path).is_file() && r_md.output_size > 1000);
    }

    #[test]
    fn convert_md_file_end_to_end() {
        let dir = std::env::temp_dir().join(format!("docsy-md-e2e-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("测试.md");
        std::fs::write(&input, "# 标题\n\n正文 **加粗**\n").unwrap();

        let result = convert(input.to_str().unwrap(), None, None, None, None).unwrap();
        assert_eq!(result.direction, Direction::MdToDocx);
        assert!(result.output_path.ends_with("测试.docx"));
        assert!(result.input_size > 0 && result.output_size > 0);
        // serde 输出必须是契约约定的 snake_case 字段
        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(json["direction"], "md_to_docx");
        assert!(json.get("output_path").is_some());
        assert!(json.get("input_size").is_some());
        assert!(json.get("output_size").is_some());

        // 生成的 docx 再转回 md
        let back = convert(&result.output_path, None, None, None, None).unwrap();
        assert_eq!(back.direction, Direction::OfficeToMd);
        let md = std::fs::read_to_string(&back.output_path).unwrap();
        assert!(md.contains("# 标题"), "md:\n{md}");
        assert!(md.contains("**加粗**"), "md:\n{md}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn safe_export_url_rejects_encoded_traversal_and_unsafe_schemes() {
        assert!(!safe_export_url("..%5c..%5csecret.txt", true));
        assert!(!safe_export_url("%2fetc%2fpasswd", true));
        assert!(!safe_export_url("assets/a%0ab.png", true));
        assert!(!safe_export_url("foo%3abar", false));
        assert!(!safe_export_url("javascript:alert(1)", false));
        assert!(!safe_export_url("file:///etc/passwd", false));
        assert!(safe_export_url("https://example.com/doc", false));
        assert!(safe_export_url("mailto:user@example.com", false));
        assert!(!safe_export_url("mailto:user@example.com", true));
        assert!(safe_export_url("#section-1", false));
        assert!(safe_export_url("images/figure-1.png", true));
    }
}

fn media_warning(rich: &media::RichMarkdown, format: OfficeOutputFormat) -> Option<String> {
    if rich.assets.is_empty() {
        return None;
    }
    match format {
        OfficeOutputFormat::Docx if rich.fallback_count > 0 => Some(format!(
            "{} 个公式暂不支持原生编辑，已嵌入清晰图片；其他公式为可编辑的 Word 公式。",
            rich.fallback_count
        )),
        OfficeOutputFormat::Xlsx => Some(
            "公式与 Mermaid 图已嵌入独立工作表，按源文顺序排列；公式在 Excel 中为图片。".into(),
        ),
        OfficeOutputFormat::Pptx => Some(
            "公式与 Mermaid 图已嵌入独立幻灯片，按源文顺序排列；公式在 PowerPoint 中为图片。"
                .into(),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod doc_default_engine_smoke {
    #[test]
    #[ignore = "manual smoke: set DOCSY_DOC_FIXTURE"]
    fn converts_legacy_doc_with_default_engine() {
        let Ok(path) = std::env::var("DOCSY_DOC_FIXTURE") else {
            eprintln!("skip: DOCSY_DOC_FIXTURE not set");
            return;
        };
        let out = super::convert(&path, None, None, None, None).expect("convert");
        let md = std::fs::read_to_string(&out.output_path).expect("read md");
        assert!(!md.trim().is_empty(), "markdown should not be empty");
        println!(
            "ok direction={:?} out={} bytes={} warning={:?}",
            out.direction, out.output_path, out.output_size, out.warning
        );
    }
}

#[cfg(test)]
mod html_default_convert_smoke {
    #[test]
    #[ignore = "manual smoke: set DOCSY_HTML_FIXTURE"]
    fn converts_html_fixture_to_markdown() {
        let Ok(path) = std::env::var("DOCSY_HTML_FIXTURE") else {
            eprintln!("skip: DOCSY_HTML_FIXTURE not set");
            return;
        };
        let out = super::convert(&path, None, None, None, None).expect("convert");
        assert_eq!(out.direction, super::Direction::HtmlToMd);
        let md = std::fs::read_to_string(&out.output_path).expect("read md");
        assert!(!md.trim().is_empty());
        println!("ok out={} bytes={}", out.output_path, out.output_size);
    }
}
