//! Locate rich Markdown using parser byte ranges; render only requested sources locally.
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, ops::Range};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preparation {
    pub source_hash: String,
    pub items: Vec<MediaRequest>,
}
#[derive(Debug, Serialize)]
pub struct MediaRequest {
    pub id: String,
    pub kind: String,
    pub source: String,
    pub display: bool,
    #[serde(skip)]
    pub range: Range<usize>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderedMarkdown {
    pub source_hash: String,
    pub items: Vec<RenderedMedia>,
}
#[derive(Debug, Deserialize)]
pub struct RenderedMedia {
    pub id: String,
    pub png: String,
    pub width: f64,
    pub height: f64,
    pub mathml: Option<String>,
}
pub struct Asset {
    pub png: Vec<u8>,
    pub width: f64,
    pub height: f64,
    pub omml: Option<String>,
    pub equation_token: String,
    pub display: bool,
    pub kind: String,
}
pub struct RichMarkdown {
    pub text: String,
    pub assets: HashMap<String, Asset>,
    pub fallback_count: usize,
}

pub fn prepare(text: &str) -> Preparation {
    let mut items = Vec::new();
    let mut protected = Vec::<Range<usize>>::new();
    let options = Options::ENABLE_TABLES | Options::ENABLE_MATH | Options::ENABLE_STRIKETHROUGH;
    let mut code: Option<(usize, bool, String)> = None;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let mermaid = matches!(kind, CodeBlockKind::Fenced(info) if info.split_whitespace().next().is_some_and(|s| s.eq_ignore_ascii_case("mermaid")));
                code = Some((range.start, mermaid, String::new()));
            }
            Event::Text(source) if code.is_some() => code.as_mut().unwrap().2.push_str(&source),
            Event::End(TagEnd::CodeBlock) => {
                if let Some((start, mermaid, source)) = code.take() {
                    let block = start..range.end;
                    protected.push(block.clone());
                    if mermaid {
                        items.push(MediaRequest {
                            id: String::new(),
                            kind: "mermaid".into(),
                            source,
                            display: true,
                            range: block,
                        });
                    }
                }
            }
            Event::InlineMath(source) | Event::DisplayMath(source) => {
                // Skip math spans nested inside already-protected constructs such as image alt text.
                if protected
                    .iter()
                    .any(|r| r.start <= range.start && r.end >= range.end)
                {
                    continue;
                }
                let display = text[range.clone()].starts_with("$$");
                protected.push(range.clone());
                // A price pair such as "$5 and $10" is not a math span.
                if !display
                    && source.starts_with(|c: char| c.is_ascii_digit())
                    && text[range.end..].starts_with(|c: char| c.is_ascii_digit())
                {
                    continue;
                }
                items.push(MediaRequest {
                    id: String::new(),
                    kind: "math".into(),
                    source: source.into_string(),
                    display,
                    range,
                });
            }
            Event::Code(_) | Event::Html(_) | Event::InlineHtml(_) => protected.push(range),
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => protected.push(range),
            _ => {}
        }
    }
    // Common LaTeX delimiters are escaped punctuation to CommonMark. Find them
    // only outside parsed code/HTML/links/math, preserving original byte offsets.
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] != b'\\'
            || !matches!(bytes[i + 1], b'(' | b'[')
            || protected.iter().any(|r| r.contains(&i))
        {
            i += 1;
            continue;
        }
        let preceding = bytes[..i].iter().rev().take_while(|b| **b == b'\\').count();
        if preceding % 2 == 1 {
            i += 2;
            continue;
        }
        let display = bytes[i + 1] == b'[';
        let close = if display { "\\]" } else { "\\)" };
        if let Some(offset) = text[i + 2..].find(close) {
            let end = i + 2 + offset + 2;
            if !protected.iter().any(|r| r.start < end && r.end > i) {
                let source = &text[i + 2..end - 2];
                if !source.trim().is_empty() {
                    items.push(MediaRequest {
                        id: String::new(),
                        kind: "math".into(),
                        source: source.into(),
                        display,
                        range: i..end,
                    });
                    i = end;
                    continue;
                }
            }
        }
        i += 2;
    }
    items.sort_by_key(|item| item.range.start);
    for (index, item) in items.iter_mut().enumerate() {
        item.id = format!("docsy-media-{index}");
    }
    Preparation {
        source_hash: format!("{:x}", Sha256::digest(text.as_bytes())),
        items,
    }
}

