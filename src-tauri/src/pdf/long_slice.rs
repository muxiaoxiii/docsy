//! 长图与长文档智能切片分页 (Long Image & Long Document A4 Slicer)
//!
//! 支持将网页长截图、手机长截屏图片（PNG/JPG/WebP/BMP）以及单页或多页 PDF，
//! 逐页智能避让文字与段落缝隙，按 A4 纸张规范切片分页，并支持页面方向、内容宽度、
//! 页眉（标题/网址、打印日期）、页脚（页码）等丰富选项。

use anyhow::{bail, Context, Result};
use chrono::Local;
use image::{DynamicImage, GenericImageView, GrayImage};
use base64::Engine as _;
use lopdf::dictionary;
use printpdf::{
    Mm, Op, PdfDocument, PdfPage, PdfSaveOptions, Pt, RawImage, XObjectTransform,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::UNIX_EPOCH;

use super::header_footer::OverlayTextConfig;
use super::overlay_pdf::build_overlay_pdf;
use super::page_info::PageSize;
use crate::external::ExternalTool;
use crate::util::fs::{copy_unique_with_stem, safe_file_stem, temp_named_path, TempPathGuard};

/// A4 纸张物理尺寸 (mm)
pub const A4_WIDTH_MM: f64 = 210.0;
pub const A4_HEIGHT_MM: f64 = 297.0;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LongSliceArgs {
    pub input_path: String,
    #[serde(default)]
    pub output_dir: Option<String>,
    #[serde(default)]
    pub output_filename: Option<String>,
    /// 纸张方向: "portrait" (默认) 或 "landscape"
    #[serde(default = "default_orientation")]
    pub orientation: String,
    /// 纸张四周留白 (mm)，默认 5.0mm
    #[serde(default = "default_margin_mm")]
    pub margin_mm: f64,
    /// 内容宽度模式: "fit" (充满可用宽度 100%), "phone" (手机适中 55%), "custom" (自定义比例)
    #[serde(default = "default_width_mode")]
    pub content_width_mode: String,
    /// 自定义内容宽度百分比 (40.0 ~ 100.0)
    #[serde(default = "default_custom_width_percent")]
    pub custom_width_percent: f64,
    /// 内容水平对齐方式: "center" (默认), "left", "right"
    #[serde(default = "default_alignment")]
    pub alignment: String,
    /// 智能避让文字行（防腰斩）
    #[serde(default = "default_true")]
    pub smart_cut: bool,
    /// 切片重叠量 (mm)，默认 0.0mm
    #[serde(default)]
    pub overlap_mm: f64,
    /// 页眉设置
    #[serde(default)]
    pub header_enabled: bool,
    #[serde(default)]
    pub header_title: Option<String>,
    #[serde(default = "default_true")]
    pub header_date: bool,
    /// 是否在日期前加上 "打印日期：" 字样
    #[serde(default = "default_true")]
    pub header_date_prefix: bool,
    #[serde(default)]
    pub custom_date: Option<String>,
    /// 页脚设置
    #[serde(default = "default_true")]
    pub footer_enabled: bool,
    /// 页码模板，支持 {page}、{total} 和 {range} 占位符
    #[serde(default = "default_page_number_style")]
    pub footer_page_number_style: String,
    /// 数字形式：arabic、chinese、roman-upper、roman-lower、circled、dingbat
    #[serde(default = "default_footer_digit_style")]
    pub footer_digit_style: String,
    /// 页脚左侧备注文本（可选），支持 `{filename}`、`{title}`、`{url}`、`{date}` 变量
    #[serde(default)]
    pub footer_text: Option<String>,
    /// 导出画质/体积预设："balanced" (200 DPI JPEG)、"print" (300 DPI JPEG)、"compact" (150 DPI JPEG)、"lossless" (Flate 原图)
    #[serde(default = "default_quality_preset")]
    pub quality_preset: String,
    /// PDF 输入时的切片方式："vector"（优先保留矢量文字与小体积）或 "raster"（光栅化切片）
    #[serde(default = "default_pdf_mode")]
    pub pdf_mode: String,
    /// 来源元数据标题/网址（供 `{title}` / `{url}` 变量使用）
    #[serde(default)]
    pub metadata_title: Option<String>,
    #[serde(default)]
    pub metadata_url: Option<String>,
}

impl Default for LongSliceArgs {
    fn default() -> Self {
        Self {
            input_path: String::new(),
            output_dir: None,
            output_filename: None,
            orientation: default_orientation(),
            margin_mm: default_margin_mm(),
            content_width_mode: default_width_mode(),
            custom_width_percent: default_custom_width_percent(),
            alignment: default_alignment(),
            smart_cut: default_true(),
            overlap_mm: 0.0,
            header_enabled: false,
            header_title: None,
            header_date: true,
            header_date_prefix: true,
            custom_date: None,
            footer_enabled: true,
            footer_page_number_style: default_page_number_style(),
            footer_digit_style: default_footer_digit_style(),
            footer_text: None,
            quality_preset: default_quality_preset(),
            pdf_mode: default_pdf_mode(),
            metadata_title: None,
            metadata_url: None,
        }
    }
}

fn default_orientation() -> String {
    "portrait".to_string()
}
fn default_margin_mm() -> f64 {
    5.0
}
fn default_width_mode() -> String {
    "fit".to_string()
}
fn default_custom_width_percent() -> f64 {
    55.0
}
fn default_alignment() -> String {
    "center".to_string()
}
fn default_true() -> bool {
    true
}
fn default_page_number_style() -> String {
    "page_of_total".to_string()
}
fn default_footer_digit_style() -> String {
    "arabic".to_string()
}
fn default_quality_preset() -> String {
    "print".to_string()
}
fn default_pdf_mode() -> String {
    "vector".to_string()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SliceInfo {
    pub page_index: usize,
    pub source_page_index: usize,
    pub y_start_px: u32,
    pub y_end_px: u32,
    pub height_px: u32,
    pub height_mm: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LongSlicePreviewResult {
    pub source_width: u32,
    pub source_height: u32,
    pub source_page_index: usize,
    pub source_page_count: usize,
    pub is_pdf: bool,
    pub total_pages: usize,
    pub page_width_mm: f64,
    pub page_height_mm: f64,
    pub content_width_mm: f64,
    pub slices: Vec<SliceInfo>,
    pub preview_data_url: Option<String>,
    pub preview_page: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LongSliceResult {
    pub output_path: String,
    pub total_pages: usize,
    pub source_width: u32,
    pub source_height: u32,
    pub source_page_count: usize,
    pub used_vector_mode: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LongSliceFileMetadata {
    pub title: Option<String>,
    pub url: Option<String>,
    pub captured_at: Option<String>,
    pub headings_count: usize,
    pub is_pdf: bool,
}

#[derive(Debug, Clone)]
struct SourceSlicePlan {
    source_page_index: usize,
    width: u32,
    height: u32,
    slices: Vec<SliceInfo>,
}

#[derive(Debug, Clone)]
struct LongSlicePlan {
    paper_w_mm: f64,
    paper_h_mm: f64,
    content_w_mm: f64,
    sources: Vec<SourceSlicePlan>,
    slices: Vec<SliceInfo>,
}

fn is_pdf_path(input_path: &Path) -> bool {
    input_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("pdf"))
        .unwrap_or(false)
}

#[derive(Clone)]
struct LongSliceSourceCacheEntry {
    key: String,
    size: u64,
    modified_millis: u128,
    estimated_bytes: usize,
    image: Arc<DynamicImage>,
}

static LONG_SLICE_SOURCE_CACHE: LazyLock<Mutex<VecDeque<LongSliceSourceCacheEntry>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));
const LONG_SLICE_SOURCE_CACHE_ENTRIES: usize = 2;
const LONG_SLICE_SOURCE_CACHE_MAX_BYTES: usize = 128 * 1024 * 1024;
const LONG_SLICE_MAX_IMAGE_PIXELS: u64 = 100_000_000;
const LONG_SLICE_MAX_OUTPUT_PAGES: usize = 2000;
const LONG_SLICE_PREVIEW_DPI: u32 = 140;
const LONG_SLICE_PREVIEW_SOURCE_DPI: u32 = 150;
const LONG_SLICE_EXPORT_SOURCE_DPI: u32 = 300;
const LONG_SLICE_MAX_RENDER_DPI: u32 = 1200;

fn estimate_image_bytes(img: &DynamicImage) -> usize {
    let (w, h) = img.dimensions();
    (w as usize)
        .saturating_mul(h as usize)
        .saturating_mul(4)
}

fn load_source_page_uncached(
    input_path: &Path,
    source_page_index: usize,
    dpi: u32,
) -> Result<DynamicImage> {
    crate::operations::check_current_cancelled()?;
    if is_pdf_path(input_path) {
        let preview_png = super::preview::render_pdf_page_to_png_with_max_dpi(
            input_path,
            source_page_index as u32,
            dpi,
            LONG_SLICE_MAX_RENDER_DPI,
        )
        .with_context(|| format!("长图 PDF 第 {source_page_index} 页解析与渲染失败"))?;
        let _png_guard = TempPathGuard::new(preview_png.clone());
        let image = image::open(&preview_png).context("读取渲染后的 PDF 图像失败")?;
        let pixels = (image.width() as u64).saturating_mul(image.height() as u64);
        if pixels > LONG_SLICE_MAX_IMAGE_PIXELS {
            bail!("渲染后的 PDF 页面像素数 ({pixels}) 超出安全上限，请先拆分源文件");
        }
        Ok(image)
    } else {
        if let Ok((w, h)) = image::image_dimensions(input_path) {
            let pixels = (w as u64).saturating_mul(h as u64);
            if pixels > LONG_SLICE_MAX_IMAGE_PIXELS {
                bail!("输入图片像素尺寸过大（{w}×{h}），超出安全内存上限，请先裁切或缩放后再分页");
            }
        }
        let image = crate::util::images::open_oriented(input_path).context("读取输入图片失败")?;
        let pixels = (image.width() as u64).saturating_mul(image.height() as u64);
        if pixels > LONG_SLICE_MAX_IMAGE_PIXELS {
            bail!("输入图片像素尺寸过大（{}×{}），超出安全内存上限", image.width(), image.height());
        }
        Ok(image)
    }
}

fn load_source_page_as_image(
    input_path: &Path,
    source_page_index: usize,
    dpi: u32,
) -> Result<Arc<DynamicImage>> {
    let clamped_dpi = dpi.clamp(36, LONG_SLICE_MAX_RENDER_DPI);
    let metadata = fs::metadata(input_path)?;
    let size = metadata.len();
    let modified_millis = metadata
        .modified()
        .unwrap_or(UNIX_EPOCH)
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let key = format!("{}:{source_page_index}:{clamped_dpi}", input_path.display());
    {
        let mut cache = LONG_SLICE_SOURCE_CACHE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(index) = cache.iter().position(|entry| {
            entry.key == key && entry.size == size && entry.modified_millis == modified_millis
        }) {
            let entry = cache.remove(index).expect("cache entry exists");
            let image = entry.image.clone();
            cache.push_back(entry);
            return Ok(image);
        }
    }

    let image = Arc::new(load_source_page_uncached(input_path, source_page_index, clamped_dpi)?);
    let estimated_bytes = estimate_image_bytes(&image);
    if estimated_bytes <= LONG_SLICE_SOURCE_CACHE_MAX_BYTES {
        let mut cache = LONG_SLICE_SOURCE_CACHE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        cache.retain(|entry| entry.key != key);
        cache.push_back(LongSliceSourceCacheEntry {
            key,
            size,
            modified_millis,
            estimated_bytes,
            image: image.clone(),
        });
        while cache.len() > LONG_SLICE_SOURCE_CACHE_ENTRIES
            || cache.iter().map(|e| e.estimated_bytes).sum::<usize>() > LONG_SLICE_SOURCE_CACHE_MAX_BYTES
        {
            if cache.len() <= 1 {
                break;
            }
            cache.pop_front();
        }
    }
    Ok(image)
}

fn build_slice_plan(
    input_path: &Path,
    args: &LongSliceArgs,
    source_dpi: u32,
) -> Result<LongSlicePlan> {
    let source_page_count = if is_pdf_path(input_path) {
        super::page_info::get_page_infos(&input_path.to_string_lossy())?.len()
    } else {
        1
    };
    let mut sources = Vec::with_capacity(source_page_count);
    let mut all_slices = Vec::new();
    let mut next_page_index = 1;
    let mut paper = (0.0, 0.0, 0.0);

    for source_page_index in 1..=source_page_count {
        crate::operations::check_current_cancelled()?;
        let source = load_source_page_as_image(input_path, source_page_index, source_dpi)?;
        let (width, height) = source.dimensions();
        let gray = args.smart_cut.then(|| source.to_luma8());
        let (paper_w_mm, paper_h_mm, content_w_mm, slices) = calculate_slices(
            width,
            height,
            gray.as_ref(),
            args,
            next_page_index,
            source_page_index,
        );
        next_page_index += slices.len();
        all_slices.extend(slices.iter().cloned());
        sources.push(SourceSlicePlan {
            source_page_index,
            width,
            height,
            slices,
        });
        paper = (paper_w_mm, paper_h_mm, content_w_mm);
    }

    Ok(LongSlicePlan {
        paper_w_mm: paper.0,
        paper_h_mm: paper.1,
        content_w_mm: paper.2,
        sources,
        slices: all_slices,
    })
}

/// 获取纸张尺寸 (宽 mm, 高 mm)
fn get_paper_size_mm(orientation: &str) -> (f64, f64) {
    if orientation.eq_ignore_ascii_case("landscape") {
        (A4_HEIGHT_MM, A4_WIDTH_MM)
    } else {
        (A4_WIDTH_MM, A4_HEIGHT_MM)
    }
}

/// 寻找智能切分线（视觉水平空白检测）
fn find_visual_cut_y(
    gray: &GrayImage,
    target_y: u32,
    search_range: u32,
    min_y: u32,
) -> u32 {
    let img_w = gray.width();
    let img_h = gray.height();
    if target_y >= img_h {
        return img_h;
    }

    let start_y = target_y.min(img_h.saturating_sub(1));
    let limit_y = min_y.max(target_y.saturating_sub(search_range));

    if start_y <= limit_y {
        return target_y;
    }

    let mut best_y = target_y;
    let mut min_variance = f64::MAX;

    for y in (limit_y..=start_y).rev().step_by(2) {
        let mut sum: u64 = 0;
        let mut sum_sq: u64 = 0;
        let mut white_like_count: u32 = 0;

        // Inspect a narrow band, not a single lucky row inside a character
        // or line. This works for scanned pages without a text layer too.
        let y0 = y.saturating_sub(2);
        let y1 = (y + 2).min(img_h - 1);
        for row in y0..=y1 {
            for x in (0..img_w).step_by(3) {
                let p = gray.get_pixel(x, row)[0] as u64;
                sum += p;
                sum_sq += p * p;
                if p >= 245 {
                    white_like_count += 1;
                }
            }
        }

        let sampled_pixels = (((img_w + 2) / 3) * (y1 - y0 + 1)) as f64;
        let mean = sum as f64 / sampled_pixels;
        let variance = (sum_sq as f64 / sampled_pixels) - (mean * mean);

        let white_ratio = white_like_count as f64 / sampled_pixels;
        let mut score = variance;
        if white_ratio > 0.95 {
            score -= 1000.0;
        } else if white_ratio > 0.85 {
            score -= 300.0;
        }

        let dist = (target_y - y) as f64;
        let total_penalty = score + dist * 0.15;

        if total_penalty < min_variance {
            min_variance = total_penalty;
            best_y = y;
        }
    }

    best_y
}

/// 计算所有切片位置及几何参数
pub fn calculate_slices(
    img_w: u32,
    img_h: u32,
    gray: Option<&GrayImage>,
    args: &LongSliceArgs,
    first_page_index: usize,
    source_page_index: usize,
) -> (f64, f64, f64, Vec<SliceInfo>) {
    let (paper_w_mm, paper_h_mm) = get_paper_size_mm(&args.orientation);
    let margin = args.margin_mm.max(0.0);

    let header_reserve_mm = if args.header_enabled { 8.0 } else { 0.0 };
    let footer_reserve_mm = if args.footer_enabled { 8.0 } else { 0.0 };

    let avail_w_mm = (paper_w_mm - 2.0 * margin).max(10.0);
    let avail_h_mm = (paper_h_mm - 2.0 * margin - header_reserve_mm - footer_reserve_mm).max(10.0);

    let content_w_mm = match args.content_width_mode.as_str() {
        "phone" => (avail_w_mm * 0.55).clamp(30.0, avail_w_mm),
        "custom" => {
            let pct = (args.custom_width_percent / 100.0).clamp(0.4, 1.0);
            (avail_w_mm * pct).clamp(30.0, avail_w_mm)
        }
        _ => avail_w_mm, // "fit"
    };

    let px_per_mm = img_w as f64 / content_w_mm;
    let ideal_slice_h_px = (avail_h_mm * px_per_mm).max(50.0);

    // 限制重叠量不得超过可用内容高度的 75%，防止恶意/极端 overlap_mm 引发页数爆炸
    let safe_overlap_mm = args.overlap_mm.clamp(0.0, avail_h_mm * 0.75);
    let overlap_px = (safe_overlap_mm * px_per_mm) as u32;
    let min_step_px = ((ideal_slice_h_px * 0.25) as u32).max(10);
    let search_range_px = ((ideal_slice_h_px * 0.20) as u32).clamp(40, 400);

    let mut slices = Vec::new();
    let mut curr_y: u32 = 0;
    let mut page_idx = first_page_index;

    while curr_y < img_h && slices.len() < LONG_SLICE_MAX_OUTPUT_PAGES {
        let target_bottom = (curr_y as f64 + ideal_slice_h_px) as u32;

        let actual_bottom = if target_bottom >= img_h {
            img_h
        } else if args.smart_cut {
            if let Some(g) = gray {
                find_visual_cut_y(g, target_bottom, search_range_px, curr_y + (ideal_slice_h_px * 0.4) as u32)
            } else {
                target_bottom
            }
        } else {
            target_bottom
        };

        let slice_h_px = actual_bottom.saturating_sub(curr_y).max(1);
        let slice_h_mm = slice_h_px as f64 / px_per_mm;

        slices.push(SliceInfo {
            page_index: page_idx,
            source_page_index,
            y_start_px: curr_y,
            y_end_px: actual_bottom,
            height_px: slice_h_px,
            height_mm: slice_h_mm,
        });

        if actual_bottom >= img_h {
            break;
        }

        curr_y = (actual_bottom.saturating_sub(overlap_px)).max(curr_y + min_step_px);
        page_idx += 1;
    }

    (paper_w_mm, paper_h_mm, content_w_mm, slices)
}

/// 格式化打印日期
fn resolve_date_text(args: &LongSliceArgs) -> String {
    args.custom_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string())
}

fn format_print_date(args: &LongSliceArgs) -> String {
    let date_str = resolve_date_text(args);
    if args.header_date_prefix {
        format!("打印日期：{}", date_str)
    } else {
        date_str
    }
}

/// 展开自定义页眉/页脚文本变量（`{filename}`, `{title}`, `{url}`, `{date}`）
pub fn expand_overlay_placeholders(raw: &str, input_path: &Path, args: &LongSliceArgs) -> String {
    let filename = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let date = resolve_date_text(args);
    let title = args
        .metadata_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(filename);
    let url = args.metadata_url.as_deref().map(str::trim).unwrap_or("");

    raw.replace("{filename}", filename)
        .replace("{title}", title)
        .replace("{url}", url)
        .replace("{date}", &date)
        .trim()
        .to_string()
}

/// 构建页眉页脚配置
fn build_overlay_configs(
    input_path: &Path,
    args: &LongSliceArgs,
    margin_mm: f64,
) -> (
    Option<OverlayTextConfig>,
    Option<OverlayTextConfig>,
    Vec<OverlayTextConfig>,
) {
    let margin_text_mm = (margin_mm * 0.6).clamp(3.0, 10.0) as f32;
    let margin_x_mm = margin_mm.max(6.0) as f32;

    let header_config = if args.header_enabled {
        args.header_title.as_ref().and_then(|t| {
            let expanded = expand_overlay_placeholders(t, input_path, args);
            if expanded.is_empty() {
                None
            } else {
                Some(OverlayTextConfig {
                    text: expanded,
                    region: "header".into(),
                    font_family: "sans".into(),
                    font_size: 8.5,
                    margin_mm: margin_text_mm,
                    margin_x_mm: Some(margin_x_mm),
                    align: "left".into(),
                    color: "#555555".into(),
                    ..Default::default()
                })
            }
        })
    } else {
        None
    };

    let mut extra_overlays = Vec::new();
    if args.header_enabled && args.header_date {
        extra_overlays.push(OverlayTextConfig {
            text: format_print_date(args),
            region: "header".into(),
            font_family: "sans".into(),
            font_size: 8.5,
            margin_mm: margin_text_mm,
            margin_x_mm: Some(margin_x_mm),
            align: "right".into(),
            color: "#555555".into(),
            ..Default::default()
        });
    }

    let footer_note = if args.footer_enabled {
        args.footer_text
            .as_deref()
            .map(|t| expand_overlay_placeholders(t, input_path, args))
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    if let Some(ref note) = footer_note {
        extra_overlays.push(OverlayTextConfig {
            text: note.clone(),
            region: "footer".into(),
            font_family: "sans".into(),
            font_size: 8.5,
            margin_mm: margin_text_mm,
            margin_x_mm: Some(margin_x_mm),
            align: "left".into(),
            color: "#555555".into(),
            ..Default::default()
        });
    }

    let footer_config = if args.footer_enabled {
        let style = match args.footer_page_number_style.as_str() {
            "page_of_total" => "第 {page} 页 / 共 {total} 页",
            "simple" => "{page} / {total}",
            "dash" => "- {page} -",
            template => template,
        };
        let has_footer_note = footer_note.is_some();
        Some(OverlayTextConfig {
            text: style.into(),
            region: "footer".into(),
            font_family: "sans".into(),
            font_size: 8.5,
            margin_mm: margin_text_mm,
            margin_x_mm: has_footer_note.then_some(margin_x_mm),
            align: if has_footer_note {
                "right".into()
            } else {
                "center".into()
            },
            color: "#555555".into(),
            number_style: args.footer_digit_style.clone(),
            ..Default::default()
        })
    } else {
        None
    };

    (header_config, footer_config, extra_overlays)
}

fn quality_preset_spec(preset: &str) -> Option<(f64, u8)> {
    match preset.trim().to_ascii_lowercase().as_str() {
        "compact" => Some((150.0, 78)),
        "balanced" => Some((200.0, 86)),
        "lossless" => None,
        _ => Some((300.0, 92)), // "print"
    }
}

fn flatten_to_rgb_white(img: &DynamicImage) -> image::RgbImage {
    match img {
        DynamicImage::ImageRgb8(rgb) => rgb.clone(),
        DynamicImage::ImageLuma8(gray) => DynamicImage::ImageLuma8(gray.clone()).to_rgb8(),
        other => {
            let rgba = other.to_rgba8();
            let (w, h) = rgba.dimensions();
            let mut out = image::RgbImage::new(w, h);
            for (src, dst) in rgba.pixels().zip(out.pixels_mut()) {
                let a = src[3] as u16;
                if a == 255 {
                    *dst = image::Rgb([src[0], src[1], src[2]]);
                } else if a == 0 {
                    *dst = image::Rgb([255, 255, 255]);
                } else {
                    let inv = 255 - a;
                    let r = ((src[0] as u16 * a + 255 * inv + 127) / 255) as u8;
                    let g = ((src[1] as u16 * a + 255 * inv + 127) / 255) as u8;
                    let b = ((src[2] as u16 * a + 255 * inv + 127) / 255) as u8;
                    *dst = image::Rgb([r, g, b]);
                }
            }
            out
        }
    }
}

fn compute_content_x_mm(paper_w_mm: f64, margin_mm: f64, content_w_mm: f64, alignment: &str) -> f64 {
    match alignment {
        "left" => margin_mm,
        "right" => paper_w_mm - margin_mm - content_w_mm,
        _ => (paper_w_mm - content_w_mm) / 2.0,
    }
}

fn pdf_has_annotations_or_forms(doc: &lopdf::Document) -> bool {
    if let Ok(catalog_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        if let Ok(cat) = doc.get_dictionary(catalog_id) {
            if cat.get(b"AcroForm").is_ok() {
                return true;
            }
        }
    }
    for (_, page_id) in doc.get_pages() {
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };
        let Ok(annots_obj) = page_dict.get(b"Annots") else {
            continue;
        };
        let has_any = match annots_obj {
            lopdf::Object::Array(arr) => !arr.is_empty(),
            lopdf::Object::Reference(id) => doc
                .get_object(*id)
                .ok()
                .and_then(|o| o.as_array().ok())
                .is_some_and(|arr| !arr.is_empty()),
            _ => true,
        };
        if has_any {
            return true;
        }
    }
    false
}

fn flatten_pdf_for_vector_slicing(input_path: &Path) -> Result<lopdf::Document> {
    const MAX_NATIVE_FLATTEN_BYTES: u64 = 128 * 1024 * 1024;
    let file_len = fs::metadata(input_path).map(|m| m.len()).unwrap_or(u64::MAX);
    if file_len > MAX_NATIVE_FLATTEN_BYTES {
        bail!("含批注/签章的大 PDF 超出矢量压平内存阈值，回退为栅格化切片以保留全部可视元素");
    }
    let raw = fs::read(input_path).context("读取来源 PDF 以压平批注失败")?;
    let mut pdoc = pdfcraft_cos::Document::open(Arc::new(raw))
        .map_err(|e| anyhow::anyhow!("解析含批注 PDF 失败，回退栅格化切片: {e}"))?;
    if pdoc.security().is_some() {
        bail!("加密 PDF 回退为栅格化切片");
    }
    super::backend::flatten::flatten_document(&mut pdoc)
        .map_err(|e| anyhow::anyhow!("原生压平批注/表单受限，回退栅格化切片以保留全部可视元素: {e}"))?;
    let flattened_bytes = pdfcraft_cos::write_full(&pdoc, &pdfcraft_cos::SaveOptions::default())
        .map_err(|e| anyhow::anyhow!("写回压平后 PDF 失败，回退栅格化切片: {e}"))?;
    let doc = lopdf::Document::load_mem(&flattened_bytes)
        .context("重新加载压平后 PDF 失败")?;
    Ok(doc)
}

fn try_render_base_slices_vector_pdf(
    input_path: &Path,
    sources: &[SourceSlicePlan],
    paper_w_mm: f64,
    paper_h_mm: f64,
    content_w_mm: f64,
    args: &LongSliceArgs,
) -> Result<Vec<u8>> {
    let mut doc = lopdf::Document::load(input_path).context("加载来源 PDF 失败")?;
    if doc.is_encrypted() || doc.trailer.get(b"Encrypt").is_ok() {
        bail!("加密 PDF 回退为栅格化切片");
    }
    // 矢量切片通过 Form XObject 包装原页 /Contents，会丢弃独立 /Annots 层；
    // 若存在电子签章、公章、批注或表单 Widget，必须先压平外观进内容流，否则回退栅格化保所见即所得！
    if pdf_has_annotations_or_forms(&doc) {
        doc = flatten_pdf_for_vector_slicing(input_path)?;
    }

    let page_sizes = super::page_info::get_page_infos(&input_path.to_string_lossy())?;
    if page_sizes.len() != sources.len() {
        bail!("PDF 页数与切片规划不一致");
    }
    for size in &page_sizes {
        if size.rotate.rem_euclid(360) != 0
            || size.raw_width_pt <= 0.0
            || size.raw_height_pt <= 0.0
            || (size.user_unit() - 1.0).abs() > 1e-4
        {
            bail!("来源页面含旋转或自定义缩放因子，回退为栅格化切片");
        }
    }

    let catalog_id = doc.trailer.get(b"Root")?.as_reference()?;
    let root_pages_id = doc
        .get_object(catalog_id)?
        .as_dict()?
        .get(b"Pages")?
        .as_reference()?;
    let old_pages = doc.get_pages();

    let margin_mm = args.margin_mm.max(0.0);
    let header_reserve_mm = if args.header_enabled { 8.0 } else { 0.0 };
    let paper_w_pt = paper_w_mm * 72.0 / 25.4;
    let paper_h_pt = paper_h_mm * 72.0 / 25.4;
    let content_w_pt = content_w_mm * 72.0 / 25.4;
    let content_x_mm = compute_content_x_mm(paper_w_mm, margin_mm, content_w_mm, args.alignment.as_str());
    let content_x_pt = content_x_mm * 72.0 / 25.4;
    let content_top_pt = (paper_h_mm - margin_mm - header_reserve_mm) * 72.0 / 25.4;

    let mut new_page_ids = Vec::new();
    let mut removed_page_ids = Vec::new();

    for planned in sources {
        crate::operations::check_current_cancelled()?;
        let orig_pid = *old_pages
            .get(&(planned.source_page_index as u32))
            .context("来源页面不存在")?;
        removed_page_ids.push(orig_pid);

        let content_bytes = doc.get_page_content(orig_pid);
        let orig_dict = doc.get_object(orig_pid)?.as_dict()?;
        let res_obj = if let Ok(raw_res) = orig_dict.get(b"Resources") {
            raw_res.clone()
        } else if let Ok((Some(dict), _)) = doc.get_page_resources(orig_pid) {
            lopdf::Object::Dictionary(dict.clone())
        } else {
            lopdf::Object::Dictionary(lopdf::Dictionary::new())
        };

        let size = &page_sizes[planned.source_page_index - 1];
        let w_pt = size.raw_width_pt as f64;
        let h_pt = size.raw_height_pt as f64;
        let box_x0 = size.box_x0 as f64;
        let box_y0 = size.box_y0 as f64;

        let mut form_stream = lopdf::Stream::new(
            lopdf::dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "FormType" => 1,
                "BBox" => vec![
                    (box_x0 as f32).into(),
                    (box_y0 as f32).into(),
                    ((box_x0 + w_pt) as f32).into(),
                    ((box_y0 + h_pt) as f32).into(),
                ],
                "Resources" => res_obj,
            },
            content_bytes,
        );
        let _ = form_stream.compress();
        let form_id = doc.add_object(lopdf::Object::Stream(form_stream));
        let xobj_name = format!("SrcP{}", planned.source_page_index);
        let scale = content_w_pt / w_pt;

        for slice in &planned.slices {
            let total_px = planned.height.max(1) as f64;
            let top_frac = (slice.y_start_px as f64 / total_px).clamp(0.0, 1.0);
            let bottom_frac = (slice.y_end_px as f64 / total_px).clamp(0.0, 1.0);
            let src_y_top = box_y0 + (1.0 - top_frac) * h_pt;
            let src_y_bottom = box_y0 + (1.0 - bottom_frac) * h_pt;
            let slice_h_pt = ((src_y_top - src_y_bottom) * scale).max(0.5);
            let content_y_bottom_pt = content_top_pt - slice_h_pt;
            let tx = content_x_pt - box_x0 * scale;
            let ty = content_y_bottom_pt - src_y_bottom * scale;

            let page_ops = format!(
                "q\n{content_x_pt:.4} {content_y_bottom_pt:.4} {content_w_pt:.4} {slice_h_pt:.4} re W n\n{scale:.6} 0 0 {scale:.6} {tx:.4} {ty:.4} cm\n/{xobj_name} Do\nQ\n"
            );
            let mut content_stream = lopdf::Stream::new(lopdf::dictionary! {}, page_ops.into_bytes());
            let _ = content_stream.compress();
            let content_id = doc.add_object(lopdf::Object::Stream(content_stream));

            let mut xobjects = lopdf::Dictionary::new();
            xobjects.set(xobj_name.as_bytes(), form_id);
            let page_id = doc.add_object(lopdf::dictionary! {
                "Type" => "Page",
                "Parent" => root_pages_id,
                "MediaBox" => vec![
                    0.0.into(),
                    0.0.into(),
                    (paper_w_pt as f32).into(),
                    (paper_h_pt as f32).into(),
                ],
                "Resources" => lopdf::dictionary! {
                    "XObject" => xobjects,
                },
                "Contents" => content_id,
            });
            new_page_ids.push(lopdf::Object::Reference(page_id));
        }
    }

    let page_count = new_page_ids.len() as i64;
    {
        let pages_dict = doc.get_object_mut(root_pages_id)?.as_dict_mut()?;
        pages_dict.set("Kids", new_page_ids);
        pages_dict.set("Count", page_count);
    }
    if let Ok(cat) = doc.get_object_mut(catalog_id).and_then(|o| o.as_dict_mut()) {
        let _ = cat.remove(b"Outlines");
    }
    for old_pid in removed_page_ids {
        doc.objects.remove(&old_pid);
    }

    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}

