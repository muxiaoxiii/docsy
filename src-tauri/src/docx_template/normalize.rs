//! Shared OOXML helpers and single-source-of-truth value/date/reference/filename
//! normalization used consistently by scan, save, render, batch, preview, and CLI.

use std::collections::HashMap;

use serde_json::Value;

use super::ooxml::XmlNode;
use super::{field_is_multiple, TemplateField, TemplateManifest};

// ── Shared OOXML helpers ────────────────────────────────────────────────────

const YELLOW_SHADING_HEX: &[&str] = &["FFFF00", "FFF200", "FFFF66"];

/// Detect a yellow authoring highlight or yellow character shading (`w:shd`)
/// inside a `w:rPr` element.
pub(super) fn is_yellow_rpr_mark(node: &XmlNode) -> bool {
    let XmlNode::Element { name, attrs, .. } = node else {
        return false;
    };
    if name == "w:highlight" {
        return attrs.iter().any(|(k, v)| {
            k == "w:val" && v.trim_matches(['"', '\'']).eq_ignore_ascii_case("yellow")
        });
    }
    if name == "w:shd" {
        let is_nil = attrs
            .iter()
            .any(|(k, v)| k == "w:val" && v.eq_ignore_ascii_case("nil"));
        if is_nil {
            return false;
        }
        return attrs.iter().any(|(k, v)| {
            k == "w:fill"
                && YELLOW_SHADING_HEX
                    .iter()
                    .any(|hex| v.trim_start_matches('#').eq_ignore_ascii_case(hex))
        });
    }
    false
}

/// Check if a `w:r` contains a `w:fldChar` and return its type (`"begin"` / `"separate"` / `"end"`).
pub(super) fn fldchar_type(node: &XmlNode) -> Option<&'static str> {
    let XmlNode::Element { children, .. } = node else {
        return None;
    };
    for child in children {
        if let XmlNode::Element { name, attrs, .. } = child {
            if name == "w:fldChar" {
                for (k, v) in attrs {
                    if k == "w:fldCharType" {
                        return match v.as_str() {
                            "begin" => Some("begin"),
                            "separate" => Some("separate"),
                            "end" => Some("end"),
                            _ => None,
                        };
                    }
                }
            }
        }
    }
    None
}

/// Update nested Word field state stack (`true` = inside field code before `separate`,
/// `false` = past `separate` in field result).
pub(super) fn update_field_stack(fld_type: &str, stack: &mut Vec<bool>) {
    match fld_type {
        "begin" => stack.push(true),
        "separate" => {
            if let Some(top) = stack.last_mut() {
                *top = false;
            }
        }
        "end" => {
            stack.pop();
        }
        _ => {}
    }
}

/// Returns `true` when any enclosing Word field is still in its code section.
pub(super) fn in_field_code(stack: &[bool]) -> bool {
    stack.iter().any(|&in_code| in_code)
}

/// Check if a formatting toggle element (`w:b`, `w:i`, `w:u`) inside `w:rPr` is actually ON,
/// respecting ECMA-376 `w:val="0" | "false" | "none"`.
pub(super) fn is_rpr_toggle_enabled(rpr: &XmlNode, elem_name: &str) -> bool {
    let XmlNode::Element { children, .. } = rpr else {
        return false;
    };
    for child in children {
        if let XmlNode::Element { name, attrs, .. } = child {
            if name == elem_name {
                let val = attrs
                    .iter()
                    .find(|(k, _)| k == "w:val")
                    .map(|(_, v)| v.as_str());
                return match val {
                    None => true,
                    Some(v) => {
                        !v.eq_ignore_ascii_case("0")
                            && !v.eq_ignore_ascii_case("false")
                            && !v.eq_ignore_ascii_case("none")
                    }
                };
            }
        }
    }
    false
}

/// Strip tracked deletions (`w:del`) recursively so confidential deleted client text
/// never leaks into saved `.docsytpl` templates or rendered outputs.
pub(super) fn strip_tracked_deletions(node: &mut XmlNode) {
    if let XmlNode::Element { children, .. } = node {
        children.retain(|child| !matches!(child, XmlNode::Element { name, .. } if name == "w:del"));
        for child in children.iter_mut() {
            strip_tracked_deletions(child);
        }
    }
}

