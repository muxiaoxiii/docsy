use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};

use crate::docx_template::ooxml::{XmlNode, XmlTree};
use crate::docx_template::package;
use crate::util::fs::TempPathGuard;

use super::{
    is_word_xml_part, unique_docx_output_path, RenderTemplateArgs, SaveTemplateArgs,
    SaveTemplateResult, TemplateInspection, TemplateManifest, TemplateMark, TemplateMeta,
    TemplateTextRun,
};
use super::{render, save, scan};

#[cfg(test)]
use super::{TemplateField, TemplateMarkRef};

/// Inspect a docx template using the quick-xml engine
pub fn inspect_docx(path: &str) -> Result<TemplateInspection> {
    let input_path = std::path::Path::new(path);
    let mut _converted_guard = None;
    let docx_path = resolve_docx_input(input_path, &mut _converted_guard)?;

    let pkg = package::read_docx_package(&docx_path)?;
    ensure_template_package_safe(&pkg)?;
    let (document_runs, marks, document_text) = scan_package_to_runs_and_marks(&pkg)?;

    let checkbox_like_count = marks.iter().filter(|m| m.checkbox_like).count();
    Ok(TemplateInspection {
        input: path.to_string(),
        converted_path: None,
        document_text,
        document_runs,
        summary: super::InspectionSummary {
            mark_count: marks.len(),
            checkbox_like_count,
        },
        marks,
    })
}

/// Save a docx template using the quick-xml engine
pub fn save_docx(args: SaveTemplateArgs) -> Result<SaveTemplateResult> {
    let mut converted_guard = None;
    let is_existing_docsytpl = args.source_docx.to_lowercase().ends_with(".docsytpl");
    let source = if is_existing_docsytpl {
        std::path::PathBuf::from(&args.source_docx)
    } else {
        resolve_docx_input(std::path::Path::new(&args.source_docx), &mut converted_guard)?
    };
    let output = if args.overwrite {
        std::path::PathBuf::from(&args.output_path)
    } else {
        unique_docx_output_path(std::path::Path::new(&args.output_path))?
    };

    if !is_existing_docsytpl
        && crate::util::fs::same_path(std::path::Path::new(&args.source_docx), &output)
    {
        anyhow::bail!("模板输出路径不能覆盖源 Word 文档，请选择其他保存位置");
    }

    // Editing a library template re-saves from the docsytpl package itself
    // (its embedded word/document.xml) instead of an external Word file.
    let (existing_manifest, pkg) = if is_existing_docsytpl {
        let (m, p) = package::read_docsytpl_package(std::path::Path::new(&args.source_docx))?;
        (Some(m), p)
    } else {
        (None, package::read_docx_package(&source)?)
    };

    let now = chrono::Utc::now().to_rfc3339();
    // Preserve template.id & template.created when overwriting an existing library
    // template so history stays attached; generate a unique non-colliding ID for
    // new templates or "Save As" copies so deleted-then-recreated names never collide.
    let (template_id, created) = if args.overwrite {
        if let Some(ref existing) = existing_manifest {
            let id = if existing.template.id.trim().is_empty() {
                super::generate_template_id()
            } else {
                existing.template.id.clone()
            };
            let created = if existing.template.created.trim().is_empty() {
                now.clone()
            } else {
                existing.template.created.clone()
            };
            (id, created)
        } else {
            (super::generate_template_id(), now.clone())
        }
    } else {
        (super::generate_template_id(), now.clone())
    };

    let mut manifest = TemplateManifest {
        format_version: 2,
        template: TemplateMeta {
            id: template_id,
            name: args.template_name,
            created,
            updated: now,
        },
        fields: args.fields,
        filename_template: args.filename_template,
    };

    ensure_template_package_safe(&pkg)?;
    let (runs, marks, _) = scan_package_to_runs_and_marks(&pkg)?;
    prune_stray_punctuation_refs(&mut manifest.fields, &runs);
    super::normalize_manifest_options(&mut manifest);
    super::sanitize_manifest_private_labels(&mut manifest, &marks);
    super::validate_manifest(&manifest)?;
    let mut xml_parts: Vec<(String, Vec<u8>)> = pkg
        .iter()
        .filter(|(name, _)| is_word_xml_part(name))
        .map(|(name, data)| (name.clone(), data.clone()))
        .collect();
    xml_parts.sort_by(|(a, _), (b, _)| word_preview_part_order(a).cmp(&word_preview_part_order(b)));

    let scan_parts: Vec<(&str, &[u8])> = xml_parts
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    let index = scan::scan_package_index_to_document_index(&scan_parts)?;
    let template_docx_parts = save::build_template_docx_with_mode(
        &xml_parts,
        &manifest.fields,
        &index,
        is_existing_docsytpl,
    )?;
    // Sync post-save SDT coordinates back to manifest so subsequent edits never
    // fail with stale pre-split start/end ranges.
    save::sync_manifest_coords_after_save(&template_docx_parts, &mut manifest.fields)?;

    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }

    // Build the output package: manifest + all XML parts + binary parts
    let mut out_pkg = HashMap::new();
    for (part_name, xml_data) in template_docx_parts {
        out_pkg.insert(part_name, xml_data);
    }
    for (name, data) in &pkg {
        if name == "manifest.json" || !copy_template_package_entry(name) {
            continue;
        }
        if !is_word_xml_part(name) && !out_pkg.contains_key(name) {
            out_pkg.insert(name.clone(), data.clone());
        }
    }
    prune_dangling_package_refs(&mut out_pkg);

    package::write_docsytpl_package(&output, &manifest, &out_pkg)?;
    super::invalidate_manifest_cache(&output.display().to_string());
    // Ensure a freshly saved live template is never hidden under stale trashed=1.
    let _ = crate::template_history::mark_template_trashed(&manifest.template.id, false);
    drop(converted_guard);
    Ok(SaveTemplateResult {
        output_path: output.display().to_string(),
        manifest,
    })
}