fn render_base_slices_jpeg_pdf(
    input_path: &Path,
    sources: &[SourceSlicePlan],
    paper_w_mm: f64,
    paper_h_mm: f64,
    content_w_mm: f64,
    args: &LongSliceArgs,
    source_dpi: u32,
    max_dpi: f64,
    jpeg_quality: u8,
) -> Result<Vec<u8>> {
    let margin_mm = args.margin_mm.max(0.0);
    let header_reserve_mm = if args.header_enabled { 8.0 } else { 0.0 };
    let pdf_sizes = if is_pdf_path(input_path) && source_dpi == LONG_SLICE_EXPORT_SOURCE_DPI {
        Some(super::page_info::get_page_infos(&input_path.to_string_lossy())?)
    } else {
        None
    };

    let mut doc = lopdf::Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut page_ids = Vec::new();
    let paper_w_pt = (paper_w_mm * 72.0 / 25.4) as f32;
    let paper_h_pt = (paper_h_mm * 72.0 / 25.4) as f32;
    let content_x_mm = compute_content_x_mm(paper_w_mm, margin_mm, content_w_mm, args.alignment.as_str());
    let content_x_pt = content_x_mm * 72.0 / 25.4;
    let content_w_pt = content_w_mm * 72.0 / 25.4;

    for planned in sources {
        crate::operations::check_current_cancelled()?;
        let render_dpi = if let Some(sizes) = &pdf_sizes {
            let size = sizes.get(planned.source_page_index - 1).context("来源页面不存在")?;
            let target_dpi = max_dpi.clamp(72.0, 300.0);
            let dpi = (target_dpi * (content_w_mm * 72.0 / 25.4) / size.width_pt as f64)
                .ceil()
                .max(72.0);
            let pixels = size.width_pt as f64 * size.height_pt as f64 * (dpi / 72.0).powi(2);
            if dpi > 1200.0 || pixels > 100_000_000.0 {
                bail!("来源页面过长或尺寸过小，无法在保证打印清晰度的同时安全渲染；请先拆分源文件");
            }
            dpi as u32
        } else {
            source_dpi
        };
        let source = load_source_page_as_image(input_path, planned.source_page_index, render_dpi)?;
        let img_w = source.width();
        let y_scale = source.height() as f64 / planned.height as f64;
        let effective_dpi = img_w as f64 / (content_w_mm / 25.4);
        let downsample_scale = if max_dpi > 0.0 && effective_dpi > max_dpi {
            Some(max_dpi / effective_dpi)
        } else {
            None
        };

        for slice in &planned.slices {
            crate::operations::check_current_cancelled()?;
            let start = ((slice.y_start_px as f64 * y_scale).round() as u32)
                .min(source.height().saturating_sub(1));
            let end =
                ((slice.y_end_px as f64 * y_scale).round() as u32).clamp(start + 1, source.height());
            let cropped = source.crop_imm(0, start, img_w, end - start);
            let mut rgb = flatten_to_rgb_white(&cropped);
            if let Some(scale) = downsample_scale {
                let target_w = ((rgb.width() as f64 * scale).round() as u32).max(1);
                let target_h = ((rgb.height() as f64 * scale).round() as u32).max(1);
                if target_w < rgb.width() || target_h < rgb.height() {
                    rgb = image::imageops::resize(
                        &rgb,
                        target_w,
                        target_h,
                        image::imageops::FilterType::Lanczos3,
                    );
                }
            }

            let (out_w, out_h) = rgb.dimensions();
            let mut jpeg_bytes = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg_bytes, jpeg_quality)
                .encode(
                    rgb.as_raw(),
                    out_w,
                    out_h,
                    image::ExtendedColorType::Rgb8,
                )
                .context("JPEG 编码切片图像失败")?;

            let img_stream = lopdf::Stream::new(
                lopdf::dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Image",
                    "Width" => out_w as i64,
                    "Height" => out_h as i64,
                    "ColorSpace" => "DeviceRGB",
                    "BitsPerComponent" => 8,
                    "Filter" => "DCTDecode",
                },
                jpeg_bytes,
            );
            let img_id = doc.add_object(lopdf::Object::Stream(img_stream));

            let content_y_bottom_mm =
                paper_h_mm - margin_mm - header_reserve_mm - slice.height_mm;
            let content_y_bottom_pt = content_y_bottom_mm * 72.0 / 25.4;
            let content_h_pt = slice.height_mm * 72.0 / 25.4;
            let ops = format!(
                "q\n{content_w_pt:.4} 0 0 {content_h_pt:.4} {content_x_pt:.4} {content_y_bottom_pt:.4} cm\n/Im1 Do\nQ\n"
            );
            let mut content_stream = lopdf::Stream::new(lopdf::dictionary! {}, ops.into_bytes());
            let _ = content_stream.compress();
            let content_id = doc.add_object(lopdf::Object::Stream(content_stream));

            let page_id = doc.add_object(lopdf::dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.0.into(), 0.0.into(), paper_w_pt.into(), paper_h_pt.into()],
                "Resources" => lopdf::dictionary! {
                    "XObject" => lopdf::dictionary! { "Im1" => img_id },
                },
                "Contents" => content_id,
            });
            page_ids.push(lopdf::Object::Reference(page_id));
        }
    }

    let page_count = page_ids.len() as i64;
    doc.objects.insert(
        pages_id,
        lopdf::Object::Dictionary(lopdf::dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids,
            "Count" => page_count,
        }),
    );
    let catalog_id = doc.add_object(lopdf::dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);

    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}

