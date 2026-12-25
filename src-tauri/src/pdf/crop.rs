//! Crop visible page bounds without rasterizing or modifying the original.
use anyhow::{bail, Context, Result};
use lopdf::{Document, Object};
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropArgs {
    input_path: String,
    output_dir: Option<String>,
    pages: Vec<u32>,
    // Normalized bounds in the displayed page, origin at top left.
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    /// 可选目标 PPI（如 200 / 150 / 100 / 72），开启后会在裁剪基础上对高分位图降采样以显著减小体积。
    #[serde(default)]
    target_ppi: Option<u32>,
    /// 可选 JPEG 压缩质量（30 ~ 98），未指定时根据 `target_ppi` 自动匹配。
    #[serde(default)]
    jpeg_quality: Option<u8>,
}

fn raw_bounds(size: &super::page_info::PageSize, a: &CropArgs) -> Result<[f32; 4]> {
    let vals = [a.left, a.top, a.right, a.bottom];
    if vals.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 1.0)
        || a.right - a.left < 0.001
        || a.bottom - a.top < 0.001
    {
        bail!("裁剪区域无效");
    }
    let map = |x: f32, y: f32| match size.rotate.rem_euclid(360) {
        0 => (x, 1.0 - y),
        90 => (y, x),
        180 => (1.0 - x, y),
        270 => (1.0 - y, 1.0 - x),
        _ => (x, 1.0 - y),
    };
    if size.rotate.rem_euclid(90) != 0 {
        bail!("不支持此页面的旋转角度");
    }
    let points = [
        map(a.left, a.top),
        map(a.right, a.top),
        map(a.left, a.bottom),
        map(a.right, a.bottom),
    ];
    let xmin = points.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
    let xmax = points.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
    let ymin = points.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let ymax = points.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
    Ok([
        size.box_x0 + xmin * size.raw_width_pt,
        size.box_y0 + ymin * size.raw_height_pt,
        size.box_x0 + xmax * size.raw_width_pt,
        size.box_y0 + ymax * size.raw_height_pt,
    ])
}