fn resolve_docx_input(
    input_path: &std::path::Path,
    guard: &mut Option<TempPathGuard>,
) -> Result<std::path::PathBuf> {
    let is_doc_ext = input_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("doc"));
    let needs_doc_conversion = if is_doc_ext {
        true
    } else if let Ok(mut f) = std::fs::File::open(input_path) {
        let mut head = [0u8; 8];
        use std::io::Read;
        f.read_exact(&mut head).is_ok()
            && head == [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]
    } else {
        false
    };
    if needs_doc_conversion {
        let converted = convert_doc_to_docx(input_path)?;
        *guard = Some(TempPathGuard::new(converted.clone()));
        Ok(converted)
    } else {
        Ok(input_path.to_path_buf())
    }
}

/// A text field may span several Word runs when its visible text uses multiple
/// character formats.  A separately selected colon, comma, or bracket is not
/// part of that field value, though: keeping it as a second reference causes
/// rendering to clear the punctuation after it writes the field value into the
/// first reference.  Keep a standalone punctuation field intact, but remove
/// accidental punctuation-only references from a multi-reference value field.
fn prune_stray_punctuation_refs(fields: &mut [super::TemplateField], runs: &[TemplateTextRun]) {
    let run_map: HashMap<&str, &TemplateTextRun> = runs
        .iter()
        .map(|run| (run.id.as_str(), run))
        .collect();

    for field in fields {
        if field.mark_refs.len() < 2
            || field.fill_all_positions
            || is_structural_field_type(&field.field_type)
        {
            continue;
        }

        // Only prune accidental UNHIGHLIGHTED punctuation runs at the leading/trailing
        // boundary of a multi-run field. Never prune explicitly yellow-highlighted or
        // interior punctuation (such as split case numbers `（` `2026` `）` ...).
        let is_stray = |reference: &super::TemplateMarkRef| -> bool {
            let Some(run) = run_map.get(reference.mark_id.as_str()) else {
                return false;
            };
            reference.start.is_none()
                && reference.end.is_none()
                && !run.highlighted
                && is_punctuation_only(&run.text)
        };

        let mut removable: HashSet<String> = HashSet::new();
        let len = field.mark_refs.len();
        let mut left = 0;
        while left < len && is_stray(&field.mark_refs[left]) {
            removable.insert(field.mark_refs[left].mark_id.clone());
            left += 1;
        }
        let mut right = len;
        while right > left && is_stray(&field.mark_refs[right - 1]) {
            removable.insert(field.mark_refs[right - 1].mark_id.clone());
            right -= 1;
        }
        if removable.is_empty() || removable.len() == len {
            continue;
        }

        field
            .mark_refs
            .retain(|reference| !removable.contains(&reference.mark_id));
        field.marks.retain(|mark_id| !removable.contains(mark_id));
    }
}

fn is_structural_field_type(field_type: &str) -> bool {
    matches!(
        field_type,
        "prefix" | "suffix" | "connector" | "delete_text" | "ignore"
    )
}

fn is_punctuation_only(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.chars().all(|ch| {
            matches!(
                ch,
                '：' | ':'
                    | '，'
                    | ','
                    | '、'
                    | '。'
                    | '；'
                    | ';'
                    | '（'
                    | '）'
                    | '('
                    | ')'
                    | '【'
                    | '】'
                    | '['
                    | ']'
                    | '《'
                    | '》'
            )
        })
}

/// Render a docx template using the quick-xml engine
pub fn render_docx(args: RenderTemplateArgs, source: &str) -> Result<String> {
    let template_path = std::path::Path::new(&args.template_path);
    let output_path = unique_docx_output_path(std::path::Path::new(&args.output_path))?;
    let (manifest, pkg) = package::read_docsytpl_package(template_path)?;
    ensure_template_package_safe(&pkg)?;
    let out_pkg = render_template_package(
        &pkg,
        &manifest,
        &args.values,
        &args.structure_overrides,
        &args.item_separator,
    )?;

    package::write_docx_package(&output_path, &out_pkg)?;

    let output_path_str = output_path.display().to_string();
    // History recording is best-effort; file is already written. An empty
    // source skips recording entirely (batch renders wait for explicit save).
    if !source.is_empty() {
        let _ = crate::template_history::record_history_run(
            &args.template_path,
            &manifest,
            &output_path_str,
            args.history_values.as_ref().unwrap_or(&args.values),
            source,
        );
    }
    Ok(output_path_str)
}