/// 为一组切片构建基础 PDF，返回 `(bytes, used_vector_mode)`
fn render_base_slices_pdf(
    input_path: &Path,
    sources: &[SourceSlicePlan],
    paper_w_mm: f64,
    paper_h_mm: f64,
    content_w_mm: f64,
    args: &LongSliceArgs,
    source_dpi: u32,
) -> Result<(Vec<u8>, bool)> {
    if is_pdf_path(input_path)
        && source_dpi == LONG_SLICE_EXPORT_SOURCE_DPI
        && !args.pdf_mode.eq_ignore_ascii_case("raster")
    {
        match try_render_base_slices_vector_pdf(
            input_path,
            sources,
            paper_w_mm,
            paper_h_mm,
            content_w_mm,
            args,
        ) {
            Ok(bytes) => return Ok((bytes, true)),
            Err(err) => {
                log::warn!(
                    "矢量 PDF 切片回退到图像渲染 ({}): {err}",
                    input_path.display()
                );
            }
        }
    }

    if let Some((max_dpi, jpeg_quality)) = quality_preset_spec(&args.quality_preset) {
        let bytes = render_base_slices_jpeg_pdf(
            input_path,
            sources,
            paper_w_mm,
            paper_h_mm,
            content_w_mm,
            args,
            source_dpi,
            max_dpi,
            jpeg_quality,
        )?;
        return Ok((bytes, false));
    }

    let margin_mm = args.margin_mm.max(0.0);
    let header_reserve_mm = if args.header_enabled { 8.0 } else { 0.0 };
    let mut doc = PdfDocument::new("Docsy Long Document Slice");
    let pdf_sizes = if is_pdf_path(input_path) && source_dpi == LONG_SLICE_EXPORT_SOURCE_DPI {
        Some(super::page_info::get_page_infos(&input_path.to_string_lossy())?)
    } else {
        None
    };

    for planned in sources {
        crate::operations::check_current_cancelled()?;
        let render_dpi = if let Some(sizes) = &pdf_sizes {
            let size = sizes.get(planned.source_page_index - 1).context("来源页面不存在")?;
            // Choose resolution for the final printed width, not the source
            // PDF's arbitrary physical page size.
            let dpi = (300.0 * (content_w_mm * 72.0 / 25.4) / size.width_pt as f64)
                .ceil()
                .max(72.0);
            let pixels = size.width_pt as f64 * size.height_pt as f64 * (dpi / 72.0).powi(2);
            if dpi > 1200.0 || pixels > 100_000_000.0 {
                bail!("来源页面过长或尺寸过小，无法在保证打印清晰度的同时安全渲染；请先拆分源文件");
            }
            dpi as u32
        } else {
            source_dpi
        };
        let source = load_source_page_as_image(input_path, planned.source_page_index, render_dpi)?;
        let img_w = source.width();
        // PDF export can render at higher resolution than the shared plan.
        // Map the planned boundaries to the exported bitmap so preview and
        // output always use the same cuts and overlap.
        let y_scale = source.height() as f64 / planned.height as f64;
        for slice in &planned.slices {
            crate::operations::check_current_cancelled()?;
            let start = ((slice.y_start_px as f64 * y_scale).round() as u32)
                .min(source.height().saturating_sub(1));
            let end =
                ((slice.y_end_px as f64 * y_scale).round() as u32).clamp(start + 1, source.height());
            let cropped = source.crop_imm(0, start, img_w, end - start);
            let flattened = DynamicImage::ImageRgb8(flatten_to_rgb_white(&cropped));
            let raw = RawImage::from_dynamic_image(flattened).map_err(|e| anyhow::anyhow!(e))?;
            let image_id = doc.add_image(&raw);

            let content_x_mm = compute_content_x_mm(paper_w_mm, margin_mm, content_w_mm, args.alignment.as_str());

            let content_y_bottom_mm =
                paper_h_mm - margin_mm - header_reserve_mm - slice.height_mm;
            let target_w_pt = content_w_mm * 72.0 / 25.4;
            let native_w_pt = img_w as f64 * 72.0 / 300.0;
            let scale = (target_w_pt / native_w_pt) as f32;

            let ops = vec![
                Op::SaveGraphicsState,
                Op::UseXobject {
                    id: image_id,
                    transform: XObjectTransform {
                        translate_x: Some(Pt((content_x_mm * 72.0 / 25.4) as f32)),
                        translate_y: Some(Pt((content_y_bottom_mm * 72.0 / 25.4) as f32)),
                        scale_x: Some(scale),
                        scale_y: Some(scale),
                        dpi: Some(300.0),
                        ..Default::default()
                    },
                },
                Op::RestoreGraphicsState,
            ];
            doc.pages.push(PdfPage::new(
                Mm(paper_w_mm as f32),
                Mm(paper_h_mm as f32),
                ops,
            ));
        }
    }

    // The library default caps each decoded image at 2 MB and resizes with
    // nearest-neighbour sampling. That destroys small text in print exports.
    let mut options = PdfSaveOptions::default();
    options.image_optimization = Some(printpdf::ImageOptimizationOptions {
        max_image_size: None,
        format: Some(printpdf::ImageCompression::Flate),
        ..Default::default()
    });
    Ok((doc.save(&options, &mut Vec::new()), false))
}

