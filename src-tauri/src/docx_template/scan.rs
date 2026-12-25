use crate::docx_template::index::{DocumentIndex, TextIndex, TextNodeRef};
use crate::docx_template::normalize::{
    fldchar_type, in_field_code, is_rpr_toggle_enabled, is_yellow_rpr_mark,
    should_skip_alternate_fallback, update_field_stack,
};
use crate::docx_template::ooxml::{XmlNode, XmlTree};
use anyhow::Result;

const CHECKBOX_CHARS: &[char] = &['□', '☐', '☑', '☒', '✓', '√', '✔', '✗', '○', '●'];

/// Scan a document XML tree and build a TextIndex
pub fn scan_document_index(part_name: &str, tree: &XmlTree) -> Result<TextIndex> {
    let mut index = TextIndex::new(part_name);

    if let XmlNode::Element { name, children, .. } = &tree.root {
        let mut field_stack: Vec<bool> = Vec::new();
        // Handle both document fragments (root = w:p) and full documents (root = w:document > w:body)
        if name == "w:p" {
            index.add_paragraph();
            let mut run_idx = 0;
            scan_paragraph_runs(children, &mut index, 0, &mut run_idx, &mut field_stack);
        } else {
            scan_element_children_recursive(name, children, &mut index, &mut field_stack);
        }
    }

    Ok(index)
}

/// Scan all XML parts as raw bytes and build a unified DocumentIndex
pub fn scan_package_index_to_document_index(parts: &[(&str, &[u8])]) -> Result<DocumentIndex> {
    let mut doc = DocumentIndex::new();
    for (part_name, data) in parts {
        let tree = XmlTree::parse(data)?;
        doc.add_part(
            part_name.to_string(),
            scan_document_index(part_name, &tree)?,
        );
    }
    Ok(doc)
}

fn is_separator_note(name: &str, attrs: &[(String, String)]) -> bool {
    if name != "w:footnote" && name != "w:endnote" {
        return false;
    }
    attrs.iter().any(|(k, v)| {
        k == "w:type" && (v == "separator" || v == "continuationSeparator")
    })
}