/// Remove `mc:Fallback` inside `mc:AlternateContent` when `mc:Choice` is present so
/// modern Word textboxes are not scanned/wrapped twice as duplicate fields.
pub(super) fn should_skip_alternate_fallback(parent_name: &str, sibling_names: &[&str], child_name: &str) -> bool {
    parent_name == "mc:AlternateContent"
        && child_name == "mc:Fallback"
        && sibling_names.contains(&"mc:Choice")
}

// ── Shared Date Parsing & Formatting ────────────────────────────────────────

/// Parse a date string into `(year, month, day)`.
/// - `"留空"` -> `Some((0, 0, 0))`
/// - Accepts `YYYY-M-D`, `YYYY/M/D`, `YYYY.M.D`, `YYYY年M月D日`, `YYYYMMDD`
/// - Rejects calendar-invalid dates (e.g., `2026-02-31`, `2025-02-29`).
pub(super) fn parse_date_parts(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "留空" {
        return Some((0, 0, 0));
    }

    let (y, m, d) = if trimmed.len() == 8 && trimmed.chars().all(|c| c.is_ascii_digit()) {
        let y: u32 = trimmed[0..4].parse().ok()?;
        let m: u32 = trimmed[4..6].parse().ok()?;
        let d: u32 = trimmed[6..8].parse().ok()?;
        (y, m, d)
    } else {
        let cleaned = trimmed
            .replace(['年', '月', '/', '.', '－', '—'], "-")
            .replace('日', "");
        let parts: Vec<&str> = cleaned
            .split('-')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() != 3 {
            return None;
        }
        let y: u32 = parts[0].parse().ok()?;
        let m: u32 = parts[1].parse().ok()?;
        let d: u32 = parts[2].parse().ok()?;
        (y, m, d)
    };

    if !(1..=9999).contains(&y) {
        return None;
    }
    chrono::NaiveDate::from_ymd_opt(y as i32, m, d)?;
    Some((y, m, d))
}

pub(super) fn is_valid_date_text(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed == "留空" {
        return true;
    }
    parse_date_parts(trimmed).is_some()
}

fn cn_digit(d: u32) -> &'static str {
    match d {
        0 => "零",
        1 => "一",
        2 => "二",
        3 => "三",
        4 => "四",
        5 => "五",
        6 => "六",
        7 => "七",
        8 => "八",
        9 => "九",
        _ => "",
    }
}

fn cn_year(y: u32) -> String {
    format!("{:04}", y)
        .chars()
        .filter_map(|c| c.to_digit(10))
        .map(cn_digit)
        .collect()
}

/// Proper Chinese calendar numeral for month (1..=12) and day (1..=31):
/// 10 -> "十", 12 -> "十二", 20 -> "二十", 25 -> "二十五", 31 -> "三十一".
pub(super) fn cn_month_or_day(n: u32) -> String {
    match n {
        0 => String::new(),
        1..=9 => cn_digit(n).to_string(),
        10 => "十".to_string(),
        11..=19 => format!("十{}", cn_digit(n - 10)),
        20 => "二十".to_string(),
        21..=29 => format!("二十{}", cn_digit(n - 20)),
        30 => "三十".to_string(),
        31 => "三十一".to_string(),
        _ => n
            .to_string()
            .chars()
            .filter_map(|c| c.to_digit(10))
            .map(cn_digit)
            .collect(),
    }
}