fn deref_dict<'a>(doc: &'a lopdf::Document, obj: &'a lopdf::Object) -> Option<&'a lopdf::Dictionary> {
    match obj {
        lopdf::Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok(),
        lopdf::Object::Dictionary(d) => Some(d),
        _ => None,
    }
}

/// 纯 Rust 内存中将 overlay 页面叠加到 base 页面上（无需依赖外部 qpdf 进程）
fn apply_overlay_in_memory(base_pdf_bytes: &[u8], overlay_bytes: &[u8]) -> Result<Vec<u8>> {
    let mut base_doc = lopdf::Document::load_mem(base_pdf_bytes)?;
    let mut overlay_doc = lopdf::Document::load_mem(overlay_bytes)?;

    let max_base_id = base_doc.max_id + 1;
    overlay_doc.renumber_objects_with(max_base_id);

    let overlay_pages: Vec<lopdf::ObjectId> = overlay_doc.get_pages().into_values().collect();

    // 复制非 Page/Catalog/Pages 的对象（字体、流、编码字典等）
    for (&id, obj) in &overlay_doc.objects {
        if overlay_pages.contains(&id) {
            continue;
        }
        if let Ok(dict) = obj.as_dict() {
            if matches!(
                dict.get(b"Type").ok().and_then(|t| t.as_name().ok()),
                Some(b"Catalog" | b"Pages" | b"Page")
            ) {
                continue;
            }
        }
        base_doc.objects.insert(id, obj.clone());
    }
    // 同步推进 base_doc.max_id，防止 PDF 1.5+ CrossReferenceStream 分配的新对象号
    // 与已插入的 overlay 对象编号冲突并覆盖 overlay 对象，或写出非法 trailer /Size。
    base_doc.max_id = base_doc.max_id.max(overlay_doc.max_id);
    for &(obj_num, _) in base_doc.objects.keys() {
        if obj_num > base_doc.max_id {
            base_doc.max_id = obj_num;
        }
    }

    let base_pages: Vec<lopdf::ObjectId> = base_doc.get_pages().into_values().collect();
    for (i, base_pid) in base_pages.iter().enumerate() {
        if let Some(&overlay_pid) = overlay_pages.get(i) {
            let overlay_page_obj = overlay_doc.get_object(overlay_pid)?;
            let overlay_dict = overlay_page_obj.as_dict()?;

            // 1. 获取 overlay 页面的字体
            let overlay_fonts = overlay_dict
                .get(b"Resources")
                .ok()
                .and_then(|r| deref_dict(&overlay_doc, r))
                .and_then(|rd| rd.get(b"Font").ok())
                .and_then(|f| deref_dict(&overlay_doc, f))
                .cloned();

            // 2. 获取 overlay 页面的 Contents
            let overlay_contents = overlay_dict.get(b"Contents").cloned().ok();

            // 3. 将字体合并到 base 页面的 /Resources /Font
            if let Some(fonts) = overlay_fonts {
                let base_page_dict = base_doc.get_object_mut(*base_pid)?.as_dict_mut()?;
                if !base_page_dict.has(b"Resources") {
                    base_page_dict.set("Resources", lopdf::Dictionary::new());
                }
                let resources_obj = base_page_dict.get_mut(b"Resources")?;
                let res_dict = match resources_obj {
                    lopdf::Object::Reference(r) => {
                        let r_id = *r;
                        base_doc.get_object_mut(r_id)?.as_dict_mut()?
                    }
                    lopdf::Object::Dictionary(ref mut d) => d,
                    _ => continue,
                };
                if !res_dict.has(b"Font") {
                    res_dict.set("Font", lopdf::Dictionary::new());
                }
                let font_obj = res_dict.get_mut(b"Font")?;
                let font_dict = match font_obj {
                    lopdf::Object::Reference(r) => {
                        let r_id = *r;
                        base_doc.get_object_mut(r_id)?.as_dict_mut()?
                    }
                    lopdf::Object::Dictionary(ref mut d) => d,
                    _ => continue,
                };
                for (k, v) in fonts.iter() {
                    font_dict.set(k.clone(), v.clone());
                }
            }

            // 4. 将 overlay Contents 流追加到 base 页面的 /Contents
            if let Some(overlay_c) = overlay_contents {
                let base_page_dict = base_doc.get_object_mut(*base_pid)?.as_dict_mut()?;
                let existing_c = base_page_dict.get(b"Contents").cloned().ok();
                let new_c = match existing_c {
                    Some(lopdf::Object::Array(mut arr)) => {
                        match overlay_c {
                            lopdf::Object::Array(o_arr) => arr.extend(o_arr),
                            other => arr.push(other),
                        }
                        lopdf::Object::Array(arr)
                    }
                    Some(single) => {
                        let mut arr = vec![single];
                        match overlay_c {
                            lopdf::Object::Array(o_arr) => arr.extend(o_arr),
                            other => arr.push(other),
                        }
                        lopdf::Object::Array(arr)
                    }
                    None => overlay_c,
                };
                base_page_dict.set("Contents", new_c);
            }
        }
    }

    let mut out = Vec::new();
    base_doc.save_to(&mut out)?;
    Ok(out)
}