/// Apply the same limits at preparation and at the conversion trust boundary.
pub fn prepare_checked(text: &str) -> Result<Preparation> {
    if text.len() > 16 * 1024 * 1024 {
        bail!("Markdown 文本过大，请分批转换");
    }
    let plan = prepare(text);
    if plan.items.len() > 500 || plan.items.iter().any(|item| item.source.len() > 50_000) {
        bail!("公式或图表过多/过长，请拆分后转换");
    }
    Ok(plan)
}

pub fn resolve(text: &str, rendered: Option<&RenderedMarkdown>) -> Result<RichMarkdown> {
    let plan = prepare_checked(text)?;
    if rendered.is_some_and(|data| data.items.len() > 500) {
        bail!("公式或图表过多，请拆分后转换");
    }
    let mut result = RichMarkdown {
        text: text.into(),
        assets: HashMap::new(),
        fallback_count: 0,
    };
    if rendered.is_some_and(|data| data.source_hash != plan.source_hash) {
        bail!("Markdown 在渲染期间发生变化，请重新转换");
    }
    if plan.items.is_empty() {
        return Ok(result);
    }
    let rendered = rendered.context("文档含公式或 Mermaid，请从 MD 转换页面进行本地渲染后导出")?;
    if rendered.source_hash != plan.source_hash {
        bail!("Markdown 在渲染期间发生变化，请重新转换");
    }
    if rendered.items.len() != plan.items.len() {
        bail!("公式或 Mermaid 渲染结果不完整，请重新转换");
    }
    let mut total = 0;
    for request in plan.items.iter().rev() {
        let matches: Vec<_> = rendered
            .items
            .iter()
            .filter(|item| item.id == request.id)
            .collect();
        if matches.len() != 1 {
            bail!("公式或 Mermaid 渲染结果缺失或重复");
        }
        let item = matches[0];
        if !item.width.is_finite()
            || !item.height.is_finite()
            || item.width <= 0.0
            || item.height <= 0.0
            || item.width > 10000.0
            || item.height > 10000.0
        {
            bail!("渲染图片尺寸无效");
        }
        if item.png.len() > 32 * 1024 * 1024 {
            bail!("单张公式或图表过大，请拆分内容");
        }
        let png = STANDARD
            .decode(
                item.png
                    .strip_prefix("data:image/png;base64,")
                    .context("渲染图片必须是 PNG")?,
            )
            .context("渲染图片编码无效")?;
        total += png.len();
        if total > 128 * 1024 * 1024 {
            bail!("公式与图表总量过大，请分批转换");
        }
        let reader =
            image::ImageReader::with_format(std::io::Cursor::new(&png), image::ImageFormat::Png);
        let (w, h) = reader.into_dimensions().context("渲染 PNG 无效")?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 32_000_000 {
            bail!("渲染图片像素过大");
        }
        if item
            .mathml
            .as_ref()
            .is_some_and(|xml| xml.len() > 1_000_000)
        {
            bail!("公式结构过大，请拆分内容");
        }
        let omml = if request.kind == "math" {
            item.mathml.as_deref().and_then(super::omml::from_mathml)
        } else {
            None
        };
        if request.kind == "math" && omml.is_none() {
            result.fallback_count += 1;
        }
        let asset_key = unused_media_key(text, &request.id);
        let replacement = format!(
            "![{}]({})",
            if request.kind == "math" {
                "公式"
            } else {
                "Mermaid 图"
            },
            asset_key
        );
        // Only wrap display math/diagrams with blank lines when standing on their own line;
        // injecting `\n\n` inside a blockquote (`>`), list item, or table row would break it.
        let line_start = result.text[..request.range.start]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let prefix_is_blank = result.text[line_start..request.range.start]
            .trim()
            .is_empty();
        let replacement = if request.display && prefix_is_blank {
            format!("\n\n{replacement}\n\n")
        } else {
            replacement
        };
        result
            .text
            .replace_range(request.range.clone(), &replacement);
        result.assets.insert(
            asset_key,
            Asset {
                png,
                equation_token: unused_equation_token(text, &request.id),
                width: item.width,
                height: item.height,
                omml,
                display: request.display,
                kind: request.kind.clone(),
            },
        );
    }
    Ok(result)
}