/// Format a date value according to `format`.
/// Idempotent: unparsable / already-formatted strings pass through unchanged.
pub(super) fn format_date_value(raw: &str, format: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if format.trim().is_empty() {
        return if trimmed == "留空" {
            String::new()
        } else {
            trimmed.to_string()
        };
    }

    let Some((y, m, d)) = parse_date_parts(trimmed) else {
        return trimmed.to_string();
    };

    const EN_MONTHS: [&str; 13] = [
        "",
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const EN_SHORT: [&str; 13] = [
        "", "Jan.", "Feb.", "Mar.", "Apr.", "May", "Jun.", "Jul.", "Aug.", "Sep.", "Oct.", "Nov.",
        "Dec.",
    ];

    if y == 0 && m == 0 && d == 0 {
        return match format {
            "cn" | "cn_full" | "blank" => "    年  月  日".to_string(),
            _ => String::new(),
        };
    }

    match format {
        "blank" => "    年  月  日".to_string(),
        "cn" => format!("{y}年{m}月{d}日"),
        "cn_full" => format!("{}年{}月{}日", cn_year(y), cn_month_or_day(m), cn_month_or_day(d)),
        "en_long" => format!("{} {d}, {y}", EN_MONTHS.get(m as usize).copied().unwrap_or("")),
        "en_short" => format!("{} {d}, {y}", EN_SHORT.get(m as usize).copied().unwrap_or("")),
        "en_dmy" => format!("{d} {} {y}", EN_MONTHS.get(m as usize).copied().unwrap_or("")),
        "en_ordinal" => {
            let ord = match d {
                1 | 21 | 31 => "st",
                2 | 22 => "nd",
                3 | 23 => "rd",
                _ => "th",
            };
            format!("{y} {} {d}{ord}", EN_MONTHS.get(m as usize).copied().unwrap_or(""))
        }
        "iso" => format!("{y:04}-{m:02}-{d:02}"),
        _ => trimmed.to_string(),
    }
}

// ── Shared Value, Checkbox & Reference Normalization ────────────────────────

pub(super) fn parse_checkbox_bool(raw: &str) -> Option<bool> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Some(false);
    }
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "true" | "1" | "yes" | "y" | "on" | "是" | "☑" | "☒" | "✓" | "✔" | "√" => {
            Some(true)
        }
        "false" | "0" | "no" | "n" | "off" | "否" | "☐" | "□" => Some(false),
        _ => None,
    }
}

/// Convert any JSON field value (including single party object `{prefix, name/text, suffix}`
/// and party arrays) into display text.
pub(super) fn value_to_display(value: &Value, item_separator: &str) -> String {
    let sep = if item_separator.is_empty() {
        "、"
    } else {
        item_separator
    };
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Object(obj) => {
            let prefix = obj.get("prefix").and_then(Value::as_str).unwrap_or("");
            let text = obj
                .get("name")
                .or_else(|| obj.get("text"))
                .or_else(|| obj.get("label"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let suffix = obj.get("suffix").and_then(Value::as_str).unwrap_or("");
            if text.is_empty() {
                String::new()
            } else {
                format!("{prefix}{text}{suffix}")
            }
        }
        Value::Array(items) => items
            .iter()
            .map(|item| value_to_display(item, sep))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(sep),
        Value::Null => String::new(),
    }
}

fn format_date_json_value(value: &Value, format: &str, sep: &str) -> Value {
    match value {
        Value::String(s) => Value::String(format_date_value(s, format)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| match item {
                    Value::String(s) => Value::String(format_date_value(s, format)),
                    Value::Object(obj) => {
                        let mut next = obj.clone();
                        if let Some(Value::String(n)) = next.get("name") {
                            let formatted = format_date_value(n, format);
                            next.insert("name".into(), Value::String(formatted));
                        } else if let Some(Value::String(t)) = next.get("text") {
                            let formatted = format_date_value(t, format);
                            next.insert("text".into(), Value::String(formatted));
                        }
                        Value::Object(next)
                    }
                    other => other.clone(),
                })
                .collect(),
        ),
        Value::Object(obj) => {
            let mut next = obj.clone();
            if let Some(Value::String(n)) = next.get("name") {
                let formatted = format_date_value(n, format);
                next.insert("name".into(), Value::String(formatted));
            } else if let Some(Value::String(t)) = next.get("text") {
                let formatted = format_date_value(t, format);
                next.insert("text".into(), Value::String(formatted));
            }
            let _ = sep;
            Value::Object(next)
        }
        other => other.clone(),
    }
}

fn is_empty_json_value(val: Option<&Value>) -> bool {
    match val {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        _ => false,
    }
}

