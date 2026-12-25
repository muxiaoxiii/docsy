//! Batch fill: export template fields to xlsx, validate import, batch render.

use anyhow::{Context, Result};
use calamine::{open_workbook, Reader, Xlsx};
use rust_xlsxwriter::{Format, Workbook};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;

use super::normalize::{
    format_date_value, is_valid_date_text, parse_checkbox_bool, reference_display_value,
    render_filename, value_to_display as norm_value_to_display,
};
use super::{engine, package};
use super::{field_is_multiple, TemplateField, TemplateManifest};

// ── Export ──────────────────────────────────────────────────────────────────

/// Column label appended to the header row; "否" marks a sample row that must
/// not be rendered (filled from the last recorded values).
const GENERATE_COL_LABEL: &str = "是否生成";
const SAMPLE_ROW_FLAG: &str = "否";
const RECORD_ID_COL_LABEL: &str = "记录编号";
const RECORD_ID_META: &str = "__docsy_record_id";
const INSTRUCTION_PREFIX: &str = "#填写说明：";
const FILL_INSTRUCTION: &str = "#填写说明：相同记录编号的连续行属于同一份文档；普通字段只填写首行；多项字段可在后续行继续填写，每个非空单元格生成一项；空白多项不会生成。请勿修改表头和隐藏行。";

/// A spreadsheet column is not always an independently fillable field. A
/// repeatable field has a second column for its per-item suffixes, while a
/// configured reference is shown for transparency but populated automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum BatchColumnKind {
    Value,
    PartyPrefix,
    PartySuffix,
    ReferenceAuto,
}

impl BatchColumnKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::PartyPrefix => "party_prefix",
            Self::PartySuffix => "party_suffix",
            Self::ReferenceAuto => "reference_auto",
        }
    }

    fn from_str(value: &str) -> Self {
        match value {
            "party_prefix" => Self::PartyPrefix,
            "party_suffix" => Self::PartySuffix,
            "reference_auto" => Self::ReferenceAuto,
            _ => Self::Value,
        }
    }

    fn accepts_input(self) -> bool {
        matches!(self, Self::Value | Self::PartyPrefix | Self::PartySuffix)
    }
}

#[derive(Clone, Copy)]
struct BatchColumn<'a> {
    field: &'a TemplateField,
    kind: BatchColumnKind,
}

fn has_configured_reference(field: &TemplateField) -> bool {
    if field.field_type != "reference" {
        return false;
    }
    let Some(reference) = field.reference.as_ref() else {
        return false;
    };
    let mode = reference.source_mode.as_str();
    (mode == "field" && !reference.source_field.trim().is_empty())
        || (mode == "semantic" && !reference.source_semantic_key.trim().is_empty())
}

fn batch_columns(manifest: &TemplateManifest) -> Vec<BatchColumn<'_>> {
    let mut columns = Vec::new();
    for field in manifest
        .fields
        .iter()
        .filter(|field| is_renderable(&field.field_type))
    {
        if has_configured_reference(field) {
            columns.push(BatchColumn {
                field,
                kind: BatchColumnKind::ReferenceAuto,
            });
            continue;
        }
        columns.push(BatchColumn {
            field,
            kind: BatchColumnKind::Value,
        });
        if field_is_multiple(field) && field.repeat_prefix {
            columns.push(BatchColumn {
                field,
                kind: BatchColumnKind::PartyPrefix,
            });
        }
        if field_is_multiple(field) && batch_repeats_suffix(field) {
            columns.push(BatchColumn {
                field,
                kind: BatchColumnKind::PartySuffix,
            });
        }
    }
    columns
}

fn batch_repeats_suffix(field: &TemplateField) -> bool {
    field.repeat_suffix
        || (field_is_multiple(field)
            && field.mark_refs.iter().any(|reference| {
                reference
                    .optional_rule
                    .as_ref()
                    .is_some_and(|rule| !rule.effective_suffix().is_empty())
            }))
}

fn field_label(field: &TemplateField) -> &str {
    if field.label.is_empty() {
        &field.name
    } else {
        &field.label
    }
}

fn reference_description(field: &TemplateField) -> String {
    let Some(reference) = field.reference.as_ref() else {
        return "待选择来源".to_string();
    };
    let source = if reference.source_mode == "semantic" {
        reference.source_semantic_key.trim()
    } else {
        reference.source_field.trim()
    };
    if source.is_empty() {
        return "待选择来源".to_string();
    }
    if let Some(index) = reference.source_index {
        format!("{}第 {} 项", source, index + 1)
    } else {
        source.to_string()
    }
}

fn batch_column_label(column: BatchColumn<'_>) -> String {
    match column.kind {
        BatchColumnKind::Value if column.field.field_type == "reference" => {
            format!("{}（引用来源待选择）", field_label(column.field))
        }
        BatchColumnKind::Value => field_label(column.field).to_string(),
        BatchColumnKind::PartyPrefix => format!("{}（每项前缀）", field_label(column.field)),
        BatchColumnKind::PartySuffix => format!("{}（每项后缀）", field_label(column.field)),
        BatchColumnKind::ReferenceAuto => format!(
            "{}（引用：{}，自动带入）",
            field_label(column.field),
            reference_description(column.field)
        ),
    }
}

/// Export template fields as an xlsx fill sheet.
/// Row 1 (hidden): metadata — template_id\tfield_id\tfield_type\tkind per column
/// Row 2: visible instructions (ignored by the importer)
/// Row 3: field labels + "是否生成" column
/// Row 4: optional sample row (flag "否") — ONLY written when `include_sample` is true
///        and caller explicitly provides sample values (never leaks prior client history by default).
#[cfg(test)]
#[allow(dead_code)]
pub fn export_fields_xlsx(
    manifest: &TemplateManifest,
    default_values: &HashMap<String, serde_json::Value>,
    output_path: &str,
) -> Result<String> {
    export_fields_xlsx_with_options(manifest, default_values, output_path, !default_values.is_empty())
}