/// Render with the same OOXML pipeline as final generation, then expose the
/// resulting text runs for the HTML preview without writing a temporary docx.
pub fn preview_docx(args: super::PreviewTemplateArgs) -> Result<super::DocsytplContent> {
    let template_path = std::path::Path::new(&args.template_path);
    let (manifest, pkg) = package::read_docsytpl_package(template_path)?;
    ensure_template_package_safe(&pkg)?;
    let rendered_pkg = render_template_package(
        &pkg,
        &manifest,
        &args.values,
        &args.structure_overrides,
        &args.item_separator,
    )?;
    let (document_runs, _marks, document_text) = scan_package_to_runs_and_marks(&rendered_pkg)?;
    Ok(super::DocsytplContent {
        document_text,
        document_runs,
    })
}

pub(super) fn render_template_package(
    pkg: &HashMap<String, Vec<u8>>,
    manifest: &super::TemplateManifest,
    values: &HashMap<String, serde_json::Value>,
    structure_overrides: &HashMap<String, super::StructureOverride>,
    item_separator: &str,
) -> Result<HashMap<String, Vec<u8>>> {
    let normalized_values =
        super::normalize::normalize_render_values(manifest, values, item_separator);
    let xml_parts: Vec<(String, Vec<u8>)> = pkg
        .iter()
        .filter(|(name, _)| is_word_xml_part(name))
        .map(|(name, data)| (name.clone(), data.clone()))
        .collect();
    let rendered_parts = render::render_docx(
        &xml_parts,
        manifest,
        &normalized_values,
        structure_overrides,
        item_separator,
    )?;

    let mut out_pkg = HashMap::new();
    for (part_name, xml_data) in rendered_parts {
        out_pkg.insert(part_name, xml_data);
    }
    for (name, data) in pkg {
        if name == "manifest.json" || !copy_template_package_entry(name) {
            continue;
        }
        if !is_word_xml_part(name) && !out_pkg.contains_key(name) {
            out_pkg.insert(name.clone(), data.clone());
        }
    }
    prune_dangling_package_refs(&mut out_pkg);
    Ok(out_pkg)
}

fn copy_template_package_entry(name: &str) -> bool {
    !name.starts_with("docProps/")
}

/// docProps 等部件会被剔除（见 copy_template_package_entry），但
/// [Content_Types].xml 的 Override 与 _rels/.rels 的 Relationship 仍指向它们，
/// 会在输出包里形成悬空关系。这里把指向缺失部件的条目一并剔除。
fn prune_dangling_package_refs(pkg: &mut HashMap<String, Vec<u8>>) {
    // [Content_Types].xml：剔除 Override 指向缺失部件的条目
    if let Some(data) = pkg.get("[Content_Types].xml").cloned() {
        if let Ok(mut tree) = XmlTree::parse(&data) {
            if let XmlNode::Element { children, .. } = &mut tree.root {
                children.retain(|child| match child {
                    XmlNode::Element { name, attrs, .. } if name == "Override" => attrs
                        .iter()
                        .find(|(k, _)| k == "PartName")
                        .map(|(_, v)| pkg.contains_key(v.trim_start_matches('/')))
                        .unwrap_or(true),
                    _ => true,
                });
            }
            if let Ok(xml) = tree.to_xml_with_decl() {
                pkg.insert("[Content_Types].xml".to_string(), xml.into_bytes());
            }
        }
    }
    // _rels/.rels：剔除 Target 指向缺失部件的关系（外部引用保留）
    if let Some(data) = pkg.get("_rels/.rels").cloned() {
        if let Ok(mut tree) = XmlTree::parse(&data) {
            if let XmlNode::Element { children, .. } = &mut tree.root {
                children.retain(|child| match child {
                    XmlNode::Element { name, attrs, .. } if name == "Relationship" => {
                        let get = |key: &str| {
                            attrs
                                .iter()
                                .find(|(k, _)| k == key)
                                .map(|(_, v)| v.as_str())
                        };
                        if get("TargetMode") == Some("External") {
                            return true;
                        }
                        match get("Target") {
                            Some(target) => pkg.contains_key(target.trim_start_matches('/')),
                            None => true,
                        }
                    }
                    _ => true,
                });
            }
            if let Ok(xml) = tree.to_xml_with_decl() {
                pkg.insert("_rels/.rels".to_string(), xml.into_bytes());
            }
        }
    }
}

pub fn ensure_template_package_safe_pub(pkg: &HashMap<String, Vec<u8>>) -> Result<()> {
    ensure_template_package_safe(pkg)
}

fn ensure_template_package_safe(pkg: &HashMap<String, Vec<u8>>) -> Result<()> {
    const UNSUPPORTED_SENSITIVE_PREFIXES: &[&str] = &[
        "word/comments",
        "customXml/",
        "word/embeddings/",
        "word/vbaProject",
        "_xmlsignatures/",
    ];
    if let Some(name) = pkg.keys().find(|name| {
        UNSUPPORTED_SENSITIVE_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
    }) {
        anyhow::bail!(
            "模板包含无法安全保留的批注、嵌入对象、宏或签名文件（{}）。请在 Word 中移除后重新导入",
            name
        );
    }
    Ok(())
}

