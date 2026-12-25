use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};

use crate::docx_template::index::DocumentIndex;
use crate::docx_template::normalize::{
    fldchar_type, in_field_code, is_yellow_rpr_mark, should_skip_alternate_fallback,
    strip_tracked_deletions, update_field_stack,
};
use crate::docx_template::ooxml::{ensure_xml_space_preserve, XmlNode, XmlTree};

use super::TemplateField;

/// Parse a coordinate-based mark_id: "{part}-p{paragraph}-r{run}"
fn parse_mark_coords(mark_id: &str) -> Option<(String, usize, usize)> {
    // Format: "part_name-p{paragraph_idx}-r{run_idx}"
    let (part, rest) = mark_id.rsplit_once("-p")?;
    let (p_str, r_str) = rest.split_once("-r")?;
    Some((part.to_string(), p_str.parse().ok()?, r_str.parse().ok()?))
}

/// Wrap marked runs in <w:sdt> content controls using coordinate-based matching
#[cfg(test)]
pub fn build_template_docx(
    package_xml: &[(String, Vec<u8>)],
    fields: &[TemplateField],
    index: &DocumentIndex,
) -> Result<Vec<(String, Vec<u8>)>> {
    build_template_docx_with_mode(package_xml, fields, index, false)
}

pub fn build_template_docx_with_mode(
    package_xml: &[(String, Vec<u8>)],
    fields: &[TemplateField],
    index: &DocumentIndex,
    is_existing_docsytpl: bool,
) -> Result<Vec<(String, Vec<u8>)>> {
    // Do not alter authoring highlights until every selected target is proven
    // to exist in the source snapshot. A stale preview must fail safely rather
    // than produce a template containing unmarked sample text.
    validate_coordinate_targets(fields, index, is_existing_docsytpl)?;
    let coord_map = build_coordinate_field_map(fields);
    let active_tags: HashSet<String> = coord_map
        .values()
        .flat_map(|entries| entries.iter().filter(|e| !e.2).map(|e| e.0.clone()))
        .collect();
    let mut results = Vec::new();

    for (part_name, xml_bytes) in package_xml {
        if !super::is_word_xml_part(part_name) {
            results.push((part_name.clone(), xml_bytes.clone()));
            continue;
        }

        let mut tree =
            XmlTree::parse(xml_bytes).with_context(|| format!("解析 XML 失败: {part_name}"))?;

        // Check for existing built-in content controls overlapping yellow marks
        if !is_existing_docsytpl {
            detect_existing_sdt(&tree.root, part_name)?;
        }
        // Strip tracked deletions (`w:del`) so deleted client PII never leaks into templates.
        strip_tracked_deletions(&mut tree.root);
        // Yellow is an authoring signal, never template content. Clear it from
        // every run (including w:shd yellow shading), including kept static text.
        strip_all_yellow_highlights(&mut tree.root);

        // Walk the tree and wrap runs at the specified coordinates BEFORE removing
        // legacy stray placeholder fragments, so run coordinates never shift mid-save.
        let mut field_stack: Vec<bool> = Vec::new();
        wrap_runs_by_coordinates(
            "",
            &mut tree.root,
            part_name,
            &coord_map,
            &active_tags,
            is_existing_docsytpl,
            &mut (0, 0),
            &mut field_stack,
        )?;

        super::render::remove_known_placeholder_fragments(
            &mut tree.root,
            coord_map
                .values()
                .flat_map(|entries| entries.iter().map(|entry| &entry.0)),
        );

        let out_xml = tree
            .to_xml_with_decl()
            .with_context(|| format!("序列化 XML 失败: {part_name}"))?;
        results.push((part_name.clone(), out_xml.into_bytes()));
    }
    Ok(results)
}

/// After saving wrapped XML parts, rescan all Docsy `<w:sdt>` tags and rewrite each
/// field's `mark_refs` / `option.marker_mark_id` to exact post-save coordinates
/// (`start = None, end = None`) so subsequent library re-edits never suffer coordinate drift.
pub(super) fn sync_manifest_coords_after_save(
    saved_xml: &[(String, Vec<u8>)],
    fields: &mut [TemplateField],
) -> Result<()> {
    let mut tag_coords: HashMap<String, String> = HashMap::new();
    for (part_name, xml_bytes) in saved_xml {
        if !super::is_word_xml_part(part_name) {
            continue;
        }
        let tree = XmlTree::parse(xml_bytes)?;
        let mut cursor = (0usize, 0usize);
        let mut field_stack: Vec<bool> = Vec::new();
        collect_sdt_tag_coords(
            "",
            &tree.root,
            part_name,
            &mut cursor,
            &mut field_stack,
            &mut tag_coords,
        );
    }

    for field in fields.iter_mut() {
        let field_id = field.id.clone();
        if is_marker_field(&field.field_type) {
            for option in &mut field.options {
                let tag = if option.marker_tag.is_empty() {
                    format!("{field_id}.option.{}", option.id)
                } else {
                    option.marker_tag.clone()
                };
                if let Some(coord) = tag_coords.get(&tag) {
                    option.marker_mark_id = coord.clone();
                }
            }
            continue;
        }
        if field.field_type == "delete_text" {
            continue;
        }
        let mark_ref_len = field.mark_refs.len();
        let mut new_marks = Vec::new();
        for (index, mark_ref) in field.mark_refs.iter_mut().enumerate() {
            let tag = if mark_ref.tag.is_empty() {
                if mark_ref_len > 1 {
                    format!("{field_id}.ref.{}", index + 1)
                } else {
                    field_id.clone()
                }
            } else {
                mark_ref.tag.clone()
            };
            if let Some(coord) = tag_coords.get(&tag) {
                mark_ref.mark_id = coord.clone();
                mark_ref.start = None;
                mark_ref.end = None;
            }
            new_marks.push(mark_ref.mark_id.clone());
        }
        if !new_marks.is_empty() {
            field.marks = new_marks;
        }
    }
    Ok(())
}

