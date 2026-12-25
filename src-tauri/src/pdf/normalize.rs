use anyhow::{Context, Result};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::path::{Path, PathBuf};

use super::page_info::{get_page_infos, PageSize, A4_HEIGHT_PT, A4_WIDTH_PT};
use super::temp_named_path;

pub fn normalize_pdf_to_a4(
    input: &Path,
    _dpi: u32,
    orientation: &str,
    content_rotation: &str,
    content_margin_mm: f32,
) -> Result<PathBuf> {
    let input_str = input.to_string_lossy().to_string();
    let pages = get_page_infos(&input_str)?;
    let page_count = pages.len() as u32;

    // 大文件：按页段规范化再合并，避免整档 Document::load
    if super::chunked::should_chunk(input, page_count) && page_count > 0 {
        let output = temp_named_path("docsy_a4_normalized", "pdf");
        super::chunked::process_pdf_chunked(
            input,
            &output,
            page_count,
            |chunk_in, chunk_out, _, _, _| {
                normalize_pdf_to_a4_whole(
                    chunk_in,
                    orientation,
                    content_rotation,
                    content_margin_mm,
                    chunk_out,
                )
            },
        )?;
        return Ok(output);
    }

    let mut doc = Document::load(input).context("读取待规范化 PDF 失败")?;
    let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();

    for (idx, page_id) in page_ids.iter().enumerate() {
        let Some(page) = pages.get(idx) else {
            continue;
        };
        let transform = a4_transform(
            page,
            orientation,
            content_rotation,
            mm_to_pt(content_margin_mm),
        );
        normalize_page_content(&mut doc, *page_id, &transform)?;
        normalize_page_annotations(&mut doc, *page_id, &transform)?;
        set_page_box(
            &mut doc,
            *page_id,
            transform.page_w,
            transform.page_h,
            transform.preserve_rotation,
        )?;
    }

    let output = temp_named_path("docsy_a4_normalized", "pdf");
    doc.save(&output).context("写入 A4 规范化 PDF 失败")?;
    // The caller immediately feeds this file into qpdf overlay. Recompressing
    // large scan streams here would decode the same images twice and does not
    // improve coordinate correctness or PDF validity.
    Ok(output)
}

fn normalize_pdf_to_a4_whole(
    input: &Path,
    orientation: &str,
    content_rotation: &str,
    content_margin_mm: f32,
    output: &Path,
) -> Result<()> {
    let input_str = input.to_string_lossy().to_string();
    let pages = get_page_infos(&input_str)?;
    let mut doc = Document::load(input).context("读取待规范化 PDF 失败")?;
    let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
    for (idx, page_id) in page_ids.iter().enumerate() {
        let Some(page) = pages.get(idx) else {
            continue;
        };
        let transform = a4_transform(
            page,
            orientation,
            content_rotation,
            mm_to_pt(content_margin_mm),
        );
        normalize_page_content(&mut doc, *page_id, &transform)?;
        normalize_page_annotations(&mut doc, *page_id, &transform)?;
        set_page_box(
            &mut doc,
            *page_id,
            transform.page_w,
            transform.page_h,
            transform.preserve_rotation,
        )?;
    }
    doc.save(output).context("写入 A4 规范化分段失败")?;
    Ok(())
}

#[derive(Debug, Clone, Copy)]
struct A4Transform {
    page_w: f32,
    page_h: f32,
    matrix: [f32; 6],
    source_clip: [f32; 4],
    preserve_rotation: bool,
}

fn a4_visual_page_size(source: &PageSize, orientation: &str) -> (f32, f32) {
    match orientation {
        "portrait" => (A4_WIDTH_PT, A4_HEIGHT_PT),
        "landscape" => (A4_HEIGHT_PT, A4_WIDTH_PT),
        "preserve" if source.width_pt > source.height_pt => (A4_HEIGHT_PT, A4_WIDTH_PT),
        "preserve" => (A4_WIDTH_PT, A4_HEIGHT_PT),
        _ if source.width_pt > source.height_pt => (A4_HEIGHT_PT, A4_WIDTH_PT),
        _ => (A4_WIDTH_PT, A4_HEIGHT_PT),
    }
}

fn fit_scale(source_w: f32, source_h: f32, page_w: f32, page_h: f32) -> f32 {
    if source_w <= 0.0 || source_h <= 0.0 {
        return 1.0;
    }
    (page_w / source_w).min(page_h / source_h).min(1.0)
}

fn a4_transform(
    source: &PageSize,
    orientation: &str,
    content_rotation: &str,
    content_margin_pt: f32,
) -> A4Transform {
    match content_rotation {
        "auto" | "clockwise" | "counterclockwise" | "180" => {
            rotated_content_transform(source, orientation, content_rotation, content_margin_pt)
        }
        _ => unrotated_content_transform(source, orientation, content_margin_pt),
    }
}

/// Change only the A4 paper size while retaining the page's current visual
/// content orientation. `/Rotate` remains intact; for quarter-turned pages the
/// raw MediaBox is therefore the inverse orientation of the requested visual
/// paper.
fn unrotated_content_transform(
    source: &PageSize,
    orientation: &str,
    content_margin_pt: f32,
) -> A4Transform {
    let (visual_page_w, visual_page_h) = a4_visual_page_size(source, orientation);
    let quarter_turned = matches!(source.rotate.rem_euclid(360), 90 | 270);
    let (page_w, page_h) = if quarter_turned {
        (visual_page_h, visual_page_w)
    } else {
        (visual_page_w, visual_page_h)
    };
    let user_unit = source.user_unit();
    let raw_w = source.raw_width_pt.max(0.0);
    let raw_h = source.raw_height_pt.max(0.0);
    let phys_raw_w = raw_w * user_unit;
    let phys_raw_h = raw_h * user_unit;
    let (safe_w, safe_h) = safe_content_size(page_w, page_h, content_margin_pt);
    let fit = fit_scale(phys_raw_w, phys_raw_h, safe_w, safe_h);
    let scale = user_unit * fit;
    let fit_matrix = [
        scale,
        0.0,
        0.0,
        scale,
        (page_w - raw_w * scale) / 2.0,
        (page_h - raw_h * scale) / 2.0,
    ];
    let origin_matrix = [1.0, 0.0, 0.0, 1.0, -source.box_x0, -source.box_y0];
    A4Transform {
        page_w,
        page_h,
        matrix: multiply_matrix(fit_matrix, origin_matrix),
        source_clip: [source.box_x0, source.box_y0, raw_w, raw_h],
        preserve_rotation: true,
    }
}