/// Normalize render values consistently across GUI, batch, preview, and CLI:
/// 1. Coerce checkbox truth strings/numbers into `Value::Bool`.
/// 2. Format `date` fields using `field.date_format` (idempotently).
/// 3. Populate semantic aliases (`semantic_key`) without letting empty strings shadow non-empty values.
/// 4. Resolve configured `reference` fields (including multi-value/party sources & `source_index`).
pub(super) fn normalize_render_values(
    manifest: &TemplateManifest,
    raw_values: &HashMap<String, Value>,
    item_separator: &str,
) -> HashMap<String, Value> {
    let mut values = raw_values.clone();
    let default_sep = if item_separator.is_empty() {
        "、"
    } else {
        item_separator
    };

    // Pass 1: Normalize scalar/date/checkbox values on non-reference fields.
    for field in &manifest.fields {
        let field_sep = if field.item_separator.is_empty() {
            default_sep
        } else {
            field.item_separator.as_str()
        };

        // Find value by id or name.
        let existing = values
            .get(&field.id)
            .or_else(|| values.get(&field.name))
            .cloned();

        if let Some(val) = existing {
            let normalized = match field.field_type.as_str() {
                "date" if !field.date_format.is_empty() => {
                    format_date_json_value(&val, &field.date_format, field_sep)
                }
                "checkbox" => match &val {
                    Value::Bool(_) => val,
                    Value::String(s) => Value::Bool(parse_checkbox_bool(s).unwrap_or(false)),
                    Value::Number(n) => Value::Bool(n.as_i64().unwrap_or(0) != 0),
                    _ => Value::Bool(false),
                },
                _ => val,
            };
            values.insert(field.id.clone(), normalized.clone());
            // Populate name alias if not already occupied by another non-empty value.
            if !field.name.trim().is_empty()
                && (is_empty_json_value(values.get(&field.name))
                    || !is_empty_json_value(Some(&normalized)))
            {
                values
                    .entry(field.name.clone())
                    .and_modify(|cur| {
                        if is_empty_json_value(Some(cur)) && !is_empty_json_value(Some(&normalized))
                        {
                            *cur = normalized.clone();
                        }
                    })
                    .or_insert_with(|| normalized.clone());
            }
            if !field.semantic_key.trim().is_empty() && !is_empty_json_value(Some(&normalized)) {
                values
                    .entry(field.semantic_key.clone())
                    .and_modify(|cur| {
                        if is_empty_json_value(Some(cur)) {
                            *cur = normalized.clone();
                        }
                    })
                    .or_insert_with(|| normalized.clone());
            }
        }

        // Also normalize per-slot overrides (`{field.id}#N`) for date/checkbox fields.
        if field.field_type == "date" && !field.date_format.is_empty() {
            let prefix = format!("{}#", field.id);
            let slot_keys: Vec<String> = values
                .keys()
                .filter(|k| k.starts_with(&prefix))
                .cloned()
                .collect();
            for sk in slot_keys {
                if let Some(v) = values.get(&sk).cloned() {
                    values.insert(sk, format_date_json_value(&v, &field.date_format, field_sep));
                }
            }
        }
    }

    // Pass 2: Resolve configured reference fields when caller didn't supply a non-empty value.
    for field in &manifest.fields {
        if field.field_type != "reference" {
            continue;
        }
        let existing = values
            .get(&field.id)
            .or_else(|| values.get(&field.name));
        if !is_empty_json_value(existing) {
            continue;
        }
        let resolved = resolve_reference_field_value(field, manifest, &values, default_sep);
        if !resolved.is_empty() {
            values.insert(field.id.clone(), Value::String(resolved));
        }
    }

    values
}

pub(super) fn resolve_reference_field_value(
    field: &TemplateField,
    manifest: &TemplateManifest,
    values: &HashMap<String, Value>,
    item_separator: &str,
) -> String {
    let Some(reference) = field.reference.as_ref() else {
        return String::new();
    };
    let mode = reference.source_mode.trim();
    if mode == "semantic" {
        let key = reference.source_semantic_key.trim();
        if key.is_empty() {
            return String::new();
        }
        return resolve_semantic_source(manifest, values, key, reference.source_index, item_separator);
    }

    let source_name = reference.source_field.trim();
    if !source_name.is_empty() {
        let source_field = manifest.fields.iter().find(|candidate| {
            candidate.id != field.id
                && (candidate.id == source_name || candidate.name == source_name)
        });
        let raw = source_field
            .and_then(|src| values.get(&src.id).or_else(|| values.get(&src.name)))
            .or_else(|| values.get(source_name));
        if let Some(val) = raw {
            let sep = source_field
                .filter(|f| !f.item_separator.is_empty())
                .map(|f| f.item_separator.as_str())
                .unwrap_or(item_separator);
            return reference_display_value(val, reference.source_index, sep);
        }
        return String::new();
    }

    // Auto mode fallback: semantic key
    let fallback_key = if !reference.source_semantic_key.trim().is_empty() {
        reference.source_semantic_key.trim()
    } else {
        field.semantic_key.trim()
    };
    if !fallback_key.is_empty() {
        return resolve_semantic_source(
            manifest,
            values,
            fallback_key,
            reference.source_index,
            item_separator,
        );
    }
    String::new()
}