fn collect_sdt_tag_coords(
    parent_name: &str,
    node: &XmlNode,
    part: &str,
    cursor: &mut (usize, usize),
    field_stack: &mut Vec<bool>,
    out: &mut HashMap<String, String>,
) {
    let XmlNode::Element {
        name,
        attrs,
        children,
    } = node
    else {
        return;
    };
    if is_separator_note_elem(name, attrs) || name == "w:del" {
        return;
    }
    if name == "w:p" {
        let p_idx = cursor.0;
        cursor.0 += 1;
        cursor.1 = 0;
        collect_sdt_tag_coords_in_para(children, part, p_idx, &mut cursor.1, field_stack, out);
        collect_nested_para_sdt_coords(name, children, part, cursor, field_stack, out);
        return;
    }
    let sibling_names: Vec<&str> = children
        .iter()
        .filter_map(|n| match n {
            XmlNode::Element { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    for child in children {
        if let XmlNode::Element { name: cname, .. } = child {
            if should_skip_alternate_fallback(name, &sibling_names, cname) {
                continue;
            }
        }
        let _ = parent_name;
        collect_sdt_tag_coords(name, child, part, cursor, field_stack, out);
    }
}

fn collect_nested_para_sdt_coords(
    parent_name: &str,
    children: &[XmlNode],
    part: &str,
    cursor: &mut (usize, usize),
    field_stack: &mut Vec<bool>,
    out: &mut HashMap<String, String>,
) {
    let sibling_names: Vec<&str> = children
        .iter()
        .filter_map(|n| match n {
            XmlNode::Element { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    for child in children {
        if let XmlNode::Element {
            name,
            attrs,
            children: sub,
        } = child
        {
            if should_skip_alternate_fallback(parent_name, &sibling_names, name)
                || is_separator_note_elem(name, attrs)
                || name == "w:del"
            {
                continue;
            }
            if name == "w:p" {
                collect_sdt_tag_coords(parent_name, child, part, cursor, field_stack, out);
            } else {
                collect_nested_para_sdt_coords(name, sub, part, cursor, field_stack, out);
            }
        }
    }
}

fn collect_sdt_tag_coords_in_para(
    children: &[XmlNode],
    part: &str,
    p_idx: usize,
    run_idx: &mut usize,
    field_stack: &mut Vec<bool>,
    out: &mut HashMap<String, String>,
) {
    for child in children {
        let XmlNode::Element {
            name,
            children: sub,
            ..
        } = child
        else {
            continue;
        };
        if name == "w:sdt" {
            let start_run = *run_idx;
            if let Some(tag) = sdt_tag_val(sub) {
                if text_run_count(child) > 0 {
                    out.entry(tag)
                        .or_insert_with(|| format!("{part}-p{p_idx}-r{start_run}"));
                }
            }
            collect_sdt_tag_coords_in_para(sub, part, p_idx, run_idx, field_stack, out);
            continue;
        }
        if name != "w:r" {
            if matches!(
                name.as_str(),
                "w:sdtContent"
                    | "w:hyperlink"
                    | "w:smartTag"
                    | "w:fldSimple"
                    | "w:ins"
                    | "w:moveTo"
            ) {
                collect_sdt_tag_coords_in_para(sub, part, p_idx, run_idx, field_stack, out);
            }
            continue;
        }
        if let Some(fld_type) = fldchar_type(child) {
            update_field_stack(fld_type, field_stack);
            if !run_has_text(child) {
                continue;
            }
        }
        if in_field_code(field_stack) {
            continue;
        }
        if run_has_text(child) {
            *run_idx += 1;
        }
    }
}

fn sdt_tag_val(sdt_children: &[XmlNode]) -> Option<String> {
    for child in sdt_children {
        if let XmlNode::Element { name, children, .. } = child {
            if name == "w:sdtPr" {
                for pr in children {
                    if let XmlNode::Element { name, attrs, .. } = pr {
                        if name == "w:tag" {
                            return attrs
                                .iter()
                                .find(|(k, _)| k == "w:val")
                                .map(|(_, v)| v.clone());
                        }
                    }
                }
            }
        }
    }
    None
}

fn is_docsy_placeholder_text(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.starts_with("{{") && trimmed.ends_with("}}") && trimmed.len() > 4
}

fn is_separator_note_elem(name: &str, attrs: &[(String, String)]) -> bool {
    (name == "w:footnote" || name == "w:endnote")
        && attrs
            .iter()
            .any(|(k, v)| k == "w:type" && (v == "separator" || v == "continuationSeparator"))
}

fn validate_coordinate_targets(
    fields: &[TemplateField],
    index: &DocumentIndex,
    is_existing_docsytpl: bool,
) -> Result<()> {
    // Pre-index (part, paragraph, run) → node so per-mark lookup is O(1).
    let mut node_index: HashMap<(String, usize, usize), &super::index::TextNodeRef> =
        HashMap::new();
    for (part, part_index) in &index.parts {
        for node in &part_index.nodes {
            node_index.insert((part.clone(), node.paragraph_index, node.run_index), node);
        }
    }
    let mut occupied: HashMap<(String, usize, usize), Vec<(usize, usize)>> = HashMap::new();
    for field in fields {
        let targets: Vec<(&str, Option<usize>, Option<usize>)> =
            if is_marker_field(&field.field_type) {
                field
                    .options
                    .iter()
                    .map(|option| (option.marker_mark_id.as_str(), None, None))
                    .collect()
            } else if field.mark_refs.is_empty() {
                field
                    .marks
                    .iter()
                    .map(|mark| (mark.as_str(), None, None))
                    .collect()
            } else {
                field
                    .mark_refs
                    .iter()
                    .map(|mark| (mark.mark_id.as_str(), mark.start, mark.end))
                    .collect()
            };

        for (mark_id, start, end) in targets {
            let (part, paragraph_index, run_index) = parse_mark_coords(mark_id)
                .with_context(|| format!("字段“{}”包含无效标记坐标", field.label))?;
            let node = node_index
                .get(&(part.clone(), paragraph_index, run_index))
                .copied()
                .with_context(|| {
                    format!(
                        "字段“{}”的标记已不在源 Word 中。请重新读取 Word 后再保存模板",
                        field.label
                    )
                })?;
            let text_len = node.text.chars().count();
            let range = if is_existing_docsytpl && is_docsy_placeholder_text(&node.text) {
                (0, text_len)
            } else {
                match (start, end) {
                    (Some(start), Some(end)) if start < end && end <= text_len => (start, end),
                    (None, None) => (0, text_len),
                    _ => anyhow::bail!(
                        "字段“{}”的标记范围无效。请重新读取 Word 后再保存模板",
                        field.label
                    ),
                }
            };
            let key = (part, paragraph_index, run_index);
            let ranges = occupied.entry(key).or_default();
            if ranges
                .iter()
                .any(|(left, right)| range.0 < *right && *left < range.1)
            {
                anyhow::bail!("字段“{}”与其他字段使用了重叠的文本范围", field.label);
            }
            ranges.push(range);
        }
    }
    Ok(())
}

/// A field target within a run: tag, field_type, is_delete, (start, end) char range
type FieldTarget = (String, String, bool, Option<usize>, Option<usize>);

/// Build a map from (part, paragraph_idx, run_idx) to field targets
fn build_coordinate_field_map(
    fields: &[TemplateField],
) -> HashMap<(String, usize, usize), Vec<FieldTarget>> {
    let mut map: HashMap<_, Vec<_>> = HashMap::new();
    for field in fields {
        if is_marker_field(&field.field_type) {
            for option in &field.options {
                add_target(
                    &mut map,
                    &option.marker_mark_id,
                    option_marker_tag(field, option),
                    &field.field_type,
                    false,
                    None,
                    None,
                );
            }
            continue;
        }

        if field.mark_refs.is_empty() {
            for mark_id in &field.marks {
                add_target(
                    &mut map,
                    mark_id,
                    if field.field_type == "delete_text" {
                        format!("__delete_{}", field.id)
                    } else {
                        field.id.clone()
                    },
                    &field.field_type,
                    field.field_type == "delete_text",
                    None,
                    None,
                );
            }
            continue;
        }

        for (index, mark_ref) in field.mark_refs.iter().enumerate() {
            let tag = if field.field_type == "delete_text" {
                format!("__delete_{}", field.id)
            } else if mark_ref.tag.is_empty() {
                fallback_ref_tag(field, index)
            } else {
                mark_ref.tag.clone()
            };
            add_target(
                &mut map,
                &mark_ref.mark_id,
                tag,
                &field.field_type,
                field.field_type == "delete_text",
                mark_ref.start,
                mark_ref.end,
            );
        }
    }
    map
}

fn add_target(
    map: &mut HashMap<(String, usize, usize), Vec<FieldTarget>>,
    mark_id: &str,
    tag: String,
    field_type: &str,
    is_delete: bool,
    start: Option<usize>,
    end: Option<usize>,
) {
    if mark_id.is_empty() {
        return;
    }
    if let Some((part, p_idx, r_idx)) = parse_mark_coords(mark_id) {
        map.entry((part, p_idx, r_idx)).or_default().push((
            tag,
            field_type.to_string(),
            is_delete,
            start,
            end,
        ));
    }
}

fn fallback_ref_tag(field: &TemplateField, index: usize) -> String {
    if field.mark_refs.len() > 1 {
        format!("{}.ref.{}", field.id, index + 1)
    } else {
        field.id.clone()
    }
}

fn option_marker_tag(field: &TemplateField, option: &super::TemplateOption) -> String {
    if option.marker_tag.is_empty() {
        format!("{}.option.{}", field.id, option.id)
    } else {
        option.marker_tag.clone()
    }
}

fn is_marker_field(field_type: &str) -> bool {
    matches!(field_type, "checkbox" | "radio_group" | "checkbox_group")
}

/// Detect content controls overlapping the yellow marks and reject them.
/// Ordinary Word content controls outside marked areas are left untouched.
fn detect_existing_sdt(root: &XmlNode, part_name: &str) -> Result<()> {
    let mut sdt_paths = Vec::new();
    find_sdt_elements(root, &mut sdt_paths, Vec::new());
    if !sdt_paths.is_empty() {
        let paths = sdt_paths
            .iter()
            .take(3)
            .map(|p| p.join(" > "))
            .collect::<Vec<_>>()
            .join("; ");
        anyhow::bail!(
            "模板的标黄区域中包含 Word 自带的内容控件（{} 处）: {}。请先在 Word 中移除这些内容控件后重新保存。\n文件: {}",
            sdt_paths.len(),
            paths,
            part_name
        );
    }
    Ok(())
}

fn find_sdt_elements(node: &XmlNode, paths: &mut Vec<Vec<String>>, current: Vec<String>) {
    if let XmlNode::Element { name, children, .. } = node {
        let mut path = current.clone();
        path.push(name.clone());
        if name == "w:sdt" && subtree_has_yellow(children) {
            paths.push(path.clone());
        }
        for child in children {
            find_sdt_elements(child, paths, path.clone());
        }
    }
}

fn subtree_has_yellow(nodes: &[XmlNode]) -> bool {
    for node in nodes {
        if is_yellow_rpr_mark(node) {
            return true;
        }
        if let XmlNode::Element { children, .. } = node {
            if subtree_has_yellow(children) {
                return true;
            }
        }
    }
    false
}

/// Walk the tree and wrap runs at specified coordinates.
/// Mirrors `scan_document_index` strictly: `cursor.0` increments immediately upon
/// entering each `<w:p>` BEFORE recursing into nested textbox paragraphs.
#[allow(clippy::too_many_arguments)]
fn wrap_runs_by_coordinates(
    parent_name: &str,
    node: &mut XmlNode,
    part: &str,
    coord_map: &HashMap<(String, usize, usize), Vec<FieldTarget>>,
    active_tags: &HashSet<String>,
    is_existing_docsytpl: bool,
    cursor: &mut (usize, usize),
    field_stack: &mut Vec<bool>,
) -> Result<()> {
    let XmlNode::Element {
        name,
        attrs,
        children,
    } = node
    else {
        return Ok(());
    };
    if is_separator_note_elem(name, attrs) || name == "w:del" {
        return Ok(());
    }
    if name == "w:p" {
        let p_idx = cursor.0;
        cursor.0 += 1;
        cursor.1 = 0;
        wrap_paragraph_runs(
            children,
            part,
            p_idx,
            cursor,
            coord_map,
            active_tags,
            is_existing_docsytpl,
            field_stack,
        )?;
    }
    let sibling_names: Vec<String> = children
        .iter()
        .filter_map(|n| match n {
            XmlNode::Element { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    let sibling_refs: Vec<&str> = sibling_names.iter().map(String::as_str).collect();
    for child in children.iter_mut() {
        if let XmlNode::Element { name: cname, .. } = child {
            if should_skip_alternate_fallback(name, &sibling_refs, cname) {
                continue;
            }
        }
        let _ = parent_name;
        wrap_runs_by_coordinates(
            name,
            child,
            part,
            coord_map,
            active_tags,
            is_existing_docsytpl,
            cursor,
            field_stack,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn wrap_paragraph_runs(
    children: &mut Vec<XmlNode>,
    part: &str,
    p_idx: usize,
    cursor: &mut (usize, usize),
    coord_map: &HashMap<(String, usize, usize), Vec<FieldTarget>>,
    active_tags: &HashSet<String>,
    is_existing_docsytpl: bool,
    field_stack: &mut Vec<bool>,
) -> Result<()> {
    let mut i = 0;

    while i < children.len() {
        let is_wr = matches!(&children[i], XmlNode::Element { name, .. } if name == "w:r");
        if !is_wr {
            if matches!(&children[i], XmlNode::Element { name, .. } if name == "w:sdt") {
                if sdt_hits_target(&children[i], part, p_idx, cursor.1, coord_map, field_stack) {
                    let run_count = text_run_count(&children[i]);
                    let key = (part.to_string(), p_idx, cursor.1);
                    if run_count == 1 {
                        if let Some(entries) = coord_map.get(&key) {
                            if entries.len() == 1 {
                                let (tag, _field_type, is_delete, start, end) = &entries[0];
                                let already_docsy = is_existing_docsytpl
                                    || is_docsy_placeholder_text(&collect_text_from_subtree(
                                        &children[i],
                                    ));
                                if already_docsy || (start.is_none() && end.is_none()) {
                                    if *is_delete {
                                        children[i] = XmlNode::Text(String::new());
                                    } else {
                                        refresh_existing_sdt(&mut children[i], tag);
                                        i += 1;
                                    }
                                    cursor.1 += 1;
                                    continue;
                                }
                            }
                        }
                    }

                    let sdt = std::mem::replace(&mut children[i], XmlNode::Text(String::new()));
                    let content = sdt_content_children(sdt);
                    children.splice(i..i + 1, content);
                    continue;
                } else if is_existing_docsytpl {
                    let existing_tag = if let XmlNode::Element { children: sub, .. } = &children[i] {
                        sdt_tag_val(sub)
                    } else {
                        None
                    };
                    let subtree_text = collect_text_from_subtree(&children[i]);
                    if existing_tag
                        .as_deref()
                        .is_some_and(|t| !active_tags.contains(t))
                        && is_docsy_placeholder_text(&subtree_text)
                    {
                        let run_count = text_run_count(&children[i]);
                        children[i] = XmlNode::Text(String::new());
                        cursor.1 += run_count;
                        i += 1;
                        continue;
                    }
                }
            }
            if matches!(
                &children[i],
                XmlNode::Element { name, .. }
                    if matches!(
                        name.as_str(),
                        "w:sdt"
                            | "w:sdtContent"
                            | "w:hyperlink"
                            | "w:smartTag"
                            | "w:fldSimple"
                            | "w:ins"
                            | "w:moveTo"
                    )
            ) {
                if let XmlNode::Element { children: sub, .. } = &mut children[i] {
                    wrap_paragraph_runs(
                        sub,
                        part,
                        p_idx,
                        cursor,
                        coord_map,
                        active_tags,
                        is_existing_docsytpl,
                        field_stack,
                    )?;
                }
            }
            i += 1;
            continue;
        }

        if let Some(fld_type) = fldchar_type(&children[i]) {
            update_field_stack(fld_type, field_stack);
            if !run_has_text(&children[i]) {
                i += 1;
                continue;
            }
        }

        if in_field_code(field_stack) {
            i += 1;
            continue;
        }

        let key = (part.to_string(), p_idx, cursor.1);
        let had_text = run_has_text(&children[i]);
        let mut inserted = 0u32;

        if let Some(field_entries) = coord_map.get(&key) {
            if !field_entries.is_empty() {
                let mut entries: Vec<&FieldTarget> = field_entries.iter().collect();
                entries.sort_by_key(|e| e.3.unwrap_or(0));

                if entries.len() == 1 {
                    let (tag, _field_type, is_delete, start, end) = entries[0].clone();
                    if is_delete {
                        if let (Some(s), Some(e)) = (start, end) {
                            delete_text_range(&mut children[i], s, e)?;
                        } else if run_has_non_text_payload(&children[i]) {
                            children[i] = make_run_with_text(&children[i], "");
                        } else {
                            children[i] = XmlNode::Text(String::new());
                        }
                    } else {
                        strip_yellow_highlight(&mut children[i]);
                        if let (Some(s), Some(e)) = (start, end) {
                            let (prefix_run, sdt_node, suffix_run) =
                                split_run_for_range(&mut children[i], &tag, s, e)?;
                            let mut replacements = Vec::new();
                            if let Some(p) = prefix_run {
                                replacements.push(p);
                            }
                            replacements.push(sdt_node);
                            if let Some(s) = suffix_run {
                                replacements.push(s);
                            }
                            let count = replacements.len();
                            children.splice(i..i + 1, replacements);
                            inserted = count as u32;
                        } else {
                            let original =
                                std::mem::replace(&mut children[i], XmlNode::Text(String::new()));
                            children[i] = wrap_as_sdt(original, &tag);
                        }
                    }
                } else {
                    let mut run_node =
                        std::mem::replace(&mut children[i], XmlNode::Text(String::new()));
                    let replacements = process_multi_field_run(&mut run_node, &entries)?;
                    let count = replacements.len();
                    children.splice(i..i + 1, replacements);
                    inserted = count as u32;
                }
            }
        }

        if inserted > 0 {
            i += inserted as usize;
        } else {
            i += 1;
        }
        if had_text {
            cursor.1 += 1;
        }
    }

    let sibling_names: Vec<String> = children
        .iter()
        .filter_map(|n| match n {
            XmlNode::Element { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    let sibling_refs: Vec<&str> = sibling_names.iter().map(String::as_str).collect();
    for child in children.iter_mut() {
        if let XmlNode::Element { name: cname, .. } = child {
            if should_skip_alternate_fallback("w:p", &sibling_refs, cname) {
                continue;
            }
        }
        find_nested_paragraphs(
            "w:p",
            child,
            part,
            cursor,
            coord_map,
            active_tags,
            is_existing_docsytpl,
            field_stack,
        )?;
    }

    Ok(())
}

fn collect_text_from_subtree(node: &XmlNode) -> String {
    match node {
        XmlNode::Text(t) => t.clone(),
        XmlNode::Element { children, .. } => {
            children.iter().map(collect_text_from_subtree).collect()
        }
    }
}

fn text_run_count(node: &XmlNode) -> usize {
    match node {
        XmlNode::Element { name, children, .. } if name == "w:r" => usize::from(run_has_text(node)),
        XmlNode::Element { children, .. } => children.iter().map(text_run_count).sum(),
        XmlNode::Text(_) => 0,
    }
}

/// Keep an already-authored Docsy content control in place when a library
/// template is edited and saved again. Only its stable tag and anonymous text
/// are refreshed; the original run properties and surrounding suffix remain.
fn refresh_existing_sdt(sdt: &mut XmlNode, tag: &str) {
    let placeholder = format!("{{{{{tag}}}}}");
    let mut wrote_placeholder = false;
    let mut updated_tag = false;
    refresh_existing_sdt_node(sdt, tag, &placeholder, &mut wrote_placeholder, &mut updated_tag);
    // Ensure `<w:sdtPr><w:tag w:val="..."/>` exists even on Word built-in SDTs that lacked `<w:tag>`.
    if !updated_tag {
        if let XmlNode::Element { children, .. } = sdt {
            let tag_elem = XmlNode::Element {
                name: "w:tag".to_string(),
                attrs: vec![("w:val".to_string(), tag.to_string())],
                children: Vec::new(),
            };
            if let Some(XmlNode::Element {
                children: pr_children,
                ..
            }) = children
                .iter_mut()
                .find(|c| matches!(c, XmlNode::Element { name, .. } if name == "w:sdtPr"))
            {
                pr_children.push(tag_elem);
            } else {
                children.insert(
                    0,
                    XmlNode::Element {
                        name: "w:sdtPr".to_string(),
                        attrs: Vec::new(),
                        children: vec![tag_elem],
                    },
                );
            }
        }
    }
}

fn refresh_existing_sdt_node(
    node: &mut XmlNode,
    tag: &str,
    placeholder: &str,
    wrote_placeholder: &mut bool,
    updated_tag: &mut bool,
) {
    let XmlNode::Element {
        name,
        attrs,
        children,
    } = node
    else {
        return;
    };

    if name == "w:tag" {
        if let Some((_, value)) = attrs.iter_mut().find(|(key, _)| key == "w:val") {
            *value = tag.to_string();
        } else {
            attrs.push(("w:val".to_string(), tag.to_string()));
        }
        *updated_tag = true;
    }

    if name == "w:rPr" {
        children.retain(|child| !is_yellow_rpr_mark(child));
    }

    if name == "w:t" {
        let value = if *wrote_placeholder {
            String::new()
        } else {
            *wrote_placeholder = true;
            placeholder.to_string()
        };
        children.clear();
        children.push(XmlNode::Text(value));
        return;
    }

    for child in children {
        refresh_existing_sdt_node(child, tag, placeholder, wrote_placeholder, updated_tag);
    }
}

#[allow(clippy::too_many_arguments)]
fn find_nested_paragraphs(
    parent_name: &str,
    node: &mut XmlNode,
    part: &str,
    cursor: &mut (usize, usize),
    coord_map: &HashMap<(String, usize, usize), Vec<FieldTarget>>,
    active_tags: &HashSet<String>,
    is_existing_docsytpl: bool,
    field_stack: &mut Vec<bool>,
) -> Result<()> {
    let XmlNode::Element {
        name,
        attrs,
        children,
    } = node
    else {
        return Ok(());
    };
    if is_separator_note_elem(name, attrs) || name == "w:del" {
        return Ok(());
    }
    if name == "w:p" {
        let p_idx = cursor.0;
        cursor.0 += 1;
        cursor.1 = 0;
        wrap_paragraph_runs(
            children,
            part,
            p_idx,
            cursor,
            coord_map,
            active_tags,
            is_existing_docsytpl,
            field_stack,
        )?;
    } else {
        let sibling_names: Vec<String> = children
            .iter()
            .filter_map(|n| match n {
                XmlNode::Element { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        let sibling_refs: Vec<&str> = sibling_names.iter().map(String::as_str).collect();
        for child in children.iter_mut() {
            if let XmlNode::Element { name: cname, .. } = child {
                if should_skip_alternate_fallback(name, &sibling_refs, cname) {
                    continue;
                }
            }
            let _ = parent_name;
            find_nested_paragraphs(
                name,
                child,
                part,
                cursor,
                coord_map,
                active_tags,
                is_existing_docsytpl,
                field_stack,
            )?;
        }
    }
    Ok(())
}

/// 取出 w:sdt 内 w:sdtContent 的子节点：只去外壳，内容 run 原样保留。
fn sdt_content_children(sdt: XmlNode) -> Vec<XmlNode> {
    if let XmlNode::Element { children, .. } = sdt {
        for child in children {
            if let XmlNode::Element { name, children, .. } = child {
                if name == "w:sdtContent" {
                    return children;
                }
            }
        }
    }
    Vec::new()
}

/// 判断 sdt 子树内是否有 run 命中目标坐标。run 计数方式与 scan/wrap 完全
/// 一致（w:sdt/w:sdtContent/w:hyperlink 透明；fldChar 与域代码区不计）。
fn sdt_hits_target(
    sdt: &XmlNode,
    part: &str,
    p_idx: usize,
    run_idx: usize,
    coord_map: &HashMap<(String, usize, usize), Vec<FieldTarget>>,
    field_stack: &[bool],
) -> bool {
    let mut idx = run_idx;
    let mut hit = false;
    let mut local_stack = field_stack.to_vec();
    if let XmlNode::Element { children, .. } = sdt {
        count_target_runs(
            children,
            part,
            p_idx,
            &mut idx,
            coord_map,
            &mut hit,
            &mut local_stack,
        );
    }
    hit
}

fn count_target_runs(
    children: &[XmlNode],
    part: &str,
    p_idx: usize,
    idx: &mut usize,
    coord_map: &HashMap<(String, usize, usize), Vec<FieldTarget>>,
    hit: &mut bool,
    field_stack: &mut Vec<bool>,
) {
    for child in children {
        let XmlNode::Element {
            name,
            children: sub,
            ..
        } = child
        else {
            continue;
        };
        if name != "w:r" {
            if matches!(
                name.as_str(),
                "w:sdt"
                    | "w:sdtContent"
                    | "w:hyperlink"
                    | "w:smartTag"
                    | "w:fldSimple"
                    | "w:ins"
                    | "w:moveTo"
            ) {
                count_target_runs(sub, part, p_idx, idx, coord_map, hit, field_stack);
            }
            continue;
        }
        if let Some(fld_type) = fldchar_type(child) {
            update_field_stack(fld_type, field_stack);
            if !run_has_text(child) {
                continue;
            }
        }
        if in_field_code(field_stack) {
            continue;
        }
        if run_has_text(child) {
            if coord_map.contains_key(&(part.to_string(), p_idx, *idx)) {
                *hit = true;
            }
            *idx += 1;
        }
    }
}

fn strip_yellow_highlight(node: &mut XmlNode) {
    if let XmlNode::Element { children, .. } = node {
        for child in children.iter_mut() {
            if let XmlNode::Element {
                name,
                children: rpr_children,
                ..
            } = child
            {
                if name == "w:rPr" {
                    rpr_children.retain(|c| !is_yellow_rpr_mark(c));
                    return;
                }
            }
        }
    }
}

fn strip_all_yellow_highlights(node: &mut XmlNode) {
    if let XmlNode::Element { children, .. } = node {
        for child in children {
            strip_yellow_highlight(child);
            strip_all_yellow_highlights(child);
        }
    }
}

fn wrap_as_sdt(run: XmlNode, tag: &str) -> XmlNode {
    let run = anonymize_run_text(run, &format!("{{{{{tag}}}}}"));
    XmlNode::Element {
        name: "w:sdt".to_string(),
        attrs: Vec::new(),
        children: vec![
            XmlNode::Element {
                name: "w:sdtPr".to_string(),
                attrs: Vec::new(),
                children: vec![XmlNode::Element {
                    name: "w:tag".to_string(),
                    attrs: vec![("w:val".to_string(), tag.to_string())],
                    children: Vec::new(),
                }],
            },
            XmlNode::Element {
                name: "w:sdtContent".to_string(),
                attrs: Vec::new(),
                children: vec![run],
            },
        ],
    }
}

fn anonymize_run_text(mut run: XmlNode, placeholder: &str) -> XmlNode {
    let mut wrote_placeholder = false;
    if let XmlNode::Element { children, .. } = &mut run {
        for child in children {
            if let XmlNode::Element {
                name,
                children: text_children,
                ..
            } = child
            {
                if name != "w:t" {
                    continue;
                }
                for text in text_children {
                    if let XmlNode::Text(value) = text {
                        if !wrote_placeholder {
                            *value = placeholder.to_string();
                            wrote_placeholder = true;
                        } else {
                            value.clear();
                        }
                    }
                }
            }
        }
    }
    run
}

/// Split a w:r element by character range.
/// Returns (prefix_run, sdt_wrapped_middle, suffix_run).
/// prefix_run: the modified run with prefix text, or None if no prefix
/// sdt_wrapped_middle: the middle portion wrapped in <w:sdt>
/// suffix_run: the modified run with suffix text, or None if no suffix
fn split_run_for_range(
    run: &mut XmlNode,
    tag: &str,
    start: usize,
    end: usize,
) -> Result<(Option<XmlNode>, XmlNode, Option<XmlNode>)> {
    let run_clone = run.clone();
    let chars: Vec<char> = collect_text_from_run(&run_clone).chars().collect();
    let start_idx = start.min(chars.len());
    let end_idx = end.min(chars.len()).max(start_idx);
    let prefix: String = chars[..start_idx].iter().collect();
    let middle: String = chars[start_idx..end_idx].iter().collect();
    let suffix_text: String = chars[end_idx..].iter().collect();

    if (!prefix.is_empty() || !suffix_text.is_empty()) && run_has_non_text_payload(&run_clone) {
        anyhow::bail!(
            "字段不能只覆盖同时包含换行、制表符或嵌入对象的部分文本；请在 Word 中把该字段拆成独立文本后重新标黄"
        );
    }

    let prefix_run = (!prefix.is_empty()).then(|| {
        let mut value = make_run_with_text(&run_clone, &prefix);
        strip_yellow_highlight(&mut value);
        value
    });
    let suffix_run = (!suffix_text.is_empty()).then(|| {
        let mut value = make_run_with_text(&run_clone, &suffix_text);
        strip_yellow_highlight(&mut value);
        value
    });
    let sdt = if middle.is_empty() {
        XmlNode::Text(String::new())
    } else {
        wrap_as_sdt(make_run_with_text(&run_clone, &middle), tag)
    };
    *run = XmlNode::Text(String::new());
    Ok((prefix_run, sdt, suffix_run))
}

/// Delete a character range within a w:r element's text
fn delete_text_range(run: &mut XmlNode, start: usize, end: usize) -> Result<()> {
    let original = run.clone();
    let chars: Vec<char> = collect_text_from_run(&original).chars().collect();
    let start_idx = start.min(chars.len());
    let end_idx = end.min(chars.len()).max(start_idx);
    if (start_idx > 0 || end_idx < chars.len()) && run_has_non_text_payload(&original) {
        anyhow::bail!(
            "删除范围不能只覆盖同时包含换行、制表符或嵌入对象的部分文本；请在 Word 中先拆分该文本"
        );
    }
    let text = format!(
        "{}{}",
        chars[..start_idx].iter().collect::<String>(),
        chars[end_idx..].iter().collect::<String>(),
    );
    *run = make_run_with_text(&original, &text);
    Ok(())
}

/// A partial split may clone this run several times. Only plain text runs are
/// safe to clone: copying a tab, break, drawing or field node would duplicate
/// document content and change the layout.
fn run_has_non_text_payload(run: &XmlNode) -> bool {
    matches!(run, XmlNode::Element { children, .. } if children.iter().any(|child| {
        !matches!(child, XmlNode::Element { name, .. } if name == "w:rPr" || name == "w:t")
    }))
}

/// Clone a w:r element preserving its structure, replacing text with content
fn make_run_with_text(run: &XmlNode, text: &str) -> XmlNode {
    if let XmlNode::Element {
        name,
        attrs,
        children,
    } = run
    {
        let mut new_children = Vec::new();
        let mut wrote_text = false;
        for child in children {
            match child {
                XmlNode::Element {
                    name,
                    attrs,
                    children,
                } if name == "w:t" => {
                    let value = if wrote_text {
                        String::new()
                    } else {
                        text.to_string()
                    };
                    wrote_text = true;
                    let mut next_attrs = attrs.clone();
                    ensure_xml_space_preserve(&mut next_attrs, &value);
                    new_children.push(XmlNode::Element {
                        name: name.clone(),
                        attrs: next_attrs,
                        children: vec![XmlNode::Text(value)],
                    });
                }
                XmlNode::Element {
                    name: cn,
                    attrs,
                    children,
                } if cn == "w:rPr" => {
                    new_children.push(XmlNode::Element {
                        name: cn.clone(),
                        attrs: attrs.clone(),
                        children: children.clone(),
                    });
                }
                other => {
                    new_children.push(other.clone());
                }
            }
        }
        XmlNode::Element {
            name: name.clone(),
            attrs: attrs.clone(),
            children: new_children,
        }
    } else {
        run.clone()
    }
}

fn run_has_text(node: &XmlNode) -> bool {
    if let XmlNode::Element { children, .. } = node {
        for c in children {
            if let XmlNode::Element {
                name,
                children: text_children,
                ..
            } = c
            {
                if name == "w:t" {
                    // Match scan.rs behavior: only count runs with non-empty text content.
                    // Empty <w:t></w:t> elements (generated by WPS/部分工具) must not
                    // advance the run index, otherwise scan and save coordinates diverge.
                    let has_content = text_children
                        .iter()
                        .any(|tc| matches!(tc, XmlNode::Text(s) if !s.is_empty()));
                    if has_content {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn process_multi_field_run(run: &mut XmlNode, entries: &[&FieldTarget]) -> Result<Vec<XmlNode>> {
    if entries.is_empty() {
        return Ok(vec![XmlNode::Text(String::new())]);
    }

    let original_text = collect_text_from_run(run);
    let chars: Vec<char> = original_text.chars().collect();
    let run_clone = run.clone();
    if run_has_non_text_payload(&run_clone) {
        anyhow::bail!(
            "同一文本 run 内不能同时保存多个字段，因为该 run 含有非文本内容；请在 Word 中拆分文本后重新标黄"
        );
    }

    // Build parts: for each entry, extract [start..end] and keep remaining text around it
    let mut result: Vec<XmlNode> = Vec::new();
    let mut cursor = 0usize;

    for entry in entries {
        let (tag, _ft, is_delete, start, end) = (*entry).clone();
        let s = start.unwrap_or(0).min(chars.len());
        let e = end.unwrap_or(chars.len()).min(chars.len()).max(s);

        // Text before this entry's range
        if cursor < s {
            let prefix_text: String = chars[cursor..s].iter().collect();
            if !prefix_text.is_empty() {
                let mut pr = make_run_with_text(&run_clone, &prefix_text);
                strip_yellow_highlight(&mut pr);
                result.push(pr);
            }
        }

        // The entry's range text
        let field_text: String = chars[s..e].iter().collect();
        if !field_text.is_empty() {
            if is_delete {
                // Skip — deleted text produces no output
            } else {
                result.push(wrap_as_sdt(
                    make_run_with_text(&run_clone, &field_text),
                    &tag,
                ));
            }
        }

        cursor = e;
    }

    // Remaining text after last entry
    if cursor < chars.len() {
        let remaining: String = chars[cursor..].iter().collect();
        if !remaining.is_empty() {
            let mut sr = make_run_with_text(&run_clone, &remaining);
            strip_yellow_highlight(&mut sr);
            result.push(sr);
        }
    }

    if result.is_empty() {
        result.push(XmlNode::Text(String::new()));
    }
    Ok(result)
}

fn collect_text_from_run(run: &XmlNode) -> String {
    if let XmlNode::Element { children, .. } = run {
        return children
            .iter()
            .filter_map(|child| match child {
                XmlNode::Element { name, children, .. } if name == "w:t" => Some(
                    children
                        .iter()
                        .filter_map(|text| match text {
                            XmlNode::Text(value) => Some(value.as_str()),
                            _ => None,
                        })
                        .collect::<String>(),
                ),
                _ => None,
            })
            .collect();
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mark_coords_valid() {
        let result = parse_mark_coords("word/document.xml-p0-r3").unwrap();
        assert_eq!(result.0, "word/document.xml");
        assert_eq!(result.1, 0);
        assert_eq!(result.2, 3);
    }

    #[test]
    fn parse_mark_coords_invalid() {
        assert!(parse_mark_coords("plain-string").is_none());
        assert!(parse_mark_coords("word/document.xml-pX-r3").is_none());
    }

    #[test]
    fn detect_existing_sdt_rejects_only_yellow_marked() {
        // sdt without yellow marks is an ordinary content control — allowed
        let plain = r#"<w:document><w:body><w:p>
            <w:sdt><w:sdtPr/><w:sdtContent><w:r><w:t>old</w:t></w:r></w:sdtContent></w:sdt>
        </w:p></w:body></w:document>"#;
        let tree = XmlTree::parse(plain.as_bytes()).unwrap();
        assert!(detect_existing_sdt(&tree.root, "word/document.xml").is_ok());

        // sdt inside a yellow-marked area must be rejected
        let marked = r#"<w:document><w:body><w:p>
            <w:sdt><w:sdtPr/><w:sdtContent><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>old</w:t></w:r></w:sdtContent></w:sdt>
        </w:p></w:body></w:document>"#;
        let tree = XmlTree::parse(marked.as_bytes()).unwrap();
        assert!(detect_existing_sdt(&tree.root, "word/document.xml").is_err());
    }

    #[test]
    fn detect_no_sdt_passes() {
        let xml = r#"<w:document><w:body><w:p>
            <w:r><w:t>plain</w:t></w:r>
        </w:p></w:body></w:document>"#;
        let tree = XmlTree::parse(xml.as_bytes()).unwrap();
        assert!(detect_existing_sdt(&tree.root, "word/document.xml").is_ok());
    }

    #[test]
    fn whole_run_delete_keeps_runs_with_non_text_payload() {
        // 整 run 删除遇到含 w:drawing 的 run 时保留原样，不抹掉嵌入对象
        let mut tree = XmlTree::parse(
            r#"<w:p><w:r><w:t>删除我</w:t><w:drawing/></w:r><w:r><w:t>纯文本</w:t></w:r></w:p>"#
                .as_bytes(),
        )
        .unwrap();
        let mut targets = HashMap::new();
        targets.insert(
            ("word/document.xml".to_string(), 0, 0),
            vec![(
                "__delete_d1".to_string(),
                "delete_text".to_string(),
                true,
                None,
                None,
            )],
        );
        targets.insert(
            ("word/document.xml".to_string(), 0, 1),
            vec![(
                "__delete_d2".to_string(),
                "delete_text".to_string(),
                true,
                None,
                None,
            )],
        );

        let active_tags = HashSet::new();
        let mut field_stack = Vec::new();
        wrap_runs_by_coordinates(
            "",
            &mut tree.root,
            "word/document.xml",
            &targets,
            &active_tags,
            false,
            &mut (0, 0),
            &mut field_stack,
        )
        .unwrap();
        let xml = tree.to_xml().unwrap();
        assert!(
            xml.contains("<w:drawing") && !xml.contains("删除我"),
            "含非文本负载的 run 保留非文本对象并清空待删文本: {xml}"
        );
        assert!(!xml.contains("纯文本"), "纯文本 run 正常删除: {xml}");
    }

    #[test]
    fn resave_unwraps_previous_sdt_instead_of_nesting() {
        // 模拟“编辑库模板再保存”：第一次保存产物的 document.xml 已含 w:sdt，
        // 第二次保存必须先去掉旧壳再包新壳，不能嵌套。
        let xml = r#"<w:document><w:body><w:p>
            <w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>张三</w:t></w:r>
        </w:p></w:body></w:document>"#;
        let fields = vec![TemplateField {
            id: "name".to_string(),
            name: "姓名".to_string(),
            label: "姓名".to_string(),
            field_type: "text".to_string(),
            marks: vec!["word/document.xml-p0-r0".to_string()],
            ..Default::default()
        }];
        let parts = vec![("word/document.xml".to_string(), xml.as_bytes().to_vec())];

        let scan_parts: Vec<(&str, &[u8])> = parts
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_slice()))
            .collect();
        let index =
            crate::docx_template::scan::scan_package_index_to_document_index(&scan_parts).unwrap();
        let first = build_template_docx(&parts, &fields, &index).unwrap();
        let first_xml = String::from_utf8(first[0].1.clone()).unwrap();
        assert!(first_xml.contains("<w:sdt>"), "first save wraps sdt");

        // 第二次保存：源已是含 sdt 的上次产物（库模板编辑路径）
        let scan_parts2: Vec<(&str, &[u8])> = first
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_slice()))
            .collect();
        let index2 =
            crate::docx_template::scan::scan_package_index_to_document_index(&scan_parts2).unwrap();
        let second = build_template_docx(&first, &fields, &index2).unwrap();
        let second_xml = String::from_utf8(second[0].1.clone()).unwrap();
        assert_eq!(
            second_xml.matches("<w:sdt>").count(),
            1,
            "再保存不能产生嵌套 sdt: {second_xml}"
        );

        // 渲染后字段必须有值（嵌套 sdt 时渲染端只认 w:r，字段会渲染为空）
        let manifest = crate::docx_template::TemplateManifest {
            format_version: 2,
            template: crate::docx_template::TemplateMeta {
                id: "t0".to_string(),
                name: "test".to_string(),
                created: String::new(),
                updated: String::new(),
            },
            fields,
            filename_template: None,
        };
        let mut values = HashMap::new();
        values.insert(
            "name".to_string(),
            serde_json::Value::String("李四".to_string()),
        );
        let rendered = crate::docx_template::render::render_docx(
            &second,
            &manifest,
            &values,
            &HashMap::new(),
            "、",
        )
        .unwrap();
        let rendered_xml = String::from_utf8(rendered[0].1.clone()).unwrap();
        assert!(
            rendered_xml.contains("李四"),
            "再保存产物渲染后字段为空: {rendered_xml}"
        );
    }

    #[test]
    fn resave_preserves_ranged_sdt_without_splitting_anonymous_placeholder() {
        let xml = r#"<w:document><w:body><w:p>
            <w:r><w:rPr><w:highlight w:val="yellow"/><w:u w:val="single"/></w:rPr><w:t>吕晗律师</w:t></w:r>
        </w:p></w:body></w:document>"#;
        let fields = vec![TemplateField {
            id: "lawyer".to_string(),
            name: "受托人".to_string(),
            label: "受托人".to_string(),
            field_type: "text".to_string(),
            mark_refs: vec![crate::docx_template::TemplateMarkRef {
                mark_id: "word/document.xml-p0-r0".to_string(),
                start: Some(0),
                end: Some(2),
                tag: "lawyer.ref.1".to_string(),
                optional_rule: None,
            }],
            ..Default::default()
        }];
        let parts = vec![("word/document.xml".to_string(), xml.as_bytes().to_vec())];

        let first_index = crate::docx_template::scan::scan_package_index_to_document_index(&[(
            parts[0].0.as_str(),
            parts[0].1.as_slice(),
        )])
        .unwrap();
        let first = build_template_docx(&parts, &fields, &first_index).unwrap();
        let first_xml = String::from_utf8(first[0].1.clone()).unwrap();
        assert!(first_xml.contains("{{lawyer.ref.1}}"));
        assert!(first_xml.contains("律师"));

        let second_index = crate::docx_template::scan::scan_package_index_to_document_index(&[(
            first[0].0.as_str(),
            first[0].1.as_slice(),
        )])
        .unwrap();
        let second = build_template_docx(&first, &fields, &second_index).unwrap();
        let second_xml = String::from_utf8(second[0].1.clone()).unwrap();

        assert_eq!(second_xml.matches("{{lawyer.ref.1}}").count(), 1);
        assert!(!second_xml.contains(">lawyer.ref.1}}</w:t>"));
        assert!(
            second_xml.contains("律师"),
            "静态后缀必须保留: {second_xml}"
        );

        let damaged_xml = first_xml.replacen(
            "</w:sdt>",
            "</w:sdt><w:r><w:t>lawyer.ref.1}}</w:t></w:r>",
            1,
        );
        let damaged = vec![("word/document.xml".to_string(), damaged_xml.into_bytes())];
        let damaged_index = crate::docx_template::scan::scan_package_index_to_document_index(&[(
            damaged[0].0.as_str(),
            damaged[0].1.as_slice(),
        )])
        .unwrap();
        let repaired = build_template_docx(&damaged, &fields, &damaged_index).unwrap();
        let repaired_xml = String::from_utf8(repaired[0].1.clone()).unwrap();
        assert_eq!(repaired_xml.matches("{{lawyer.ref.1}}").count(), 1);
        assert!(!repaired_xml.contains(">lawyer.ref.1}}</w:t>"));
    }

    #[test]
    fn multi_range_run_does_not_shift_later_source_run_coordinates() {
        let mut tree = XmlTree::parse(
            r#"<w:p><w:r><w:t>甲乙丙丁</w:t></w:r><w:r><w:t>后续字段</w:t></w:r></w:p>"#.as_bytes(),
        )
        .unwrap();
        let mut targets = HashMap::new();
        targets.insert(
            ("word/document.xml".to_string(), 0, 0),
            vec![
                (
                    "first".to_string(),
                    "text".to_string(),
                    false,
                    Some(0),
                    Some(1),
                ),
                (
                    "second".to_string(),
                    "text".to_string(),
                    false,
                    Some(2),
                    Some(3),
                ),
            ],
        );
        targets.insert(
            ("word/document.xml".to_string(), 0, 1),
            vec![("later".to_string(), "text".to_string(), false, None, None)],
        );

        let active_tags = HashSet::new();
        let mut field_stack = Vec::new();
        wrap_runs_by_coordinates(
            "",
            &mut tree.root,
            "word/document.xml",
            &targets,
            &active_tags,
            false,
            &mut (0, 0),
            &mut field_stack,
        )
        .unwrap();

        let xml = tree.to_xml().unwrap();
        assert!(xml.contains("w:val=\"first\""));
        assert!(xml.contains("w:val=\"second\""));
        assert!(xml.contains("w:val=\"later\""));
        assert!(xml.contains("{{later}}"));
        assert!(!xml.contains(">后续字段<"));
    }

    #[test]
    fn textbox_nested_paragraphs_and_mc_fallback_keep_coordinates_aligned() {
        let xml = r#"<w:document><w:body>
            <w:p>
                <w:r><w:t>外层前置</w:t></w:r>
                <mc:AlternateContent>
                    <mc:Choice Requires="wps">
                        <w:r><w:drawing><wps:txbx><w:txbxContent><w:p>
                            <w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>框内字段</w:t></w:r>
                        </w:p></w:txbxContent></wps:txbx></w:drawing></w:r>
                    </mc:Choice>
                    <mc:Fallback>
                        <w:r><w:pict><v:textbox><w:txbxContent><w:p>
                            <w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>框内字段</w:t></w:r>
                        </w:p></w:txbxContent></v:textbox></w:pict></w:r>
                    </mc:Fallback>
                </mc:AlternateContent>
                <w:r><w:rPr><w:shd w:val="clear" w:fill="FFFF00"/></w:rPr><w:t>外层字段</w:t></w:r>
            </w:p>
        </w:body></w:document>"#;

        let parts = vec![("word/document.xml".to_string(), xml.as_bytes().to_vec())];
        let pkg: HashMap<String, Vec<u8>> = parts.iter().cloned().collect();
        let (_, marks, _) = crate::docx_template::engine::scan_package_to_runs_and_marks(&pkg).unwrap();
        let scan_parts: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
        assert_eq!(marks.len(), 2, "mc:Fallback must not duplicate textbox mark; yellow w:shd must be detected: {marks:?}");
        // p0 (outer paragraph) precedes p1 (nested textbox paragraph) in DocumentIndex order
        assert_eq!(marks[0].text, "外层字段");
        assert_eq!(marks[1].text, "框内字段");

        let fields = vec![
            TemplateField {
                id: "outer".into(),
                name: "外层".into(),
                label: "外层".into(),
                field_type: "text".into(),
                marks: vec![marks[0].id.clone()],
                ..Default::default()
            },
            TemplateField {
                id: "inner".into(),
                name: "框内".into(),
                label: "框内".into(),
                field_type: "text".into(),
                marks: vec![marks[1].id.clone()],
                ..Default::default()
            },
        ];
        let index = crate::docx_template::scan::scan_package_index_to_document_index(&scan_parts).unwrap();
        let saved = build_template_docx_with_mode(&parts, &fields, &index, false).unwrap();
        let saved_xml = String::from_utf8(saved[0].1.clone()).unwrap();
        assert!(saved_xml.contains("{{inner}}"), "textbox mark wrapped accurately: {saved_xml}");
        assert!(saved_xml.contains("{{outer}}"), "outer yellow w:shd mark wrapped accurately: {saved_xml}");
        assert!(!saved_xml.contains("FFFF00"), "yellow w:shd highlight must be stripped on save: {saved_xml}");
    }

    #[test]
    fn resave_docsytpl_clears_orphaned_sdt_and_strips_tracked_deletions() {
        let xml = r#"<w:document><w:body><w:p>
            <w:del w:id="1"><w:r><w:delText>已删旧字</w:delText></w:r></w:del>
            <w:sdt><w:sdtPr><w:tag w:val="keep"/></w:sdtPr><w:sdtContent><w:r><w:t>{{keep}}</w:t></w:r></w:sdtContent></w:sdt>
            <w:sdt><w:sdtPr><w:tag w:val="removed"/></w:sdtPr><w:sdtContent><w:r><w:t>{{removed}}</w:t></w:r></w:sdtContent></w:sdt>
        </w:p></w:body></w:document>"#;
        let parts = vec![("word/document.xml".to_string(), xml.as_bytes().to_vec())];
        let scan_parts: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
        let index = crate::docx_template::scan::scan_package_index_to_document_index(&scan_parts).unwrap();
        let fields = vec![TemplateField {
            id: "keep".into(),
            name: "保留".into(),
            label: "保留".into(),
            field_type: "text".into(),
            marks: vec!["word/document.xml-p0-r0".into()],
            ..Default::default()
        }];
        let saved = build_template_docx_with_mode(&parts, &fields, &index, true).unwrap();
        let saved_xml = String::from_utf8(saved[0].1.clone()).unwrap();
        assert!(!saved_xml.contains("已删旧字"), "w:del must be stripped: {saved_xml}");
        assert!(saved_xml.contains("{{keep}}"), "active field preserved: {saved_xml}");
        assert!(!saved_xml.contains("{{removed}}"), "orphaned SDT placeholder must be cleared: {saved_xml}");
    }
}