/// How legacy `.doc` is converted before template scanning.
///
/// - `doc2x`（默认）：sidecar binary，能保留黄色高亮字段
/// - `oxide` / `office_oxide`：in-process `office_oxide`（一般会丢标黄）
/// - `auto`：oxide 先试；无黄标且 doc2x 更好则用 doc2x
fn doc_engine_preference() -> String {
    std::env::var("DOCSY_DOC_ENGINE")
        .ok()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "doc2x".to_string())
}

fn convert_with_oxide(path: &std::path::Path) -> Result<std::path::PathBuf> {
    // Enforce MAX_DOCX_BYTES before handing to office_oxide.
    let _ = super::read_file_with_limit(path, super::MAX_DOCX_BYTES, "旧版 .doc 文件")?;
    let doc = office_oxide::Document::open(path.display().to_string())
        .with_context(|| format!("无法读取旧版 .doc 文件: {}", path.display()))?;
    let output = crate::util::fs::temp_named_path("docsy-template-oxide", "docx");
    let guard = TempPathGuard::new(output.clone());
    doc.save_as(output.display().to_string())
        .with_context(|| format!("office_oxide 转换 .doc → .docx 失败: {}", path.display()))?;
    let _ = crate::util::fs::set_private_permissions(&output);
    std::mem::forget(guard);
    Ok(output)
}

fn convert_with_doc2x(path: &std::path::Path) -> Result<std::path::PathBuf> {
    let bytes = super::read_file_with_limit(path, super::MAX_DOCX_BYTES, "旧版 .doc 文件")?;
    let converted = crate::doc2docx::convert_doc_to_docx(&bytes)
        .with_context(|| format!("doc2x 转换 .doc → .docx 失败: {}", path.display()))?;
    let output = crate::util::fs::temp_named_path("docsy-template-doc2x", "docx");
    crate::util::fs::write_private_file(&output, &converted)
        .with_context(|| format!("无法写入转换后的 docx: {}", output.display()))?;
    Ok(output)
}

fn count_yellow_marks(docx_path: &std::path::Path) -> usize {
    let Ok(pkg) = package::read_docx_package(docx_path) else {
        return 0;
    };
    scan_package_to_runs_and_marks(&pkg)
        .map(|(_, marks, _)| marks.len())
        .unwrap_or(0)
}

/// Convert old `.doc` to `.docx` for template scan/save.
fn convert_doc_to_docx(path: &std::path::Path) -> Result<std::path::PathBuf> {
    let preference = doc_engine_preference();
    match preference.as_str() {
        "oxide" | "office_oxide" => convert_with_oxide(path),
        "doc2x" => match convert_with_doc2x(path) {
            Ok(p) => Ok(p),
            Err(doc2x_err) if crate::doc2docx::converter_path().is_none() => {
                // If sidecar isn't bundled in this build, fall back gracefully to office_oxide.
                log::warn!("doc2x unavailable, falling back to office_oxide: {doc2x_err:#}");
                convert_with_oxide(path).map_err(|_| doc2x_err)
            }
            Err(err) => Err(err),
        },
        _ => {
            let oxide = convert_with_oxide(path);
            match oxide {
                Ok(candidate) => {
                    let candidate_guard = TempPathGuard::new(candidate.clone());
                    let oxide_marks = count_yellow_marks(&candidate);
                    if oxide_marks > 0 {
                        std::mem::forget(candidate_guard);
                        return Ok(candidate);
                    }
                    match convert_with_doc2x(path) {
                        Ok(sidecar) => {
                            let sidecar_guard = TempPathGuard::new(sidecar.clone());
                            let sidecar_marks = count_yellow_marks(&sidecar);
                            if sidecar_marks > oxide_marks {
                                drop(candidate_guard);
                                std::mem::forget(sidecar_guard);
                                return Ok(sidecar);
                            }
                            drop(sidecar_guard);
                            std::mem::forget(candidate_guard);
                            Ok(candidate)
                        }
                        Err(sidecar_error) => {
                            if crate::doc2docx::converter_path().is_some() {
                                log::warn!(
                                    "doc2x fallback failed for {}: {sidecar_error:#}",
                                    path.display()
                                );
                            }
                            std::mem::forget(candidate_guard);
                            Ok(candidate)
                        }
                    }
                }
                Err(oxide_error) => match convert_with_doc2x(path) {
                    Ok(sidecar) => Ok(sidecar),
                    Err(sidecar_error) => Err(oxide_error.context(format!(
                        "doc2x 兜底也失败: {sidecar_error:#}"
                    ))),
                },
            }
        }
    }
}