fn scan_element_children_recursive(
    parent_name: &str,
    children: &[XmlNode],
    index: &mut TextIndex,
    field_stack: &mut Vec<bool>,
) {
    let sibling_names: Vec<&str> = children
        .iter()
        .filter_map(|n| match n {
            XmlNode::Element { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();

    for node in children {
        if let XmlNode::Element {
            name,
            attrs,
            children: sub_children,
        } = node
        {
            if should_skip_alternate_fallback(parent_name, &sibling_names, name)
                || is_separator_note(name, attrs)
                || name == "w:del"
            {
                continue;
            }
            if name == "w:p" {
                index.add_paragraph();
                let p_idx = index.paragraph_count - 1;
                let mut run_idx = 0;
                scan_paragraph_runs(sub_children, index, p_idx, &mut run_idx, field_stack);
            }
            // Always recurse into all children — w:p inside txbxContent are descendants
            scan_element_children_recursive(name, sub_children, index, field_stack);
        }
    }
}

fn scan_paragraph_runs(
    children: &[XmlNode],
    index: &mut TextIndex,
    paragraph_idx: usize,
    run_idx: &mut usize,
    field_stack: &mut Vec<bool>,
) {
    for child in children {
        if let XmlNode::Element {
            name,
            attrs: _,
            children,
        } = child
        {
            if name != "w:r" {
                // Recursively scan inline containers so coordinate counting stays
                // identical to save. Skip tracked deletions (`w:del`).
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
                    scan_paragraph_runs(children, index, paragraph_idx, run_idx, field_stack);
                }
                continue;
            }

            // Detect Word field boundaries (MDG-012) using a proper nesting stack
            if let Some(fld_type) = fldchar_type(child) {
                update_field_stack(fld_type, field_stack);
                // Only skip if this run carries no visible w:t text
                if collect_direct_run_text(children).is_empty() {
                    continue;
                }
            }

            // Skip runs inside field code region (instrText etc.)
            if in_field_code(field_stack) {
                continue;
            }

            let mut bold = false;
            let mut italic = false;
            let mut underline = false;
            let mut highlighted = false;

            // Check w:rPr for formatting
            for rpr_child in children.iter() {
                if let XmlNode::Element { name, .. } = rpr_child {
                    if name == "w:rPr" {
                        bold = is_rpr_toggle_enabled(rpr_child, "w:b");
                        italic = is_rpr_toggle_enabled(rpr_child, "w:i");
                        underline = is_rpr_toggle_enabled(rpr_child, "w:u");
                        highlighted = has_yellow_highlight(rpr_child);
                    }
                }
            }

            // A run is the stable coordinate shared by scan and save.
            let text = collect_direct_run_text(children);
            if !text.is_empty() {
                let checkbox_like = is_checkbox_text(&text);
                let option_label = if checkbox_like {
                    text.clone()
                } else {
                    String::new()
                };
                index.add_text_node(TextNodeRef {
                    paragraph_index: paragraph_idx,
                    run_index: *run_idx,
                    text_index: 0,
                    text,
                    highlighted,
                    bold,
                    italic,
                    underline,
                    checkbox_like,
                    option_label,
                });
                *run_idx += 1;
            }
        }
    }
}

fn has_yellow_highlight(node: &XmlNode) -> bool {
    if is_yellow_rpr_mark(node) {
        return true;
    }
    if let XmlNode::Element { children, .. } = node {
        for child in children {
            if has_yellow_highlight(child) {
                return true;
            }
        }
    }
    false
}

fn collect_text(children: &[XmlNode]) -> String {
    let mut buf = String::new();
    for child in children {
        match child {
            XmlNode::Text(text) => buf.push_str(text),
            XmlNode::Element { .. } => {
                buf.push_str(&collect_text(match child {
                    XmlNode::Element { children, .. } => children,
                    _ => continue,
                }));
            }
        }
    }
    buf
}

fn collect_direct_run_text(children: &[XmlNode]) -> String {
    children
        .iter()
        .filter_map(|child| match child {
            XmlNode::Element { name, children, .. } if name == "w:t" => {
                Some(collect_text(children))
            }
            _ => None,
        })
        .collect()
}

fn is_checkbox_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut chars = trimmed.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return CHECKBOX_CHARS.contains(&ch);
    }
    is_bracketed_checkbox(trimmed)
}