/// 将页眉页脚覆盖层合并到基础 PDF 上（纯 Rust 内核优先，不依赖外部 qpdf 进程）
fn apply_overlay_if_needed(
    input_path: &Path,
    base_pdf_bytes: &[u8],
    page_count: usize,
    paper_w_mm: f64,
    paper_h_mm: f64,
    args: &LongSliceArgs,
    page_start: u32,
    total_pages: u32,
) -> Result<Vec<u8>> {
    let (header, footer, extra) = build_overlay_configs(input_path, args, args.margin_mm);
    if header.is_none() && footer.is_none() && extra.is_empty() {
        return Ok(base_pdf_bytes.to_vec());
    }

    let paper_w_pt = (paper_w_mm * 72.0 / 25.4) as f32;
    let paper_h_pt = (paper_h_mm * 72.0 / 25.4) as f32;

    let page_sizes = vec![
        PageSize {
            width_pt: paper_w_pt,
            height_pt: paper_h_pt,
            raw_width_pt: paper_w_pt,
            raw_height_pt: paper_h_pt,
            box_x0: 0.0,
            box_y0: 0.0,
            rotate: 0,
        };
        page_count
    ];

    let (overlay_bytes, _warnings) = build_overlay_pdf(
        header.as_ref(),
        footer.as_ref(),
        &extra,
        &page_sizes,
        page_start,
        total_pages,
    )?;

    let native_error = match apply_overlay_in_memory(base_pdf_bytes, &overlay_bytes) {
        Ok(merged) => return Ok(merged),
        Err(error) => error,
    };

    let qpdf_tool = crate::external::QpdfTool;
    if let Ok(bin) = qpdf_tool.binary_path() {
        let base_temp = temp_named_path("docsy_base_slice", "pdf");
        let overlay_temp = temp_named_path("docsy_overlay_slice", "pdf");
        let output_temp = temp_named_path("docsy_merged_slice", "pdf");
        let _base_guard = TempPathGuard::new(base_temp.clone());
        let _overlay_guard = TempPathGuard::new(overlay_temp.clone());
        let _output_guard = TempPathGuard::new(output_temp.clone());

        fs::write(&base_temp, base_pdf_bytes)?;
        fs::write(&overlay_temp, &overlay_bytes)?;

        let mut cmd = crate::external::hidden_command(&bin);
        cmd.arg(&base_temp)
            .arg("--overlay")
            .arg(&overlay_temp)
            .arg("--")
            .arg(&output_temp);

        let result = super::qpdf::run_cancellable("长图分页页眉页脚叠加", cmd)
            .context("调用 qpdf 合并页眉页脚失败")?;

        if super::qpdf::status_is_success(&result.status) && output_temp.exists() {
            return fs::read(&output_temp).context("读取 qpdf 叠加输出失败");
        }
    }

    Err(native_error).context("页眉页脚覆盖层合并失败，qpdf 回退也不可用")
}

/// 采用纯 Rust 图像管线合成 A4 预览图（零外部 Poppler / pdftoppm 依赖）
fn render_preview_image(
    source: &DynamicImage,
    slice: &SliceInfo,
    paper_w_mm: f64,
    paper_h_mm: f64,
    content_w_mm: f64,
    args: &LongSliceArgs,
) -> Result<String> {
    let dpi = LONG_SLICE_PREVIEW_DPI as f64;
    let canvas_w = ((paper_w_mm * dpi) / 25.4).round() as u32;
    let canvas_h = ((paper_h_mm * dpi) / 25.4).round() as u32;

    let mut canvas = image::RgbaImage::from_pixel(
        canvas_w,
        canvas_h,
        image::Rgba([255, 255, 255, 255]),
    );

    let img_w = source.width();
    let cropped = source.crop_imm(0, slice.y_start_px, img_w, slice.height_px);

    let content_w_px = ((content_w_mm * dpi) / 25.4).round().max(1.0) as u32;
    let content_h_px = ((slice.height_mm * dpi) / 25.4).round().max(1.0) as u32;

    let resized = cropped.resize_exact(
        content_w_px,
        content_h_px,
        image::imageops::FilterType::Triangle,
    );

    let margin_px = ((args.margin_mm.max(0.0) * dpi) / 25.4).round() as i64;
    let header_reserve_px = if args.header_enabled {
        ((8.0 * dpi) / 25.4).round() as i64
    } else {
        0
    };

    let content_x = match args.alignment.as_str() {
        "left" => margin_px,
        "right" => canvas_w as i64 - margin_px - content_w_px as i64,
        _ => (canvas_w as i64 - content_w_px as i64) / 2,
    };

    let content_y = margin_px + header_reserve_px;

    image::imageops::overlay(&mut canvas, &resized, content_x, content_y);

    let mut buf = std::io::Cursor::new(Vec::new());
    canvas.write_to(&mut buf, image::ImageFormat::Png)?;
    let b64 = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        buf.into_inner(),
    );
    Ok(format!("data:image/png;base64,{}", b64))
}