fn rotated_content_transform(
    source: &PageSize,
    orientation: &str,
    requested_rotation: &str,
    content_margin_pt: f32,
) -> A4Transform {
    let (page_w, page_h) = a4_visual_page_size(source, orientation);
    let (safe_w, safe_h) = safe_content_size(page_w, page_h, content_margin_pt);
    let rotation = if requested_rotation == "auto" {
        let normal_scale = fit_scale(source.width_pt, source.height_pt, safe_w, safe_h);
        let quarter_scale = fit_scale(source.height_pt, source.width_pt, safe_w, safe_h);
        if quarter_scale > normal_scale + 0.0001 {
            "clockwise"
        } else {
            "none"
        }
    } else {
        requested_rotation
    };
    let quarter_turn = matches!(rotation, "clockwise" | "counterclockwise");
    let (content_w, content_h) = if quarter_turn {
        (source.height_pt, source.width_pt)
    } else {
        (source.width_pt, source.height_pt)
    };
    let scale = fit_scale(content_w, content_h, safe_w, safe_h);
    let fit_matrix = [
        scale,
        0.0,
        0.0,
        scale,
        (page_w - content_w * scale) / 2.0,
        (page_h - content_h * scale) / 2.0,
    ];
    let user_unit = source.user_unit();
    let unit_matrix = [user_unit, 0.0, 0.0, user_unit, 0.0, 0.0];
    let user_rotation = content_rotation_matrix(source.width_pt, source.height_pt, rotation);
    let source_rotation = unrotate_matrix(source);
    let origin_matrix = [1.0, 0.0, 0.0, 1.0, -source.box_x0, -source.box_y0];
    A4Transform {
        page_w,
        page_h,
        matrix: multiply_matrix(
            multiply_matrix(
                multiply_matrix(multiply_matrix(fit_matrix, user_rotation), unit_matrix),
                source_rotation,
            ),
            origin_matrix,
        ),
        source_clip: [
            source.box_x0,
            source.box_y0,
            source.raw_width_pt,
            source.raw_height_pt,
        ],
        preserve_rotation: false,
    }
}

fn safe_content_size(page_w: f32, page_h: f32, requested_margin_pt: f32) -> (f32, f32) {
    let margin = if requested_margin_pt.is_finite() {
        requested_margin_pt.max(0.0)
    } else {
        0.0
    };
    (
        (page_w - margin * 2.0).max(1.0),
        (page_h - margin * 2.0).max(1.0),
    )
}

fn mm_to_pt(value: f32) -> f32 {
    value * 72.0 / 25.4
}

fn content_rotation_matrix(width: f32, height: f32, rotation: &str) -> [f32; 6] {
    match rotation {
        "clockwise" => [0.0, -1.0, 1.0, 0.0, 0.0, width],
        "counterclockwise" => [0.0, 1.0, -1.0, 0.0, height, 0.0],
        "180" => [-1.0, 0.0, 0.0, -1.0, width, height],
        _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    }
}

fn unrotate_matrix(source: &PageSize) -> [f32; 6] {
    match source.rotate.rem_euclid(360) {
        // ISO 32000-1 §7.7.3.3: /Rotate 90 rotates the page 90° clockwise;
        // /Rotate 270 rotates 270° clockwise (90° counterclockwise).
        90 => [0.0, -1.0, 1.0, 0.0, 0.0, source.raw_width_pt],
        180 => [
            -1.0,
            0.0,
            0.0,
            -1.0,
            source.raw_width_pt,
            source.raw_height_pt,
        ],
        270 => [0.0, 1.0, -1.0, 0.0, source.raw_height_pt, 0.0],
        _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    }
}

fn multiply_matrix(left: [f32; 6], right: [f32; 6]) -> [f32; 6] {
    [
        left[0] * right[0] + left[2] * right[1],
        left[1] * right[0] + left[3] * right[1],
        left[0] * right[2] + left[2] * right[3],
        left[1] * right[2] + left[3] * right[3],
        left[0] * right[4] + left[2] * right[5] + left[4],
        left[1] * right[4] + left[3] * right[5] + left[5],
    ]
}

