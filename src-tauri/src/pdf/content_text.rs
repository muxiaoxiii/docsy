use anyhow::{Context, Result};
use lopdf::content::{Content, Operation};
use lopdf::Object;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::{cmap::ToUnicodeCMap, temp_named_path, text_utils::normalize_for_match};

#[derive(Debug, Clone, Default)]
pub(crate) struct PlainTextCleanupPlan {
    pub header_targets: Vec<PlainTextTarget>,
    pub footer_targets: Vec<PlainTextTarget>,
    pub header_zone_mm: f32,
    pub footer_zone_mm: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct PlainTextTarget {
    pub text: String,
    pub normalized_text: String,
    pub page_start: u32,
    pub page_end: u32,
    pub bbox: Option<PlainTextTargetBBox>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PlainTextTargetBBox {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub page: u32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PlainTextCleanupResult {
    pub removed_header: usize,
    pub removed_footer: usize,
    pub diagnostics: Vec<DeleteDiagnostic>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DeleteDiagnostic {
    pub reason: DeleteDiagnosticReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum DeleteDiagnosticReason {
    /// Text could not be reliably decoded (non-standard font lacking ToUnicode)
    /// and was matched/removed via detected bbox fallback.
    #[default]
    BboxFallbackFontUndecodable,
}

impl PlainTextCleanupResult {
    pub(crate) fn removed(&self) -> usize {
        self.removed_header + self.removed_footer
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextRegion {
    Header,
    Footer,
}

/// 2D 变换矩阵 [a b c d e f]，对应 PDF 的六位矩阵（约定与 compress.rs 一致）。
type Matrix = [f64; 6];

/// 单位矩阵：页面内容流入口处的初始 CTM。
const IDENTITY_MATRIX: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// 矩阵复合：先应用 m2，再应用 m1；新 cm / Form Matrix 接在当前 CTM 右侧。
fn mat_mul(m1: Matrix, m2: Matrix) -> Matrix {
    [
        m1[0] * m2[0] + m1[2] * m2[1],
        m1[1] * m2[0] + m1[3] * m2[1],
        m1[0] * m2[2] + m1[2] * m2[3],
        m1[1] * m2[2] + m1[3] * m2[3],
        m1[0] * m2[4] + m1[2] * m2[5] + m1[4],
        m1[1] * m2[4] + m1[3] * m2[5] + m1[5],
    ]
}

/// 用 CTM 把流内局部坐标 (x, y) 变换到页面坐标。
fn transform_point(m: &Matrix, x: f32, y: f32) -> (f32, f32) {
    let (x, y) = (f64::from(x), f64::from(y));
    (
        (m[0] * x + m[2] * y + m[4]) as f32,
        (m[1] * x + m[3] * y + m[5]) as f32,
    )
}

/// 从 cm 算子的 6 个操作数解析矩阵。
fn operands_to_matrix(operands: &[Object]) -> Option<Matrix> {
    if operands.len() != 6 {
        return None;
    }
    let mut m = [0.0f64; 6];
    for (i, operand) in operands.iter().enumerate() {
        m[i] = match operand {
            Object::Integer(value) => *value as f64,
            Object::Real(value) => f64::from(*value),
            _ => return None,
        };
    }
    Some(m)
}

#[derive(Debug, Clone, Default)]
struct TextState {
    in_text: bool,
    x: f32,
    y: f32,
    leading: f32,
    font_name: Option<String>,
}

pub(crate) fn delete_plain_header_footer_to_temp(
    input_path: &str,
    plan: &PlainTextCleanupPlan,
) -> Result<Option<(PathBuf, PlainTextCleanupResult)>> {
    if plan.header_targets.is_empty() && plan.footer_targets.is_empty() {
        return Ok(None);
    }
    let output = temp_named_path("docsy_plain_hf_deleted", "pdf");
    let result = delete_plain_header_footer_file(input_path, &output, plan)?;
    if result.removed() == 0 {
        let _ = std::fs::remove_file(&output);
        return Ok(None);
    }
    Ok(Some((output, result)))
}

fn delete_plain_header_footer_file(
    input_path: &str,
    output_path: &Path,
    plan: &PlainTextCleanupPlan,
) -> Result<PlainTextCleanupResult> {
    let input = Path::new(input_path);
    let index = super::qpdf_stream::QpdfObjectIndex::load(input)?;
    let font_cmaps = super::cmap::load_font_cmaps(input, &index)?;

    // 诊断：记录 target 信息
    for (i, t) in plan.header_targets.iter().enumerate() {
        log::info!(
            "plain_delete.target header[{}]: text={:?} normalized={:?} pages={}-{} bbox={}",
            i,
            t.text,
            t.normalized_text,
            t.page_start,
            t.page_end,
            t.bbox
                .as_ref()
                .map(|b| format!(
                    "({},{} - {},{}) w={} h={}",
                    b.x0, b.y0, b.x1, b.y1, b.width, b.height
                ))
                .unwrap_or_else(|| "null".to_string())
        );
    }
    for (i, t) in plan.footer_targets.iter().enumerate() {
        log::info!(
            "plain_delete.target footer[{}]: text={:?} normalized={:?} pages={}-{} bbox={}",
            i,
            t.text,
            t.normalized_text,
            t.page_start,
            t.page_end,
            t.bbox
                .as_ref()
                .map(|b| format!(
                    "({},{} - {},{}) w={} h={}",
                    b.x0, b.y0, b.x1, b.y1, b.width, b.height
                ))
                .unwrap_or_else(|| "null".to_string())
        );
    }

    let direct_references = index
        .pages()
        .iter()
        .flat_map(|page| page.contents.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut streams =
        super::qpdf_stream::load_editable_streams(input, &direct_references, "删除现有页眉页脚")?;
    let mut seeds = Vec::new();
    for page in index.pages() {
        let has_targets = !active_targets(&plan.header_targets, page.number).is_empty()
            || !active_targets(&plan.footer_targets, page.number).is_empty();
        let geometry = page
            .page_box
            .map(|bounds| visible_page_geometry(bounds, page.rotation, page.user_unit));
        let page_box = geometry.map(|(bounds, _)| bounds);
        if has_targets && page_box.is_none() {
            anyhow::bail!("第 {} 页缺少可解析的页面尺寸，未修改原文件", page.number);
        }
        // Carry CTM and q/Q stack continuously across multi-stream /Contents arrays
        // (e.g. A4-normalized PDFs with `[prefix(q cm), original, suffix(Q)]`).
        let base_ctm = geometry.map(|(_, matrix)| matrix).unwrap_or(IDENTITY_MATRIX);
        let mut running_ctm = base_ctm;
        let mut running_ctm_stack: Vec<Matrix> = Vec::new();
        for content_ref in &page.contents {
            seeds.push(QpdfStreamUsageSeed {
                object_ref: content_ref.clone(),
                page: page.number,
                page_box,
                fonts: page.fonts.clone(),
                xobjects: page.xobjects.clone(),
                ctm: running_ctm,
                depth: 0,
                ancestors: BTreeSet::from([content_ref.clone()]),
            });
            if let Some(stream) = streams.get(content_ref) {
                for op in &stream.operations {
                    match op.operator.as_str() {
                        "q" => running_ctm_stack.push(running_ctm),
                        "Q" => running_ctm = running_ctm_stack.pop().unwrap_or(base_ctm),
                        "cm" => {
                            if let Some(m) = operands_to_matrix(&op.operands) {
                                running_ctm = mat_mul(running_ctm, m);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    let mut usages: BTreeMap<String, Vec<QpdfStreamUsage>> = BTreeMap::new();
    // Deduplicate only identical (object_ref, page, quantized_ctm) placements so a Form XObject
    // invoked twice on the same page with different `cm` (e.g. header + body) is checked at BOTH
    // placements and triggers the shared-stream safety bail instead of silently deleting body text.
    let mut visited: BTreeSet<(String, u32, [i64; 6])> = BTreeSet::new();
    let mut cursor = 0;
    while cursor < seeds.len() {
        let missing = seeds[cursor..]
            .iter()
            .map(|seed| seed.object_ref.clone())
            .filter(|reference| !streams.contains_key(reference))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            streams.extend(super::qpdf_stream::load_editable_streams(
                input,
                &missing,
                "删除现有页眉页脚 Form",
            )?);
        }
        let seed = seeds[cursor].clone();
        cursor += 1;
        if seed.depth >= 128 {
            anyhow::bail!("PDF Form 嵌套超过安全上限，未修改原文件");
        }
        let ctm_key = quantize_matrix(&seed.ctm);
        if !visited.insert((seed.object_ref.clone(), seed.page, ctm_key)) {
            continue;
        }
        let stream = streams
            .get(&seed.object_ref)
            .with_context(|| format!("qpdf 未返回内容流 {}", seed.object_ref))?;
        usages
            .entry(seed.object_ref.clone())
            .or_default()
            .push(QpdfStreamUsage {
                page: seed.page,
                page_box: seed.page_box,
                fonts: seed.fonts.clone(),
                ctm: seed.ctm,
            });
        // 扫描 Do 算子时同步跟踪 q/Q/cm 维护 CTM：进入 Form 前用其 /Matrix
        // 左乘当前 CTM，使嵌套 Form（含页内 cm 平移/缩放）内的文本坐标能
        // 正确换算回页面坐标，bbox 兜底匹配才不会丢失。
        let mut ctm = seed.ctm;
        let mut ctm_stack: Vec<Matrix> = Vec::new();
        for operation in &stream.operations {
            match operation.operator.as_str() {
                "q" => ctm_stack.push(ctm),
                "Q" => ctm = ctm_stack.pop().unwrap_or(seed.ctm),
                "cm" => {
                    if let Some(m) = operands_to_matrix(&operation.operands) {
                        ctm = mat_mul(ctm, m);
                    }
                }
                "Do" => {
                    let Some(name) = operation
                        .operands
                        .first()
                        .and_then(|object| object.as_name().ok())
                        .and_then(|name| std::str::from_utf8(name).ok())
                    else {
                        continue;
                    };
                    let Some(form_ref) = seed
                        .xobjects
                        .get(name)
                        .filter(|reference| index.is_form(reference))
                    else {
                        continue;
                    };
                    if seed.ancestors.contains(form_ref) {
                        continue;
                    }
                    let form_matrix = index.form_matrix(form_ref).unwrap_or(IDENTITY_MATRIX);
                    let mut next_ancestors = seed.ancestors.clone();
                    next_ancestors.insert(form_ref.clone());
                    // Per PDF spec, a Form XObject without its own /Resources inherits the caller's.
                    let (form_fonts, form_xobjects) = if index.form_has_resources(form_ref) {
                        (index.form_fonts(form_ref), index.form_xobjects(form_ref))
                    } else {
                        (seed.fonts.clone(), seed.xobjects.clone())
                    };
                    seeds.push(QpdfStreamUsageSeed {
                        object_ref: form_ref.clone(),
                        page: seed.page,
                        // 坐标经 CTM 换算到页面空间后，比较用的页面范围也应沿用
                        // 页面自身的 box，而不是 Form 的 BBox。
                        page_box: seed.page_box,
                        fonts: form_fonts,
                        xobjects: form_xobjects,
                        ctm: mat_mul(ctm, form_matrix),
                        depth: seed.depth + 1,
                        ancestors: next_ancestors,
                    });
                }
                _ => {}
            }
        }
    }

    let mut result = PlainTextCleanupResult::default();
    let mut changed_streams = BTreeMap::new();
    for (object_ref, stream_usages) in usages {
        let stream = streams
            .get(&object_ref)
            .with_context(|| format!("qpdf 未返回内容流 {object_ref}"))?;
        let original = encoded_operations(&stream.operations)?;
        let mut desired_operations = None;
        let mut desired_bytes = None;
        let mut changed = false;
        for usage in &stream_usages {
            let header_targets = active_targets(&plan.header_targets, usage.page);
            let footer_targets = active_targets(&plan.footer_targets, usage.page);
            let Some(page_box) = usage.page_box else {
                if header_targets.is_empty() && footer_targets.is_empty() {
                    continue;
                }
                anyhow::bail!("第 {} 页引用的内容流缺少坐标范围，未修改原文件", usage.page);
            };
            let page_plan = PagePlainTextPlan {
                header_targets,
                footer_targets,
                header_zone_pt: mm_to_pt(plan.header_zone_mm.max(1.0)),
                footer_zone_pt: mm_to_pt(plan.footer_zone_mm.max(1.0)),
                page_box,
            };
            let local_cmaps = local_font_cmaps(&usage.fonts, &font_cmaps);
            let local_standard_fonts = local_standard_font_names(&usage.fonts, &index);
            let (filtered, usage_result) = filter_page_operations_with_fonts(
                &stream.operations,
                &page_plan,
                usage.page,
                &local_cmaps,
                &local_standard_fonts,
                &usage.ctm,
            );
            let bytes = encoded_operations(&filtered)?;
            if let Some(expected) = desired_bytes.as_ref() {
                if expected != &bytes {
                    anyhow::bail!(
                        "现有页眉页脚位于多页共享内容流中，但只在部分引用页命中；为避免修改未选页面，原文件已保留"
                    );
                }
            } else {
                desired_bytes = Some(bytes.clone());
                desired_operations = Some(filtered);
            }
            if bytes != original {
                changed = true;
                result.removed_header += usage_result.removed_header;
                result.removed_footer += usage_result.removed_footer;
                result.diagnostics.extend(usage_result.diagnostics);
            }
        }
        if changed {
            let mut edited = stream.clone();
            edited.operations = desired_operations.unwrap_or_else(|| stream.operations.clone());
            remove_unused_fallback_font_resource(&mut edited);
            changed_streams.insert(object_ref, edited);
        }
    }
    if result.removed() == 0 {
        return Ok(result);
    }
    super::qpdf_stream::update_streams(input, output_path, &changed_streams, "现有页眉页脚")?;
    Ok(result)
}

#[derive(Debug, Clone)]
struct QpdfStreamUsageSeed {
    object_ref: String,
    page: u32,
    page_box: Option<PageBox>,
    fonts: BTreeMap<String, String>,
    xobjects: BTreeMap<String, String>,
    /// 该流入口处累积的 CTM（含外层 cm 与 Form /Matrix），用于把流内
    /// 文本坐标换算回页面坐标。
    ctm: Matrix,
    depth: usize,
    ancestors: BTreeSet<String>,
}

fn quantize_matrix(m: &Matrix) -> [i64; 6] {
    [
        (m[0] * 1000.0).round() as i64,
        (m[1] * 1000.0).round() as i64,
        (m[2] * 1000.0).round() as i64,
        (m[3] * 1000.0).round() as i64,
        (m[4] * 100.0).round() as i64,
        (m[5] * 100.0).round() as i64,
    ]
}

fn local_standard_font_names(
    fonts: &BTreeMap<String, String>,
    index: &super::qpdf_stream::QpdfObjectIndex,
) -> BTreeSet<String> {
    fonts
        .iter()
        .filter_map(|(name, reference)| {
            index
                .is_standard_single_byte_font(reference)
                .then(|| name.clone())
        })
        .collect()
}

#[derive(Debug, Clone)]
struct QpdfStreamUsage {
    page: u32,
    page_box: Option<PageBox>,
    fonts: BTreeMap<String, String>,
    ctm: Matrix,
}

fn local_font_cmaps(
    fonts: &BTreeMap<String, String>,
    all_cmaps: &BTreeMap<String, ToUnicodeCMap>,
) -> BTreeMap<String, ToUnicodeCMap> {
    fonts
        .iter()
        .filter_map(|(name, reference)| {
            all_cmaps
                .get(reference)
                .cloned()
                .map(|cmap| (name.clone(), cmap))
        })
        .collect()
}

// Page text and detection bboxes must share visible, rotated CropBox space.
fn visible_page_geometry(
    value: super::qpdf_stream::QpdfBox,
    rotation: i64,
    unit: f32,
) -> (PageBox, Matrix) {
    let (x0, y0, x1, y1) = (
        f64::from(value.x0),
        f64::from(value.y0),
        f64::from(value.x1),
        f64::from(value.y1),
    );
    let (width, height) = ((x1 - x0).abs() as f32, (y1 - y0).abs() as f32);
    let (w, h, matrix) = match rotation.rem_euclid(360) {
        90 => (height, width, [0., -1., 1., 0., -y0, x1]),
        180 => (width, height, [-1., 0., 0., -1., x1, y1]),
        270 => (height, width, [0., 1., -1., 0., y1, -x0]),
        _ => (width, height, [1., 0., 0., 1., -x0, -y0]),
    };
    (
        PageBox {
            width: w * unit,
            min_y: 0.,
            max_y: h * unit,
        },
        matrix.map(|v| v * f64::from(unit)),
    )
}

fn encoded_operations(operations: &[Operation]) -> Result<Vec<u8>> {
    Content {
        operations: operations.to_vec(),
    }
    .encode()
    .context("编码 PDF 内容流失败")
}

fn remove_unused_fallback_font_resource(stream: &mut super::qpdf_stream::QpdfEditableStream) {
    if operations_use_font(&stream.operations, b"FCJKFallback") {
        return;
    }
    let Some(dictionary) = stream.dictionary.as_object_mut() else {
        return;
    };
    let Some(resources) = dictionary
        .get_mut("/Resources")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    let Some(fonts) = resources
        .get_mut("/Font")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    fonts.remove("/FCJKFallback");
}

fn operations_use_font(operations: &[Operation], font_name: &[u8]) -> bool {
    operations.iter().any(|operation| {
        operation.operator == "Tf"
            && operation
                .operands
                .first()
                .and_then(|object| object.as_name().ok())
                == Some(font_name)
    })
}

struct PagePlainTextPlan<'a> {
    header_targets: Vec<&'a PlainTextTarget>,
    footer_targets: Vec<&'a PlainTextTarget>,
    header_zone_pt: f32,
    footer_zone_pt: f32,
    page_box: PageBox,
}

#[derive(Debug, Clone, Copy)]
struct PageBox {
    width: f32,
    min_y: f32,
    max_y: f32,
}

fn active_targets(targets: &[PlainTextTarget], page_number: u32) -> Vec<&PlainTextTarget> {
    targets
        .iter()
        .filter(|target| {
            let start = target.page_start.max(1);
            let end = target.page_end.max(start);
            page_number >= start && page_number <= end
        })
        .collect()
}

#[cfg(test)]
fn filter_page_operations(
    operations: &[Operation],
    plan: &PagePlainTextPlan,
    page_number: u32,
) -> (Vec<Operation>, PlainTextCleanupResult) {
    filter_page_operations_with_cmaps(
        operations,
        plan,
        page_number,
        &BTreeMap::new(),
        &IDENTITY_MATRIX,
    )
}

#[cfg(test)]
fn filter_page_operations_with_cmaps(
    operations: &[Operation],
    plan: &PagePlainTextPlan,
    page_number: u32,
    font_cmaps: &BTreeMap<String, ToUnicodeCMap>,
    ctm: &Matrix,
) -> (Vec<Operation>, PlainTextCleanupResult) {
    filter_page_operations_with_fonts(
        operations,
        plan,
        page_number,
        font_cmaps,
        &BTreeSet::new(),
        ctm,
    )
}

fn filter_page_operations_with_fonts(
    operations: &[Operation],
    plan: &PagePlainTextPlan,
    page_number: u32,
    font_cmaps: &BTreeMap<String, ToUnicodeCMap>,
    standard_fonts: &BTreeSet<String>,
    ctm: &Matrix,
) -> (Vec<Operation>, PlainTextCleanupResult) {
    let mut output = Vec::with_capacity(operations.len());
    let mut result = PlainTextCleanupResult::default();
    let mut state = TextState::default();
    let mut current_ctm = *ctm;
    // Save/restore CTM, font_name, and leading across `q`/`Q` per ISO 32000-1 Table 52.
    let mut graphics_stack: Vec<(Matrix, Option<String>, f32)> = Vec::new();
    let mut text_line_matrix = IDENTITY_MATRIX;

    for operation in operations {
        match operation.operator.as_str() {
            "q" => graphics_stack.push((current_ctm, state.font_name.clone(), state.leading)),
            "Q" => {
                if let Some((saved_ctm, saved_font, saved_leading)) = graphics_stack.pop() {
                    current_ctm = saved_ctm;
                    state.font_name = saved_font;
                    state.leading = saved_leading;
                } else {
                    current_ctm = *ctm;
                }
            }
            "cm" => if let Some(matrix) = operands_to_matrix(&operation.operands) {
                current_ctm = mat_mul(current_ctm, matrix);
            },
            "BT" => text_line_matrix = IDENTITY_MATRIX,
            "Tm" => {
                if let Some(matrix) = operands_to_matrix(&operation.operands) {
                    text_line_matrix = matrix;
                }
            }
            "Td" | "TD" => {
                if let (Some(tx), Some(ty)) = (
                    number_operand(operation, 0),
                    number_operand(operation, 1),
                ) {
                    text_line_matrix = mat_mul(
                        text_line_matrix,
                        [1.0, 0.0, 0.0, 1.0, f64::from(tx), f64::from(ty)],
                    );
                }
            }
            "T*" | "'" | "\"" => {
                text_line_matrix = mat_mul(
                    text_line_matrix,
                    [1.0, 0.0, 0.0, 1.0, 0.0, f64::from(-state.leading)],
                );
            }
            _ => {}
        }

        update_text_state_before_show(&mut state, operation);
        let shown_text = shown_text_with_cmaps(operation, &state, font_cmaps);
        // Use the full 6-element text line matrix (preserving Tm scale/rotation) composed with CTM.
        let (page_x, page_y) = transform_point(
            &current_ctm,
            text_line_matrix[4] as f32,
            text_line_matrix[5] as f32,
        );
        let page_state = TextState {
            x: page_x,
            y: page_y,
            ..state.clone()
        };
        let mut remove_region = None;
        if let Some(text) = shown_text.as_deref() {
            // 文本匹配：必须在 zone 内 + 文本内容匹配
            let in_header_zone = is_in_header_zone(page_state.y, plan);
            let in_footer_zone = is_in_footer_zone(page_state.y, plan);
            if in_header_zone && matches_any_target_by_text(text, &plan.header_targets) {
                remove_region = Some(TextRegion::Header);
            } else if in_footer_zone && matches_any_target_by_text(text, &plan.footer_targets) {
                remove_region = Some(TextRegion::Footer);
            }
            // 诊断：记录前2页文本操作的匹配情况
            if page_number <= 2 && !plan.header_targets.is_empty() {
                log::info!(
                    "plain_delete.match page={} y={:.1} in_header={} in_footer={} text={:?} matched={:?}",
                    page_number, page_state.y, in_header_zone, in_footer_zone,
                    text.chars().take(20).collect::<String>(),
                    remove_region
                );
            }
        }
        // Only allow bbox fallback when text could NOT be decoded reliably
        // (no ToUnicode CMap AND not a standard single-byte PDF font such as WinAnsi/MacRoman).
        // Never blindly delete text decoded through a ToUnicode CMap or standard font when its content does not match.
        let reliably_decoded = shown_text.is_some()
            && state.font_name.as_deref().is_some_and(|font_name| {
                font_cmaps.contains_key(font_name) || standard_fonts.contains(font_name)
            });
        if remove_region.is_none()
            && !reliably_decoded
            && matches!(operation.operator.as_str(), "Tj" | "TJ" | "'" | "\"")
        {
            let page_h = plan.page_box.max_y;
            let header_by_bbox = is_in_header_zone(page_state.y, plan)
                && matches_any_target_by_bbox(&page_state, &plan.header_targets, page_number, page_h);
            let footer_by_bbox = !header_by_bbox
                && is_in_footer_zone(page_state.y, plan)
                && matches_any_target_by_bbox(&page_state, &plan.footer_targets, page_number, page_h);
            if header_by_bbox {
                remove_region = Some(TextRegion::Header);
                result.diagnostics.push(DeleteDiagnostic {
                    reason: DeleteDiagnosticReason::BboxFallbackFontUndecodable,
                });
            } else if footer_by_bbox {
                remove_region = Some(TextRegion::Footer);
                result.diagnostics.push(DeleteDiagnostic {
                    reason: DeleteDiagnosticReason::BboxFallbackFontUndecodable,
                });
            }
        }
        match remove_region {
            Some(region) => {
                match region {
                    TextRegion::Header => result.removed_header += 1,
                    TextRegion::Footer => result.removed_footer += 1,
                }
                // Preserve implicit line-move / spacing side effects of `'` and `"` operators
                // so subsequent relative-positioned text lines do not shift upward.
                if operation.operator == "'" {
                    output.push(Operation::new("T*", Vec::new()));
                } else if operation.operator == "\"" {
                    if let Some(aw) = operation.operands.first().cloned() {
                        output.push(Operation::new("Tw", vec![aw]));
                    }
                    if let Some(ac) = operation.operands.get(1).cloned() {
                        output.push(Operation::new("Tc", vec![ac]));
                    }
                    output.push(Operation::new("T*", Vec::new()));
                }
            }
            None => output.push(operation.clone()),
        }
        update_text_state_after_show(&mut state, operation);
    }

    (output, result)
}

fn update_text_state_before_show(state: &mut TextState, operation: &Operation) {
    match operation.operator.as_str() {
        "BT" => {
            state.in_text = true;
            state.x = 0.0;
            state.y = 0.0;
        }
        "ET" => {
            state.in_text = false;
        }
        "Td" => {
            if let (Some(tx), Some(ty)) =
                (number_operand(operation, 0), number_operand(operation, 1))
            {
                state.x += tx;
                state.y += ty;
            }
        }
        "TD" => {
            if let (Some(tx), Some(ty)) =
                (number_operand(operation, 0), number_operand(operation, 1))
            {
                state.leading = -ty;
                state.x += tx;
                state.y += ty;
            }
        }
        "Tm" => {
            if let (Some(x), Some(y)) = (number_operand(operation, 4), number_operand(operation, 5))
            {
                state.x = x;
                state.y = y;
            }
        }
        "Tf" => {
            state.font_name = operation
                .operands
                .first()
                .and_then(|object| object.as_name().ok())
                .and_then(|name| std::str::from_utf8(name).ok())
                .map(str::to_string);
        }
        "TL" => {
            if let Some(leading) = number_operand(operation, 0) {
                state.leading = leading;
            }
        }
        "T*" | "'" | "\"" => {
            state.y -= state.leading;
        }
        _ => {}
    }
}

fn update_text_state_after_show(_state: &mut TextState, _operation: &Operation) {}

fn number_operand(operation: &Operation, index: usize) -> Option<f32> {
    match operation.operands.get(index)? {
        Object::Integer(value) => Some(*value as f32),
        Object::Real(value) => Some(*value),
        _ => None,
    }
}

#[cfg(test)]
fn shown_text(operation: &Operation) -> Option<String> {
    shown_text_with_cmaps(operation, &TextState::default(), &BTreeMap::new())
}

fn shown_text_with_cmaps(
    operation: &Operation,
    state: &TextState,
    font_cmaps: &BTreeMap<String, ToUnicodeCMap>,
) -> Option<String> {
    match operation.operator.as_str() {
        "Tj" | "'" => operation
            .operands
            .first()
            .and_then(|object| object_text(object, state, font_cmaps)),
        "\"" => operation
            .operands
            .get(2)
            .and_then(|object| object_text(object, state, font_cmaps)),
        "TJ" => {
            let Object::Array(items) = operation.operands.first()? else {
                return None;
            };
            let mut text = String::new();
            for item in items {
                if matches!(item, Object::String(_, _)) {
                    let part = object_text(item, state, font_cmaps)?;
                    text.push_str(&part);
                }
            }
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        }
        _ => None,
    }
}

fn object_text(
    object: &Object,
    state: &TextState,
    font_cmaps: &BTreeMap<String, ToUnicodeCMap>,
) -> Option<String> {
    let Object::String(bytes, _) = object else {
        return None;
    };
    if let Some(font_name) = state.font_name.as_deref() {
        if let Some(cmap) = font_cmaps.get(font_name) {
            return cmap.decode(bytes);
        }
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|chunk| u16::from_be_bytes([chunk[0], chunk[1]]))
            .collect::<Vec<_>>();
        return String::from_utf16(&units).ok();
    }
    // Ordinary content streams often use PDFDocEncoding or a legacy CJK
    // single-byte encoding even when no ToUnicode CMap is attached. Reuse the
    // artifact decoder here instead of silently treating those strings as
    // undecodable; bbox fallback remains available when it still returns None.
    super::artifacts::decode_pdf_string(object)
}

fn is_in_header_zone(y: f32, plan: &PagePlainTextPlan) -> bool {
    y >= plan.page_box.max_y - plan.header_zone_pt
        && y <= plan.page_box.max_y + 24.0
        && plan.page_box.width > 0.0
}

fn is_in_footer_zone(y: f32, plan: &PagePlainTextPlan) -> bool {
    y >= plan.page_box.min_y - 24.0
        && y <= plan.page_box.min_y + plan.footer_zone_pt
        && plan.page_box.width > 0.0
}

fn matches_any_target_by_text(text: &str, targets: &[&PlainTextTarget]) -> bool {
    targets.iter().any(|target| target_matches(text, target))
}

fn matches_any_target_by_bbox(
    state: &TextState,
    targets: &[&PlainTextTarget],
    page_number: u32,
    page_height: f32,
) -> bool {
    targets
        .iter()
        .any(|target| target_bbox_matches(state, target, page_number, page_height))
}

fn target_matches(text: &str, target: &PlainTextTarget) -> bool {
    let normalized_text = normalize_for_match(text);
    let target_text = normalize_for_match(&target.text);
    let target_normalized = normalize_for_match(&target.normalized_text);
    if !target_text.is_empty() && normalized_text == target_text {
        return true;
    }
    if !target_normalized.is_empty() && normalized_text == target_normalized {
        return true;
    }
    if target_normalized.contains("{page}")
        || target_normalized.contains("{total}")
        || target_normalized.contains("{roman-page}")
        || target_normalized.contains("{range}")
    {
        return placeholder_pattern_matches(&normalized_text, &target_normalized);
    }
    false
}

fn target_bbox_matches(
    state: &TextState,
    target: &PlainTextTarget,
    page_number: u32,
    page_height: f32,
) -> bool {
    let Some(bbox) = target.bbox else {
        return false;
    };
    if bbox.width <= 0.0 || bbox.height <= 0.0 {
        return false;
    }
    let start = target.page_start.max(1);
    let end = target.page_end.max(start);
    if page_number < start || page_number > end {
        return false;
    }
    if bbox.page > 0 {
        if bbox.page < start || bbox.page > end {
            return false;
        }
        if start == end && bbox.page != page_number {
            return false;
        }
    }
    let x_padding = 12.0;
    let y_padding = 8.0;
    // 使用 lopdf 的页面高度（page_height）而非 pdftotext 的 bbox.height
    // 避免 CropBox/MediaBox 不一致导致的坐标偏移
    let height = if page_height > 0.0 {
        page_height
    } else {
        bbox.height
    };
    let pdf_y0 = height - bbox.y1;
    let pdf_y1 = height - bbox.y0;
    state.x >= bbox.x0 - x_padding
        && state.x <= bbox.x1 + x_padding
        && state.y >= pdf_y0 - y_padding
        && state.y <= pdf_y1 + y_padding
}

fn placeholder_pattern_matches(text: &str, pattern: &str) -> bool {
    let mut regex = String::from("^");
    let mut rest = pattern;
    while let Some(index) = rest.find('{') {
        regex.push_str(&regex::escape(&rest[..index]));
        if rest[index..].starts_with("{page}") {
            regex.push_str(r"\d+");
            rest = &rest[index + 6..];
        } else if rest[index..].starts_with("{total}") {
            regex.push_str(r"\d+");
            rest = &rest[index + 7..];
        } else if rest[index..].starts_with("{roman-page}") {
            regex.push_str(r"[IVXLCDMivxlcdm]+");
            rest = &rest[index + 12..];
        } else if rest[index..].starts_with("{range}") {
            regex.push_str(r"\d+\s*/\s*\d+");
            rest = &rest[index + 7..];
        } else {
            regex.push_str("\\{");
            rest = &rest[index + 1..];
        }
    }
    regex.push_str(&regex::escape(rest));
    regex.push('$');
    Regex::new(&regex)
        .map(|re| re.is_match(text))
        .unwrap_or(false)
}

fn mm_to_pt(mm: f32) -> f32 {
    mm * 72.0 / 25.4
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::content::Operation;
    use lopdf::dictionary;
    use lopdf::{Dictionary, Document, Stream};

    #[test]
    fn removes_matching_header_text_in_header_zone() {
        let operations = vec![
            Operation::new("BT", vec![]),
            Operation::new(
                "Tm",
                vec![
                    1.into(),
                    0.into(),
                    0.into(),
                    1.into(),
                    460.into(),
                    812.into(),
                ],
            ),
            Operation::new("Tj", vec![Object::string_literal("Existing Header")]),
            Operation::new("ET", vec![]),
            Operation::new("BT", vec![]),
            Operation::new(
                "Tm",
                vec![
                    1.into(),
                    0.into(),
                    0.into(),
                    1.into(),
                    72.into(),
                    500.into(),
                ],
            ),
            Operation::new("Tj", vec![Object::string_literal("Existing Header")]),
            Operation::new("ET", vec![]),
        ];
        let target = PlainTextTarget {
            text: "Existing Header".to_string(),
            normalized_text: "Existing Header".to_string(),
            page_start: 1,
            page_end: 1,
            bbox: None,
        };
        let plan = PagePlainTextPlan {
            header_targets: vec![&target],
            footer_targets: vec![],
            header_zone_pt: 60.0,
            footer_zone_pt: 60.0,
            page_box: PageBox {
                width: 595.0,
                min_y: 0.0,
                max_y: 842.0,
            },
        };
        let (filtered, result) = filter_page_operations(&operations, &plan, 1);
        assert_eq!(result.removed_header, 1);
        assert_eq!(
            filtered.iter().filter_map(shown_text).collect::<Vec<_>>(),
            vec!["Existing Header".to_string()]
        );
    }

    /// 回归：同一个 `BT ... ET` 里先用绝对/相对定位画页眉页码，紧接着用相对
    /// `Td` 画页脚。删除页眉页码时必须保留前面的定位算子——相对 `Td` 以
    /// 「上一行起点」为基准，删掉 `Td` 或让状态错位都会把后面的页脚/正文
    /// 整体搬走。证据33 就是这样：`294.71 818 Td` 后 `[(2)]TJ`，
    /// 再 `-223.79 -790.08 Td` 画页脚。
    #[test]
    fn removes_header_page_number_without_shifting_following_relative_text() {
        let operations = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec![Object::Name(b"TT0".to_vec()), 10.55.into()]),
            Operation::new("Td", vec![294.71.into(), 818.into()]),
            Operation::new(
                "TJ",
                vec![Object::Array(vec![
                    Object::String(b"2".to_vec(), lopdf::StringFormat::Literal),
                    Object::Real(-2.199),
                    Object::String(b" ".to_vec(), lopdf::StringFormat::Literal),
                ])],
            ),
            Operation::new("Td", vec![(-223.79).into(), (-790.08).into()]),
            Operation::new(
                "TJ",
                vec![Object::Array(vec![
                    Object::String(b"\\".to_vec(), lopdf::StringFormat::Literal),
                    Object::Real(4.995),
                    Object::String(b"\\".to_vec(), lopdf::StringFormat::Literal),
                    Object::Real(5.905),
                    Object::String(b"4161-0388-8997".to_vec(), lopdf::StringFormat::Literal),
                ])],
            ),
            Operation::new("ET", vec![]),
        ];
        let target = PlainTextTarget {
            text: "2".to_string(),
            normalized_text: "{page}".to_string(),
            page_start: 2,
            page_end: 75,
            bbox: None,
        };
        let plan = PagePlainTextPlan {
            header_targets: vec![&target],
            footer_targets: vec![],
            header_zone_pt: 51.0,
            footer_zone_pt: 51.0,
            page_box: PageBox {
                width: 595.22,
                min_y: 0.0,
                max_y: 842.0,
            },
        };
        let (filtered, result) = filter_page_operations(&operations, &plan, 2);
        assert_eq!(result.removed_header, 1);
        // 只删 TJ，两个 Td 都保留。
        assert_eq!(filtered.len(), operations.len() - 1);
        assert!(
            filtered
                .iter()
                .any(|operation| operation.operator == "Td" && operation.operands.len() == 2)
        );
        let shown = filtered.iter().filter_map(shown_text).collect::<Vec<_>>();
        assert!(!shown.iter().any(|value| value.trim() == "2"));
        assert!(shown.iter().any(|value| value.contains("4161-0388-8997")));
        // 相对位移后页脚仍应落在 (70.92, 27.92)：起点与相对量都不能被动过。
        let mut state = TextState::default();
        for operation in &filtered {
            update_text_state_before_show(&mut state, operation);
        }
        assert!((state.x - 70.92).abs() < 0.01, "x={}", state.x);
        assert!((state.y - 27.92).abs() < 0.01, "y={}", state.y);
    }

    #[test]
    fn matches_page_number_placeholder_targets() {
        let target = PlainTextTarget {
            text: "1/20".to_string(),
            normalized_text: "{page}/{total}".to_string(),
            page_start: 1,
            page_end: 20,
            bbox: None,
        };
        assert!(target_matches(" 2 / 20 ", &target));
        assert!(!target_matches("body 2 / 20", &target));
    }

    #[test]
    fn deletes_header_by_detected_bbox_when_text_is_not_decodable() {
        let operations = vec![
            Operation::new("BT", vec![]),
            Operation::new(
                "Tm",
                vec![
                    1.into(),
                    0.into(),
                    0.into(),
                    1.into(),
                    506.into(),
                    808.into(),
                ],
            ),
            Operation::new("Tj", vec![Object::string_literal("encoded-glyphs")]),
            Operation::new("ET", vec![]),
            Operation::new("BT", vec![]),
            Operation::new(
                "Tm",
                vec![
                    1.into(),
                    0.into(),
                    0.into(),
                    1.into(),
                    90.into(),
                    700.into(),
                ],
            ),
            Operation::new("Tj", vec![Object::string_literal("body text")]),
            Operation::new("ET", vec![]),
        ];
        let target = PlainTextTarget {
            text: "测试页眉3".to_string(),
            normalized_text: "测试页眉3".to_string(),
            page_start: 1,
            page_end: 1,
            bbox: Some(PlainTextTargetBBox {
                x0: 505.0,
                y0: 15.0,
                x1: 578.0,
                y1: 35.0,
                page: 1,
                width: 595.0,
                height: 842.0,
            }),
        };
        let plan = PagePlainTextPlan {
            header_targets: vec![&target],
            footer_targets: vec![],
            header_zone_pt: 60.0,
            footer_zone_pt: 60.0,
            page_box: PageBox {
                width: 595.0,
                min_y: 0.0,
                max_y: 842.0,
            },
        };
        let (filtered, result) = filter_page_operations(&operations, &plan, 1);
        assert_eq!(result.removed_header, 1);
        let text = filtered.iter().filter_map(shown_text).collect::<Vec<_>>();
        assert!(!text.iter().any(|value| value == "encoded-glyphs"));
        assert!(text.iter().any(|value| value == "body text"));
    }

    #[test]
    fn decodes_cid_text_with_current_font_tounicode_map() {
        let operations = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec![Object::Name(b"FCID".to_vec()), 12.into()]),
            Operation::new(
                "Tm",
                vec![
                    1.into(),
                    0.into(),
                    0.into(),
                    1.into(),
                    120.into(),
                    812.into(),
                ],
            ),
            Operation::new(
                "Tj",
                vec![Object::String(
                    vec![0, 1, 0, 2],
                    lopdf::StringFormat::Hexadecimal,
                )],
            ),
            Operation::new("ET", vec![]),
        ];
        let target = PlainTextTarget {
            text: "中文".to_string(),
            normalized_text: "中文".to_string(),
            page_start: 1,
            page_end: 1,
            bbox: None,
        };
        let plan = PagePlainTextPlan {
            header_targets: vec![&target],
            footer_targets: vec![],
            header_zone_pt: 60.0,
            footer_zone_pt: 60.0,
            page_box: PageBox {
                width: 595.0,
                min_y: 0.0,
                max_y: 842.0,
            },
        };
        let cmap = ToUnicodeCMap::parse(
            br#"
            1 begincodespacerange <0000> <00ff> endcodespacerange
            2 beginbfchar <0001> <4E2D> <0002> <6587> endbfchar
            "#,
        )
        .unwrap();
        let font_cmaps = BTreeMap::from([(String::from("FCID"), cmap)]);
        let (filtered, result) =
            filter_page_operations_with_cmaps(&operations, &plan, 1, &font_cmaps, &IDENTITY_MATRIX);
        assert_eq!(result.removed_header, 1);
        assert!(filtered.iter().all(|operation| operation.operator != "Tj"));
    }

    #[test]
    fn decodes_pdf_doc_encoding_in_plain_content_streams() {
        let operation = Operation::new(
            "Tj",
            vec![Object::String(
                b"Header \x8dQuoted\x8e".to_vec(),
                lopdf::StringFormat::Literal,
            )],
        );

        assert_eq!(shown_text(&operation), Some("Header “Quoted”".to_string()));
    }

    #[test]
    fn deletes_plain_text_from_pdf_file() {
        let input = temp_named_path("docsy_plain_text_input", "pdf");
        let output = temp_named_path("docsy_plain_text_output", "pdf");
        create_plain_text_test_pdf(&input);
        let plan = PlainTextCleanupPlan {
            header_targets: vec![PlainTextTarget {
                text: "Existing Header".to_string(),
                normalized_text: "Existing Header".to_string(),
                page_start: 1,
                page_end: 1,
                bbox: None,
            }],
            header_zone_mm: 25.0,
            footer_zone_mm: 25.0,
            ..Default::default()
        };
        let result =
            delete_plain_header_footer_file(&input.to_string_lossy(), &output, &plan).unwrap();
        assert_eq!(result.removed_header, 1);
        let doc = Document::load(&output).unwrap();
        let page_id = doc.get_pages().into_values().next().unwrap();
        let content = doc.get_and_decode_page_content(page_id).unwrap();
        let text = content
            .operations
            .iter()
            .filter_map(shown_text)
            .collect::<Vec<_>>();
        assert!(!text.iter().any(|value| value == "Existing Header"));
        assert!(text.iter().any(|value| value == "Body Existing Header"));
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(output);
    }

    #[test]
    fn deletes_plain_text_when_page_box_is_inherited() {
        let input = temp_named_path("docsy_plain_text_inherited_input", "pdf");
        let output = temp_named_path("docsy_plain_text_inherited_output", "pdf");
        create_plain_text_test_pdf_with_inherited_media_box(&input);
        let plan = PlainTextCleanupPlan {
            header_targets: vec![PlainTextTarget {
                text: "Existing Header".to_string(),
                normalized_text: "Existing Header".to_string(),
                page_start: 1,
                page_end: 1,
                bbox: None,
            }],
            header_zone_mm: 25.0,
            footer_zone_mm: 25.0,
            ..Default::default()
        };
        let result =
            delete_plain_header_footer_file(&input.to_string_lossy(), &output, &plan).unwrap();
        assert_eq!(result.removed_header, 1);
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(output);
    }

    #[test]
    fn deletes_confirmed_plain_header_inside_form_xobject() {
        let input = temp_named_path("docsy_plain_form_input", "pdf");
        let output = temp_named_path("docsy_plain_form_output", "pdf");
        create_plain_text_form_test_pdf(&input);
        let plan = PlainTextCleanupPlan {
            header_targets: vec![PlainTextTarget {
                text: "Legacy Docsy Header".to_string(),
                normalized_text: "Legacy Docsy Header".to_string(),
                page_start: 1,
                page_end: 1,
                bbox: None,
            }],
            header_zone_mm: 25.0,
            footer_zone_mm: 25.0,
            ..Default::default()
        };

        let result =
            delete_plain_header_footer_file(&input.to_string_lossy(), &output, &plan).unwrap();

        assert_eq!(result.removed_header, 1);
        let document = Document::load(&output).unwrap();
        assert!(document.objects.values().all(|object| {
            !format!("{object:?}").contains("STSong-Light")
                && object
                    .as_stream()
                    .ok()
                    .and_then(|stream| stream.get_plain_content().ok())
                    .map(|content| {
                        !String::from_utf8_lossy(&content).contains("Legacy Docsy Header")
                    })
                    .unwrap_or(true)
        }));
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(output);
    }

    #[test]
    fn matches_bbox_with_ctm_from_nested_form() {
        // 模拟嵌套 Form：文本在 Form 局部坐标 (460, 112)，外层 CTM 平移
        // (0, 700) 后页面坐标为 (460, 812)，bbox 兜底应命中页眉目标。
        let ctm: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 700.0];
        let operations = vec![
            Operation::new("BT", vec![]),
            Operation::new(
                "Tm",
                vec![
                    1.into(),
                    0.into(),
                    0.into(),
                    1.into(),
                    460.into(),
                    112.into(),
                ],
            ),
            Operation::new("Tj", vec![Object::string_literal("encoded-glyphs")]),
            Operation::new("ET", vec![]),
        ];
        let target = PlainTextTarget {
            text: "嵌套页眉".to_string(),
            normalized_text: "嵌套页眉".to_string(),
            page_start: 1,
            page_end: 1,
            bbox: Some(PlainTextTargetBBox {
                x0: 440.0,
                y0: 20.0,
                x1: 520.0,
                y1: 40.0,
                page: 1,
                width: 595.0,
                height: 842.0,
            }),
        };
        let plan = PagePlainTextPlan {
            header_targets: vec![&target],
            footer_targets: vec![],
            header_zone_pt: 60.0,
            footer_zone_pt: 60.0,
            page_box: PageBox {
                width: 595.0,
                min_y: 0.0,
                max_y: 842.0,
            },
        };
        let (filtered, result) =
            filter_page_operations_with_cmaps(&operations, &plan, 1, &BTreeMap::new(), &ctm);
        assert_eq!(result.removed_header, 1);
        assert!(result
            .diagnostics
            .iter()
            .any(|d| d.reason == DeleteDiagnosticReason::BboxFallbackFontUndecodable));
        assert!(filtered.iter().all(|operation| operation.operator != "Tj"));
    }

    #[test]
    fn deletes_header_by_bbox_inside_nested_form_with_cm() {
        // 回归：页内 cm 平移 400pt -> 中间 Form 的 /Matrix 平移 300pt ->
        // 内层 Form 局部坐标 (460, 112)，合成页面坐标 (460, 812)。
        // 修复前 CTM 未组合，bbox 兜底匹配不上，文本被保守跳过。
        let input = temp_named_path("docsy_plain_nested_form_input", "pdf");
        let output = temp_named_path("docsy_plain_nested_form_output", "pdf");
        create_nested_form_cm_test_pdf(&input);
        let plan = PlainTextCleanupPlan {
            header_targets: vec![PlainTextTarget {
                text: "嵌套页眉".to_string(),
                normalized_text: "嵌套页眉".to_string(),
                page_start: 1,
                page_end: 1,
                bbox: Some(PlainTextTargetBBox {
                    x0: 440.0,
                    y0: 20.0,
                    x1: 520.0,
                    y1: 40.0,
                    page: 1,
                    width: 595.0,
                    height: 842.0,
                }),
            }],
            header_zone_mm: 25.0,
            footer_zone_mm: 25.0,
            ..Default::default()
        };

        let result =
            delete_plain_header_footer_file(&input.to_string_lossy(), &output, &plan).unwrap();

        assert_eq!(result.removed_header, 1);
        let document = Document::load(&output).unwrap();
        assert!(document.objects.values().all(|object| {
            object
                .as_stream()
                .ok()
                .and_then(|stream| stream.get_plain_content().ok())
                .map(|content| !String::from_utf8_lossy(&content).contains("Nested Form Header"))
                .unwrap_or(true)
        }));
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(output);
    }

    #[test]
    fn detects_and_deletes_visible_header_footer_on_rotated_cropped_pages() {
        for rotation in [0_i64, 90, 180, 270] {
            for nested in [false, true] {
                let input = temp_named_path("docsy_rotated_hf_input", "pdf");
                let output = temp_named_path("docsy_rotated_hf_output", "pdf");
                create_plain_text_test_pdf(&input);
                let mut doc = Document::load(&input).unwrap();
                let page_id = *doc.get_pages().values().next().unwrap();
                let resources = doc
                    .get_dictionary(page_id)
                    .unwrap()
                    .get(b"Resources")
                    .unwrap()
                    .clone();
                let mut ops = Content::decode(&doc.get_page_content(page_id))
                    .unwrap()
                    .operations;
                ops.extend(
                    Content::decode(b"BT /F1 12 Tf 1 0 0 1 280 20 Tm (492) Tj ET")
                        .unwrap()
                        .operations,
                );
                let (raw_w, raw_h) = if matches!(rotation, 90 | 270) {
                    (842., 595.)
                } else {
                    (595., 842.)
                };
                let (x0, y0, x1, y1) = (10., 20., 10. + raw_w, 20. + raw_h);
                let inverse: Matrix = match rotation {
                    90 => [0., 1., -1., 0., x1, y0],
                    180 => [-1., 0., 0., -1., x1, y1],
                    270 => [0., -1., 1., 0., x0, y1],
                    _ => [1., 0., 0., 1., x0, y0],
                };
                let cm = |m: Matrix| {
                    Operation::new(
                        "cm",
                        m.into_iter().map(|v| Object::Real(v as f32)).collect(),
                    )
                };
                let page_content = if nested {
                    // Form scale/translation must be composed after the page transform.
                    let form = doc.add_object(Stream::new(dictionary! {
                        "Type" => "XObject", "Subtype" => "Form",
                        "BBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                        "Matrix" => vec![0.5.into(), 0.into(), 0.into(), 0.5.into(), 7.into(), 11.into()],
                        "Resources" => resources.clone(),
                    }, Content { operations: ops }.encode().unwrap()));
                    doc.get_dictionary_mut(page_id).unwrap().set(
                        "Resources",
                        dictionary! { "XObject" => dictionary! { "Fx" => form } },
                    );
                    vec![
                        cm(inverse),
                        cm([2., 0., 0., 2., -14., -22.]),
                        Operation::new("Do", vec![Object::Name(b"Fx".to_vec())]),
                    ]
                } else {
                    let mut root = vec![cm(inverse)];
                    root.extend(ops);
                    root
                };
                let content = doc.add_object(Stream::new(
                    dictionary! {},
                    Content {
                        operations: page_content,
                    }
                    .encode()
                    .unwrap(),
                ));
                let unit = if rotation == 180 { 2.0_f32 } else { 1.0_f32 };
                let page = doc.get_dictionary_mut(page_id).unwrap();
                page.set(
                    "MediaBox",
                    vec![
                        0.into(),
                        0.into(),
                        (x1 as f32 + 10.).into(),
                        (y1 as f32 + 20.).into(),
                    ],
                );
                page.set(
                    "CropBox",
                    vec![
                        (x0 as f32).into(),
                        (y0 as f32).into(),
                        (x1 as f32).into(),
                        (y1 as f32).into(),
                    ],
                );
                page.set("Rotate", rotation);
                page.set("UserUnit", Object::Real(unit));
                page.set("Contents", content);
                doc.save(&input).unwrap();
                let args = serde_json::from_value(serde_json::json!({ "inputPath": input, "headerZoneMm": 40, "footerZoneMm": 40, "scanArtifacts": false })).unwrap();
                let detection =
                    serde_json::to_value(super::super::detection::detect(&args).unwrap()).unwrap();
                let page = &detection["pages"][0];
                assert_eq!(page["width"].as_f64().unwrap(), f64::from(595. * unit));
                assert_eq!(page["height"].as_f64().unwrap(), f64::from(842. * unit));
                assert!(
                    page["headers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|line| line["text"].as_str().unwrap().contains("Existing Header")),
                    "{detection}"
                );
                assert!(
                    page["footers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|line| line["text"] == "492"),
                    "{detection}"
                );
                let target = |text: &str| PlainTextTarget {
                    text: text.into(),
                    normalized_text: text.into(),
                    page_start: 1,
                    page_end: 1,
                    bbox: None,
                };
                let plan = PlainTextCleanupPlan {
                    header_targets: vec![target("Existing Header")],
                    footer_targets: vec![target("492")],
                    header_zone_mm: 40.,
                    footer_zone_mm: 40.,
                };
                let removed =
                    delete_plain_header_footer_file(&input.to_string_lossy(), &output, &plan)
                        .unwrap();
                assert_eq!(
                    removed.removed_header, 1,
                    "rotation={rotation}, nested={nested}"
                );
                assert_eq!(
                    removed.removed_footer, 1,
                    "rotation={rotation}, nested={nested}"
                );
                let text = crate::external::hidden_command(
                    crate::external::PopplerTool::binary_path_for("pdftotext").unwrap(),
                )
                .arg("-cropbox")
                .arg(&output)
                .arg("-")
                .output()
                .unwrap();
                let text = String::from_utf8_lossy(&text.stdout);
                assert!(text.contains("Body Existing Header"), "{text}");
                assert_eq!(text.matches("Existing Header").count(), 1, "{text}");
                assert!(!text.contains("492"), "{text}");
                let _ = std::fs::remove_file(input);
                let _ = std::fs::remove_file(output);
            }
        }
    }

    fn create_nested_form_cm_test_pdf(path: &Path) {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        // 最内层 Form：局部坐标 (460, 112) 处的文本。
        let inner_form_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            },
            Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new(
                        "Tm",
                        vec![
                            1.into(),
                            0.into(),
                            0.into(),
                            1.into(),
                            460.into(),
                            112.into(),
                        ],
                    ),
                    Operation::new("Tj", vec![Object::string_literal("Nested Form Header")]),
                    Operation::new("ET", vec![]),
                ],
            }
            .encode()
            .unwrap(),
        ));
        // 中间 Form：/Matrix 平移 300pt，再引用内层 Form。
        let middle_form_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Matrix" => vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), 300.into()],
                "Resources" => dictionary! {
                    "XObject" => dictionary! { "Fx2" => inner_form_id },
                },
            },
            Content {
                operations: vec![Operation::new("Do", vec![Object::Name(b"Fx2".to_vec())])],
            }
            .encode()
            .unwrap(),
        ));
        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! { "Fx1" => middle_form_id },
        });
        // 页面内容：q + cm 平移 400pt 后 Do 中间 Form，Q 恢复。
        let page_content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), 400.into()],
                ),
                Operation::new("Do", vec![Object::Name(b"Fx1".to_vec())]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(
            Dictionary::new(),
            page_content.encode().unwrap(),
        ));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(path).unwrap();
    }

    fn create_plain_text_test_pdf(path: &Path) {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! {
                "F1" => font_id,
            },
        });
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 10.into()]),
                Operation::new(
                    "Tm",
                    vec![
                        1.into(),
                        0.into(),
                        0.into(),
                        1.into(),
                        460.into(),
                        812.into(),
                    ],
                ),
                Operation::new("Tj", vec![Object::string_literal("Existing Header")]),
                Operation::new("ET", vec![]),
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 12.into()]),
                Operation::new(
                    "Tm",
                    vec![
                        1.into(),
                        0.into(),
                        0.into(),
                        1.into(),
                        72.into(),
                        500.into(),
                    ],
                ),
                Operation::new("Tj", vec![Object::string_literal("Body Existing Header")]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(path).unwrap();
    }

    fn create_plain_text_form_test_pdf(path: &Path) {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let fallback_font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => "STSong-Light",
            "Encoding" => "UniGB-UCS2-H",
        });
        let form_content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new(
                    "Tm",
                    vec![
                        1.into(),
                        0.into(),
                        0.into(),
                        1.into(),
                        460.into(),
                        812.into(),
                    ],
                ),
                Operation::new("Tj", vec![Object::string_literal("Legacy Docsy Header")]),
                Operation::new("ET", vec![]),
            ],
        };
        let form_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! {
                    "Font" => dictionary! { "FCJKFallback" => fallback_font_id },
                },
            },
            form_content.encode().unwrap(),
        ));
        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! { "Fx1" => form_id },
        });
        let page_content = Content {
            operations: vec![Operation::new("Do", vec![Object::Name(b"Fx1".to_vec())])],
        };
        let content_id = doc.add_object(Stream::new(
            Dictionary::new(),
            page_content.encode().unwrap(),
        ));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog_id);
        doc.save(path).unwrap();
    }

    fn create_plain_text_test_pdf_with_inherited_media_box(path: &Path) {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! {
                "F1" => font_id,
            },
        });
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 10.into()]),
                Operation::new(
                    "Tm",
                    vec![
                        1.into(),
                        0.into(),
                        0.into(),
                        1.into(),
                        460.into(),
                        812.into(),
                    ],
                ),
                Operation::new("Tj", vec![Object::string_literal("Existing Header")]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(path).unwrap();
    }

    #[test]
    fn standard_font_non_matching_text_is_not_deleted_by_bbox_fallback() {
        let operations = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 10.into()]),
            Operation::new(
                "Tm",
                vec![1.into(), 0.into(), 0.into(), 1.into(), 506.into(), 808.into()],
            ),
            Operation::new("Tj", vec![Object::string_literal("Unrelated Body Header")]),
            Operation::new("ET", vec![]),
        ];
        let target = PlainTextTarget {
            text: "Old Header".to_string(),
            normalized_text: "Old Header".to_string(),
            page_start: 1,
            page_end: 5,
            bbox: Some(PlainTextTargetBBox {
                x0: 500.0,
                y0: 15.0,
                x1: 580.0,
                y1: 40.0,
                page: 1,
                width: 595.0,
                height: 842.0,
            }),
        };
        let plan = PagePlainTextPlan {
            header_targets: vec![&target],
            footer_targets: vec![],
            header_zone_pt: 60.0,
            footer_zone_pt: 60.0,
            page_box: PageBox {
                width: 595.0,
                min_y: 0.0,
                max_y: 842.0,
            },
        };
        let standard_fonts = BTreeSet::from(["F1".to_string()]);
        let (filtered, result) = filter_page_operations_with_fonts(
            &operations,
            &plan,
            2,
            &BTreeMap::new(),
            &standard_fonts,
            &IDENTITY_MATRIX,
        );
        assert_eq!(result.removed_header, 0);
        assert_eq!(filtered.len(), operations.len());
    }

    #[test]
    fn placeholder_pattern_supports_roman_and_range() {
        assert!(placeholder_pattern_matches("IV", "{roman-page}"));
        assert!(placeholder_pattern_matches("3/12", "{range}"));
        assert!(!placeholder_pattern_matches("not-a-page", "{roman-page}"));
    }
}