fn resolve_semantic_source(
    manifest: &TemplateManifest,
    values: &HashMap<String, Value>,
    semantic_key: &str,
    source_index: Option<usize>,
    item_separator: &str,
) -> String {
    let sep = if item_separator.is_empty() {
        "、"
    } else {
        item_separator
    };
    let mut parts = Vec::new();
    for candidate in &manifest.fields {
        if candidate.field_type == "reference" || candidate.semantic_key.trim() != semantic_key {
            continue;
        }
        if let Some(val) = values.get(&candidate.id).or_else(|| values.get(&candidate.name)) {
            if let Some(idx) = source_index {
                let picked = reference_display_value(val, Some(idx), sep);
                if !picked.is_empty() {
                    return picked;
                }
            } else {
                let text = value_to_display(val, sep);
                if !text.is_empty() {
                    parts.push(text);
                }
            }
        }
    }
    if !parts.is_empty() {
        return parts.join(sep);
    }
    values
        .get(semantic_key)
        .map(|val| reference_display_value(val, source_index, sep))
        .unwrap_or_default()
}

pub(super) fn reference_display_value(
    value: &Value,
    source_index: Option<usize>,
    item_separator: &str,
) -> String {
    let sep = if item_separator.is_empty() {
        "、"
    } else {
        item_separator
    };
    match value {
        Value::Array(items) => {
            if let Some(index) = source_index {
                items
                    .get(index)
                    .map(|item| value_to_display(item, sep))
                    .unwrap_or_default()
            } else {
                items
                    .iter()
                    .map(|item| value_to_display(item, sep))
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join(sep)
            }
        }
        Value::String(text) if source_index.is_some() => text
            .split(sep)
            .nth(source_index.unwrap_or(0))
            .map(|part| part.trim().to_string())
            .unwrap_or_default(),
        _ => value_to_display(value, sep),
    }
}