fn unused_media_key(text: &str, id: &str) -> String {
    if !text.contains(id) {
        return id.to_string();
    }
    let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
    let short = &digest[..12];
    let mut key = format!("{id}-{short}");
    while text.contains(&key) {
        key.push('x');
    }
    key
}

fn unused_equation_token(text: &str, id: &str) -> String {
    // A token is internal, and must never alias literal user text.
    let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
    let mut token = format!("DOCSYOMML{digest}{}END", id.replace('-', ""));
    while text.contains(&token) {
        token.push('X');
    }
    token
}

pub fn inject_equations(bytes: Vec<u8>, assets: &HashMap<String, Asset>) -> Result<Vec<u8>> {
    use std::io::{Cursor, Read, Write};
    if !assets.values().any(|asset| asset.omml.is_some()) {
        return Ok(bytes);
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let run = regex::Regex::new(r"(?s)<w:r(?:\s[^>]*)?>.*?</w:r>")?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name()?.into_owned();
        let options = zip::write::SimpleFileOptions::default().compression_method(entry.compression());
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        if name == "word/document.xml" {
            let mut xml = String::from_utf8(data)?;
            xml = xml.replacen("<w:document ", "<w:document xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\" ", 1);
            let replacements: HashMap<_, _> = assets
                .values()
                .filter_map(|asset| {
                    asset
                        .omml
                        .as_ref()
                        .map(|omml| (asset.equation_token.as_str(), omml.as_str()))
                })
                .collect();
            let text = regex::Regex::new(r"<w:t(?:\s[^>]*)?>([^<]*)</w:t>")?;
            xml = run
                .replace_all(&xml, |caps: &regex::Captures| {
                    text.captures(&caps[0])
                        .and_then(|t| replacements.get(&t[1]))
                        .map(|omml| (*omml).to_owned())
                        .unwrap_or_else(|| caps[0].to_owned())
                })
                .into_owned();
            if replacements.keys().any(|token| xml.contains(token)) {
                bail!("原生公式写入失败，请重新转换");
            }
            data = xml.into_bytes();
        }
        writer.start_file(name, options)?;
        writer.write_all(&data)?;
    }
    Ok(writer.finish()?.into_inner())
}