/// Scan all XML parts and produce runs + marks for the Tauri inspect response.
/// Also used by `inspect_docsytpl_content` to extract documentRuns from a package.
pub fn scan_package_to_runs_and_marks(
    pkg: &HashMap<String, Vec<u8>>,
) -> Result<(Vec<TemplateTextRun>, Vec<TemplateMark>, String)> {
    use crate::docx_template::scan;

    let mut xml_parts: Vec<_> = pkg
        .iter()
        .filter(|(name, _)| is_word_xml_part(name))
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    xml_parts.sort_by(|(a, _), (b, _)| word_preview_part_order(a).cmp(&word_preview_part_order(b)));

    let doc_index = scan::scan_package_index_to_document_index(&xml_parts)?;

    let mut runs = Vec::new();
    let mut marks = Vec::new();
    let mut flat_text = String::new();
    let mut last_paragraph: Option<(String, usize)> = None;

    for (part_name, part_index) in &doc_index.parts {
        let mut paragraph_texts: HashMap<usize, String> = HashMap::new();
        for node in &part_index.nodes {
            paragraph_texts
                .entry(node.paragraph_index)
                .or_default()
                .push_str(&node.text);
        }

        for (idx, node) in part_index.nodes.iter().enumerate() {
            let id = format!(
                "{}-p{}-r{}",
                part_name, node.paragraph_index, node.run_index
            );
            let paragraph_text = paragraph_texts
                .get(&node.paragraph_index)
                .cloned()
                .unwrap_or_default();
            let option_label = if node.checkbox_like {
                infer_checkbox_option_label(&part_index.nodes, idx)
                    .unwrap_or_else(|| node.option_label.clone())
            } else {
                node.option_label.clone()
            };
            runs.push(TemplateTextRun {
                id: id.clone(),
                part: part_name.clone(),
                run_index: node.run_index,
                paragraph_index: node.paragraph_index,
                text: node.text.clone(),
                paragraph_text: paragraph_text.clone(),
                checkbox_like: node.checkbox_like,
                option_label: option_label.clone(),
                highlighted: node.highlighted,
                bold: node.bold,
                italic: node.italic,
                underline: node.underline,
            });

            if node.highlighted && !node.text.trim().is_empty() {
                marks.push(TemplateMark {
                    id: id.clone(),
                    part: part_name.clone(),
                    paragraph_index: node.paragraph_index,
                    run_index: node.run_index,
                    text: node.text.clone(),
                    context: paragraph_text,
                    checkbox_like: node.checkbox_like,
                    option_label,
                });
            }

            // 按段落聚合：同一段落内的 run 文本直接拼接，段落间用换行分隔
            let current = (part_name.clone(), node.paragraph_index);
            if last_paragraph.is_some() && last_paragraph.as_ref() != Some(&current) {
                flat_text.push('\n');
            }
            flat_text.push_str(&node.text);
            last_paragraph = Some(current);
        }
    }

    Ok((runs, marks, flat_text))
}

fn infer_checkbox_option_label(
    nodes: &[crate::docx_template::index::TextNodeRef],
    checkbox_idx: usize,
) -> Option<String> {
    let current = nodes.get(checkbox_idx)?;
    let mut following = String::new();
    for next in nodes.iter().skip(checkbox_idx + 1) {
        if next.paragraph_index != current.paragraph_index || next.checkbox_like {
            break;
        }
        following.push_str(&next.text);
        if following.chars().count() >= 32 {
            break;
        }
    }
    let trimmed = following
        .trim()
        .trim_end_matches(|c: char| matches!(c, '：' | ':' | '，' | ',' | '；' | ';' | '。'));
    if trimmed.is_empty() {
        return None;
    }
    let short: String = trimmed.chars().take(24).collect();
    Some(short.trim().to_string()).filter(|s| !s.is_empty())
}