// ── Shared Filename Rendering & Sanitization ────────────────────────────────

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Sanitize a single filename stem (no extension) safely across macOS & Windows:
/// - Removes control characters (`\x00-\x1F`, `\x7F`)
/// - Replaces filesystem-illegal characters (`/\:*?"<>|`) with `_`
/// - Trims leading/trailing spaces and dots (prevents hidden `.foo` or Windows invalid `foo.`)
/// - Avoids Windows reserved device names (`CON`, `NUL`, etc.)
/// - Caps UTF-8 byte length at 180 bytes on a valid char boundary (prevents `ENAMETOOLONG`)
pub(super) fn sanitize_filename_stem(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = cleaned.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let mut bounded = truncate_utf8_bytes(trimmed, 180)
        .trim_matches(|c: char| c.is_whitespace() || c == '.')
        .to_string();

    let base_before_dot = bounded.split('.').next().unwrap_or("");
    if WINDOWS_RESERVED_NAMES
        .iter()
        .any(|reserved| base_before_dot.eq_ignore_ascii_case(reserved))
    {
        bounded = format!("_{bounded}");
    }
    bounded
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn chinese_index(n: usize) -> String {
    if n == 0 {
        return "零".to_string();
    }
    if n <= 31 {
        return cn_month_or_day(n as u32);
    }
    n.to_string()
}

pub(super) fn render_filename(
    name_pattern: &str,
    values: &HashMap<String, Value>,
    manifest: &TemplateManifest,
    index: usize,
) -> String {
    let today = chrono::Local::now();
    let template_name_safe = sanitize_filename_stem(&manifest.template.name);
    let fallback_stem = if template_name_safe.is_empty() {
        format!("文书-{index}")
    } else {
        format!("{template_name_safe}-{index}")
    };

    // Explicit `name_pattern` takes precedence over `manifest.filename_template`.
    if !name_pattern.trim().is_empty() {
        let mut name = name_pattern.to_string();
        let renderable: Vec<&TemplateField> = manifest
            .fields
            .iter()
            .filter(|f| {
                !matches!(
                    f.field_type.as_str(),
                    "delete_text" | "prefix" | "suffix" | "ignore"
                )
            })
            .collect();
        for (idx, field) in renderable.iter().enumerate() {
            let val = values
                .get(&field.id)
                .or_else(|| values.get(&field.name))
                .map(|v| value_to_display(v, "、"))
                .unwrap_or_default();
            let clean_val = sanitize_filename_stem(&val);
            name = name.replace(&format!("{{{}}}", idx + 1), &clean_val);
            name = name.replace(&format!("{{{}}}", field.name), &clean_val);
            name = name.replace(&format!("{{{}}}", field.label), &clean_val);
            name = name.replace(&format!("[[{}]]", field.name), &clean_val);
            name = name.replace(&format!("[[{}]]", field.label), &clean_val);
        }
        name = name.replace("{序号}", &index.to_string());
        name = name.replace("{序号01}", &format!("{index:02}"));
        name = name.replace("{序号001}", &format!("{index:03}"));
        name = name.replace("{中文序号}", &chinese_index(index));
        name = name.replace("{日期}", &today.format("%Y%m%d").to_string());
        name = name.replace("{日期-}", &today.format("%Y-%m-%d").to_string());
        name = name.replace("{日期短}", &today.format("%m%d").to_string());
        name = name.replace("{模板名}", &template_name_safe);

        let stem = sanitize_filename_stem(name.strip_suffix(".docx").unwrap_or(&name));
        let final_stem = if stem.is_empty() { fallback_stem } else { stem };
        return format!("{final_stem}.docx");
    }

    if let Some(ref ft) = manifest.filename_template {
        if !ft.tokens.is_empty() {
            let mut parts: Vec<String> = Vec::new();
            for token in &ft.tokens {
                let text = match token.token_type.as_str() {
                    "field" => {
                        let matched = manifest.fields.iter().find(|f| {
                            f.name == token.value || f.label == token.value || f.id == token.value
                        });
                        matched
                            .and_then(|f| values.get(&f.id).or_else(|| values.get(&f.name)))
                            .or_else(|| values.get(&token.value))
                            .map(|v| value_to_display(v, "、"))
                            .unwrap_or_default()
                    }
                    "preset" => match token.value.as_str() {
                        "日期" => today.format("%Y%m%d").to_string(),
                        "日期-" => today.format("%Y-%m-%d").to_string(),
                        "日期短" => today.format("%m%d").to_string(),
                        "模板名" => manifest.template.name.clone(),
                        "序号" => index.to_string(),
                        "序号01" => format!("{index:02}"),
                        "序号001" => format!("{index:03}"),
                        "中文序号" => chinese_index(index),
                        other => other.to_string(),
                    },
                    "literal" => token.value.clone(),
                    _ => String::new(),
                };
                if !text.is_empty() {
                    parts.push(text);
                }
            }
            let raw = parts.concat();
            let stem = sanitize_filename_stem(raw.strip_suffix(".docx").unwrap_or(&raw));
            let final_stem = if stem.is_empty() { fallback_stem } else { stem };
            return format!("{final_stem}.docx");
        }
    }

    format!("{fallback_stem}.docx")
}

/// Ensure multiple-value check matches across modules.
#[allow(dead_code)]
pub(super) fn is_multiple_field(field: &TemplateField) -> bool {
    field_is_multiple(field)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docx_template::{
        FilenameTemplate, FilenameToken, TemplateField, TemplateFieldReference, TemplateManifest,
        TemplateMeta,
    };

    #[test]
    fn date_formatting_and_validation_handle_chinese_and_calendar_bounds() {
        // Calendar validation: rejects Feb 30, Apr 31, non-leap Feb 29; accepts leap Feb 29.
        assert!(!is_valid_date_text("2026-02-30"));
        assert!(!is_valid_date_text("2026-04-31"));
        assert!(!is_valid_date_text("2025-02-29"));
        assert!(is_valid_date_text("2024-02-29"));
        assert!(is_valid_date_text("2026年10月25日"));

        // cn_full proper Chinese numeral rendering (十月二十五日, not 一零月二五日)
        assert_eq!(format_date_value("2026-10-25", "cn_full"), "二零二六年十月二十五日");
        assert_eq!(format_date_value("2026-12-10", "cn_full"), "二零二六年十二月十日");
        assert_eq!(format_date_value("2026-01-11", "cn_full"), "二零二六年一月十一日");
        assert_eq!(format_date_value("2026-03-31", "cn_full"), "二零二六年三月三十一日");

        // Zero-padded ISO
        assert_eq!(format_date_value("2026年8月5日", "iso"), "2026-08-05");
        // Blank keyword for iso/english -> empty instead of "--" or ","
        assert_eq!(format_date_value("留空", "iso"), "");
        assert_eq!(format_date_value("留空", "en_long"), "");
        assert_eq!(format_date_value("留空", "cn"), "    年  月  日");
    }

    #[test]
    fn sanitize_filename_strips_control_chars_windows_reserved_and_caps_utf8_bytes() {
        assert_eq!(sanitize_filename_stem("a/b\\c:d*e?f\u{0000}\u{001f}"), "a_b_c_d_e_f");
        assert_eq!(sanitize_filename_stem("CON"), "_CON");
        assert_eq!(sanitize_filename_stem("lpt1.txt"), "_lpt1.txt");
        let long_cn = "中文案号测试".repeat(30); // > 500 bytes
        let safe = sanitize_filename_stem(&long_cn);
        assert!(safe.len() <= 180);
        assert!(std::str::from_utf8(safe.as_bytes()).is_ok());
    }

    #[test]
    fn filename_name_pattern_overrides_manifest_template_and_supports_all_presets() {
        let manifest = TemplateManifest {
            format_version: 2,
            template: TemplateMeta {
                id: "t1".into(),
                name: "委托书".into(),
                created: String::new(),
                updated: String::new(),
            },
            fields: vec![TemplateField {
                id: "p1".into(),
                name: "委托人".into(),
                label: "委托人".into(),
                field_type: "text".into(),
                ..Default::default()
            }],
            filename_template: Some(FilenameTemplate {
                tokens: vec![FilenameToken {
                    id: "tok1".into(),
                    token_type: "literal".into(),
                    value: "默认名".into(),
                }],
                separator: String::new(),
            }),
        };
        let mut vals = HashMap::new();
        vals.insert("p1".into(), serde_json::json!("张三"));
        let name = render_filename("{中文序号}-{序号001}-{模板名}-{委托人}", &vals, &manifest, 3);
        assert_eq!(name, "三-003-委托书-张三.docx");
    }

    #[test]
    fn normalize_render_values_resolves_party_list_reference_and_date_format() {
        let manifest = TemplateManifest {
            format_version: 2,
            template: TemplateMeta {
                id: "t1".into(),
                name: "测试".into(),
                created: String::new(),
                updated: String::new(),
            },
            fields: vec![
                TemplateField {
                    id: "d1".into(),
                    name: "日期".into(),
                    label: "日期".into(),
                    field_type: "date".into(),
                    date_format: "cn_full".into(),
                    ..Default::default()
                },
                TemplateField {
                    id: "parties".into(),
                    name: "当事人".into(),
                    label: "当事人".into(),
                    field_type: "party_list".into(),
                    multiple: true,
                    ..Default::default()
                },
                TemplateField {
                    id: "ref_first".into(),
                    name: "首当事人".into(),
                    label: "首当事人".into(),
                    field_type: "reference".into(),
                    reference: Some(TemplateFieldReference {
                        source_mode: "field".into(),
                        source_field: "parties".into(),
                        source_semantic_key: String::new(),
                        source_index: Some(0),
                    }),
                    ..Default::default()
                },
            ],
            filename_template: None,
        };
        let mut raw = HashMap::new();
        raw.insert("d1".into(), serde_json::json!("2026-10-25"));
        raw.insert(
            "parties".into(),
            serde_json::json!([
                { "prefix": "原告", "name": "甲公司", "suffix": "（一审）" },
                { "name": "乙公司" }
            ]),
        );

        let normalized = normalize_render_values(&manifest, &raw, "、");
        assert_eq!(normalized.get("d1"), Some(&serde_json::json!("二零二六年十月二十五日")));
        assert_eq!(
            normalized.get("ref_first"),
            Some(&serde_json::json!("原告甲公司（一审）"))
        );
    }
}