fn render_full_preview_page(
    input_path: &Path,
    planned: &SourceSlicePlan,
    slice: &SliceInfo,
    paper_w_mm: f64,
    paper_h_mm: f64,
    content_w_mm: f64,
    args: &LongSliceArgs,
    total_pages: usize,
) -> Result<String> {
    let single_source = SourceSlicePlan {
        source_page_index: planned.source_page_index,
        width: planned.width,
        height: planned.height,
        slices: vec![slice.clone()],
    };
    let (base_bytes, _) = render_base_slices_pdf(
        input_path,
        &[single_source],
        paper_w_mm,
        paper_h_mm,
        content_w_mm,
        args,
        LONG_SLICE_PREVIEW_SOURCE_DPI,
    )?;
    let final_bytes = apply_overlay_if_needed(
        input_path,
        &base_bytes,
        1,
        paper_w_mm,
        paper_h_mm,
        args,
        slice.page_index as u32,
        total_pages as u32,
    )?;
    let temp_pdf = temp_named_path("docsy_preview_page", "pdf");
    fs::write(&temp_pdf, final_bytes)?;
    let png_path = super::preview::render_pdf_page_to_png(&temp_pdf, 1, LONG_SLICE_PREVIEW_DPI);
    let _ = fs::remove_file(&temp_pdf);
    let png_path = png_path.context("渲染完整 A4 预览失败")?;
    let png_bytes = fs::read(&png_path)?;
    let _ = fs::remove_file(png_path);
    let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png_bytes);
    Ok(format!("data:image/png;base64,{}", b64))
}

/// 生成与最终导出一致的 A4 预览
pub fn preview_long_slice(
    args: &LongSliceArgs,
    preview_page: usize,
) -> Result<LongSlicePreviewResult> {
    let path = Path::new(&args.input_path);
    if !path.exists() {
        bail!("输入文件不存在: {}", args.input_path);
    }

    let plan = build_slice_plan(path, args, LONG_SLICE_PREVIEW_SOURCE_DPI)?;
    let total_pages = plan.slices.len();
    let target_page_idx = preview_page.clamp(1, total_pages.max(1));
    let slice = plan
        .slices
        .get(target_page_idx - 1)
        .context("未能生成当前页面的切片预览")?;
    let planned = plan
        .sources
        .iter()
        .find(|source| source.source_page_index == slice.source_page_index)
        .context("切片预览缺少来源页面")?;
    let source_page_index = planned.source_page_index;
    let source_width = planned.width;
    let source_height = planned.height;
    let (header, footer, extra) = build_overlay_configs(path, args, args.margin_mm);
    let overlay_requested = header.is_some() || footer.is_some() || !extra.is_empty();
    let mut preview_data_url = None;

    if !overlay_requested {
        let source = load_source_page_as_image(path, source_page_index, LONG_SLICE_PREVIEW_SOURCE_DPI)?;
        if let Ok(data_url) = render_preview_image(
            &source,
            slice,
            plan.paper_w_mm,
            plan.paper_h_mm,
            plan.content_w_mm,
            args,
        ) {
            preview_data_url = Some(data_url);
        }
    }
    if preview_data_url.is_none() {
        preview_data_url = Some(render_full_preview_page(
            path,
            planned,
            slice,
            plan.paper_w_mm,
            plan.paper_h_mm,
            plan.content_w_mm,
            args,
            total_pages,
        )?);
    }

    Ok(LongSlicePreviewResult {
        source_width,
        source_height,
        source_page_index,
        source_page_count: plan.sources.len(),
        is_pdf: is_pdf_path(path),
        total_pages,
        page_width_mm: plan.paper_w_mm,
        page_height_mm: plan.paper_h_mm,
        content_width_mm: plan.content_w_mm,
        slices: plan.slices,
        preview_data_url,
        preview_page: target_page_idx,
    })
}

/// 执行切片并输出标准 A4 多页 PDF
pub fn process_long_slice(args: &LongSliceArgs) -> Result<LongSliceResult> {
    crate::operations::check_current_cancelled()?;

    let input_path = Path::new(&args.input_path);
    if !input_path.exists() {
        bail!("输入文件不存在: {}", args.input_path);
    }

    // Plan once at preview resolution; re-render at export resolution only
    // after the cut boundaries have been decided.
    let plan = build_slice_plan(input_path, args, LONG_SLICE_PREVIEW_SOURCE_DPI)?;
    if plan.slices.is_empty() {
        bail!("未能对输入文件划分出切片页面");
    }
    let total_pages = plan.slices.len();
    let first_source = plan.sources.first().context("输入文件没有可处理页面")?;
    let source_width = first_source.width;
    let source_height = first_source.height;
    let source_page_count = plan.sources.len();

    let parent = match &args.output_dir {
        Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
        _ => input_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".")),
    };

    let base_name = args.output_filename.as_deref().unwrap_or_else(|| {
        input_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("document")
    });

    let target_stem = format!("{}_A4", safe_file_stem(base_name));
    let (base_bytes, used_vector_mode) = render_base_slices_pdf(
        input_path,
        &plan.sources,
        plan.paper_w_mm,
        plan.paper_h_mm,
        plan.content_w_mm,
        args,
        LONG_SLICE_EXPORT_SOURCE_DPI,
    )?;
    let final_bytes = apply_overlay_if_needed(
        input_path,
        &base_bytes,
        total_pages,
        plan.paper_w_mm,
        plan.paper_h_mm,
        args,
        1,
        total_pages as u32,
    )?;

    fs::create_dir_all(&parent)
        .with_context(|| format!("创建长图分页输出目录失败: {}", parent.display()))?;

    let temp_output = temp_named_path("docsy_long_slice", "pdf");
    let _temp_guard = TempPathGuard::new(temp_output.clone());
    fs::write(&temp_output, final_bytes).context("写入临时 PDF 失败")?;
    let _ = crate::util::fs::set_private_permissions(&temp_output);

    let final_output = copy_unique_with_stem(&temp_output, &parent, &target_stem, "pdf")
        .context("落盘长图分页 PDF 失败")?;

    Ok(LongSliceResult {
        output_path: final_output.to_string_lossy().to_string(),
        total_pages,
        source_width,
        source_height,
        source_page_count,
        used_vector_mode,
    })
}