fn normalize_page_content(
    doc: &mut Document,
    page_id: ObjectId,
    transform: &A4Transform,
) -> Result<()> {
    let contents = doc
        .get_object(page_id)
        .context("读取 PDF 页面对象失败")?
        .as_dict()
        .context("PDF 页面对象不是字典")?
        .get(b"Contents")
        .ok()
        .cloned();
    let Some(contents) = contents else {
        return Ok(());
    };

    // /Contents may reference an array, not just a single stream. Nesting that
    // array inside our wrapper makes qpdf's overlay omit the original body.
    // Resolve the container, retaining the original stream references and bytes.
    let items = match contents {
        Object::Reference(id) => match doc.get_object(id).context("读取 PDF 正文内容流失败")?
        {
            Object::Array(items) => items.clone(),
            Object::Stream(_) => vec![Object::Reference(id)],
            Object::Null => vec![],
            _ => anyhow::bail!("PDF 正文引用既不是内容流也不是内容流数组，已停止规范化"),
        },
        Object::Array(items) => items,
        Object::Stream(stream) => vec![Object::Reference(doc.add_object(stream))],
        Object::Null => vec![],
        _ => anyhow::bail!("PDF 正文既不是内容流也不是内容流数组，已停止规范化"),
    };
    let mut originals = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Object::Reference(id) => {
                match doc
                    .get_object(id)
                    .context("读取 PDF 正文数组中的内容流失败")?
                {
                    Object::Stream(_) => originals.push(Object::Reference(id)),
                    Object::Null => {}
                    _ => anyhow::bail!("PDF 正文数组包含非内容流引用，已停止规范化以避免丢失正文"),
                }
            }
            Object::Stream(stream) => originals.push(Object::Reference(doc.add_object(stream))),
            Object::Null => {}
            _ => anyhow::bail!("PDF 正文数组包含非内容流对象，已停止规范化以避免丢失正文"),
        }
    }

    let prefix = Content {
        operations: vec![
            Operation::new("q", vec![]),
            Operation::new(
                "cm",
                vec![
                    pdf_number(transform.matrix[0]),
                    pdf_number(transform.matrix[1]),
                    pdf_number(transform.matrix[2]),
                    pdf_number(transform.matrix[3]),
                    pdf_number(transform.matrix[4]),
                    pdf_number(transform.matrix[5]),
                ],
            ),
            // Enlarging CropBox to A4 must not reveal a neighboring page or
            // bleed hidden by the old CropBox. Clip the source in its own
            // coordinate system after installing the placement transform.
            Operation::new(
                "re",
                transform
                    .source_clip
                    .iter()
                    .map(|v| pdf_number(*v))
                    .collect(),
            ),
            Operation::new("W", vec![]),
            Operation::new("n", vec![]),
        ],
    }
    .encode()
    .context("编码 A4 规范化前置内容流失败")?;
    let suffix = Content {
        operations: vec![Operation::new("Q", vec![])],
    }
    .encode()
    .context("编码 A4 规范化后置内容流失败")?;
    let prefix_id = doc.add_object(Stream::new(Dictionary::new(), prefix));
    let suffix_id = doc.add_object(Stream::new(Dictionary::new(), suffix));

    let mut wrapped = vec![Object::Reference(prefix_id)];
    wrapped.extend(originals);
    wrapped.push(Object::Reference(suffix_id));

    doc.get_object_mut(page_id)
        .context("读取 PDF 页面对象失败")?
        .as_dict_mut()
        .context("PDF 页面对象不是字典")?
        .set("Contents", Object::Array(wrapped));
    Ok(())
}

fn transform_point_f32(matrix: &[f32; 6], x: f32, y: f32) -> (f32, f32) {
    (
        matrix[0] * x + matrix[2] * y + matrix[4],
        matrix[1] * x + matrix[3] * y + matrix[5],
    )
}

fn object_as_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(v) => Some(*v),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn transform_rect_array(values: &mut [Object], matrix: &[f32; 6]) {
    if values.len() < 4 {
        return;
    }
    let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
        object_as_f32(&values[0]),
        object_as_f32(&values[1]),
        object_as_f32(&values[2]),
        object_as_f32(&values[3]),
    ) else {
        return;
    };
    let corners = [
        transform_point_f32(matrix, x0, y0),
        transform_point_f32(matrix, x1, y0),
        transform_point_f32(matrix, x0, y1),
        transform_point_f32(matrix, x1, y1),
    ];
    let min_x = corners.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
    let min_y = corners.iter().map(|c| c.1).fold(f32::INFINITY, f32::min);
    let max_x = corners.iter().map(|c| c.0).fold(f32::NEG_INFINITY, f32::max);
    let max_y = corners.iter().map(|c| c.1).fold(f32::NEG_INFINITY, f32::max);
    values[0] = pdf_number(min_x);
    values[1] = pdf_number(min_y);
    values[2] = pdf_number(max_x);
    values[3] = pdf_number(max_y);
}

fn transform_point_pairs(values: &mut [Object], matrix: &[f32; 6]) {
    for pair in values.chunks_exact_mut(2) {
        if let (Some(x), Some(y)) = (object_as_f32(&pair[0]), object_as_f32(&pair[1])) {
            let (nx, ny) = transform_point_f32(matrix, x, y);
            pair[0] = pdf_number(nx);
            pair[1] = pdf_number(ny);
        }
    }
}

fn transform_annotation_dict(dict: &mut Dictionary, matrix: &[f32; 6]) {
    if let Ok(Object::Array(rect)) = dict.get_mut(b"Rect") {
        transform_rect_array(rect, matrix);
    }
    for key in [b"QuadPoints".as_slice(), b"L".as_slice(), b"Vertices".as_slice()] {
        if let Ok(Object::Array(points)) = dict.get_mut(key) {
            transform_point_pairs(points, matrix);
        }
    }
    if let Ok(Object::Array(ink_list)) = dict.get_mut(b"InkList") {
        for stroke in ink_list {
            if let Object::Array(points) = stroke {
                transform_point_pairs(points, matrix);
            }
        }
    }
}