pub fn crop_pdf_pages(args: &CropArgs) -> Result<String> {
    if let Some(ppi) = args.target_ppi {
        if !(50..=600).contains(&ppi) {
            bail!("目标 PPI 必须在 50 ~ 600 之间");
        }
    }
    let input = Path::new(&args.input_path);
    let sizes = super::page_info::get_page_infos(&args.input_path)?;
    if args.pages.is_empty()
        || args
            .pages
            .iter()
            .any(|p| *p == 0 || *p as usize > sizes.len())
    {
        bail!("请选择有效的页面范围");
    }
    let mut doc = Document::load(input).context("无法打开 PDF；加密文件请先解锁")?;
    if doc.is_encrypted() || doc.trailer.get(b"Encrypt").is_ok() {
        bail!("加密文件请先解锁");
    }
    let pages = doc.get_pages();
    for page in &args.pages {
        crate::operations::check_current_cancelled()?;
        let bounds = raw_bounds(&sizes[*page as usize - 1], args)?;
        let page_id = *pages.get(page).context("页面不存在")?;
        let dict = doc.get_object_mut(page_id)?.as_dict_mut()?;
        dict.set(
            "CropBox",
            Object::Array(bounds.iter().map(|v| Object::Real(*v)).collect()),
        );
    }
    let parent = args
        .output_dir
        .as_deref()
        .filter(|v| !v.trim().is_empty())
        .map(Path::new)
        .or_else(|| input.parent())
        .context("无法确定输出目录")?;
    if !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("创建裁剪输出目录失败: {}", parent.display()))?;
    }
    let stem = format!(
        "{}_cropped",
        super::safe_file_stem(
            input
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap_or("document")
        )
    );
    let temp = super::temp_named_path("docsy_crop", "pdf");
    let _temp_guard = crate::util::fs::TempPathGuard::new(temp.clone());
    doc.save(&temp).context("保存裁剪 PDF 失败")?;

    if let Some(ppi) = args.target_ppi {
        let compressed_temp = super::temp_named_path("docsy_crop_ppi", "pdf");
        let _comp_guard = crate::util::fs::TempPathGuard::new(compressed_temp.clone());
        let quality = args
            .jpeg_quality
            .unwrap_or_else(|| {
                if ppi <= 100 {
                    72
                } else if ppi <= 160 {
                    80
                } else if ppi <= 220 {
                    85
                } else {
                    90
                }
            })
            .clamp(30, 98);
        crate::pdf::compress::compress_pdf_with_progress(
            &temp,
            &compressed_temp,
            &crate::pdf::compress::CompressOptions {
                target_dpi: ppi,
                jpeg_quality: quality,
            },
            &mut |_| {},
        )?;
        let path = crate::util::fs::copy_unique_with_stem(&compressed_temp, parent, &stem, "pdf")?;
        return Ok(path.to_string_lossy().to_string());
    }

    let path = crate::util::fs::copy_unique_with_stem(&temp, parent, &stem, "pdf")?;
    Ok(path.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, Document};

    #[test]
    fn crop_preserves_source_and_maps_rotated_visible_page() {
        let dir = crate::util::fs::temp_named_path("docsy_crop_test", "dir");
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let input = dir.join("source.pdf");
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages,
        "MediaBox" => vec![10.into(), 20.into(), 410.into(), 220.into()], "Rotate" => 90 });
        doc.objects.insert(
            pages,
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        doc.save(&input).unwrap();
        let original = std::fs::read(&input).unwrap();
        let args = CropArgs {
            input_path: input.to_string_lossy().into(),
            output_dir: None,
            pages: vec![1],
            left: 0.25,
            top: 0.1,
            right: 0.75,
            bottom: 0.6,
            target_ppi: None,
            jpeg_quality: None,
        };
        let output = crop_pdf_pages(&args).unwrap();
        assert_eq!(std::fs::read(&input).unwrap(), original);
        let result = Document::load(output).unwrap();
        let id = *result.get_pages().get(&1).unwrap();
        let bounds = result
            .get_object(id)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"CropBox")
            .unwrap()
            .as_array()
            .unwrap();
        let values: Vec<f32> = bounds.iter().map(|o| o.as_float().unwrap()).collect();
        for (actual, expected) in values.iter().zip([50.0, 70.0, 250.0, 170.0]) {
            assert!((actual - expected).abs() < 0.001);
        }
    }

    #[test]
    fn crop_with_target_ppi_downsamples_high_dpi_images_and_keeps_crop_box() {
        let dir = crate::util::fs::temp_named_path("docsy_crop_ppi_test", "dir");
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let input = dir.join("high_dpi.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        // 600x600 RGB raw image drawn into 72x72 pt box (600 effective DPI)
        let img_bytes: Vec<u8> = (0..(600 * 600 * 3)).map(|i| (i % 251) as u8).collect();
        let img_stream = lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 600,
                "Height" => 600,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
            },
            img_bytes,
        );
        let img_id = doc.add_object(img_stream);
        let content_stream = lopdf::Stream::new(
            dictionary! {},
            b"q 72 0 0 72 0 0 cm /Im0 Do Q\n".to_vec(),
        );
        let content_id = doc.add_object(content_stream);
        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! { "Im0" => img_id }
        });
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
        doc.objects.insert(
            pages_id,
            dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 }.into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        doc.save(&input).unwrap();

        let in_size = std::fs::metadata(&input).unwrap().len();
        let args = CropArgs {
            input_path: input.to_string_lossy().into(),
            output_dir: Some(dir.display().to_string()),
            pages: vec![1],
            left: 0.1,
            top: 0.1,
            right: 0.9,
            bottom: 0.9,
            target_ppi: Some(72),
            jpeg_quality: Some(75),
        };
        let output = crop_pdf_pages(&args).unwrap();
        let out_size = std::fs::metadata(&output).unwrap().len();
        assert!(out_size < in_size, "expected compressed output {out_size} < {in_size}");

        let out_doc = Document::load(&output).unwrap();
        let out_page = *out_doc.get_pages().get(&1).unwrap();
        let dict = out_doc.get_object(out_page).unwrap().as_dict().unwrap();
        assert!(dict.get(b"CropBox").is_ok());
    }

    #[test]
    #[ignore = "manual crop comparison using a real PDF"]
    fn manual_crop_real_pdf() {
        let args = CropArgs {
            input_path: std::env::var("DOCSY_TEST_CROP_INPUT").unwrap(),
            output_dir: Some(std::env::var("DOCSY_TEST_CROP_OUTPUT").unwrap()),
            pages: vec![1],
            left: 0.1,
            top: 0.1,
            right: 0.9,
            bottom: 0.9,
            target_ppi: None,
            jpeg_quality: None,
        };
        println!("{}", crop_pdf_pages(&args).unwrap());
    }
}