fn word_preview_part_order(name: &str) -> (u8, usize, &str) {
    let rank = if name == "word/document.xml" {
        0
    } else if name.starts_with("word/header") {
        1
    } else if name.starts_with("word/footer") {
        2
    } else if name == "word/footnotes.xml" {
        3
    } else if name == "word/endnotes.xml" {
        4
    } else {
        5
    };
    let num = name
        .strip_prefix("word/header")
        .or_else(|| name.strip_prefix("word/footer"))
        .and_then(|s| s.strip_suffix(".xml"))
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    (rank, num, name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn create_minimal_docx() -> Result<std::path::PathBuf> {
        let dir = std::env::temp_dir().join(format!("docsy-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;

        let docx_path = dir.join("test.docx");

        let doc_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r>
        <w:rPr><w:highlight w:val="yellow"/><w:b/></w:rPr>
        <w:t>张三</w:t>
      </w:r>
    </w:p>
    <w:p>
      <w:r><w:t>案件编号：</w:t></w:r>
      <w:r>
        <w:rPr><w:highlight w:val="yellow"/></w:rPr>
        <w:t>(2026)沪01民初100号</w:t>
      </w:r>
    </w:p>
    <w:p>
      <w:r>
        <w:rPr><w:highlight w:val="yellow"/></w:rPr>
        <w:t>原告方</w:t>
      </w:r>
    </w:p>
  </w:body>
</w:document>"#;

        let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

        let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

        let file = std::fs::File::create(&docx_path)?;
        let mut writer = zip::ZipWriter::new(file);
        let opts =
            zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        writer.start_file("[Content_Types].xml", opts)?;
        writer.write_all(content_types.as_bytes())?;
        writer.start_file("_rels/.rels", opts)?;
        writer.write_all(rels.as_bytes())?;
        writer.start_file("word/document.xml", opts)?;
        writer.write_all(doc_xml.as_bytes())?;
        writer.finish()?;

        Ok(docx_path)
    }

    #[test]
    fn end_to_end_inspect_save_render() {
        let docx_path = create_minimal_docx().unwrap();
        let output_dir = std::env::temp_dir().join(format!("docsy-e2e-{}", std::process::id()));
        std::fs::create_dir_all(&output_dir).unwrap();

        // 1. Inspect the docx
        let inspection = inspect_docx(&docx_path.display().to_string()).unwrap();

        assert_eq!(
            inspection.marks.len(),
            3,
            "should find 3 yellow-highlighted marks"
        );
        assert_eq!(inspection.summary.mark_count, 3);

        // Verify coordinate-based mark IDs
        for mark in &inspection.marks {
            assert!(
                mark.id.contains("-p"),
                "mark id should be coordinate-based: {}",
                mark.id
            );
            assert!(
                mark.id.contains("-r"),
                "mark id should include run index: {}",
                mark.id
            );
        }

        // 2. Create field definitions for the marks
        let name_mark = inspection.marks.iter().find(|m| m.text == "张三").unwrap();
        let case_mark = inspection
            .marks
            .iter()
            .find(|m| m.text.contains("沪01民初"))
            .unwrap();

        let fields = vec![
            TemplateField {
                id: "name".to_string(),
                name: "姓名".to_string(),
                label: "姓名".to_string(),
                field_type: "text".to_string(),
                marks: vec![name_mark.id.clone()],
                mark_refs: vec![TemplateMarkRef {
                    mark_id: name_mark.id.clone(),
                    tag: "name".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            TemplateField {
                id: "case_no".to_string(),
                name: "案号".to_string(),
                label: "案号".to_string(),
                field_type: "text".to_string(),
                marks: vec![case_mark.id.clone()],
                mark_refs: vec![TemplateMarkRef {
                    mark_id: case_mark.id.clone(),
                    tag: "case_no".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];

        // 3. Save as template
        let tpl_path = output_dir.join("test.docsytpl");
        let save_args = SaveTemplateArgs {
            source_docx: docx_path.display().to_string(),
            output_path: tpl_path.display().to_string(),
            template_name: "E2E Test".to_string(),
            fields: fields.clone(),
            filename_template: None,
            overwrite: false,
        };
        let saved = save_docx(save_args).unwrap();
        assert_eq!(saved.manifest.format_version, 2);
        let (_, template_package) =
            package::read_docsytpl_package(std::path::Path::new(&saved.output_path)).unwrap();
        let template_xml =
            String::from_utf8_lossy(template_package.get("word/document.xml").unwrap());
        assert!(
            !template_xml.contains("张三"),
            "saved template must not retain marked private text"
        );
        assert!(
            !template_xml.contains("沪01民初100号"),
            "saved template must not retain marked private text"
        );

        // 4. Render template with values
        let mut values = HashMap::new();
        values.insert(
            "name".to_string(),
            serde_json::Value::String("新姓名".to_string()),
        );
        values.insert(
            "case_no".to_string(),
            serde_json::Value::String("(2026)沪01民初999号".to_string()),
        );

        let preview = preview_docx(crate::docx_template::PreviewTemplateArgs {
            template_path: saved.output_path.clone(),
            values: values.clone(),
            structure_overrides: HashMap::new(),
            item_separator: "、".to_string(),
        })
        .unwrap();
        assert!(preview.document_text.contains("新姓名"));
        assert!(preview.document_text.contains("沪01民初999号"));
        assert!(preview.document_runs.iter().any(|run| run.bold));

        let render_args = RenderTemplateArgs {
            item_separator: "、".to_string(),
            template_path: saved.output_path.clone(),
            output_path: output_dir.join("output.docx").display().to_string(),
            values,
            history_values: None,
            structure_overrides: HashMap::new(),
        };
        let output_path = render_docx(render_args, "single").unwrap();

        // 5. Verify rendered output
        let rendered_pkg = package::read_docx_package(std::path::Path::new(&output_path)).unwrap();
        let doc_xml = rendered_pkg.get("word/document.xml").unwrap();
        let doc_str = String::from_utf8_lossy(doc_xml);

        assert!(
            doc_str.contains("新姓名"),
            "rendered name field value missing"
        );
        assert!(
            doc_str.contains("沪01民初999号"),
            "rendered case number missing"
        );
        assert!(
            !doc_str.contains("张三"),
            "name field original text replaced"
        );
        assert!(
            !doc_str.contains("沪01民初100号"),
            "case_no field original text replaced"
        );
        assert!(
            doc_str.contains("<w:b"),
            "bold format preserved in template"
        );

        // Clean up
        let _ = std::fs::remove_dir_all(&output_dir);
        let _ = std::fs::remove_dir_all(docx_path.parent().unwrap());
    }

    #[test]
    fn ignores_accidental_punctuation_ref_in_multi_run_value_field() {
        let mut fields = vec![TemplateField {
            id: "court".to_string(),
            name: "法院".to_string(),
            label: "法院".to_string(),
            field_type: "text".to_string(),
            marks: vec![
                "word/document.xml-p0-r0".to_string(),
                "word/document.xml-p0-r1".to_string(),
            ],
            mark_refs: vec![
                TemplateMarkRef {
                    mark_id: "word/document.xml-p0-r0".to_string(),
                    tag: "court.ref.1".to_string(),
                    ..Default::default()
                },
                TemplateMarkRef {
                    mark_id: "word/document.xml-p0-r1".to_string(),
                    tag: "court.ref.2".to_string(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }];
        let runs = vec![
            TemplateTextRun {
                id: "word/document.xml-p0-r0".to_string(),
                part: "word/document.xml".to_string(),
                run_index: 0,
                paragraph_index: 0,
                text: "北京知识产权法院".to_string(),
                paragraph_text: String::new(),
                checkbox_like: false,
                option_label: String::new(),
                highlighted: true,
                bold: false,
                italic: false,
                underline: false,
            },
            TemplateTextRun {
                id: "word/document.xml-p0-r1".to_string(),
                part: "word/document.xml".to_string(),
                run_index: 1,
                paragraph_index: 0,
                text: "：".to_string(),
                paragraph_text: String::new(),
                checkbox_like: false,
                option_label: String::new(),
                highlighted: false,
                bold: false,
                italic: false,
                underline: false,
            },
        ];

        prune_stray_punctuation_refs(&mut fields, &runs);
        assert_eq!(fields[0].mark_refs.len(), 1);
        assert_eq!(fields[0].marks, ["word/document.xml-p0-r0"]);
    }

    #[test]
    fn end_to_end_table_party_list_replication() {
        let docx_path = create_table_docx().unwrap();
        let output_dir =
            std::env::temp_dir().join(format!("docsy-e2e-table-{}", std::process::id()));
        std::fs::create_dir_all(&output_dir).unwrap();

        // 1. Inspect
        let inspection = inspect_docx(&docx_path.display().to_string()).unwrap();
        assert!(
            !inspection.marks.is_empty(),
            "should find party_list marks in table"
        );

        let party_mark = inspection
            .marks
            .iter()
            .find(|m| m.text == "原告方")
            .unwrap();
        let date_mark = inspection.marks.iter().find(|m| m.text == "2026").unwrap();

        // 2. Define fields
        let fields = vec![
            TemplateField {
                id: "parties".to_string(),
                name: "当事人".to_string(),
                label: "当事人".to_string(),
                field_type: "party_list".to_string(),
                marks: vec![party_mark.id.clone()],
                mark_refs: vec![TemplateMarkRef {
                    mark_id: party_mark.id.clone(),
                    tag: "parties".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            TemplateField {
                id: "case_date".to_string(),
                name: "日期".to_string(),
                label: "日期".to_string(),
                field_type: "text".to_string(),
                marks: vec![date_mark.id.clone()],
                mark_refs: vec![TemplateMarkRef {
                    mark_id: date_mark.id.clone(),
                    tag: "case_date".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];

        // 3. Save
        let tpl_path = output_dir.join("table.docsytpl");
        let saved = save_docx(SaveTemplateArgs {
            source_docx: docx_path.display().to_string(),
            output_path: tpl_path.display().to_string(),
            template_name: "Table E2E".to_string(),
            fields,
            filename_template: None,
            overwrite: false,
        })
        .unwrap();
        assert_eq!(saved.manifest.format_version, 2);

        // 4. Render — party_list with 3 items should replicate 3 rows
        let mut values = HashMap::new();
        values.insert(
            "parties".to_string(),
            serde_json::json!([
                { "name": "张三", "suffix": "" },
                { "name": "李四", "suffix": "" },
                { "name": "王五", "suffix": "" }
            ]),
        );
        values.insert(
            "case_date".to_string(),
            serde_json::Value::String("2026年7月20日".to_string()),
        );

        let output_path = render_docx(
            RenderTemplateArgs {
                template_path: saved.output_path.clone(),
                output_path: output_dir.join("rendered.docx").display().to_string(),
                values,
                history_values: None,
                structure_overrides: HashMap::new(),
                item_separator: "、".to_string(),
            },
            "single",
        )
        .unwrap();

        let rendered_pkg = package::read_docx_package(std::path::Path::new(&output_path)).unwrap();
        let doc_str = String::from_utf8_lossy(rendered_pkg.get("word/document.xml").unwrap());

        assert!(doc_str.contains("张三"), "party item 1 rendered");
        assert!(doc_str.contains("李四"), "party item 2 rendered");
        assert!(doc_str.contains("王五"), "party item 3 rendered");
        assert!(doc_str.contains("2026年7月20日"), "date field rendered");
        assert!(
            !doc_str.contains("原告方"),
            "party_list placeholder replaced"
        );

        let _ = std::fs::remove_dir_all(&output_dir);
        let _ = std::fs::remove_dir_all(docx_path.parent().unwrap());
    }

    fn create_table_docx() -> Result<std::path::PathBuf> {
        let dir = std::env::temp_dir().join(format!("docsy-test-table-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let docx_path = dir.join("test_table.docx");

        let doc_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:t>日期：</w:t></w:r>
      <w:r>
        <w:rPr><w:highlight w:val="yellow"/></w:rPr>
        <w:t>2026</w:t>
      </w:r>
      <w:r><w:t>年</w:t></w:r>
    </w:p>
    <w:tbl>
      <w:tr>
        <w:tc><w:p>
          <w:r>
            <w:rPr><w:highlight w:val="yellow"/></w:rPr>
            <w:t>原告方</w:t>
          </w:r>
        </w:p></w:tc>
        <w:tc><w:p>
          <w:r><w:t>诉讼地位</w:t></w:r>
        </w:p></w:tc>
      </w:tr>
    </w:tbl>
  </w:body>
</w:document>"#;

        let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

        let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

        let file = std::fs::File::create(&docx_path)?;
        let mut writer = zip::ZipWriter::new(file);
        let opts =
            zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        writer.start_file("[Content_Types].xml", opts)?;
        writer.write_all(content_types.as_bytes())?;
        writer.start_file("_rels/.rels", opts)?;
        writer.write_all(rels.as_bytes())?;
        writer.start_file("word/document.xml", opts)?;
        writer.write_all(doc_xml.as_bytes())?;
        writer.finish()?;

        Ok(docx_path)
    }

    #[test]
    fn scan_ignores_unhighlighted_checkboxes_and_populates_context_and_option_label() {
        let doc_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:t>（2026）京73行初</w:t></w:r>
      <w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>6</w:t></w:r>
      <w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>506</w:t></w:r>
      <w:r><w:t>号</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:t>☑同意</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:t>□传真，传真号码为：</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:t>☑</w:t></w:r>
      <w:r><w:t>同意</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>□</w:t></w:r>
      <w:r><w:t>电子送达</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>☑包含文字的标黄</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#;

        let mut pkg = HashMap::new();
        pkg.insert("word/document.xml".to_string(), doc_xml.as_bytes().to_vec());

        let (runs, marks, _) = scan_package_to_runs_and_marks(&pkg).unwrap();
        assert_eq!(
            marks.len(),
            4,
            "only yellow-highlighted runs should become marks; unhighlighted checkboxes must be ignored"
        );
        assert_eq!(marks[0].text, "6");
        assert_eq!(marks[0].paragraph_index, 0);
        assert_eq!(marks[0].context, "（2026）京73行初6506号");
        assert!(!marks[0].checkbox_like);

        assert_eq!(marks[1].text, "506");
        assert_eq!(marks[1].paragraph_index, 0);
        assert_eq!(marks[1].context, "（2026）京73行初6506号");

        assert_eq!(marks[2].text, "□");
        assert_eq!(marks[2].paragraph_index, 4);
        assert!(marks[2].checkbox_like);
        assert_eq!(marks[2].option_label, "电子送达");

        assert_eq!(marks[3].text, "☑包含文字的标黄");
        assert!(
            !marks[3].checkbox_like,
            "highlighted checkbox + prose must stay text so rendering does not wipe prose"
        );

        let p0_run = runs.iter().find(|r| r.id == "word/document.xml-p0-r1").unwrap();
        assert_eq!(p0_run.paragraph_text, "（2026）京73行初6506号");
    }
}


#[cfg(test)]
mod doc_engine_probe {
    use super::*;
    use std::path::PathBuf;

    fn count_yellow(path: &std::path::Path) -> usize {
        let pkg = package::read_docx_package(path).expect("read converted docx");
        let xml_parts: Vec<_> = pkg
            .iter()
            .filter(|(name, _)| is_word_xml_part(name))
            .map(|(name, data)| (name.as_str(), data.as_slice()))
            .collect();
        // cheap string search on utf8 lossy
        let mut n = 0;
        for (_, data) in xml_parts {
            let s = String::from_utf8_lossy(data);
            n += s.matches("w:highlight").count();
            n += s.matches("w:val=\"yellow\"").count();
        }
        n
    }

    #[test]
    #[ignore = "manual probe: set DOCSY_TEST_DOC"]
    fn oxide_vs_doc2x_yellow_probe() {
        let doc = std::env::var("DOCSY_TEST_DOC").expect("set DOCSY_TEST_DOC to a .doc path");
        let path = PathBuf::from(doc);
        let oxide = convert_with_oxide(&path).expect("oxide convert");
        let oxide_marks = count_yellow(&oxide);
        println!("oxide yellow/highlight hits: {oxide_marks} path={}", oxide.display());

        match convert_with_doc2x(&path) {
            Ok(sidecar) => {
                let sidecar_marks = count_yellow(&sidecar);
                println!("doc2x yellow/highlight hits: {sidecar_marks} path={}", sidecar.display());
            }
            Err(e) => println!("doc2x failed: {e:#}"),
        }

        // also full inspect path counts
        let inspection = inspect_docx(path.to_str().unwrap()).expect("inspect");
        println!("inspect marks={} checkbox={}", inspection.summary.mark_count, inspection.summary.checkbox_like_count);
        assert!(inspection.summary.mark_count > 0 || oxide_marks > 0, "expected some yellow marks somewhere");
    }
}