fn is_bracketed_checkbox(trimmed: &str) -> bool {
    let inner = if let Some(rest) = trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        rest
    } else if let Some(rest) = trimmed
        .strip_prefix('（')
        .and_then(|s| s.strip_suffix('）'))
    {
        rest
    } else {
        return false;
    };
    let inner_trimmed = inner.trim();
    if inner_trimmed.is_empty() {
        // Require at least one space inside empty parentheses like "( )" or "（ ）",
        // matching conventional blank checkbox boxes rather than empty "()".
        return !inner.is_empty();
    }
    let mut chars = inner_trimmed.chars();
    matches!((chars.next(), chars.next()), (Some(ch), None) if CHECKBOX_CHARS.contains(&ch))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docx_template::ooxml::XmlTree;

    fn parse_xml(xml_str: &str) -> XmlTree {
        XmlTree::parse(xml_str.as_bytes()).unwrap()
    }

    #[test]
    fn scan_single_paragraph_with_highlight() {
        let tree = parse_xml(
            r#"<w:document><w:body><w:p>
            <w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr>
            <w:t>原告</w:t></w:r>
        </w:p></w:body></w:document>"#,
        );

        let index = scan_document_index("word/document.xml", &tree).unwrap();

        assert_eq!(index.total_text_nodes(), 1);
        assert_eq!(index.paragraph_count, 1);
        assert!(index.nodes[0].highlighted);
        assert_eq!(index.nodes[0].text, "原告");
        assert_eq!(index.nodes[0].paragraph_index, 0);
        assert_eq!(index.nodes[0].run_index, 0);
    }

    #[test]
    fn scan_multiple_paragraphs() {
        let tree = parse_xml(
            r#"<w:document><w:body>
            <w:p><w:r><w:t>A</w:t></w:r></w:p>
            <w:p><w:r><w:t>B</w:t></w:r></w:p>
        </w:body></w:document>"#,
        );
        let index = scan_document_index("word/document.xml", &tree).unwrap();

        assert_eq!(index.total_text_nodes(), 2);
        assert_eq!(index.paragraph_count, 2);
        assert_eq!(index.nodes[0].paragraph_index, 0);
        assert_eq!(index.nodes[1].paragraph_index, 1);
    }

    #[test]
    fn scan_hyperlink_nested_yellow_run() {
        // Highlighted text inside w:hyperlink must be discovered too.
        let tree = parse_xml(
            r#"<w:document><w:body><w:p>
            <w:hyperlink r:id="rId1"><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>链接标黄</w:t></w:r></w:hyperlink>
        </w:p></w:body></w:document>"#,
        );
        let index = scan_document_index("word/document.xml", &tree).unwrap();
        assert_eq!(index.total_text_nodes(), 1);
        assert!(
            index.nodes[0].highlighted,
            "hyperlink run should be highlighted"
        );
    }

    #[test]
    fn scan_split_text_run() {
        let tree = parse_xml(
            r#"<w:document><w:body><w:p>
            <w:r><w:rPr><w:b/></w:rPr><w:t>202</w:t></w:r>
            <w:r><w:t>6</w:t></w:r>
            <w:r><w:t>年</w:t></w:r>
        </w:p></w:body></w:document>"#,
        );
        let index = scan_document_index("word/document.xml", &tree).unwrap();

        assert_eq!(index.total_text_nodes(), 3);
        assert!(index.nodes[0].bold);
        assert!(!index.nodes[1].bold);
        assert_eq!(index.nodes[0].run_index, 0);
        assert_eq!(index.nodes[1].run_index, 1);
    }

    #[test]
    fn scan_checkbox_text() {
        let tree = parse_xml(
            r#"<w:document><w:body>
            <w:p><w:r><w:t>□</w:t></w:r></w:p>
            <w:p><w:r><w:t>(√)</w:t></w:r></w:p>
            <w:p><w:r><w:t>（ ）</w:t></w:r></w:p>
            <w:p><w:r><w:t>☑同意</w:t></w:r></w:p>
            <w:p><w:r><w:t>□传真，传真号码为：</w:t></w:r></w:p>
            <w:p><w:r><w:t>（2026）京73行初6506号</w:t></w:r></w:p>
            </w:body></w:document>"#,
        );
        let index = scan_document_index("word/document.xml", &tree).unwrap();

        assert!(index.nodes[0].checkbox_like);
        assert_eq!(index.nodes[0].option_label, "□");
        assert!(index.nodes[1].checkbox_like);
        assert!(index.nodes[2].checkbox_like);
        assert!(
            !index.nodes[3].checkbox_like,
            "checkbox + label text in one run must not be treated as a standalone checkbox symbol"
        );
        assert!(
            !index.nodes[4].checkbox_like,
            "sentence containing checkbox must not be treated as a standalone checkbox symbol"
        );
        assert!(!index.nodes[5].checkbox_like);
    }

    #[test]
    fn scan_text_box_content() {
        let tree = parse_xml(
            r#"<w:document><w:body><w:p>
            <w:r><w:t>before</w:t></w:r>
            <w:r><w:drawing><w:txbxContent>
                <w:p><w:r><w:t>inside</w:t></w:r></w:p>
            </w:txbxContent></w:drawing></w:r>
            <w:r><w:t>after</w:t></w:r>
        </w:p></w:body></w:document>"#,
        );
        let index = scan_document_index("word/document.xml", &tree).unwrap();

        let texts: Vec<&str> = index.nodes.iter().map(|n| n.text.as_str()).collect();
        eprintln!(
            "scan_text_box: paragraphs={} nodes={} texts={:?}",
            index.paragraph_count,
            index.total_text_nodes(),
            texts
        );
        assert!(texts.contains(&"before"));
        assert!(texts.contains(&"inside"));
        assert!(texts.contains(&"after"));
    }

    #[test]
    fn scan_preserves_non_yellow_highlight() {
        let tree = parse_xml(
            r#"<w:document><w:body><w:p>
            <w:r><w:rPr><w:highlight w:val="green"/></w:rPr>
            <w:t>review</w:t></w:r>
        </w:p></w:body></w:document>"#,
        );
        let index = scan_document_index("word/document.xml", &tree).unwrap();

        assert!(
            !index.nodes[0].highlighted,
            "non-yellow highlight should not be marked"
        );
    }
}