pub fn export_fields_xlsx_with_options(
    manifest: &TemplateManifest,
    default_values: &HashMap<String, serde_json::Value>,
    output_path: &str,
    include_sample: bool,
) -> Result<String> {
    let columns = batch_columns(manifest);
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let text_format = Format::new().set_num_format("@");

    // Row 0 (hidden): metadata.
    ws.set_row_hidden(0)?;
    ws.write_string(0, 0, RECORD_ID_META)?;
    for (col, column) in columns.iter().enumerate() {
        let col = col as u16 + 1;
        let meta = format!(
            "{}\t{}\t{}\t{}",
            manifest.template.id,
            column.field.id,
            column.field.field_type,
            column.kind.as_str()
        );
        ws.write_string(0, col, &meta)?;
    }

    // Row 1: user-facing instructions.
    ws.write_string(1, 0, FILL_INSTRUCTION)?;

    // Row 2: field labels + generate flag column
    ws.write_string(2, 0, RECORD_ID_COL_LABEL)?;
    for (col, column) in columns.iter().enumerate() {
        ws.write_string(2, col as u16 + 1, batch_column_label(*column))?;
    }
    ws.write_string(2, columns.len() as u16 + 1, GENERATE_COL_LABEL)?;

    // Apply "@" text number format to all data columns so Excel/WPS never truncates
    // 18-digit Chinese ID cards, bank accounts, or leading-zero case numbers.
    ws.set_column_format(0, &text_format)?;
    for (col, _) in columns.iter().enumerate() {
        ws.set_column_format(col as u16 + 1, &text_format)?;
    }

    // Row 3: optional sample row (explicitly provided defaults only; no silent client PII leak).
    if include_sample && !default_values.is_empty() {
        ws.write_string(3, 0, "示例001")?;
        for (col, column) in columns.iter().enumerate() {
            let raw_val = default_values
                .get(&column.field.id)
                .or_else(|| default_values.get(&column.field.name));
            let sep = if column.field.item_separator.is_empty() {
                "、"
            } else {
                column.field.item_separator.as_str()
            };
            let sample = match column.kind {
                BatchColumnKind::Value => raw_val
                    .map(|value| sample_display_for_field(column.field, value, sep)),
                BatchColumnKind::PartyPrefix => {
                    raw_val.map(|value| party_affixes_to_display(value, "prefix", sep))
                }
                BatchColumnKind::PartySuffix => {
                    raw_val.map(|value| party_affixes_to_display(value, "suffix", sep))
                }
                BatchColumnKind::ReferenceAuto => {
                    Some(format!("自动带入：{}", reference_description(column.field)))
                }
            };
            if let Some(value) = sample.filter(|s| !s.is_empty()) {
                ws.write_string(3, col as u16 + 1, value)?;
            }
        }
        ws.write_string(3, columns.len() as u16 + 1, SAMPLE_ROW_FLAG)?;
    }

    // Auto-fit column widths (approximate)
    ws.set_column_width(0, 14)?;
    for (col, column) in columns.iter().enumerate() {
        let label_len = batch_column_label(*column).chars().count();
        let width = (label_len as f64 * 2.0 + 4.0).clamp(10.0, 40.0);
        ws.set_column_width(col as u16 + 1, width)?;
    }

    let path = PathBuf::from(output_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let stage = crate::util::fs::sibling_temp_path(&path, "docsy-batch-xlsx");
    let _guard = crate::util::fs::TempPathGuard::new(stage.clone());
    wb.save(&stage)
        .with_context(|| format!("写入 Excel 失败: {}", path.display()))?;
    let _ = crate::util::fs::set_private_permissions(&stage);
    crate::util::fs::replace_file(&stage, &path)
        .with_context(|| format!("保存 Excel 失败: {}", path.display()))?;

    Ok(path.display().to_string())
}

fn sample_display_for_field(
    field: &TemplateField,
    value: &serde_json::Value,
    sep: &str,
) -> String {
    match field.field_type.as_str() {
        "radio_group" | "select" => {
            if let Some(raw) = value.as_str() {
                field
                    .options
                    .iter()
                    .find(|o| o.id == raw || o.label == raw)
                    .map(|o| o.label.clone())
                    .unwrap_or_else(|| raw.to_string())
            } else {
                value_to_display_for_column(value, BatchColumnKind::Value)
            }
        }
        "checkbox_group" => {
            if let Some(arr) = value.as_array() {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .map(|raw| {
                        field
                            .options
                            .iter()
                            .find(|o| o.id == raw || o.label == raw)
                            .map(|o| o.label.clone())
                            .unwrap_or_else(|| raw.to_string())
                    })
                    .collect::<Vec<_>>()
                    .join(sep)
            } else {
                value_to_display_for_column(value, BatchColumnKind::Value)
            }
        }
        "checkbox" => match value.as_bool() {
            Some(true) => "是".to_string(),
            Some(false) => "否".to_string(),
            None => value_to_display_for_column(value, BatchColumnKind::Value),
        },
        _ => value_to_display_for_column(value, BatchColumnKind::Value),
    }
}

fn is_renderable(field_type: &str) -> bool {
    !matches!(field_type, "delete_text" | "prefix" | "suffix" | "ignore")
}

fn value_to_display(value: &serde_json::Value) -> String {
    norm_value_to_display(value, "、")
}

fn value_to_display_for_column(value: &serde_json::Value, kind: BatchColumnKind) -> String {
    if kind != BatchColumnKind::Value {
        return String::new();
    }
    match value {
        serde_json::Value::Array(items) => items
            .iter()
            .map(|item| match item {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Object(obj) => obj
                    .get("name")
                    .or_else(|| obj.get("text"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                _ => String::new(),
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("、"),
        _ => value_to_display(value),
    }
}

fn party_affixes_to_display(value: &serde_json::Value, key: &str, sep: &str) -> String {
    let serde_json::Value::Array(items) = value else {
        return String::new();
    };
    let parts: Vec<String> = items
        .iter()
        .map(|item| {
            item.as_object()
                .and_then(|obj| obj.get(key))
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .trim()
                .to_string()
        })
        .collect();
    if parts.iter().all(|p| p.is_empty()) {
        return String::new();
    }
    parts.join(sep)
}

fn sheet_header_row(rows: &[Vec<calamine::Data>]) -> usize {
    let instruction = rows
        .get(1)
        .and_then(|row| row.first())
        .map(cell_to_string)
        .unwrap_or_default();
    if instruction.trim_start().starts_with(INSTRUCTION_PREFIX) {
        2
    } else {
        1
    }
}

fn is_skip_generate_flag(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    matches!(lower.as_str(), "否" | "不生成" | "n" | "no" | "false" | "0")
}

fn collect_record_groups(
    rows: &[Vec<calamine::Data>],
    data_start: usize,
    record_id_col: Option<usize>,
    generate_col: Option<usize>,
    col_map: &[(usize, &TemplateField, BatchColumnKind)],
) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut last_explicit_id: Option<String> = None;
    let mut last_record_skipped = false;

    for (row_idx, row) in rows.iter().enumerate().skip(data_start) {
        let explicit_id = record_id_col
            .and_then(|col| row.get(col))
            .map(cell_to_string)
            .unwrap_or_default()
            .trim()
            .to_string();

        let is_skipped_row = generate_col.is_some_and(|col| {
            row.get(col)
                .map(cell_to_string)
                .is_some_and(|value| is_skip_generate_flag(&value))
        });

        if is_skipped_row {
            // Remember that this record (and its trailing continuation rows) was skipped
            // so continuation rows NEVER leak into the previous client's document.
            last_record_skipped = true;
            last_explicit_id = if explicit_id.is_empty() {
                None
            } else {
                Some(explicit_id)
            };
            continue;
        }

        let populated = col_map
            .iter()
            .filter(|(_, _, kind)| kind.accepts_input())
            .filter_map(|(col, field, kind)| {
                let value = row.get(*col).map(cell_to_string).unwrap_or_default();
                (!value.trim().is_empty()).then_some((*field, *kind))
            })
            .collect::<Vec<_>>();
        if populated.is_empty() {
            // Blank separator row resets continuation tracking
            last_record_skipped = false;
            last_explicit_id = None;
            continue;
        }

        let has_value_cell = populated
            .iter()
            .any(|(_, kind)| *kind == BatchColumnKind::Value);
        let continuation_only = populated.iter().all(|(field, _)| field_is_multiple(field));

        if !explicit_id.is_empty() {
            if last_explicit_id.as_deref() == Some(explicit_id.as_str()) {
                if last_record_skipped {
                    continue;
                }
                if let Some(last) = groups.last_mut() {
                    last.push(row_idx);
                    continue;
                }
            }
            if !has_value_cell {
                continue;
            }
            last_record_skipped = false;
            last_explicit_id = Some(explicit_id);
            groups.push(vec![row_idx]);
        } else if continuation_only && last_record_skipped {
            // Belongs to the skipped record above — skip instead of leaking to prior group!
            continue;
        } else if continuation_only && !groups.is_empty() {
            groups.last_mut().expect("checked non-empty").push(row_idx);
        } else if has_value_cell {
            last_record_skipped = false;
            last_explicit_id = None;
            groups.push(vec![row_idx]);
        }
    }
    groups
}

// ── Validation ──────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchValidationResult {
    pub valid: bool,
    pub template_id_match: bool,
    pub total_rows: usize,
    pub valid_rows: usize,
    pub errors: Vec<BatchValidationError>,
    pub warnings: Vec<BatchValidationWarning>,
    pub column_mapping: Vec<ColumnMapping>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchValidationError {
    pub row: usize,
    pub col: usize,
    pub field_name: String,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchValidationWarning {
    pub col: usize,
    pub field_name: String,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ColumnMapping {
    pub col: usize,
    pub field_id: String,
    pub field_name: String,
    pub field_type: String,
    pub matched: bool,
}

struct ParsedBatchSheet<'a> {
    rows: Vec<Vec<calamine::Data>>,
    formulas: Vec<Vec<String>>,
    row_offset: usize,
    data_start: usize,
    template_id_match: bool,
    id_mismatch_warning: Option<String>,
    generate_col_idx: Option<usize>,
    record_id_col_idx: Option<usize>,
    column_mapping: Vec<ColumnMapping>,
    group_col_map: Vec<(usize, &'a TemplateField, BatchColumnKind)>,
    duplicate_col_warnings: Vec<BatchValidationWarning>,
}

/// Shared Excel workbook parser used by both `validate_imported_xlsx` and `batch_render`
/// so validation and rendering never diverge on header/metadata matching.
fn parse_batch_sheet<'a>(
    manifest: &'a TemplateManifest,
    xlsx_path: &str,
) -> Result<ParsedBatchSheet<'a>> {
    let mut workbook: Xlsx<_> =
        open_workbook(xlsx_path).with_context(|| format!("打开 Excel 失败: {xlsx_path}"))?;

    let sheet_name = workbook
        .sheet_names()
        .first()
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Excel 文件没有工作表"))?;

    let range = workbook
        .worksheet_range(&sheet_name)
        .map_err(|e| anyhow::anyhow!("读取工作表失败: {e}"))?;
    let row_offset = range.start().map(|(r, _)| r as usize).unwrap_or(0);
    let rows: Vec<Vec<calamine::Data>> = range.rows().map(|r| r.to_vec()).collect();
    let formulas: Vec<Vec<String>> = workbook
        .worksheet_formula(&sheet_name)
        .ok()
        .map(|f_range| {
            f_range
                .rows()
                .map(|r| r.iter().cloned().collect::<Vec<String>>())
                .collect()
        })
        .unwrap_or_default();

    if rows.len() < 2 {
        anyhow::bail!("Excel 文件至少需要 2 行（表头 + 数据）");
    }

    // Detect whether row 0 carries hidden Docsy metadata or visible headers directly.
    let has_meta_row = rows[0].iter().any(|cell| {
        let s = cell_to_string(cell);
        s == RECORD_ID_META || s.split('\t').count() >= 3
    });
    let header_row = if has_meta_row {
        sheet_header_row(&rows)
    } else {
        0
    };
    let Some(header_cells) = rows.get(header_row) else {
        anyhow::bail!("Excel 文件缺少表头行或数据行，请保留完整模板表头后再导入");
    };
    let data_start = header_row + 1;

    let renderable: Vec<&TemplateField> = manifest
        .fields
        .iter()
        .filter(|f| is_renderable(&f.field_type))
        .collect();

    let mut column_mapping = Vec::new();
    let mut template_id_match = true;
    let mut id_mismatch_warning: Option<String> = None;
    let mut generate_col_idx: Option<usize> = None;
    let mut record_id_col_idx: Option<usize> = None;
    let mut group_col_map: Vec<(usize, &TemplateField, BatchColumnKind)> = Vec::new();
    let mut seen_field_kinds: HashSet<(&str, BatchColumnKind)> = HashSet::new();
    let mut duplicate_col_warnings = Vec::new();

    let col_count = header_cells
        .len()
        .max(if has_meta_row { rows[0].len() } else { 0 });

    for col_idx in 0..col_count {
        let header_label = header_cells
            .get(col_idx)
            .map(cell_to_string)
            .unwrap_or_default()
            .trim()
            .to_string();

        if header_label == GENERATE_COL_LABEL {
            generate_col_idx = Some(col_idx);
            continue;
        }
        if header_label == RECORD_ID_COL_LABEL {
            record_id_col_idx = Some(col_idx);
            continue;
        }

        let meta_str = if has_meta_row {
            rows[0]
                .get(col_idx)
                .map(cell_to_string)
                .unwrap_or_default()
        } else {
            String::new()
        };
        if meta_str == RECORD_ID_META {
            record_id_col_idx = Some(col_idx);
            continue;
        }

        let parts: Vec<&str> = meta_str.split('\t').collect();
        if has_meta_row && parts.len() >= 3 {
            let tpl_id = parts[0];
            let field_id = parts[1];
            let kind = parts
                .get(3)
                .map(|value| BatchColumnKind::from_str(value))
                .unwrap_or(BatchColumnKind::Value);

            if tpl_id != manifest.template.id {
                template_id_match = false;
                id_mismatch_warning.get_or_insert_with(|| {
                    "模板 ID 与当前模板不一致，已按字段 ID / 名称回退匹配导入".to_string()
                });
            }

            // First try exact field_id match; if missing (e.g., cross-template or recreated template),
            // genuinely fall back to matching visible header label / field name.
            let stripped_label = strip_affix_label_suffix(&header_label);
            let matched_field = renderable
                .iter()
                .find(|f| f.id == field_id)
                .or_else(|| {
                    if header_label.is_empty() {
                        None
                    } else {
                        renderable.iter().find(|f| {
                            f.label == header_label
                                || f.name == header_label
                                || f.label == stripped_label
                                || f.name == stripped_label
                        })
                    }
                })
                .copied();

            if let Some(field) = matched_field {
                if kind.accepts_input() {
                    if !seen_field_kinds.insert((field.id.as_str(), kind)) {
                        duplicate_col_warnings.push(BatchValidationWarning {
                            col: col_idx,
                            field_name: field.label.clone(),
                            message: format!(
                                "字段“{}”在 Excel 中存在重复列，仅使用首个匹配列",
                                field.label
                            ),
                        });
                    } else {
                        group_col_map.push((col_idx, field, kind));
                    }
                }
            }
            column_mapping.push(ColumnMapping {
                col: col_idx,
                field_id: matched_field
                    .map(|f| f.id.clone())
                    .unwrap_or_else(|| field_id.to_string()),
                field_name: matched_field
                    .map(|f| f.label.clone())
                    .unwrap_or_else(|| {
                        if header_label.is_empty() {
                            field_id.to_string()
                        } else {
                            header_label
                        }
                    }),
                // Always use live manifest field_type when matched (never stale Excel metadata)
                field_type: matched_field
                    .map(|f| f.field_type.clone())
                    .unwrap_or_else(|| parts[2].to_string()),
                matched: matched_field.is_some(),
            });
        } else if !header_label.is_empty() {
            let (kind, lookup_name) = infer_column_kind_from_header(&header_label);
            let matched_field = renderable
                .iter()
                .find(|f| f.label == lookup_name || f.name == lookup_name)
                .copied();
            if let Some(field) = matched_field {
                if kind.accepts_input() {
                    if !seen_field_kinds.insert((field.id.as_str(), kind)) {
                        duplicate_col_warnings.push(BatchValidationWarning {
                            col: col_idx,
                            field_name: field.label.clone(),
                            message: format!(
                                "字段“{}”在 Excel 中存在重复列，仅使用首个匹配列",
                                field.label
                            ),
                        });
                    } else {
                        group_col_map.push((col_idx, field, kind));
                    }
                }
            }
            column_mapping.push(ColumnMapping {
                col: col_idx,
                field_id: matched_field.map(|f| f.id.clone()).unwrap_or_default(),
                field_name: header_label,
                field_type: matched_field
                    .map(|f| f.field_type.clone())
                    .unwrap_or_else(|| "text".to_string()),
                matched: matched_field.is_some(),
            });
        }
    }

    Ok(ParsedBatchSheet {
        rows,
        formulas,
        row_offset,
        data_start,
        template_id_match,
        id_mismatch_warning,
        generate_col_idx,
        record_id_col_idx,
        column_mapping,
        group_col_map,
        duplicate_col_warnings,
    })
}

fn strip_affix_label_suffix(label: &str) -> &str {
    for suffix in ["（逐项前缀）", "（逐项后缀）", "（自动引用，可留空）"] {
        if let Some(base) = label.strip_suffix(suffix) {
            return base.trim();
        }
    }
    label.trim()
}

fn infer_column_kind_from_header(label: &str) -> (BatchColumnKind, &str) {
    if let Some(base) = label.strip_suffix("（逐项前缀）") {
        return (BatchColumnKind::PartyPrefix, base.trim());
    }
    if let Some(base) = label.strip_suffix("（逐项后缀）") {
        return (BatchColumnKind::PartySuffix, base.trim());
    }
    if let Some(base) = label.strip_suffix("（自动引用，可留空）") {
        return (BatchColumnKind::ReferenceAuto, base.trim());
    }
    (BatchColumnKind::Value, label.trim())
}

/// Validate an imported xlsx file against the template manifest.
/// Returns validation result with errors/warnings.
pub fn validate_imported_xlsx(
    manifest: &TemplateManifest,
    xlsx_path: &str,
) -> Result<BatchValidationResult> {
    let parsed = parse_batch_sheet(manifest, xlsx_path)?;
    let renderable: Vec<&TemplateField> = manifest
        .fields
        .iter()
        .filter(|f| is_renderable(&f.field_type))
        .collect();

    let mapped_value_field_ids: HashSet<&str> = parsed
        .group_col_map
        .iter()
        .filter(|(_, _, kind)| *kind == BatchColumnKind::Value)
        .map(|(_, field, _)| field.id.as_str())
        .collect();

    let mut warnings = Vec::new();
    if let Some(message) = parsed.id_mismatch_warning {
        warnings.push(BatchValidationWarning {
            col: 0,
            field_name: "模板".to_string(),
            message,
        });
    }
    warnings.extend(parsed.duplicate_col_warnings);

    for mapping in &parsed.column_mapping {
        if !mapping.matched && !mapping.field_name.is_empty() {
            warnings.push(BatchValidationWarning {
                col: mapping.col,
                field_name: mapping.field_name.clone(),
                message: format!("列“{}”未匹配到模板字段，将被忽略", mapping.field_name),
            });
        }
    }

    let mut errors = Vec::new();
    let mut missing_required_column = false;
    for field in &renderable {
        if field.required
            && !has_configured_reference(field)
            && !mapped_value_field_ids.contains(field.id.as_str())
        {
            missing_required_column = true;
            errors.push(BatchValidationError {
                row: 0,
                col: 0,
                field_name: field.label.clone(),
                message: format!("必填字段“{}”在 Excel 中未找到对应列（阻断导入）", field.label),
            });
        }
    }

    let mut valid_rows = 0;
    let mut total_data_rows = 0;
    let field_by_id: HashMap<&str, &TemplateField> =
        renderable.iter().map(|f| (f.id.as_str(), *f)).collect();

    let groups = collect_record_groups(
        &parsed.rows,
        parsed.data_start,
        parsed.record_id_col_idx,
        parsed.generate_col_idx,
        &parsed.group_col_map,
    );
    for group in groups {
        let group_first_row = group[0] + parsed.row_offset;
        let mut row_valid = !missing_required_column;
        for (col_idx, field, kind) in &parsed.group_col_map {
            if *kind != BatchColumnKind::Value {
                continue;
            }
            let mut texts: Vec<(usize, String)> = Vec::new();
            for &local_row_idx in &group {
                let excel_row = local_row_idx + parsed.row_offset;
                if let Some(cell) = parsed.rows.get(local_row_idx).and_then(|r| r.get(*col_idx)) {
                    match cell {
                        calamine::Data::Error(err) => {
                            errors.push(BatchValidationError {
                                row: excel_row,
                                col: *col_idx,
                                field_name: field.label.clone(),
                                message: format!("单元格包含公式错误：{err:?}"),
                            });
                            row_valid = false;
                            continue;
                        }
                        calamine::Data::Empty => {
                            let has_formula = parsed
                                .formulas
                                .get(local_row_idx)
                                .and_then(|r| r.get(*col_idx))
                                .is_some_and(|f| !f.trim().is_empty());
                            if has_formula {
                                errors.push(BatchValidationError {
                                    row: excel_row,
                                    col: *col_idx,
                                    field_name: field.label.clone(),
                                    message: "公式单元格缺少缓存计算结果，请先在 Excel/WPS 中打开并保存后再导入".to_string(),
                                });
                                row_valid = false;
                            }
                            continue;
                        }
                        _ => {
                            let val = cell_to_string(cell);
                            if !val.trim().is_empty() {
                                texts.push((excel_row, val));
                            }
                        }
                    }
                }
            }

            if field.required && texts.is_empty() {
                errors.push(BatchValidationError {
                    row: group_first_row,
                    col: *col_idx,
                    field_name: field.label.clone(),
                    message: format!("必填字段“{}”为空", field.label),
                });
                row_valid = false;
            }

            if !field_is_multiple(field) {
                let mut distinct = texts
                    .iter()
                    .map(|(_, value)| value.trim())
                    .filter(|value| !value.is_empty())
                    .collect::<Vec<_>>();
                distinct.sort_unstable();
                distinct.dedup();
                if distinct.len() > 1 {
                    errors.push(BatchValidationError {
                        row: group_first_row,
                        col: *col_idx,
                        field_name: field.label.clone(),
                        message: format!(
                            "同一记录的普通字段“{}”填写了不同内容，请只在首行填写",
                            field.label
                        ),
                    });
                    row_valid = false;
                }
            }

            let sep = if field.item_separator.is_empty() {
                "、"
            } else {
                field.item_separator.as_str()
            };
            match field.field_type.as_str() {
                "date" => {
                    for (cell_row, text) in &texts {
                        let parts: Vec<&str> = if field_is_multiple(field) {
                            text.split(sep).map(str::trim).filter(|s| !s.is_empty()).collect()
                        } else {
                            vec![text.trim()]
                        };
                        for part in parts {
                            if !is_valid_date_text(part) {
                                errors.push(BatchValidationError {
                                    row: *cell_row,
                                    col: *col_idx,
                                    field_name: field.label.clone(),
                                    message: format!("日期格式不正确或日期不存在：{part}"),
                                });
                                row_valid = false;
                            }
                        }
                    }
                }
                "checkbox" => {
                    for (cell_row, text) in &texts {
                        if parse_checkbox_bool(text).is_none() {
                            errors.push(BatchValidationError {
                                row: *cell_row,
                                col: *col_idx,
                                field_name: field.label.clone(),
                                message: format!(
                                    "勾选值无法识别“{}”，请填写 是/否/true/false/☑/☐",
                                    text.trim()
                                ),
                            });
                            row_valid = false;
                        }
                    }
                }
                "radio_group" if !field.options.is_empty() => {
                    for (cell_row, text) in &texts {
                        let trimmed = text.trim();
                        if !field
                            .options
                            .iter()
                            .any(|o| o.label == trimmed || o.id == trimmed)
                        {
                            errors.push(BatchValidationError {
                                row: *cell_row,
                                col: *col_idx,
                                field_name: field.label.clone(),
                                message: format!("选项“{trimmed}”不在模板可选列表中"),
                            });
                            row_valid = false;
                        }
                    }
                }
                "checkbox_group" if !field.options.is_empty() => {
                    for (cell_row, text) in &texts {
                        for item in text
                            .split(['、', ',', '，', ';', '；'])
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            if !field
                                .options
                                .iter()
                                .any(|o| o.label == item || o.id == item)
                            {
                                errors.push(BatchValidationError {
                                    row: *cell_row,
                                    col: *col_idx,
                                    field_name: field.label.clone(),
                                    message: format!("多选项“{item}”不在模板可选列表中"),
                                });
                                row_valid = false;
                            }
                        }
                    }
                }
                _ => {}
            }
            let _ = field_by_id;
        }
        total_data_rows += 1;
        if row_valid {
            valid_rows += 1;
        }
    }

    if missing_required_column {
        valid_rows = 0;
    }

    Ok(BatchValidationResult {
        valid: errors.is_empty(),
        template_id_match: parsed.template_id_match,
        total_rows: total_data_rows,
        valid_rows,
        errors,
        warnings,
        column_mapping: parsed.column_mapping,
    })
}

fn cell_to_string(cell: &calamine::Data) -> String {
    match cell {
        calamine::Data::String(s) => s.clone(),
        calamine::Data::Float(f) => {
            // 仅在 i64 可精确表示的范围内（|f| <= 2^53）按整数输出；
            // 超出范围时 `as i64` 会静默饱和成 i64::MAX，改用原始浮点格式
            if f.fract() == 0.0 && f.abs() <= 9_007_199_254_740_992.0 {
                format!("{}", *f as i64)
            } else {
                f.to_string()
            }
        }
        calamine::Data::Int(i) => i.to_string(),
        calamine::Data::Bool(b) => b.to_string(),
        calamine::Data::Error(_) => String::new(),
        calamine::Data::Empty => String::new(),
        // Excel 日期/时间单元格：区分时长、纯时间、日期时间与纯日期
        calamine::Data::DateTime(dt) => {
            if dt.is_duration() {
                if let Some(td) = dt.as_duration() {
                    let total_secs = td.num_seconds().abs();
                    let h = total_secs / 3600;
                    let m = (total_secs % 3600) / 60;
                    let s = total_secs % 60;
                    return format!("{h:02}:{m:02}:{s:02}");
                }
            }
            if let Some(naive) = dt.as_datetime() {
                let raw_val = dt.as_f64();
                let time_part = naive.time();
                let zero_time = chrono::NaiveTime::from_hms_opt(0, 0, 0).unwrap();
                if raw_val.abs() < 1.0 && time_part != zero_time {
                    return time_part.format("%H:%M:%S").to_string();
                }
                if time_part != zero_time {
                    naive.format("%Y-%m-%d %H:%M:%S").to_string()
                } else {
                    naive.format("%Y-%m-%d").to_string()
                }
            } else {
                dt.to_string()
            }
        }
        calamine::Data::DateTimeIso(s) => s
            .split('T')
            .next()
            .unwrap_or(s)
            .trim_end_matches('Z')
            .split('+')
            .next()
            .unwrap_or(s)
            .to_string(),
        calamine::Data::DurationIso(s) => s.clone(),
    }
}

// ── Batch Render ────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenderResult {
    pub total: usize,
    pub success: usize,
    pub failed: usize,
    pub outputs: Vec<String>,
    pub errors: Vec<BatchRenderError>,
    /// Structured values per successfully rendered row (for history saving).
    #[serde(default)]
    pub rows: Vec<BatchRenderRow>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenderRow {
    pub output_path: String,
    pub values: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenderError {
    pub row: usize,
    pub message: String,
}

#[allow(clippy::too_many_arguments)]
pub fn batch_render(
    manifest: &TemplateManifest,
    xlsx_path: &str,
    output_dir: &str,
    template_path: &str,
    name_pattern: &str,
    skip_rows: &[usize],
    structure_overrides: &HashMap<String, super::StructureOverride>,
    item_separator: &str,
) -> Result<BatchRenderResult> {
    batch_render_with_progress(
        manifest,
        xlsx_path,
        output_dir,
        template_path,
        name_pattern,
        skip_rows,
        structure_overrides,
        item_separator,
        None,
        |_, _| {},
    )
}

#[allow(clippy::too_many_arguments)]
pub fn batch_render_with_progress<F>(
    manifest: &TemplateManifest,
    xlsx_path: &str,
    output_dir: &str,
    template_path: &str,
    name_pattern: &str,
    skip_rows: &[usize],
    structure_overrides: &HashMap<String, super::StructureOverride>,
    item_separator: &str,
    cancel: Option<&CancellationToken>,
    mut on_progress: F,
) -> Result<BatchRenderResult>
where
    F: FnMut(usize, usize),
{
    let parsed = parse_batch_sheet(manifest, xlsx_path)?;
    if parsed.group_col_map.is_empty() {
        anyhow::bail!("未能从 Excel 表头或元数据行匹配到任何字段");
    }

    let output_dir_path = Path::new(output_dir);
    std::fs::create_dir_all(output_dir_path)?;

    // Read and validate the `.docsytpl` package ONCE for the whole batch instead of unzipping per row.
    let (pkg_manifest, pkg) = package::read_docsytpl_package(Path::new(template_path))?;
    engine::ensure_template_package_safe_pub(&pkg)?;
    let _ = pkg_manifest;

    let mut result = BatchRenderResult {
        total: 0,
        success: 0,
        failed: 0,
        outputs: Vec::new(),
        errors: Vec::new(),
        rows: Vec::new(),
    };

    let all_groups = collect_record_groups(
        &parsed.rows,
        parsed.data_start,
        parsed.record_id_col_idx,
        parsed.generate_col_idx,
        &parsed.group_col_map,
    );
    let active_groups: Vec<Vec<usize>> = all_groups
        .into_iter()
        .filter(|group| {
            !group
                .iter()
                .any(|index| skip_rows.contains(&(*index + parsed.row_offset)))
        })
        .collect();
    let planned_total = active_groups.len();
    on_progress(0, planned_total);

    for (done_idx, group) in active_groups.into_iter().enumerate() {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            anyhow::bail!("批量生成已取消（已完成 {}/{} 份）", result.success, planned_total);
        }

        let excel_row = group[0] + parsed.row_offset;
        result.total += 1;

        let (render_values, raw_history_values) = build_group_values_pair(
            &parsed.rows,
            &group,
            &parsed.group_col_map,
            manifest,
            structure_overrides,
            item_separator,
        );

        let filename = generate_filename(name_pattern, &render_values, manifest, result.success + 1);
        let output_path = unique_output_path(output_dir_path, &filename);

        let rendered = engine::render_template_package(
            &pkg,
            manifest,
            &render_values,
            structure_overrides,
            item_separator,
        )
        .and_then(|out_pkg| {
            package::write_docx_package(&output_path, &out_pkg)?;
            Ok(output_path.display().to_string())
        });

        match rendered {
            Ok(path) => {
                result.outputs.push(path.clone());
                result.rows.push(BatchRenderRow {
                    output_path: path,
                    values: raw_history_values,
                });
                result.success += 1;
            }
            Err(e) => {
                result.errors.push(BatchRenderError {
                    row: excel_row,
                    message: e.to_string(),
                });
                result.failed += 1;
            }
        }
        on_progress(done_idx + 1, planned_total);
    }

    Ok(result)
}

#[cfg(test)]
fn build_group_values(
    rows: &[Vec<calamine::Data>],
    row_indices: &[usize],
    col_map: &[(usize, &TemplateField, BatchColumnKind)],
    manifest: &TemplateManifest,
) -> HashMap<String, serde_json::Value> {
    let empty_overrides = HashMap::new();
    build_group_values_pair(rows, row_indices, col_map, manifest, &empty_overrides, "、").0
}

fn build_group_values_pair(
    rows: &[Vec<calamine::Data>],
    row_indices: &[usize],
    col_map: &[(usize, &TemplateField, BatchColumnKind)],
    manifest: &TemplateManifest,
    structure_overrides: &HashMap<String, super::StructureOverride>,
    item_separator: &str,
) -> (HashMap<String, serde_json::Value>, HashMap<String, serde_json::Value>) {
    let mut values = HashMap::new();
    let mut raw_values = HashMap::new();
    let mut name_counts: HashMap<&str, usize> = HashMap::new();
    for field in &manifest.fields {
        *name_counts.entry(field.name.as_str()).or_default() += 1;
    }

    for field in manifest
        .fields
        .iter()
        .filter(|field| is_renderable(&field.field_type) && !field_is_multiple(field))
    {
        let Some((col, _, kind)) = col_map.iter().find(|(_, candidate, kind)| {
            candidate.id == field.id && *kind == BatchColumnKind::Value
        }) else {
            continue;
        };
        if *kind == BatchColumnKind::ReferenceAuto {
            continue;
        }
        let text = row_indices
            .iter()
            .filter_map(|index| rows.get(*index).and_then(|row| row.get(*col)))
            .map(cell_to_string)
            .find(|value| !value.trim().is_empty())
            .unwrap_or_default();
        let (value, raw_value) = match field.field_type.as_str() {
            "checkbox" => {
                let b = serde_json::Value::Bool(parse_checkbox_bool(&text).unwrap_or(false));
                (b.clone(), b)
            }
            "radio_group" | "select" => {
                let trimmed = text.trim();
                let matched_option = field
                    .options
                    .iter()
                    .find(|opt| opt.label == trimmed || opt.id == trimmed);
                let v = match matched_option {
                    Some(opt) => serde_json::Value::String(opt.id.clone()),
                    None => serde_json::Value::String(trimmed.to_string()),
                };
                (v.clone(), v)
            }
            "checkbox_group" => {
                let items: Vec<serde_json::Value> = text
                    .split(['、', ',', '，', ';', '；'])
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(|s| {
                        let matched = field
                            .options
                            .iter()
                            .find(|opt| opt.label == s || opt.id == s);
                        match matched {
                            Some(opt) => serde_json::Value::String(opt.id.clone()),
                            None => serde_json::Value::String(s.to_string()),
                        }
                    })
                    .collect();
                let v = serde_json::Value::Array(items);
                (v.clone(), v)
            }
            "date" => {
                let trimmed = text.trim();
                let raw = serde_json::Value::String(trimmed.to_string());
                let formatted = if field.date_format.is_empty() {
                    raw.clone()
                } else {
                    serde_json::Value::String(format_date_value(trimmed, &field.date_format))
                };
                (formatted, raw)
            }
            _ => {
                let v = serde_json::Value::String(text.trim().to_string());
                (v.clone(), v)
            }
        };

        values.insert(field.id.clone(), value.clone());
        raw_values.insert(field.id.clone(), raw_value.clone());
        if !field.name.is_empty() && name_counts.get(field.name.as_str()) == Some(&1) {
            values.insert(field.name.clone(), value);
            raw_values.insert(field.name.clone(), raw_value);
        }
    }

    let fallback_sep = if item_separator.is_empty() {
        "、"
    } else {
        item_separator
    };
    for field in manifest
        .fields
        .iter()
        .filter(|field| field_is_multiple(field))
    {
        let separator = structure_overrides
            .get(&field.id)
            .and_then(|o| o.item_separator.as_deref())
            .filter(|s| !s.is_empty())
            .or_else(|| (!field.item_separator.is_empty()).then_some(field.item_separator.as_str()))
            .unwrap_or(fallback_sep);
        let value_col = col_map
            .iter()
            .find(|(_, candidate, kind)| {
                candidate.id == field.id && *kind == BatchColumnKind::Value
            })
            .map(|(col, _, _)| *col);
        let prefix_col = col_map
            .iter()
            .find(|(_, candidate, kind)| {
                candidate.id == field.id && *kind == BatchColumnKind::PartyPrefix
            })
            .map(|(col, _, _)| *col);
        let suffix_col = col_map
            .iter()
            .find(|(_, candidate, kind)| {
                candidate.id == field.id && *kind == BatchColumnKind::PartySuffix
            })
            .map(|(col, _, _)| *col);
        let Some(value_col) = value_col else {
            continue;
        };
        let default_prefixes = default_party_prefixes(field);
        let default_suffixes = default_party_suffixes(field);
        let mut items = Vec::new();
        let mut raw_items = Vec::new();
        for row_index in row_indices {
            let Some(row) = rows.get(*row_index) else {
                continue;
            };
            let names = row
                .get(value_col)
                .map(cell_to_string)
                .unwrap_or_default()
                .split(separator)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>();
            if names.is_empty() {
                continue;
            }
            let prefixes = split_affix_cell(row, prefix_col, separator);
            let suffixes = split_affix_cell(row, suffix_col, separator);
            for (local_index, name) in names.into_iter().enumerate() {
                let item_index = items.len();
                let prefix = prefixes
                    .get(local_index)
                    .filter(|value| !value.is_empty())
                    .cloned()
                    .or_else(|| default_prefixes.get(item_index).cloned())
                    .or_else(|| default_prefixes.first().cloned())
                    .unwrap_or_default();
                let suffix = suffixes
                    .get(local_index)
                    .filter(|value| !value.is_empty())
                    .cloned()
                    .or_else(|| default_suffixes.get(item_index).cloned())
                    .or_else(|| default_suffixes.first().cloned())
                    .unwrap_or_default();
                let normalized_name = if !suffix.is_empty() && name.ends_with(&suffix) {
                    name[..name.len() - suffix.len()].trim().to_string()
                } else {
                    name
                };
                let raw_name = if !prefix.is_empty() && normalized_name.starts_with(&prefix) {
                    normalized_name[prefix.len()..].trim().to_string()
                } else {
                    normalized_name
                };
                let formatted_name = if field.field_type == "date" && !field.date_format.is_empty() {
                    format_date_value(&raw_name, &field.date_format)
                } else {
                    raw_name.clone()
                };
                let make_obj = |n: String| {
                    if prefix.is_empty() {
                        serde_json::json!({ "name": n, "suffix": suffix })
                    } else {
                        serde_json::json!({ "name": n, "prefix": prefix, "suffix": suffix })
                    }
                };
                items.push(make_obj(formatted_name));
                raw_items.push(make_obj(raw_name));
            }
        }
        if items.is_empty() {
            continue;
        }
        let value = serde_json::Value::Array(items);
        let raw_value = serde_json::Value::Array(raw_items);
        values.insert(field.id.clone(), value.clone());
        raw_values.insert(field.id.clone(), raw_value.clone());
        if !field.name.is_empty() && name_counts.get(field.name.as_str()) == Some(&1) {
            values.insert(field.name.clone(), value);
            raw_values.insert(field.name.clone(), raw_value);
        }
    }

    // Add non-empty semantic key aliases (never let empty string shadow a populated value)
    let semantic_pairs: Vec<(String, serde_json::Value)> = manifest
        .fields
        .iter()
        .filter(|f| is_renderable(&f.field_type))
        .filter_map(|f| {
            let sk = f.semantic_key.trim();
            if !sk.is_empty() && sk != f.name {
                values
                    .get(&f.id)
                    .filter(|v| !value_to_display(v).trim().is_empty())
                    .map(|v| (sk.to_string(), v.clone()))
            } else {
                None
            }
        })
        .collect();
    for (sk, v) in semantic_pairs {
        values.entry(sk).or_insert(v);
    }

    resolve_configured_references(&mut values, manifest, fallback_sep);
    resolve_configured_references(&mut raw_values, manifest, fallback_sep);

    (values, raw_values)
}

fn split_affix_cell(row: &[calamine::Data], col: Option<usize>, separator: &str) -> Vec<String> {
    col.and_then(|index| row.get(index))
        .map(cell_to_string)
        .unwrap_or_default()
        .split(separator)
        .map(|value| value.trim().to_string())
        .collect()
}

#[cfg(test)]
fn build_row_values(
    row: &[calamine::Data],
    col_map: &[(usize, &TemplateField, BatchColumnKind)],
    manifest: &TemplateManifest,
) -> HashMap<String, serde_json::Value> {
    build_group_values(&[row.to_vec()], &[0], col_map, manifest)
}

fn default_party_suffixes(field: &TemplateField) -> Vec<String> {
    field
        .mark_refs
        .iter()
        .filter_map(|reference| reference.optional_rule.as_ref())
        .map(|rule| rule.effective_suffix().trim().to_string())
        .filter(|suffix| !suffix.is_empty())
        .collect()
}

fn default_party_prefixes(field: &TemplateField) -> Vec<String> {
    field
        .mark_refs
        .iter()
        .filter_map(|reference| reference.optional_rule.as_ref())
        .map(|rule| rule.effective_prefix().trim().to_string())
        .filter(|prefix| !prefix.is_empty())
        .collect()
}

fn resolve_configured_references(
    values: &mut HashMap<String, serde_json::Value>,
    manifest: &TemplateManifest,
    item_separator: &str,
) {
    let mut name_counts: HashMap<&str, usize> = HashMap::new();
    for field in &manifest.fields {
        *name_counts.entry(field.name.as_str()).or_default() += 1;
    }
    for _ in 0..manifest.fields.len().max(1) {
        let mut changed = false;
        for field in manifest
            .fields
            .iter()
            .filter(|field| has_configured_reference(field))
        {
            let Some(reference) = field.reference.as_ref() else {
                continue;
            };
            let source_key = if reference.source_mode == "semantic" {
                reference.source_semantic_key.trim()
            } else {
                reference.source_field.trim()
            };
            let Some(source) = values.get(source_key).cloned() else {
                continue;
            };
            let resolved_str =
                reference_display_value(&source, reference.source_index, item_separator);
            let resolved = serde_json::Value::String(resolved_str);
            if values.get(&field.id) != Some(&resolved) {
                values.insert(field.id.clone(), resolved.clone());
                if !field.name.is_empty() && name_counts.get(field.name.as_str()) == Some(&1) {
                    values.insert(field.name.clone(), resolved);
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

fn generate_filename(
    pattern: &str,
    values: &HashMap<String, serde_json::Value>,
    manifest: &TemplateManifest,
    index: usize,
) -> String {
    render_filename(pattern, values, manifest, index)
}

fn unique_output_path(dir: &Path, filename: &str) -> PathBuf {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    crate::util::fs::unique_output_path(dir, stem, "docx")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_field(id: &str, ftype: &str) -> TemplateField {
        TemplateField {
            id: id.to_string(),
            name: id.to_string(),
            label: id.to_string(),
            field_type: ftype.to_string(),
            ..Default::default()
        }
    }

    fn test_manifest(fields: Vec<TemplateField>) -> TemplateManifest {
        TemplateManifest {
            format_version: 2,
            template: super::super::TemplateMeta {
                id: "t0".to_string(),
                name: "test".to_string(),
                created: String::new(),
                updated: String::new(),
            },
            fields,
            filename_template: None,
        }
    }

    fn single_cell_value(field: &TemplateField, cell: calamine::Data) -> serde_json::Value {
        let manifest = test_manifest(vec![field.clone()]);
        let col_map: Vec<(usize, &TemplateField, BatchColumnKind)> =
            vec![(0, &manifest.fields[0], BatchColumnKind::Value)];
        let values = build_row_values(&[cell], &col_map, &manifest);
        values
            .get(&field.id)
            .cloned()
            .unwrap_or(serde_json::Value::Null)
    }

    #[test]
    fn filename_literal_separators_are_not_duplicated() {
        let fields = vec![test_field("请求人", "text"), test_field("受托人", "text")];
        let mut manifest = test_manifest(fields);
        manifest.template.name = "行政裁决所函".to_string();
        manifest.filename_template = Some(super::super::FilenameTemplate {
            separator: "-".to_string(),
            tokens: vec![
                super::super::FilenameToken {
                    id: "1".to_string(),
                    token_type: "preset".to_string(),
                    value: "模板名".to_string(),
                },
                super::super::FilenameToken {
                    id: "2".to_string(),
                    token_type: "literal".to_string(),
                    value: "-".to_string(),
                },
                super::super::FilenameToken {
                    id: "3".to_string(),
                    token_type: "field".to_string(),
                    value: "请求人".to_string(),
                },
                super::super::FilenameToken {
                    id: "4".to_string(),
                    token_type: "literal".to_string(),
                    value: "-".to_string(),
                },
                super::super::FilenameToken {
                    id: "5".to_string(),
                    token_type: "field".to_string(),
                    value: "受托人".to_string(),
                },
            ],
        });
        let values = HashMap::from([
            (
                "请求人".to_string(),
                serde_json::Value::String("隆基绿能".to_string()),
            ),
            (
                "受托人".to_string(),
                serde_json::Value::String("吕晗律师".to_string()),
            ),
        ]);

        assert_eq!(
            generate_filename("", &values, &manifest, 1),
            "行政裁决所函-隆基绿能-吕晗律师.docx"
        );
    }

    #[test]
    fn filename_value_tokens_match_preview_without_hidden_separator() {
        let fields = vec![test_field("请求人", "text")];
        let mut manifest = test_manifest(fields);
        manifest.template.name = "所函".to_string();
        manifest.filename_template = Some(super::super::FilenameTemplate {
            separator: "-".to_string(),
            tokens: vec![
                super::super::FilenameToken {
                    id: "1".to_string(),
                    token_type: "preset".to_string(),
                    value: "模板名".to_string(),
                },
                super::super::FilenameToken {
                    id: "2".to_string(),
                    token_type: "field".to_string(),
                    value: "请求人".to_string(),
                },
            ],
        });
        let values = HashMap::from([(
            "请求人".to_string(),
            serde_json::Value::String("甲公司".to_string()),
        )]);

        assert_eq!(
            generate_filename("", &values, &manifest, 1),
            "所函甲公司.docx"
        );
    }

    #[test]
    fn checkbox_truth_table_includes_cn_check_marks() {
        let field = test_field("c", "checkbox");
        // "√" 与 "☒"（带叉勾选框）均为勾选，与 scan.rs CHECKBOX_CHARS 对齐
        for checked in ["√", "☒", "☑", "✓", "✔", "是", "true", "1", "yes"] {
            assert_eq!(
                single_cell_value(&field, calamine::Data::String(checked.to_string())),
                serde_json::Value::Bool(true),
                "{checked} 应判定为勾选"
            );
        }
        for unchecked in ["☐", "□", "否", "false", ""] {
            assert_eq!(
                single_cell_value(&field, calamine::Data::String(unchecked.to_string())),
                serde_json::Value::Bool(false),
                "{unchecked} 应判定为未勾选"
            );
        }
    }

    #[test]
    fn batch_party_values_keep_per_item_suffixes_in_a_separate_column() {
        let mut field = test_field("lawyers", "party_list");
        field.name = "律师".to_string();
        field.mark_refs = vec![
            super::super::TemplateMarkRef {
                optional_rule: Some(super::super::OptionalFieldRule {
                    enabled: true,
                    remove_empty_suffix: "律师".to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            },
            super::super::TemplateMarkRef {
                optional_rule: Some(super::super::OptionalFieldRule {
                    enabled: true,
                    remove_empty_suffix: "实习律师".to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        ];
        let manifest = test_manifest(vec![field]);
        let columns = vec![
            (0, &manifest.fields[0], BatchColumnKind::Value),
            (1, &manifest.fields[0], BatchColumnKind::PartySuffix),
        ];
        let values = build_row_values(
            &[
                calamine::Data::String("吕晗、李月春".to_string()),
                calamine::Data::String("律师、实习律师".to_string()),
            ],
            &columns,
            &manifest,
        );
        assert_eq!(
            values.get("lawyers"),
            Some(&serde_json::json!([
                { "name": "吕晗", "suffix": "律师" },
                { "name": "李月春", "suffix": "实习律师" }
            ]))
        );
    }

    #[test]
    fn batch_party_values_use_template_suffixes_when_suffix_column_is_empty() {
        let mut field = test_field("lawyers", "party_list");
        field.name = "律师".to_string();
        field.mark_refs = vec![
            super::super::TemplateMarkRef {
                optional_rule: Some(super::super::OptionalFieldRule {
                    enabled: true,
                    remove_empty_suffix: "律师".to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            },
            super::super::TemplateMarkRef {
                optional_rule: Some(super::super::OptionalFieldRule {
                    enabled: true,
                    remove_empty_suffix: "实习律师".to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        ];
        let manifest = test_manifest(vec![field]);
        let columns = vec![
            (0, &manifest.fields[0], BatchColumnKind::Value),
            (1, &manifest.fields[0], BatchColumnKind::PartySuffix),
        ];
        let values = build_row_values(
            &[
                calamine::Data::String("吕晗、李月春".to_string()),
                calamine::Data::Empty,
            ],
            &columns,
            &manifest,
        );
        assert_eq!(
            values.get("lawyers"),
            Some(&serde_json::json!([
                { "name": "吕晗", "suffix": "律师" },
                { "name": "李月春", "suffix": "实习律师" }
            ]))
        );
    }

    #[test]
    fn vertical_continuation_rows_build_one_record_with_multiple_items() {
        let court = test_field("court", "text");
        let mut lawyers = test_field("lawyers", "text");
        lawyers.multiple = true;
        lawyers.repeat_suffix = true;
        lawyers.mark_refs = vec![super::super::TemplateMarkRef {
            optional_rule: Some(super::super::OptionalFieldRule {
                enabled: true,
                remove_empty_suffix: "律师".to_string(),
                default_suffix: Some("律师".to_string()),
                ..Default::default()
            }),
            ..Default::default()
        }];
        let manifest = test_manifest(vec![court, lawyers]);
        let columns = vec![
            (1, &manifest.fields[0], BatchColumnKind::Value),
            (2, &manifest.fields[1], BatchColumnKind::Value),
            (3, &manifest.fields[1], BatchColumnKind::PartySuffix),
        ];
        let rows = vec![
            vec![
                calamine::Data::String("001".into()),
                calamine::Data::String("最高人民法院".into()),
                calamine::Data::String("李月春".into()),
                calamine::Data::String("律师".into()),
            ],
            vec![
                calamine::Data::Empty,
                calamine::Data::Empty,
                calamine::Data::String("吕晗".into()),
                calamine::Data::String("实习律师".into()),
            ],
        ];
        let groups = collect_record_groups(&rows, 0, Some(0), None, &columns);
        assert_eq!(groups, vec![vec![0, 1]]);

        let values = build_group_values(&rows, &groups[0], &columns, &manifest);
        assert_eq!(
            values.get("court"),
            Some(&serde_json::Value::String("最高人民法院".into()))
        );
        assert_eq!(
            values.get("lawyers"),
            Some(&serde_json::json!([
                { "name": "李月春", "suffix": "律师" },
                { "name": "吕晗", "suffix": "实习律师" }
            ]))
        );
    }

    #[test]
    fn instruction_row_is_not_treated_as_the_header() {
        let rows = vec![
            vec![calamine::Data::String(RECORD_ID_META.into())],
            vec![calamine::Data::String(FILL_INSTRUCTION.into())],
            vec![calamine::Data::String(RECORD_ID_COL_LABEL.into())],
        ];
        assert_eq!(sheet_header_row(&rows), 2);
    }

    #[test]
    fn configured_reference_is_resolved_without_an_excel_input_column() {
        let mut source = test_field("requester", "text");
        source.name = "请求人".to_string();
        let mut reference = test_field("principal", "reference");
        reference.name = "委托人".to_string();
        reference.reference = Some(super::super::TemplateFieldReference {
            source_mode: "field".to_string(),
            source_field: "请求人".to_string(),
            source_semantic_key: String::new(),
            source_index: None,
        });
        let manifest = test_manifest(vec![source, reference]);
        let columns = vec![(0, &manifest.fields[0], BatchColumnKind::Value)];
        let values = build_row_values(
            &[calamine::Data::String(
                "西安隆基乐叶光伏科技有限公司".to_string(),
            )],
            &columns,
            &manifest,
        );
        assert_eq!(
            values.get("principal"),
            Some(&serde_json::Value::String(
                "西安隆基乐叶光伏科技有限公司".to_string()
            ))
        );
    }

    #[test]
    fn float_cell_does_not_saturate_to_i64_max() {
        // 超出 i64 精确范围的大浮点不得静默饱和成 i64::MAX
        assert_eq!(
            cell_to_string(&calamine::Data::Float(1e20)),
            "100000000000000000000"
        );
        // 2^53 边界仍按整数输出（无 ".0" 后缀）
        assert_eq!(
            cell_to_string(&calamine::Data::Float(9_007_199_254_740_992.0)),
            "9007199254740992"
        );
        assert_eq!(cell_to_string(&calamine::Data::Float(42.0)), "42");
        assert_eq!(cell_to_string(&calamine::Data::Float(-42.0)), "-42");
        assert_eq!(cell_to_string(&calamine::Data::Float(3.5)), "3.5");
    }

    #[test]
    fn batch_date_values_apply_field_date_format() {
        let mut field = test_field("d", "date");
        field.date_format = "cn".to_string();
        assert_eq!(
            single_cell_value(&field, calamine::Data::String("2026-08-05".to_string())),
            serde_json::Value::String("2026年8月5日".to_string())
        );
        assert_eq!(
            single_cell_value(&field, calamine::Data::String("2026年8月5日".to_string())),
            serde_json::Value::String("2026年8月5日".to_string())
        );
        assert_eq!(
            single_cell_value(&field, calamine::Data::String("20260805".to_string())),
            serde_json::Value::String("2026年8月5日".to_string())
        );

        field.date_format = "cn_full".to_string();
        assert_eq!(
            single_cell_value(&field, calamine::Data::String("2026-08-05".to_string())),
            serde_json::Value::String("二零二六年八月五日".to_string())
        );

        field.date_format = "iso".to_string();
        assert_eq!(
            single_cell_value(&field, calamine::Data::String("2026年8月5日".to_string())),
            serde_json::Value::String("2026-08-05".to_string())
        );

        field.date_format = "en_long".to_string();
        assert_eq!(
            single_cell_value(&field, calamine::Data::String("2026-08-05".to_string())),
            serde_json::Value::String("August 5, 2026".to_string())
        );

        field.date_format = "en_ordinal".to_string();
        assert_eq!(
            single_cell_value(&field, calamine::Data::String("2026-08-05".to_string())),
            serde_json::Value::String("2026 August 5th".to_string())
        );

        field.date_format = "blank".to_string();
        assert_eq!(
            single_cell_value(&field, calamine::Data::String("留空".to_string())),
            serde_json::Value::String("    年  月  日".to_string())
        );
    }

    #[test]
    fn batch_date_values_passthrough_when_unparsable_or_no_format() {
        let mut field = test_field("d", "date");
        field.date_format = "cn".to_string();
        // 无法解析的日期原样透传，不报错
        assert_eq!(
            single_cell_value(&field, calamine::Data::String("待定".to_string())),
            serde_json::Value::String("待定".to_string())
        );
        // 未设置 date_format 时不做格式转换
        field.date_format = String::new();
        assert_eq!(
            single_cell_value(&field, calamine::Data::String("2026年8月5日".to_string())),
            serde_json::Value::String("2026年8月5日".to_string())
        );
    }

    #[test]
    fn skipped_record_does_not_leak_continuation_rows_to_previous_client() {
        let mut f_name = test_field("name", "text");
        f_name.name = "姓名".into();
        let mut f_party = test_field("parties", "party_list");
        f_party.multiple = true;
        let col_map: Vec<(usize, &TemplateField, BatchColumnKind)> = vec![
            (2, &f_name, BatchColumnKind::Value),
            (3, &f_party, BatchColumnKind::Value),
        ];
        let rows = vec![
            vec![], // meta
            vec![], // header
            vec![
                calamine::Data::String("1".into()),
                calamine::Data::String("是".into()),
                calamine::Data::String("客户A".into()),
                calamine::Data::String("A1".into()),
            ],
            vec![
                calamine::Data::String("2".into()),
                calamine::Data::String("否".into()),
                calamine::Data::String("客户B".into()),
                calamine::Data::String("B1".into()),
            ],
            // Continuation row belonging to skipped 客户B (empty record id & empty generate flag)
            vec![
                calamine::Data::Empty,
                calamine::Data::Empty,
                calamine::Data::Empty,
                calamine::Data::String("B2_SECRET".into()),
            ],
            // Non-contiguous duplicate record id "1" later in the sheet must start a separate record
            vec![
                calamine::Data::String("1".into()),
                calamine::Data::String("是".into()),
                calamine::Data::String("客户C".into()),
                calamine::Data::String("C1".into()),
            ],
        ];
        let groups = collect_record_groups(&rows, 2, Some(0), Some(1), &col_map);
        assert_eq!(groups.len(), 2, "must produce 客户A and 客户C as 2 distinct records");
        assert_eq!(groups[0], vec![2], "客户A must NOT absorb skipped 客户B continuation row");
        assert_eq!(groups[1], vec![5], "non-contiguous record id 1 must not merge into 客户A");
    }

    #[test]
    fn validate_blocks_missing_required_column_and_handles_two_row_instruction_sheet() {
        let mut req_field = test_field("case_no", "text");
        req_field.required = true;
        let manifest = TemplateManifest {
            format_version: 2,
            template: crate::docx_template::TemplateMeta {
                id: "t1".into(),
                name: "测试模板".into(),
                created: String::new(),
                updated: String::new(),
            },
            fields: vec![req_field],
            filename_template: None,
        };

        let temp_dir = crate::util::fs::temp_named_path("docsy-batch-val", "dir");
        std::fs::create_dir_all(&temp_dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(temp_dir.clone()).unwrap();

        // 1) Missing required column -> valid_rows must be 0
        let missing_col_xlsx = temp_dir.join("missing.xlsx");
        {
            let mut wb = rust_xlsxwriter::Workbook::new();
            let ws = wb.add_worksheet();
            ws.write_string(0, 0, "__docsy_record_id").unwrap();
            ws.write_string(0, 1, "t1|other|text").unwrap();
            ws.write_string(1, 0, "记录编号").unwrap();
            ws.write_string(1, 1, "其他列").unwrap();
            ws.write_string(2, 0, "1").unwrap();
            ws.write_string(2, 1, "值").unwrap();
            wb.save(&missing_col_xlsx).unwrap();
        }
        let res = validate_imported_xlsx(&manifest, missing_col_xlsx.to_str().unwrap()).unwrap();
        assert!(!res.valid);
        assert_eq!(res.valid_rows, 0, "missing required column must block all rows");

        // 2) 2-row sheet where row 0 is hidden meta & row 1 is #填写说明： must NOT panic
        let two_row_xlsx = temp_dir.join("two_row.xlsx");
        {
            let mut wb = rust_xlsxwriter::Workbook::new();
            let ws = wb.add_worksheet();
            ws.write_string(0, 0, "__docsy_record_id").unwrap();
            ws.write_string(1, 0, "#填写说明：测试").unwrap();
            wb.save(&two_row_xlsx).unwrap();
        }
        assert!(validate_imported_xlsx(&manifest, two_row_xlsx.to_str().unwrap()).is_err());

        // 3) Export with include_sample=false writes NO sample data row
        let clean_export = temp_dir.join("clean_export.xlsx");
        let mut defaults = HashMap::new();
        defaults.insert("case_no".into(), serde_json::json!("SECRET-CASE-999"));
        export_fields_xlsx_with_options(
            &manifest,
            &defaults,
            clean_export.to_str().unwrap(),
            false,
        )
        .unwrap();
        let mut wb: calamine::Xlsx<_> = calamine::open_workbook(&clean_export).unwrap();
        let sheet_name = wb.sheet_names()[0].clone();
        let range = wb.worksheet_range(&sheet_name).unwrap();
        let all_cells: String = range.rows().flatten().map(cell_to_string).collect();
        assert!(
            !all_cells.contains("SECRET-CASE-999"),
            "include_sample=false must never write sample/history values into xlsx"
        );
    }
}