fn decode_pdf_text_object(obj: &lopdf::Object) -> Option<String> {
    let bytes = match obj {
        lopdf::Object::String(b, _) => b.as_slice(),
        _ => return None,
    };
    let text = if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    let trimmed = text.trim().trim_end_matches('\0').trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn apply_capture_json_metadata(meta: &mut LongSliceFileMetadata, json: &serde_json::Value) {
    if meta.title.is_none() {
        meta.title = json
            .get("title")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    if meta.url.is_none() {
        meta.url = json
            .get("url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    if meta.captured_at.is_none() {
        meta.captured_at = json
            .get("capturedAt")
            .or_else(|| json.get("captured_at"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    if meta.headings_count == 0 {
        meta.headings_count = json
            .get("headingsCount")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .or_else(|| json.get("headings").and_then(|v| v.as_array()).map(Vec::len))
            .unwrap_or(0);
    }
}

/// 读取长图或网页采集 PDF 附带的元数据（优先读取同级 `.docsy-capture.json` 与 PDF `/Info` `/DocsyMeta`）
pub fn inspect_long_slice_metadata(input_path: &Path) -> Result<LongSliceFileMetadata> {
    if !input_path.exists() {
        bail!("输入文件不存在: {}", input_path.display());
    }
    let is_pdf = is_pdf_path(input_path);
    let mut meta = LongSliceFileMetadata {
        is_pdf,
        ..Default::default()
    };

    let sidecar_exact = PathBuf::from(format!("{}.docsy-capture.json", input_path.to_string_lossy()));
    let sidecar_stem = input_path.with_extension("docsy-capture.json");
    for candidate in [sidecar_exact, sidecar_stem] {
        if candidate.is_file() {
            if let Ok(raw) = fs::read_to_string(&candidate) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    apply_capture_json_metadata(&mut meta, &val);
                }
            }
        }
    }

    if is_pdf {
        if let Ok(doc) = lopdf::Document::load(input_path) {
            if let Ok(info_obj) = doc.trailer.get(b"Info") {
                if let Some(info_dict) = deref_dict(&doc, info_obj) {
                    if let Ok(docsy_obj) = info_dict.get(b"DocsyMeta") {
                        if let Some(b64) = decode_pdf_text_object(docsy_obj) {
                            if let Ok(decoded) =
                                base64::engine::general_purpose::STANDARD.decode(b64.as_bytes())
                            {
                                if let Ok(val) =
                                    serde_json::from_slice::<serde_json::Value>(&decoded)
                                {
                                    apply_capture_json_metadata(&mut meta, &val);
                                }
                            }
                        }
                    }
                    if meta.title.is_none() {
                        if let Ok(title_obj) = info_dict.get(b"Title") {
                            meta.title = decode_pdf_text_object(title_obj);
                        }
                    }
                    if meta.url.is_none() {
                        if let Ok(subj_obj) = info_dict.get(b"Subject") {
                            if let Some(subj) = decode_pdf_text_object(subj_obj) {
                                if subj.starts_with("http://") || subj.starts_with("https://") {
                                    meta.url = Some(subj);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_slices_keep_source_pixels_without_default_downsampling() {
        let dir = temp_named_path("docsy_slice_resolution", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let input = dir.join("large.png");
        let image = image::RgbImage::from_fn(1800, 2200, |x, y| image::Rgb([(x % 251) as u8, (y % 253) as u8, 90]));
        image.save(&input).unwrap();
        let args: LongSliceArgs = serde_json::from_value(serde_json::json!({"inputPath":input,"outputDir":dir,"smartCut":false,"headerEnabled":false,"footerEnabled":false})).unwrap();
        let result = process_long_slice(&args).unwrap();
        let doc = lopdf::Document::load(result.output_path).unwrap();
        let image_widths: Vec<i64> = doc.objects.values().filter_map(|obj| {
            let stream = obj.as_stream().ok()?;
            if stream.dict.get(b"Subtype").ok()?.as_name().ok()? != b"Image" { return None; }
            stream.dict.get(b"Width").ok()?.as_i64().ok()
        }).collect();
        assert!(!image_widths.is_empty());
        assert!(image_widths.iter().all(|width| *width == 1800), "{image_widths:?}");
    }

    #[test]
    fn adjacent_slices_overlap_by_the_requested_print_distance() {
        let args: LongSliceArgs = serde_json::from_value(serde_json::json!({"inputPath":"example.png","smartCut":false,"overlapMm":10})).unwrap();
        let (_, _, width, slices) = calculate_slices(1200, 5000, None, &args, 1, 1);
        assert!(slices.len() > 1);
        let expected = (10.0 * 1200.0 / width) as u32;
        for pair in slices.windows(2) {
            assert_eq!(pair[0].y_end_px - pair[1].y_start_px, expected);
        }
    }

    #[test]
    fn smart_cut_avoids_scanned_text_band() {
        let mut image = GrayImage::from_pixel(300, 300, image::Luma([255]));
        for y in 170..=200 {
            for x in 20..280 { image.put_pixel(x, y, image::Luma([0])); }
        }
        let cut = find_visual_cut_y(&image, 190, 45, 120);
        assert!(cut < 168, "cut through text band at {cut}");
    }

    #[test]
    #[ignore = "manual comparison on a user-supplied image"]
    fn manual_export_long_image_for_visual_check() {
        let input = std::env::var("DOCSY_TEST_LONG_IMAGE").unwrap();
        let output = std::env::var("DOCSY_TEST_LONG_OUTPUT").unwrap();
        let overlap: f64 = std::env::var("DOCSY_TEST_LONG_OVERLAP").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let args: LongSliceArgs = serde_json::from_value(serde_json::json!({"inputPath":input,"outputDir":output,"smartCut":true,"overlapMm":overlap,"headerEnabled":false,"footerEnabled":true})).unwrap();
        let result = process_long_slice(&args).unwrap();
        println!("{}", result.output_path);
    }

    #[test]
    fn test_calculate_slices_on_tall_image() {
        let (paper_w, paper_h, content_w, slices) = calculate_slices(
            1080,
            7500,
            None,
            &LongSliceArgs {
                input_path: "mock.png".into(),
                content_width_mode: "phone".into(),
                smart_cut: false,
                header_date: false,
                header_date_prefix: false,
                footer_enabled: false,
                ..Default::default()
            },
            1,
            1,
        );

        assert_eq!(paper_w, 210.0);
        assert_eq!(paper_h, 297.0);
        assert!(content_w > 50.0 && content_w < 200.0);
        assert!(slices.len() >= 3);
        assert_eq!(slices.first().unwrap().y_start_px, 0);
        assert_eq!(slices.last().unwrap().y_end_px, 7500);
    }

    #[test]
    fn test_process_long_slice_creates_valid_pdf() {
        let dir = crate::util::fs::temp_named_path("docsy_test_slice", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();

        let img_path = dir.join("long_test.png");
        let mut img = image::RgbImage::from_pixel(400, 2400, image::Rgb([255, 255, 255]));
        for y in 200..250 {
            for x in 50..350 {
                img.put_pixel(x, y, image::Rgb([30, 30, 30]));
            }
        }
        for y in 1200..1250 {
            for x in 50..350 {
                img.put_pixel(x, y, image::Rgb([30, 30, 30]));
            }
        }
        img.save(&img_path).unwrap();

        let args = LongSliceArgs {
            input_path: img_path.to_string_lossy().to_string(),
            output_dir: Some(dir.to_string_lossy().to_string()),
            output_filename: Some("test_sliced".to_string()),
            custom_width_percent: 100.0,
            overlap_mm: 2.0,
            header_enabled: true,
            header_title: Some("https://example.com/long-page".into()),
            header_date: true,
            header_date_prefix: true,
            custom_date: Some("2026-11-02".into()),
            ..Default::default()
        };

        let result = process_long_slice(&args).expect("处理长图切片失败");
        assert!(result.total_pages >= 2);
        assert!(Path::new(&result.output_path).exists());
        let meta = fs::metadata(&result.output_path).unwrap();
        assert!(meta.len() > 1000);
        // 验证没有字体未子集化膨胀（应远小于 1MB，而不是 23MB）
        assert!(meta.len() < 1_000_000);

        // 验证纯 Rust 内存合并成功将字体与文字流注入到了输出 PDF
        let out_doc = lopdf::Document::load(&result.output_path).unwrap();
        let pages: Vec<lopdf::ObjectId> = out_doc.get_pages().into_values().collect();
        assert_eq!(pages.len(), result.total_pages);
        let p1 = out_doc.get_object(pages[0]).unwrap().as_dict().unwrap();
        assert!(p1.has(b"Resources"));
        let p1_res = deref_dict(&out_doc, p1.get(b"Resources").unwrap()).unwrap();
        assert!(p1_res.has(b"Font")); // 包含纯 Rust 注入的页眉页脚字体

        let preview = preview_long_slice(&args, 1).expect("预览生成失败");
        assert_eq!(preview.total_pages, result.total_pages);
        assert_eq!(preview.source_page_count, 1);
        let data_url = preview.preview_data_url.as_ref().unwrap();
        let encoded = data_url.strip_prefix("data:image/png;base64,").unwrap();
        let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded)
            .unwrap();
        let preview_image = image::load_from_memory(&bytes).unwrap().to_rgba8();
        let (width, height) = preview_image.dimensions();
        let ink_in_region = |start_y, end_y| {
            (start_y..end_y)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .filter(|(x, y)| {
                    let pixel = preview_image.get_pixel(*x, *y).0;
                    pixel[0] < 200 || pixel[1] < 200 || pixel[2] < 200
                })
                .count()
        };
        assert!(ink_in_region(0, 35) > 0, "预览缺少页眉文字");
        assert!(
            ink_in_region(height.saturating_sub(35), height) > 0,
            "预览缺少页脚页码"
        );
    }

    #[test]
    fn test_multi_page_pdf_processes_every_source_page() {
        let dir = crate::util::fs::temp_named_path("docsy_test_multipage_slice", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let input = dir.join("two_pages.pdf");
        let mut pdf = PdfDocument::new("Two long pages");
        for _ in 0..2 {
            pdf.pages.push(PdfPage::new(Mm(80.0), Mm(400.0), Vec::new()));
        }
        fs::write(&input, pdf.save(&PdfSaveOptions::default(), &mut Vec::new())).unwrap();
        let args = LongSliceArgs {
            input_path: input.to_string_lossy().to_string(),
            output_dir: Some(dir.to_string_lossy().to_string()),
            output_filename: Some("two_pages_sliced".to_string()),
            smart_cut: false,
            header_date: false,
            header_date_prefix: false,
            footer_enabled: false,
            ..Default::default()
        };

        let result = process_long_slice(&args).expect("多页 PDF 切片失败");
        assert_eq!(result.source_page_count, 2);
        assert!(result.total_pages >= 2);
        let output = lopdf::Document::load(&result.output_path).unwrap();
        assert_eq!(output.get_pages().len(), result.total_pages);

        let preview = preview_long_slice(&args, result.total_pages).unwrap();
        assert_eq!(preview.source_page_count, 2);
        assert_eq!(preview.source_page_index, 2);
        let source_pages = preview
            .slices
            .iter()
            .map(|slice| slice.source_page_index)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(source_pages, [1, 2].into_iter().collect());
        assert!(preview
            .slices
            .windows(2)
            .all(|pair| pair[0].page_index + 1 == pair[1].page_index));
    }

    #[test]
    fn footer_formats_use_shared_number_pipeline() {
        let args = LongSliceArgs {
            input_path: "unused.png".into(),
            custom_width_percent: 100.0,
            smart_cut: false,
            header_date: false,
            header_date_prefix: false,
            footer_enabled: true,
            footer_page_number_style: "第{page}页（共{total}页）".into(),
            footer_digit_style: "chinese".into(),
            ..Default::default()
        };
        let (_, footer, _) = build_overlay_configs(Path::new(&args.input_path), &args, args.margin_mm);
        let footer = footer.unwrap();
        assert_eq!(
            crate::pdf::overlay_font::expand_config_placeholders(&footer, 2, 5),
            "第二页（共五页）"
        );
        let mut roman = args.clone();
        roman.footer_page_number_style = "Page {page} of {total}".into();
        roman.footer_digit_style = "roman-upper".into();
        let (_, footer, _) = build_overlay_configs(Path::new(&roman.input_path), &roman, roman.margin_mm);
        assert_eq!(
            crate::pdf::overlay_font::expand_config_placeholders(&footer.unwrap(), 2, 5),
            "Page II of V"
        );
    }

    #[test]
    fn overlay_placeholders_expand_filename_title_url_and_date() {
        let args = LongSliceArgs {
            input_path: "/evidence/案涉网页截图.pdf".into(),
            header_enabled: true,
            header_title: Some("{filename} | {title}".into()),
            footer_enabled: true,
            footer_text: Some("来源：{url} ({date})".into()),
            custom_date: Some("2026-12-08".into()),
            metadata_title: Some("裁判文书详情页".into()),
            metadata_url: Some("https://example.com/doc/123".into()),
            ..Default::default()
        };
        let (header, footer, extra) = build_overlay_configs(Path::new(&args.input_path), &args, args.margin_mm);
        assert_eq!(header.unwrap().text, "案涉网页截图 | 裁判文书详情页");
        let footer = footer.unwrap();
        assert_eq!(footer.align, "right");
        assert!(extra.iter().any(|o| o.region == "footer" && o.align == "left" && o.text == "来源：https://example.com/doc/123 (2026-12-08)"));
    }

    #[test]
    fn balanced_quality_preset_downsamples_large_screenshot_to_jpeg() {
        let dir = temp_named_path("docsy_balanced_jpeg", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let input = dir.join("wide_retina.png");
        let img = image::RgbaImage::from_fn(2800, 1200, |x, y| {
            image::Rgba([(x % 255) as u8, (y % 255) as u8, 180, 128])
        });
        img.save(&input).unwrap();
        let args: LongSliceArgs = serde_json::from_value(serde_json::json!({
            "inputPath": input,
            "outputDir": dir,
            "qualityPreset": "balanced",
            "smartCut": false,
            "headerEnabled": false,
            "footerEnabled": false
        }))
        .unwrap();
        let res = process_long_slice(&args).unwrap();
        assert!(!res.used_vector_mode);
        let doc = lopdf::Document::load(&res.output_path).unwrap();
        let widths_and_filters: Vec<(i64, Vec<u8>)> = doc
            .objects
            .values()
            .filter_map(|obj| {
                let s = obj.as_stream().ok()?;
                if s.dict.get(b"Subtype").ok()?.as_name().ok()? != b"Image" {
                    return None;
                }
                let w = s.dict.get(b"Width").ok()?.as_i64().ok()?;
                let filter = s.dict.get(b"Filter").ok()?.as_name().ok()?.to_vec();
                Some((w, filter))
            })
            .collect();
        assert_eq!(widths_and_filters.len(), 1);
        assert!(widths_and_filters[0].0 < 2000, "{widths_and_filters:?}");
        assert_eq!(widths_and_filters[0].1, b"DCTDecode");
    }

    #[test]
    fn vector_pdf_slicing_keeps_form_xobjects_without_raster_images() {
        let dir = temp_named_path("docsy_vector_slice", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let input = dir.join("tall_web.pdf");

        let mut doc = lopdf::Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(lopdf::dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let content_id = doc.add_object(lopdf::Stream::new(
            lopdf::dictionary! {},
            b"BT /F1 18 Tf 40 2100 Td (Docsy Vector Heading) Tj ET".to_vec(),
        ));
        let page_id = doc.add_object(lopdf::dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 2200.into()],
            "Resources" => lopdf::dictionary! {
                "Font" => lopdf::dictionary! { "F1" => font_id },
            },
            "Contents" => content_id,
        });
        doc.objects.insert(
            pages_id,
            lopdf::Object::Dictionary(lopdf::dictionary! {
                "Type" => "Pages",
                "Kids" => vec![lopdf::Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let cat_id = doc.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", cat_id);
        doc.save(&input).unwrap();

        let args = LongSliceArgs {
            input_path: input.to_string_lossy().into(),
            output_dir: Some(dir.to_string_lossy().into()),
            pdf_mode: "vector".into(),
            smart_cut: false,
            header_enabled: false,
            footer_enabled: false,
            ..Default::default()
        };
        let res = process_long_slice(&args).unwrap();
        assert!(res.used_vector_mode);
        assert!(res.total_pages >= 2);

        let out_doc = lopdf::Document::load(&res.output_path).unwrap();
        assert_eq!(out_doc.get_pages().len(), res.total_pages);
        let form_count = out_doc
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .filter(|s| s.dict.get(b"Subtype").and_then(|v| v.as_name()).ok() == Some(b"Form"))
            .count();
        let raster_count = out_doc
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .filter(|s| s.dict.get(b"Subtype").and_then(|v| v.as_name()).ok() == Some(b"Image"))
            .count();
        assert!(form_count >= 1);
        assert_eq!(raster_count, 0);
    }

    #[test]
    fn inspect_long_slice_metadata_reads_pdf_docsy_meta_and_sidecar() {
        let dir = temp_named_path("docsy_meta_read", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let pdf_path = dir.join("captured.pdf");

        let mut doc = lopdf::Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let page_id = doc.add_object(lopdf::dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        doc.objects.insert(
            pages_id,
            lopdf::Object::Dictionary(lopdf::dictionary! {
                "Type" => "Pages",
                "Kids" => vec![lopdf::Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let cat_id = doc.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        let payload = serde_json::json!({
            "title": "证据保全网页",
            "url": "https://example.org/evidence/99",
            "capturedAt": "2026-12-08T11:30:00Z",
            "headingsCount": 4
        });
        let encoded = base64::engine::general_purpose::STANDARD.encode(payload.to_string().as_bytes());
        let info_id = doc.add_object(lopdf::dictionary! {
            "Title" => lopdf::Object::string_literal("Fallback Title"),
            "Subject" => lopdf::Object::string_literal("https://fallback.example"),
            "DocsyMeta" => lopdf::Object::string_literal(encoded),
        });
        doc.trailer.set("Root", cat_id);
        doc.trailer.set("Info", info_id);
        doc.save(&pdf_path).unwrap();

        let meta = inspect_long_slice_metadata(&pdf_path).unwrap();
        assert!(meta.is_pdf);
        assert_eq!(meta.title.as_deref(), Some("证据保全网页"));
        assert_eq!(meta.url.as_deref(), Some("https://example.org/evidence/99"));
        assert_eq!(meta.captured_at.as_deref(), Some("2026-12-08T11:30:00Z"));
        assert_eq!(meta.headings_count, 4);
    }

    #[test]
    fn source_cache_reuses_unchanged_images_and_invalidates_replacements() {
        let dir = crate::util::fs::temp_named_path("docsy_test_slice_cache", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let input = dir.join("source.png");
        image::RgbImage::from_pixel(8, 16, image::Rgb([255, 255, 255]))
            .save(&input)
            .unwrap();
        let first = load_source_page_as_image(&input, 1, LONG_SLICE_PREVIEW_SOURCE_DPI).unwrap();
        let second = load_source_page_as_image(&input, 1, LONG_SLICE_PREVIEW_SOURCE_DPI).unwrap();
        assert!(Arc::ptr_eq(&first, &second));

        image::RgbImage::from_pixel(16, 16, image::Rgb([0, 0, 0]))
            .save(&input)
            .unwrap();
        let replaced = load_source_page_as_image(&input, 1, LONG_SLICE_PREVIEW_SOURCE_DPI).unwrap();
        assert!(!Arc::ptr_eq(&first, &replaced));
        assert_eq!(replaced.width(), 16);
    }

    #[test]
    fn apply_overlay_in_memory_updates_max_id_for_pdf15_xref_stream() {
        // Base PDF 1.5 with CrossReferenceStream (saved via lopdf compress/save_modern)
        let mut base = lopdf::Document::with_version("1.5");
        let pages_id = base.new_object_id();
        let content_id = base.add_object(lopdf::Stream::new(
            lopdf::Dictionary::new(),
            b"q 0 0 100 100 re f Q".to_vec(),
        ));
        let page_id = base.add_object(lopdf::dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.0.into(), 0.0.into(), 595.28.into(), 841.89.into()],
            "Resources" => lopdf::dictionary! {},
            "Contents" => content_id,
        });
        base.objects.insert(
            pages_id,
            lopdf::Object::Dictionary(lopdf::dictionary! {
                "Type" => "Pages",
                "Kids" => vec![lopdf::Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let cat_id = base.add_object(lopdf::dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        base.trailer.set("Root", cat_id);
        base.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceStream;
        let mut base_bytes = Vec::new();
        base.save_to(&mut base_bytes).unwrap();

        let page_sizes = vec![PageSize {
            width_pt: 595.28,
            height_pt: 841.89,
            raw_width_pt: 595.28,
            raw_height_pt: 841.89,
            box_x0: 0.0,
            box_y0: 0.0,
            rotate: 0,
        }];
        let footer = OverlayTextConfig {
            text: "第 {page} 页 / 共 {total} 页".into(),
            region: "footer".into(),
            font_family: "sans".into(),
            font_size: 9.0,
            margin_mm: 5.0,
            align: "center".into(),
            ..Default::default()
        };
        let (overlay_bytes, _) = build_overlay_pdf(None, Some(&footer), &[], &page_sizes, 1, 1).unwrap();

        let merged_bytes = apply_overlay_in_memory(&base_bytes, &overlay_bytes).unwrap();
        let reloaded = lopdf::Document::load_mem(&merged_bytes).expect("merged PDF 1.5 must parse cleanly");
        let max_obj = reloaded.objects.keys().map(|(n, _)| *n).max().unwrap_or(0);
        let size = reloaded.trailer.get(b"Size").unwrap().as_i64().unwrap() as u32;
        assert!(
            size > max_obj,
            "trailer /Size ({size}) must exceed highest object id ({max_obj})"
        );
        // Verify all overlay font & content references still resolve (were NOT overwritten by XRefStm!)
        let merged_page = *reloaded.get_pages().values().next().unwrap();
        let merged_dict = reloaded.get_dictionary(merged_page).unwrap();
        let contents = merged_dict.get(b"Contents").unwrap().as_array().unwrap();
        assert_eq!(contents.len(), 2);
        for c in contents {
            let r = c.as_reference().unwrap();
            assert!(reloaded.get_object(r).unwrap().as_stream().is_ok());
        }
    }

    #[test]
    fn vector_slicing_flattens_visible_stamp_annotation_instead_of_dropping_it() {
        let dir = temp_named_path("docsy_vector_slice_annot", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let pdf_path = dir.join("signed_long.pdf");

        let mut doc = lopdf::Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let ap_stream = lopdf::Stream::new(
            lopdf::dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "FormType" => 1,
                "BBox" => vec![0.0.into(), 0.0.into(), 100.0.into(), 40.0.into()],
            },
            b"q 1 0 0 rg 0 0 100 40 re f Q".to_vec(),
        );
        let ap_id = doc.add_object(lopdf::Object::Stream(ap_stream));
        let annot_id = doc.add_object(lopdf::dictionary! {
            "Type" => "Annot",
            "Subtype" => "Stamp",
            "Rect" => vec![50.0.into(), 50.0.into(), 150.0.into(), 90.0.into()],
            "F" => 4,
            "AP" => lopdf::dictionary! { "N" => ap_id },
        });
        let content_id = doc.add_object(lopdf::Stream::new(
            lopdf::Dictionary::new(),
            b"q 0 0 0 rg 10 10 200 10 re f Q".to_vec(),
        ));
        let page_id = doc.add_object(lopdf::dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.0.into(), 0.0.into(), 595.0.into(), 1600.0.into()],
            "Resources" => lopdf::dictionary! {},
            "Contents" => content_id,
            "Annots" => vec![lopdf::Object::Reference(annot_id)],
        });
        doc.objects.insert(
            pages_id,
            lopdf::Object::Dictionary(lopdf::dictionary! {
                "Type" => "Pages",
                "Kids" => vec![lopdf::Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let cat_id = doc.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", cat_id);
        doc.save(&pdf_path).unwrap();

        let args = LongSliceArgs {
            input_path: pdf_path.to_string_lossy().to_string(),
            footer_enabled: false,
            ..Default::default()
        };
        let sources = vec![SourceSlicePlan {
            source_page_index: 1,
            width: 595,
            height: 1600,
            slices: vec![
                SliceInfo {
                    page_index: 1,
                    source_page_index: 1,
                    y_start_px: 0,
                    y_end_px: 800,
                    height_px: 800,
                    height_mm: 270.0,
                },
                SliceInfo {
                    page_index: 2,
                    source_page_index: 1,
                    y_start_px: 800,
                    y_end_px: 1600,
                    height_px: 800,
                    height_mm: 270.0,
                },
            ],
        }];

        let out_bytes = try_render_base_slices_vector_pdf(&pdf_path, &sources, 210.0, 297.0, 200.0, &args)
            .expect("stamp with /AP /N should flatten cleanly into vector slices");
        let out_doc = lopdf::Document::load_mem(&out_bytes).unwrap();
        // Verify flattened red stamp graphics ("1 0 0 rg 0 0 100 40 re f") survived inside a Form XObject!
        let found_stamp_graphic = out_doc.objects.values().any(|obj| {
            obj.as_stream()
                .ok()
                .and_then(|s| s.decompressed_content().ok().or_else(|| Some(s.content.clone())))
                .is_some_and(|b| String::from_utf8_lossy(&b).contains("1 0 0 rg"))
        });
        assert!(found_stamp_graphic, "flattened stamp appearance must be preserved in vector slices");
    }

    #[test]
    fn extreme_overlap_is_clamped_against_page_explosion() {
        let args = LongSliceArgs {
            overlap_mm: 500.0,
            smart_cut: false,
            ..Default::default()
        };
        let (_, _, _, slices) = calculate_slices(800, 12000, None, &args, 1, 1);
        assert!(slices.len() < 100, "clamped overlap should prevent page explosion, got {}", slices.len());
    }
}