/// Excel and PowerPoint can't place arbitrary native Word math inline. Preserve
/// source order using separate visual sheets/slides, alongside editable text.
pub fn office_ir(
    rich: &RichMarkdown,
    format: office_oxide::DocumentFormat,
    resource_root: Option<&std::path::Path>,
) -> office_oxide::ir::DocumentIR {
    use office_oxide::ir::{DocumentIR, Element, Image, ImageFormat, Section};
    let pattern =
        regex::Regex::new(r"!\[(?:公式|Mermaid 图)\]\((docsy-media-\d+(?:-[0-9a-fx]+)?)\)").unwrap();
    let mut result = DocumentIR::from_markdown("", format);
    let mut end = 0;
    let mut local_image_budget: usize = 0;
    for caps in pattern.captures_iter(&rich.text) {
        let found = caps.get(0).unwrap();
        if let Some(asset) = rich.assets.get(&caps[1]) {
            let text = &rich.text[end..found.start()];
            if !text.trim().is_empty() {
                result.sections.extend(sections_with_local_images(
                    text,
                    format,
                    resource_root,
                    &mut local_image_budget,
                ));
            }
            let scale = (850.0 / asset.width).min(600.0 / asset.height).min(1.0);
            result.sections.push(Section {
                title: None,
                elements: vec![Element::Image(Image {
                    data: Some(asset.png.clone()),
                    format: Some(ImageFormat::Png),
                    alt_text: Some(
                        if asset.kind == "math" {
                            "公式"
                        } else {
                            "Mermaid 图"
                        }
                        .into(),
                    ),
                    display_width_emu: Some((asset.width * scale * 9525.0) as u64),
                    display_height_emu: Some((asset.height * scale * 9525.0) as u64),
                    ..Default::default()
                })],
                ..Default::default()
            });
            end = found.end();
        }
    }
    if !rich.text[end..].trim().is_empty() {
        result.sections.extend(sections_with_local_images(
            &rich.text[end..],
            format,
            resource_root,
            &mut local_image_budget,
        ));
    }
    sanitize_ir_hyperlinks(&mut result);
    result
}

fn sanitize_ir_inline(content: &mut [office_oxide::ir::InlineContent]) {
    for item in content {
        if let office_oxide::ir::InlineContent::Text(span) = item {
            if let Some(url) = span.hyperlink.as_deref() {
                if !crate::markdown::safe_export_url(url, false) {
                    span.hyperlink = None;
                    span.hyperlink_tooltip = None;
                }
            }
        }
    }
}

fn sanitize_ir_elements(elements: &mut [office_oxide::ir::Element]) {
    use office_oxide::ir::Element;
    for elem in elements {
        match elem {
            Element::Heading(h) => sanitize_ir_inline(&mut h.content),
            Element::Paragraph(p) => sanitize_ir_inline(&mut p.content),
            Element::Table(t) => {
                for row in &mut t.rows {
                    for cell in &mut row.cells {
                        sanitize_ir_elements(&mut cell.content);
                    }
                }
            }
            Element::List(list) => {
                for item in &mut list.items {
                    sanitize_ir_elements(&mut item.content);
                    if let Some(nested) = item.nested.as_mut() {
                        sanitize_ir_list(nested);
                    }
                }
            }
            Element::TextBox(tb) => sanitize_ir_elements(&mut tb.content),
            Element::Footnote(n) | Element::Endnote(n) => sanitize_ir_elements(&mut n.content),
            Element::Image(img) => {
                if let Some(url) = img.hyperlink.as_deref() {
                    if !crate::markdown::safe_export_url(url, false) {
                        img.hyperlink = None;
                    }
                }
            }
            Element::ThematicBreak
            | Element::PageBreak
            | Element::ColumnBreak
            | Element::CodeBlock(_)
            | Element::Shape(_)
            | _ => {}
        }
    }
}

fn sanitize_ir_list(list: &mut office_oxide::ir::List) {
    for item in &mut list.items {
        sanitize_ir_elements(&mut item.content);
        if let Some(nested) = item.nested.as_mut() {
            sanitize_ir_list(nested);
        }
    }
}

fn sanitize_ir_hyperlinks(ir: &mut office_oxide::ir::DocumentIR) {
    for section in &mut ir.sections {
        sanitize_ir_elements(&mut section.elements);
    }
}