/// Transform `/Annots` coordinates (`/Rect`, `/QuadPoints`, `/L`, `/Vertices`, `/InkList`)
/// by the same A4 placement matrix applied to `/Contents` so annotations, highlights, links,
/// and signature stamps stay aligned with page content after normalization.
fn normalize_page_annotations(
    doc: &mut Document,
    page_id: ObjectId,
    transform: &A4Transform,
) -> Result<()> {
    let annots_entry = doc
        .get_object(page_id)
        .ok()
        .and_then(|o| o.as_dict().ok())
        .and_then(|d| d.get(b"Annots").ok())
        .cloned();
    let Some(annots_entry) = annots_entry else {
        return Ok(());
    };
    let mut annot_refs: Vec<ObjectId> = Vec::new();
    match annots_entry {
        Object::Array(items) => {
            for item in items {
                if let Object::Reference(id) = item {
                    annot_refs.push(id);
                }
            }
            if let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
                if let Ok(Object::Array(direct_items)) = page_dict.get_mut(b"Annots") {
                    for item in direct_items {
                        if let Object::Dictionary(dict) = item {
                            transform_annotation_dict(dict, &transform.matrix);
                        }
                    }
                }
            }
        }
        Object::Reference(arr_id) => {
            if let Ok(Object::Array(items)) = doc.get_object(arr_id) {
                for item in items {
                    if let Object::Reference(id) = item {
                        annot_refs.push(*id);
                    }
                }
            }
            if let Ok(Object::Array(direct_items)) = doc.get_object_mut(arr_id) {
                for item in direct_items {
                    if let Object::Dictionary(dict) = item {
                        transform_annotation_dict(dict, &transform.matrix);
                    }
                }
            }
        }
        _ => {}
    }
    let mut visited = std::collections::BTreeSet::new();
    for id in annot_refs {
        if !visited.insert(id) {
            continue;
        }
        if let Ok(Object::Dictionary(dict)) = doc.get_object_mut(id) {
            transform_annotation_dict(dict, &transform.matrix);
        }
    }
    Ok(())
}

fn set_page_box(
    doc: &mut Document,
    page_id: ObjectId,
    width: f32,
    height: f32,
    preserve_rotation: bool,
) -> Result<()> {
    let page = doc
        .get_object_mut(page_id)
        .context("读取 PDF 页面对象失败")?
        .as_dict_mut()
        .context("PDF 页面对象不是字典")?;
    let box_object = Object::Array(vec![
        pdf_number(0.0),
        pdf_number(0.0),
        pdf_number(width),
        pdf_number(height),
    ]);
    // qpdf sizes overlay/underlay forms against the destination page boxes.
    // Leaving a source-sized TrimBox/ArtBox/BleedBox while only enlarging the
    // MediaBox and CropBox makes an A4 overlay get scaled back into the old
    // content area. A normalized page must expose one consistent A4 box.
    for name in ["MediaBox", "CropBox", "TrimBox", "BleedBox", "ArtBox"] {
        page.set(name, box_object.clone());
    }
    // Normalized A4 pages express physical pt directly in default user space (UserUnit = 1.0).
    page.remove(b"UserUnit");
    if !preserve_rotation {
        // `/Rotate` is inheritable. Removing a page-local value could expose
        // a rotation from the parent page tree, so forced directions must
        // explicitly reset it.
        page.set("Rotate", 0);
    }
    Ok(())
}

fn pdf_number(value: f32) -> Object {
    Object::Real(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::external::ExternalTool;
    use crate::pdf::header_footer::OverlayTextConfig;
    use crate::pdf::overlay_font::mm_to_pt;
    use crate::pdf::overlay_pdf::build_overlay_pdf;
    use lopdf::dictionary;

    fn page_size(width: f32, height: f32) -> PageSize {
        PageSize {
            width_pt: width,
            height_pt: height,
            raw_width_pt: width,
            raw_height_pt: height,
            box_x0: 0.0,
            box_y0: 0.0,
            rotate: 0,
        }
    }

    #[test]
    fn a4_normalize_does_not_upscale_small_pages() {
        let source = PageSize {
            width_pt: 300.0,
            height_pt: 400.0,
            raw_width_pt: 300.0,
            raw_height_pt: 400.0,
            box_x0: 0.0,
            box_y0: 0.0,
            rotate: 0,
        };
        assert_eq!(
            fit_scale(source.width_pt, source.height_pt, A4_WIDTH_PT, A4_HEIGHT_PT),
            1.0
        );
    }

    #[test]
    fn a4_normalize_scales_down_large_pages() {
        let source = PageSize {
            width_pt: A4_WIDTH_PT * 2.0,
            height_pt: A4_HEIGHT_PT * 2.0,
            raw_width_pt: A4_WIDTH_PT * 2.0,
            raw_height_pt: A4_HEIGHT_PT * 2.0,
            box_x0: 0.0,
            box_y0: 0.0,
            rotate: 0,
        };
        assert!(
            (fit_scale(source.width_pt, source.height_pt, A4_WIDTH_PT, A4_HEIGHT_PT) - 0.5).abs()
                < 0.001
        );
    }

    #[test]
    fn safety_margin_keeps_wide_content_away_from_a4_edges() {
        let margin = mm_to_pt(10.0);
        let source = page_size(A4_WIDTH_PT, 120.0);

        let transform = a4_transform(&source, "portrait", "none", margin);

        let expected_scale = (A4_WIDTH_PT - margin * 2.0) / A4_WIDTH_PT;
        assert!((transform.matrix[0] - expected_scale).abs() < 0.001);
        assert!((transform.matrix[4] - margin).abs() < 0.01);
        assert!(
            (A4_WIDTH_PT - (transform.matrix[4] + source.width_pt * expected_scale) - margin).abs()
                < 0.01
        );
    }

    #[test]
    fn a4_normalize_keeps_rotated_landscape_visual_orientation() {
        let source = PageSize {
            width_pt: 842.0,
            height_pt: 595.0,
            raw_width_pt: 595.0,
            raw_height_pt: 842.0,
            box_x0: 0.0,
            box_y0: 0.0,
            rotate: 90,
        };
        let transform = a4_transform(&source, "preserve", "none", 0.0);

        assert_eq!(
            (transform.page_w, transform.page_h),
            (A4_WIDTH_PT, A4_HEIGHT_PT)
        );
        assert!(transform.preserve_rotation);
        assert!(transform.matrix[1].abs() < f32::EPSILON);
        assert!(transform.matrix[2].abs() < f32::EPSILON);
    }

    #[test]
    fn preserve_mode_keeps_page_rotation_entry() {
        let mut doc = Document::with_version("1.7");
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
            "Rotate" => 90,
        });

        set_page_box(&mut doc, page_id, A4_WIDTH_PT, A4_HEIGHT_PT, true).unwrap();

        let page = doc.get_dictionary(page_id).unwrap();
        assert_eq!(page.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
    }

    #[test]
    fn explicit_content_rotation_resets_page_rotation_entry() {
        let mut doc = Document::with_version("1.7");
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
            "Rotate" => 90,
        });

        set_page_box(&mut doc, page_id, A4_WIDTH_PT, A4_HEIGHT_PT, false).unwrap();

        let page = doc.get_dictionary(page_id).unwrap();
        assert_eq!(page.get(b"Rotate").unwrap().as_i64().unwrap(), 0);
    }

    #[test]
    fn portrait_paper_does_not_rotate_landscape_content_by_default() {
        let source = PageSize {
            width_pt: A4_HEIGHT_PT,
            height_pt: A4_WIDTH_PT,
            raw_width_pt: A4_HEIGHT_PT,
            raw_height_pt: A4_WIDTH_PT,
            box_x0: 0.0,
            box_y0: 0.0,
            rotate: 0,
        };
        let transform = a4_transform(&source, "portrait", "none", 0.0);

        assert_eq!(
            (transform.page_w, transform.page_h),
            (A4_WIDTH_PT, A4_HEIGHT_PT)
        );
        assert!(transform.preserve_rotation);
        assert!(transform.matrix[1].abs() < f32::EPSILON);
        assert!(transform.matrix[2].abs() < f32::EPSILON);
    }

    #[test]
    fn landscape_paper_does_not_rotate_portrait_content_by_default() {
        let source = PageSize {
            width_pt: A4_WIDTH_PT,
            height_pt: A4_HEIGHT_PT,
            raw_width_pt: A4_WIDTH_PT,
            raw_height_pt: A4_HEIGHT_PT,
            box_x0: 0.0,
            box_y0: 0.0,
            rotate: 0,
        };
        let transform = a4_transform(&source, "landscape", "none", 0.0);

        assert_eq!(
            (transform.page_w, transform.page_h),
            (A4_HEIGHT_PT, A4_WIDTH_PT)
        );
        assert!(transform.preserve_rotation);
        assert!(transform.matrix[1].abs() < f32::EPSILON);
        assert!(transform.matrix[2].abs() < f32::EPSILON);
    }

    #[test]
    fn automatic_rotation_is_opt_in_and_uses_the_better_fit() {
        let source = page_size(1000.0, 200.0);

        let transform = a4_transform(&source, "portrait", "auto", 0.0);

        assert!(!transform.preserve_rotation);
        assert!(transform.matrix[1] < 0.0);
        assert!(transform.matrix[2] > 0.0);
    }

    #[test]
    fn explicit_counterclockwise_rotation_is_respected() {
        let source = page_size(1000.0, 200.0);

        let transform = a4_transform(&source, "portrait", "counterclockwise", 0.0);

        assert!(!transform.preserve_rotation);
        assert!(transform.matrix[1] > 0.0);
        assert!(transform.matrix[2] < 0.0);
    }

    #[test]
    fn non_zero_source_origin_is_translated_before_centering() {
        let mut source = page_size(300.0, 400.0);
        source.box_x0 = 18.0;
        source.box_y0 = 24.0;
        let transform = a4_transform(&source, "portrait", "none", 0.0);
        let x = transform.matrix[0] * source.box_x0
            + transform.matrix[2] * source.box_y0
            + transform.matrix[4];
        let y = transform.matrix[1] * source.box_x0
            + transform.matrix[3] * source.box_y0
            + transform.matrix[5];
        assert!((x - (A4_WIDTH_PT - 300.0) / 2.0).abs() < 0.01);
        assert!((y - (A4_HEIGHT_PT - 400.0) / 2.0).abs() < 0.01);
    }

    #[test]
    fn normalization_wraps_original_stream_without_reencoding_it() {
        let mut doc = Document::with_version("1.7");
        let original_bytes = b"q 1 0 0 1 20 30 cm /Original Do Q".to_vec();
        let content_id = doc.add_object(Stream::new(Dictionary::new(), original_bytes.clone()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Contents" => content_id,
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
        });
        let transform = a4_transform(&page_size(300.0, 400.0), "portrait", "none", 0.0);

        normalize_page_content(&mut doc, page_id, &transform).unwrap();

        let page = doc.get_dictionary(page_id).unwrap();
        let contents = page.get(b"Contents").unwrap().as_array().unwrap();
        assert_eq!(contents.len(), 3);
        assert_eq!(contents[1].as_reference().unwrap(), content_id);
        assert_eq!(
            doc.get_object(content_id)
                .unwrap()
                .as_stream()
                .unwrap()
                .content,
            original_bytes
        );

        let prefix_id = contents[0].as_reference().unwrap();
        let prefix = doc.get_object(prefix_id).unwrap().as_stream().unwrap();
        let operations = Content::decode(&prefix.content).unwrap().operations;
        assert_eq!(operations[0].operator, "q");
        assert_eq!(operations[1].operator, "cm");

        let suffix_id = contents[2].as_reference().unwrap();
        let suffix = doc.get_object(suffix_id).unwrap().as_stream().unwrap();
        let operations = Content::decode(&suffix.content).unwrap().operations;
        assert_eq!(operations[0].operator, "Q");
    }

    #[test]
    fn normalization_expands_indirect_content_arrays_without_reencoding() {
        let mut doc = Document::with_version("1.7");
        let original_bytes = [
            b"q\n".to_vec(),
            b"1 0 0 rg 10 20 100 120 re f\n".to_vec(),
            b"Q\n".to_vec(),
        ];
        let ids: Vec<_> = original_bytes
            .iter()
            .map(|bytes| doc.add_object(Stream::new(Dictionary::new(), bytes.clone())))
            .collect();
        let array_id = doc.add_object(Object::Array(
            ids.iter().copied().map(Object::Reference).collect(),
        ));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Contents" => array_id,
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
        });
        let transform = a4_transform(&page_size(300.0, 400.0), "portrait", "none", 10.0);

        normalize_page_content(&mut doc, page_id, &transform).unwrap();

        let contents = doc
            .get_dictionary(page_id)
            .unwrap()
            .get(b"Contents")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(
            contents.len(),
            ids.len() + 2,
            "normalization must expand the indirect array, not nest it"
        );
        for (index, id) in ids.iter().enumerate() {
            assert_eq!(contents[index + 1].as_reference().unwrap(), *id);
            assert_eq!(
                doc.get_object(*id).unwrap().as_stream().unwrap().content,
                original_bytes[index]
            );
        }
    }

    #[test]
    fn normalization_keeps_cropped_out_content_out_of_the_new_margins() {
        if crate::external::PopplerTool::binary_path_for("pdftoppm").is_err() {
            return;
        }
        let input = temp_named_path("docsy_normalize_crop_clip", "pdf");
        let _input_guard = crate::util::fs::TempPathGuard::new(input.clone());
        let mut doc = Document::with_version("1.7");
        let pages = doc.new_object_id();
        let content = doc.add_object(Stream::new(
            Dictionary::new(),
            b"1 0 0 rg 0 0 300 400 re f 0 0 1 rg 300 0 300 400 re f".to_vec(),
        ));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "Resources" => Dictionary::new(),
            "MediaBox" => vec![0.into(), 0.into(), 600.into(), 400.into()],
            "CropBox" => vec![300.into(), 0.into(), 600.into(), 400.into()],
        });
        doc.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            }
            .into(),
        );
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        doc.save(&input).unwrap();

        let normalized = normalize_pdf_to_a4(&input, 200, "portrait", "none", 10.0).unwrap();
        let _normalized_guard = crate::util::fs::TempPathGuard::new(normalized.clone());
        let png = crate::pdf::preview::render_pdf_page_to_png(&normalized, 1, 72).unwrap();
        let _png_guard = crate::util::fs::TempPathGuard::new(png.clone());
        let image = ::image::open(png).unwrap().to_rgb8();
        assert_eq!(
            image.get_pixel(50, 420).0,
            [255, 255, 255],
            "cropped-out neighboring page leaked into the A4 margin"
        );
        assert_eq!(image.get_pixel(300, 420).0, [0, 0, 255]);
    }

    #[test]
    fn normalization_unrotate_preserves_visual_orientation_for_rotate_90_and_270() {
        assert!(
            crate::external::PopplerTool::binary_path_for("pdftoppm").is_ok(),
            "pdftoppm is required for visual orientation verification"
        );
        for rotate in [90_i64, 270_i64] {
            let input = temp_named_path(&format!("docsy_normalize_rot_{rotate}"), "pdf");
            let _input_guard = crate::util::fs::TempPathGuard::new(input.clone());
            let mut doc = Document::with_version("1.7");
            let pages = doc.new_object_id();
            // Red box at raw bottom-left (0..180, 0..180), Blue box at raw top-right (220..400, 420..600)
            let content = doc.add_object(Stream::new(
                Dictionary::new(),
                b"1 0 0 rg 0 0 180 180 re f 0 0 1 rg 220 420 180 180 re f".to_vec(),
            ));
            let page = doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => pages, "Contents" => content,
                "Resources" => Dictionary::new(),
                "MediaBox" => vec![0.into(), 0.into(), 400.into(), 600.into()],
                "Rotate" => rotate,
            });
            doc.objects.insert(
                pages,
                dictionary! {
                    "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
                }
                .into(),
            );
            let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
            doc.trailer.set("Root", root);
            doc.save(&input).unwrap();

            // Render original rotated page as visual ground truth
            let orig_png = crate::pdf::preview::render_pdf_page_to_png(&input, 1, 72).unwrap();
            let _orig_guard = crate::util::fs::TempPathGuard::new(orig_png.clone());
            let orig_img = ::image::open(orig_png).unwrap().to_rgb8();

            let normalized =
                normalize_pdf_to_a4(&input, 200, "landscape", "auto", 0.0).unwrap();
            let _norm_guard = crate::util::fs::TempPathGuard::new(normalized.clone());
            let norm_png =
                crate::pdf::preview::render_pdf_page_to_png(&normalized, 1, 72).unwrap();
            let _norm_png_guard = crate::util::fs::TempPathGuard::new(norm_png.clone());
            let norm_img = ::image::open(norm_png).unwrap().to_rgb8();

            // Helper: sample dominant red/blue corner inside the 600x400 centered content area
            let (nw, nh) = norm_img.dimensions();
            let (ow, oh) = orig_img.dimensions();
            let orig_tl = orig_img.get_pixel(ow / 8, oh / 8).0;
            let orig_br = orig_img.get_pixel(ow * 7 / 8, oh * 7 / 8).0;
            // Content 600x400 centered inside A4 landscape 842x595 => x in [121..721], y in [97..497]
            let norm_tl = norm_img.get_pixel(nw * 22 / 100, nh * 25 / 100).0;
            let norm_br = norm_img.get_pixel(nw * 78 / 100, nh * 75 / 100).0;

            assert_eq!(
                norm_tl, orig_tl,
                "Rotate {rotate}: top-left pixel mismatch (expected {orig_tl:?}, got {norm_tl:?})"
            );
            assert_eq!(
                norm_br, orig_br,
                "Rotate {rotate}: bottom-right pixel mismatch (expected {orig_br:?}, got {norm_br:?})"
            );
        }
    }

    #[test]
    fn normalization_refuses_malformed_contents_instead_of_saving_an_empty_body() {
        let mut doc = Document::with_version("1.7");
        let invalid = doc.add_object(Object::Array(vec![Object::Integer(7)]));
        let page = doc.add_object(dictionary! { "Type" => "Page", "Contents" => invalid });
        let before = doc
            .get_dictionary(page)
            .unwrap()
            .get(b"Contents")
            .unwrap()
            .clone();
        let transform = a4_transform(&page_size(300.0, 400.0), "portrait", "none", 0.0);
        assert!(normalize_page_content(&mut doc, page, &transform).is_err());
        assert_eq!(
            doc.get_dictionary(page).unwrap().get(b"Contents").unwrap(),
            &before
        );
    }

    #[test]
    fn a4_overlay_keeps_body_from_indirect_content_array() {
        if crate::external::QpdfTool.binary_path().is_err() {
            return;
        }
        let input = temp_named_path("docsy_indirect_contents_input", "pdf");
        let _input_guard = crate::util::fs::TempPathGuard::new(input.clone());
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let ids: Vec<_> = [
            b"q\n".as_slice(),
            b"1 0 0 rg 10 20 100 120 re f\n".as_slice(),
            b"Q\n".as_slice(),
        ]
        .iter()
        .map(|bytes| doc.add_object(Stream::new(Dictionary::new(), bytes.to_vec())))
        .collect();
        let array_id = doc.add_object(Object::Array(
            ids.into_iter().map(Object::Reference).collect(),
        ));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "Contents" => array_id,
            "Resources" => Dictionary::new(),
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        doc.save(&input).unwrap();
        let output = temp_named_path("docsy_indirect_contents_overlay", "pdf");
        let job: crate::pdf::header_footer::HeaderFooterJob =
            serde_json::from_value(serde_json::json!({
                "inputPath": input, "outputPath": output, "normalizeA4": true,
                "header": { "text": "HEADER", "region": "header", "fontFamily": "auto" },
            }))
            .unwrap();

        let result = crate::pdf::header_footer::batch_overlay(&[job]).unwrap();
        assert!(result.failed.is_empty(), "{:?}", result.failed);
        assert_eq!(result.results.len(), 1);
        let actual_output = PathBuf::from(&result.results[0].output_path);
        let _output_guard = crate::util::fs::TempPathGuard::new(actual_output.clone());
        let output_doc = Document::load(actual_output).unwrap();
        let page_id = output_doc.get_pages().into_values().next().unwrap();
        let (inline, indirect) = output_doc.get_page_resources(page_id).unwrap();
        let resources: Vec<_> = inline
            .into_iter()
            .chain(
                indirect
                    .iter()
                    .map(|id| output_doc.get_dictionary(*id).unwrap()),
            )
            .collect();
        let mut body_found = false;
        for resource in resources {
            let Ok((_, Object::Dictionary(xobjects))) = resource
                .get(b"XObject")
                .and_then(|object| output_doc.dereference(object))
            else {
                continue;
            };
            for (_, object) in xobjects.iter() {
                let stream = output_doc
                    .get_object(object.as_reference().unwrap())
                    .unwrap()
                    .as_stream()
                    .unwrap();
                let bytes = stream
                    .decompressed_content()
                    .unwrap_or_else(|_| stream.content.clone());
                let operations = Content::decode(&bytes).unwrap().operations;
                body_found |= operations.iter().any(|op| op.operator == "re")
                    && operations.iter().any(|op| op.operator == "f");
            }
        }
        assert!(
            body_found,
            "A4 + page-header processing silently dropped the original body drawing"
        );
    }

    #[test]
    fn normalized_page_dimensions_drive_the_following_overlay_coordinates() {
        if crate::external::QpdfTool.binary_path().is_err() {
            return;
        }
        let input = temp_named_path("docsy_normalize_overlay_input", "pdf");
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tj", vec![Object::string_literal("body text")]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(Dictionary::new(), content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => Dictionary::new(),
            "MediaBox" => vec![18.into(), 24.into(), 318.into(), 424.into()],
            "CropBox" => vec![18.into(), 24.into(), 318.into(), 424.into()],
            "TrimBox" => vec![18.into(), 24.into(), 318.into(), 424.into()],
            "BleedBox" => vec![18.into(), 24.into(), 318.into(), 424.into()],
            "ArtBox" => vec![18.into(), 24.into(), 318.into(), 424.into()],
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
        doc.save(&input).unwrap();

        let normalized = normalize_pdf_to_a4(&input, 200, "portrait", "none", 10.0).unwrap();
        let page_infos = get_page_infos(&normalized.to_string_lossy()).unwrap();
        assert_eq!(page_infos.len(), 1);
        assert!((page_infos[0].width_pt - A4_WIDTH_PT).abs() < 0.1);
        assert!((page_infos[0].height_pt - A4_HEIGHT_PT).abs() < 0.1);
        assert_eq!(page_infos[0].box_x0, 0.0);
        assert_eq!(page_infos[0].box_y0, 0.0);

        let normalized_doc = Document::load(&normalized).unwrap();
        let normalized_page = normalized_doc.get_pages().into_values().next().unwrap();
        let normalized_page_dict = normalized_doc.get_dictionary(normalized_page).unwrap();
        for name in [
            &b"MediaBox"[..],
            &b"CropBox"[..],
            &b"TrimBox"[..],
            &b"BleedBox"[..],
            &b"ArtBox"[..],
        ] {
            let values = normalized_page_dict.get(name).unwrap().as_array().unwrap();
            let number = |object: &Object| match object {
                Object::Real(value) => *value,
                Object::Integer(value) => *value as f32,
                _ => panic!("page box coordinate must be numeric"),
            };
            assert!((number(&values[0]) - 0.0).abs() < 0.1);
            assert!((number(&values[1]) - 0.0).abs() < 0.1);
            assert!((number(&values[2]) - A4_WIDTH_PT).abs() < 0.1);
            assert!((number(&values[3]) - A4_HEIGHT_PT).abs() < 0.1);
        }

        let header = OverlayTextConfig {
            text: "Header".to_string(),
            region: "header".to_string(),
            font_family: "auto".to_string(),
            font_size: 10.0,
            margin_mm: 2.0,
            margin_x_mm: None,
            align: "center".to_string(),
            offset_x_mm: 0.0,
            color: "#000000".to_string(),
            page_start: None,
            page_end: None,
            number_style: String::new(),
            number_offset: 0,
            number_total: None,
            artifact_kind: "HeaderText".to_string(),
            duplex_mode: None,
        };
        let (overlay, _) = build_overlay_pdf(Some(&header), None, &[], &page_infos, 1, 1).unwrap();
        let overlay_path = temp_named_path("docsy_normalize_overlay_layer", "pdf");
        let output_path = temp_named_path("docsy_normalize_overlay_result", "pdf");
        std::fs::write(&overlay_path, &overlay).unwrap();
        let qpdf = crate::external::QpdfTool.binary_path().unwrap();
        let status = crate::external::hidden_command(qpdf)
            .arg(&normalized)
            .arg("--overlay")
            .arg(&overlay_path)
            .arg("--")
            .arg(&output_path)
            .status()
            .unwrap();
        assert!(crate::pdf::qpdf::status_is_success(&status));

        let output_doc = Document::load(&output_path).unwrap();
        let output_page = output_doc.get_pages().into_values().next().unwrap();
        let output_ops = output_doc
            .get_and_decode_page_content(output_page)
            .unwrap()
            .operations;
        let overlay_matrix = output_ops
            .iter()
            .rfind(|operation| operation.operator == "cm")
            .expect("qpdf overlay transform missing");
        let matrix_number = |index: usize| match &overlay_matrix.operands[index] {
            Object::Real(value) => *value,
            Object::Integer(value) => *value as f32,
            _ => panic!("overlay matrix operand must be numeric"),
        };
        assert!((matrix_number(0) - 1.0).abs() < 0.001);
        assert!((matrix_number(3) - 1.0).abs() < 0.001);
        assert!(matrix_number(4).abs() < 0.001);
        assert!(matrix_number(5).abs() < 0.001);

        let overlay_doc = Document::load_mem(&overlay).unwrap();
        let overlay_page = overlay_doc.get_pages().into_values().next().unwrap();
        let operations = overlay_doc
            .get_and_decode_page_content(overlay_page)
            .unwrap()
            .operations;
        let tm = operations.iter().find(|op| op.operator == "Tm").unwrap();
        let y = match &tm.operands[5] {
            Object::Real(value) => *value,
            Object::Integer(value) => *value as f32,
            _ => panic!("expected numeric text position"),
        };
        assert!((y - (A4_HEIGHT_PT - mm_to_pt(2.0))).abs() < 0.1);

        let normalized_ops = normalized_doc
            .get_and_decode_page_content(normalized_page)
            .unwrap()
            .operations;
        assert!(normalized_ops
            .iter()
            .any(|operation| operation.operator == "Tj"));

        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(normalized);
        let _ = std::fs::remove_file(overlay_path);
        let _ = std::fs::remove_file(output_path);
    }

    #[test]
    fn user_unit_with_nonzero_crop_box_centers_in_physical_a4_coordinates() {
        let source = PageSize {
            width_pt: 320.0,
            height_pt: 320.0,
            raw_width_pt: 160.0,
            raw_height_pt: 160.0,
            box_x0: 20.0,
            box_y0: 30.0,
            rotate: 0,
        };
        let transform = a4_transform(&source, "portrait", "none", 0.0);
        assert!((transform.page_w - A4_WIDTH_PT).abs() < 0.01);
        assert!((transform.page_h - A4_HEIGHT_PT).abs() < 0.01);
        // Source box corner (20, 30) in user space (160x160 user units = 320x320 pt)
        // must map to centered physical offset ((595.28 - 320)/2, (841.89 - 320)/2).
        let x0 = transform.matrix[0] * 20.0 + transform.matrix[2] * 30.0 + transform.matrix[4];
        let y0 = transform.matrix[1] * 20.0 + transform.matrix[3] * 30.0 + transform.matrix[5];
        let x1 = transform.matrix[0] * 180.0 + transform.matrix[2] * 190.0 + transform.matrix[4];
        let y1 = transform.matrix[1] * 180.0 + transform.matrix[3] * 190.0 + transform.matrix[5];
        assert!((x0 - (A4_WIDTH_PT - 320.0) / 2.0).abs() < 0.01);
        assert!((y0 - (A4_HEIGHT_PT - 320.0) / 2.0).abs() < 0.01);
        assert!(((x1 - x0) - 320.0).abs() < 0.01);
        assert!(((y1 - y0) - 320.0).abs() < 0.01);
    }
}