fn load_bounded_local_image(
    root: &std::path::Path,
    dest: &str,
    cumulative_bytes: &mut usize,
) -> Option<(Vec<u8>, u32, u32)> {
    use std::io::Read;
    const MAX_SINGLE: u64 = 20 * 1024 * 1024;
    const MAX_TOTAL: usize = 128 * 1024 * 1024;
    let path = crate::markdown::md_to_docx::safe_image_path(root, dest)?;
    let file = std::fs::File::open(&path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_SINGLE {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_SINGLE + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_SINGLE {
        return None;
    }
    if cumulative_bytes.saturating_add(bytes.len()) > MAX_TOTAL {
        return None;
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 32_000_000 {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    decoded.write_to(&mut png, image::ImageFormat::Png).ok()?;
    let png_bytes = png.into_inner();
    if cumulative_bytes.saturating_add(png_bytes.len()) > MAX_TOTAL {
        return None;
    }
    *cumulative_bytes += png_bytes.len();
    Some((png_bytes, w, h))
}

fn sections_with_local_images(
    markdown: &str,
    format: office_oxide::DocumentFormat,
    resource_root: Option<&std::path::Path>,
    local_image_budget: &mut usize,
) -> Vec<office_oxide::ir::Section> {
    use office_oxide::ir::{DocumentIR, Element, Image, ImageFormat, Section};
    let Some(root) = resource_root else {
        return DocumentIR::from_markdown(markdown, format).sections;
    };
    // Parse with pulldown-cmark so images inside fenced/indented code blocks are
    // untouched, and remote/missing images stay intact in the surrounding text.
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut embedded: Vec<(Range<usize>, String, Vec<u8>, u32, u32)> = Vec::new();
    let mut active_image: Option<(usize, String, String)> = None;
    for (event, range) in Parser::new_ext(markdown, options).into_offset_iter() {
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                active_image = Some((range.start, dest_url.into_string(), String::new()));
            }
            Event::Text(t) | Event::Code(t) if active_image.is_some() => {
                if let Some((_, _, alt)) = active_image.as_mut() {
                    alt.push_str(&t);
                }
            }
            Event::End(TagEnd::Image) => {
                if let Some((start, dest, alt)) = active_image.take() {
                    if dest.is_empty()
                        || dest.starts_with("docsy-media-")
                        || dest.starts_with("http://")
                        || dest.starts_with("https://")
                    {
                        continue;
                    }
                    if let Some((png, w, h)) =
                        load_bounded_local_image(root, &dest, local_image_budget)
                    {
                        embedded.push((start..range.end, alt, png, w, h));
                    }
                }
            }
            _ => {}
        }
    }
    if embedded.is_empty() {
        return DocumentIR::from_markdown(markdown, format).sections;
    }
    let mut sections = Vec::new();
    let mut cursor = 0usize;
    for (range, alt, png, w, h) in embedded {
        if range.start > cursor {
            let text = &markdown[cursor..range.start];
            if !text.trim().is_empty() {
                sections.extend(DocumentIR::from_markdown(text, format).sections);
            }
        }
        cursor = range.end;
        let scale = (850.0 / w as f32).min(600.0 / h as f32).min(1.0);
        sections.push(Section {
            title: None,
            elements: vec![Element::Image(Image {
                data: Some(png),
                format: Some(ImageFormat::Png),
                alt_text: Some(if alt.is_empty() { "图片".into() } else { alt }),
                display_width_emu: Some((w as f32 * scale * 9525.0) as u64),
                display_height_emu: Some((h as f32 * scale * 9525.0) as u64),
                ..Default::default()
            })],
            ..Default::default()
        });
    }
    if cursor < markdown.len() && !markdown[cursor..].trim().is_empty() {
        sections.extend(DocumentIR::from_markdown(&markdown[cursor..], format).sections);
    }
    sections
}

pub fn html_fragment(rich: &RichMarkdown) -> String {
    let mut fragment = super::safe_html_fragment(&rich.text);
    for (id, asset) in &rich.assets {
        let style = if asset.display {
            "display:block;margin:1em auto;max-width:100%;height:auto"
        } else {
            "vertical-align:middle;max-width:100%;height:auto"
        };
        fragment = fragment.replace(
            &format!("src=\"{id}\""),
            &format!(
                "src=\"data:image/png;base64,{}\" width=\"{}\" style=\"{style}\"",
                STANDARD.encode(&asset.png),
                asset.width.ceil()
            ),
        );
    }
    fragment
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};
    fn tiny_png() -> String {
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(30, 15)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        format!("data:image/png;base64,{}", STANDARD.encode(bytes.get_ref()))
    }
    fn rendered(text: &str, mathml: &str) -> RenderedMarkdown {
        let prep = prepare(text);
        RenderedMarkdown {
            source_hash: prep.source_hash,
            items: prep
                .items
                .into_iter()
                .map(|r| RenderedMedia {
                    id: r.id,
                    png: tiny_png(),
                    width: 10.0,
                    height: 5.0,
                    mathml: (r.kind == "math").then(|| mathml.into()),
                })
                .collect(),
        }
    }
    fn zip_part(bytes: &[u8], name: &str) -> String {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }
    #[test]
    fn parser_preserves_code_currency_and_escaped_delimiters() {
        let text = "正文 $x^2$ 与 \\(a+b\\)。\n\n$$\\frac{1}{2}$$\n\n\\[x+y\\]\n\n```mermaid\ngraph LR\n A-->B\n```\n\n`$code$`\n\n```txt\n$not_math$\n\\(not_math\\)\n```\n\n价格 \\$5 和 \\$10\n\\\\(literal\\\\)";
        let plan = prepare(text);
        let currency = prepare("价格 $5 和 $10，预算 US$20");
        assert!(currency.items.is_empty(), "{currency:?}");
        assert_eq!(plan.items.len(), 5, "{plan:?}");
        assert_eq!(plan.items[0].source, "x^2");
        assert_eq!(plan.items[1].source, "a+b");
        assert_eq!(plan.items[4].kind, "mermaid");
        let data = rendered(text, "<math><mi>x</mi></math>");
        let rich = resolve(text, Some(&data)).unwrap();
        assert!(rich.text.contains("`$code$`"));
        assert!(rich.text.contains("$not_math$"));
        assert!(rich.text.contains("![Mermaid 图](docsy-media-4)"));
    }
    #[test]
    fn multilingual_offsets_text_and_currency_survive_export() {
        let body = "Français café cœur e\u{301} — 日本語 かな カナ — 한국어 한글 😀";
        let text = format!("{body} $x^2$ fin\n\n\\[y+1\\]\n\n```mermaid\ngraph LR\nA[日本語]-->B[한국어]\n```\n\nPrix $5 et $10 ; 価格 US$20 ; 가격 ₩2000");
        let plan = prepare(&text);
        assert_eq!(plan.items.len(), 3, "{plan:?}");
        assert_eq!(plan.items[0].source, "x^2");
        assert_eq!(&text[plan.items[1].range.clone()], "\\[y+1\\]");
        let data = rendered(
            &text,
            "<math><mtext>café cœur 日本語 한국어</mtext><mo>=</mo><mn>2</mn></math>",
        );
        let rich = resolve(&text, Some(&data)).unwrap();
        assert!(rich.text.contains(body));
        assert!(rich
            .text
            .contains("Prix $5 et $10 ; 価格 US$20 ; 가격 ₩2000"));
        let bytes = super::super::md_to_docx::build_docx_bytes_with_media(
            &rich.text,
            std::path::Path::new("."),
            super::super::md_to_docx::DocxStylePreset::Professional,
            Some(&rich.assets),
        )
        .unwrap();
        let xml = zip_part(&bytes, "word/document.xml");
        assert!(xml.contains(body));
        assert!(xml.contains("<m:t xml:space=\"preserve\">café cœur 日本語 한국어</m:t>"));
    }

    #[test]
    fn real_browser_multilingual_export() {
        let text = include_str!("fixtures/multilingual.md");
        let data: RenderedMarkdown =
            serde_json::from_str(include_str!("fixtures/multilingual.json")).unwrap();
        let rich = resolve(&text, Some(&data)).unwrap();
        assert_eq!(rich.assets.len(), 2);
        assert_eq!(rich.fallback_count, 0);
        let temp = crate::util::fs::temp_named_path("docsy-media-fixture", "out");
        let dir = temp.as_path();
        std::fs::create_dir_all(dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(temp.clone()).unwrap();
        for format in ["docx", "html", "xlsx", "pptx"] {
            let result = super::super::convert_text_with_media(
                &text,
                format,
                dir.to_str(),
                Some("multilingual"),
                None,
                Some(&data),
            )
            .unwrap();
            let bytes = std::fs::read(&result.output_path).unwrap();
            let content = if format == "html" {
                String::from_utf8(bytes).unwrap()
            } else {
                let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
                let mut content = String::new();
                for i in 0..zip.len() {
                    let mut entry = zip.by_index(i).unwrap();
                    if entry.name().unwrap().ends_with(".xml") {
                        entry.read_to_string(&mut content).unwrap();
                    }
                }
                content
            };
            for language in ["café", "cœur", "日本語", "한국어", "e\u{301}", "😀"] {
                assert!(content.contains(language), "{format}: {language}");
            }
            if format == "docx" {
                assert_eq!(content.matches("<m:oMath>").count(), 1);
                assert_eq!(content.matches("<w:drawing>").count(), 1);
                assert!(content.contains("café cœur 日本語 한국어"), "{content}");
            }
            println!("{}", result.output_path);
        }
    }

    #[test]
    fn conversion_enforces_limits_without_prepare_command() {
        assert!(resolve(&"x".repeat(16 * 1024 * 1024 + 1), None).is_err());
        let many = "$x$ ".repeat(501);
        assert!(resolve(&many, None)
            .err()
            .unwrap()
            .to_string()
            .contains("过多"));
        assert!(resolve(&format!("$${}$$", "x".repeat(50_001)), None)
            .err()
            .unwrap()
            .to_string()
            .contains("过长"));
        let mut data = rendered("plain", "");
        data.items = (0..501)
            .map(|i| RenderedMedia {
                id: i.to_string(),
                png: String::new(),
                width: 1.0,
                height: 1.0,
                mathml: None,
            })
            .collect();
        assert!(resolve("plain", Some(&data)).is_err());
    }

    #[test]
    fn detects_changed_sources_missing_assets_and_invalid_images() {
        let mut data = rendered("$x$", "<math><mi>x</mi></math>");
        assert!(resolve("$y$", Some(&data)).is_err());
        assert!(resolve("$x$", None).is_err());
        data.items[0].png = "data:image/png;base64,bm90IGEgcG5n".into();
        assert!(resolve("$x$", Some(&data)).is_err());
        data.items.clear();
        assert!(resolve("$x$", Some(&data)).is_err());
    }
    #[test]
    fn equation_placeholders_never_replace_literal_body_text() {
        let text = "DOCSYOMMLdocsymedia0END $x$";
        let data = rendered(text, "<math><mi>x</mi></math>");
        let rich = resolve(text, Some(&data)).unwrap();
        let bytes = super::super::md_to_docx::build_docx_bytes_with_media(
            &rich.text,
            std::path::Path::new("."),
            super::super::md_to_docx::DocxStylePreset::Professional,
            Some(&rich.assets),
        )
        .unwrap();
        let xml = zip_part(&bytes, "word/document.xml");
        assert!(xml.contains("DOCSYOMMLdocsymedia0END"));
        assert_eq!(xml.matches("<m:oMath>").count(), 1);
    }

    #[test]
    fn docx_has_editable_math_and_embedded_fallback_and_diagram() {
        let text = "before $x$ after\n\n$$y$$\n\n```mermaid\ngraph LR\nA-->B\n```";
        let mut data = rendered(text, "<math><mfrac><mi>x</mi><mn>2</mn></mfrac></math>");
        data.items[1].mathml = Some("<math><menclose><mi>y</mi></menclose></math>".into());
        let rich = resolve(text, Some(&data)).unwrap();
        assert_eq!(rich.fallback_count, 1);
        let bytes = super::super::md_to_docx::build_docx_bytes_with_media(
            &rich.text,
            std::path::Path::new("."),
            super::super::md_to_docx::DocxStylePreset::Professional,
            Some(&rich.assets),
        )
        .unwrap();
        let xml = zip_part(&bytes, "word/document.xml");
        assert!(xml.contains("<m:f>"));
        assert!(
            xml.contains("xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"")
        );
        assert!(!xml.contains("DOCSYOMML"));
        assert_eq!(xml.matches("<w:drawing>").count(), 2);
        assert!(xml.find("before").unwrap() < xml.find("<m:oMath>").unwrap());
        assert!(xml.find("<m:oMath>").unwrap() < xml.find("after").unwrap());
        let html = html_fragment(&rich);
        assert_eq!(html.matches("data:image/png;base64,").count(), 3);
        assert!(!html.contains("docsy-media-"));
    }

    #[test]
    fn office_ir_sanitizes_dangerous_hyperlinks_and_keeps_code_blocks_intact() {
        let md = "Click [bad](javascript:alert(1)) [file](file:///etc/passwd) [ok](https://example.com)\n\n```md\n![not-an-image](local.png)\n```\n\n![remote](https://example.com/pic.png)";
        let rich = resolve(md, None).unwrap();
        let ir = office_ir(&rich, office_oxide::DocumentFormat::Pptx, Some(std::path::Path::new(".")));
        let json = serde_json::to_string(&ir).unwrap();
        assert!(!json.contains("javascript:"), "javascript link leaked into IR: {json}");
        assert!(!json.contains("file:///"), "file link leaked into IR: {json}");
        assert!(json.contains("https://example.com"), "safe link dropped: {json}");
        assert!(json.contains("![not-an-image](local.png)"), "code block image syntax damaged: {json}");
    }
    #[test]
    fn real_browser_media_export() {
        let text = "# 公式与图表验证\n\n能量 $E=mc^2$。\n\n$$\\frac{-b \\pm \\sqrt{b^2-4ac}}{2a}$$\n\n$$\\begin{pmatrix}a&b\\\\c&d\\end{pmatrix}$$\n\n$$\\sum_{i=1}^{n} i=\\frac{n(n+1)}{2}$$\n\n```mermaid\nflowchart LR\n A[导入 Markdown] --> B{包含公式?}\n B -->|是| C[可编辑 Word 公式]\n B -->|否| D[正常转换]\n```";
        let data: RenderedMarkdown =
            serde_json::from_str(include_str!("fixtures/rendered.json")).unwrap();
        // Fixture must stay bound to this exact source; never rewrite the hash in-test.
        assert_eq!(
            data.source_hash,
            prepare(text).source_hash,
            "fixtures/rendered.json sourceHash is out of date for real_browser_media_export"
        );
        let temp = crate::util::fs::temp_named_path("docsy-media-fixture", "out");
        let dir = temp.as_path();
        std::fs::create_dir_all(dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(temp.clone()).unwrap();
        let rich = resolve(text, Some(&data)).unwrap();
        assert_eq!(rich.fallback_count, 0, "common formulas must be editable");
        for format in ["docx", "html", "xlsx", "pptx"] {
            let result = super::super::convert_text_with_media(
                text,
                format,
                dir.to_str(),
                Some("rich-markdown"),
                None,
                Some(&data),
            )
            .unwrap();
            let bytes = std::fs::read(&result.output_path).unwrap();
            if format == "docx" {
                let xml = zip_part(&bytes, "word/document.xml");
                assert_eq!(xml.matches("<m:oMath>").count(), 4);
                assert_eq!(xml.matches("<w:drawing>").count(), 1);
            } else if format == "html" {
                assert_eq!(
                    String::from_utf8(bytes)
                        .unwrap()
                        .matches("data:image/png;base64,")
                        .count(),
                    5
                );
            } else {
                let zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
                assert_eq!(
                    zip.file_names().map(Result::unwrap)
                        .filter(|name| name.contains("/media/") && name.ends_with(".png"))
                        .count(),
                    5,
                    "{format} embeds every image"
                );
            }
            println!("{}", result.output_path);
        }
    }
}
