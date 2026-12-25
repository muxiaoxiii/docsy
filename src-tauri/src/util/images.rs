use anyhow::{anyhow, bail, Context, Result};
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, RgbaImage};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SUPPORTED_IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "gif", "svg", "heic", "heif",
];

const MAX_SVG_RASTER_EDGE: u32 = 3200;
const MIN_SVG_RASTER_EDGE: u32 = 1600;
const MAX_SVG_PIXELS: u64 = 16_000_000;
const MAX_HEIC_CACHE_FILES: usize = 64;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageImportInspection {
    pub heic_files: Vec<String>,
    pub animated_files: Vec<String>,
    pub ffmpeg_available: bool,
}

pub fn extension_lower(path: &Path) -> String {
    path.extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn is_supported_image_ext(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    SUPPORTED_IMAGE_EXTENSIONS.contains(&lower.as_str())
}

pub fn is_heic_path(path: &Path) -> bool {
    matches!(extension_lower(path).as_str(), "heic" | "heif")
}

pub fn is_svg_path(path: &Path) -> bool {
    extension_lower(path) == "svg"
}

fn svg_font_resolver() -> &'static resvg::usvg::FontdbResolver {
    static FONT_RESOLVER: OnceLock<resvg::usvg::FontdbResolver> = OnceLock::new();
    FONT_RESOLVER.get_or_init(resvg::usvg::FontdbResolver::system)
}

fn find_ffmpeg_binary() -> Option<PathBuf> {
    crate::external::ExternalTool::binary_path(&crate::external::ffmpeg::FfmpegTool).ok()
}

fn parse_svg_tree(path: &Path) -> Result<resvg::usvg::Tree> {
    let data = fs::read(path).with_context(|| format!("读取 SVG 文件失败: {}", path.display()))?;
    let mut options = resvg::usvg::Options::default();
    if let Some(parent) = path.parent() {
        options.resources_dir = Some(parent.to_path_buf());
    }
    let resolvers = resvg::usvg::Resolvers {
        font: svg_font_resolver(),
        ..resvg::usvg::Resolvers::default()
    };
    resvg::usvg::Tree::from_data(&data, &options, &resolvers)
        .map_err(|err| anyhow!("解析 SVG 文件失败 ({}): {err}", path.display()))
}

fn compute_svg_raster_size(tree: &resvg::usvg::Tree) -> Result<(u32, u32, f32)> {
    let size = tree.size();
    let src_w = size.width();
    let src_h = size.height();
    if !src_w.is_finite() || !src_h.is_finite() || src_w <= 0.0 || src_h <= 0.0 {
        bail!("SVG 画布尺寸无效");
    }
    let max_src = src_w.max(src_h);
    let mut scale = if max_src < MIN_SVG_RASTER_EDGE as f32 {
        (MIN_SVG_RASTER_EDGE as f32 / max_src).clamp(1.0, 4.0)
    } else {
        2.0_f32
    };
    if max_src * scale > MAX_SVG_RASTER_EDGE as f32 {
        scale = MAX_SVG_RASTER_EDGE as f32 / max_src;
    }
    let mut target_w = (src_w * scale).round().max(1.0) as u32;
    let mut target_h = (src_h * scale).round().max(1.0) as u32;
    if u64::from(target_w) * u64::from(target_h) > MAX_SVG_PIXELS {
        let shrink = ((MAX_SVG_PIXELS as f64) / (f64::from(target_w) * f64::from(target_h))).sqrt() as f32;
        scale *= shrink;
        target_w = (src_w * scale).round().max(1.0) as u32;
        target_h = (src_h * scale).round().max(1.0) as u32;
    }
    Ok((target_w, target_h, scale))
}

fn render_svg_to_image(path: &Path) -> Result<DynamicImage> {
    let tree = parse_svg_tree(path)?;
    let (target_w, target_h, scale) = compute_svg_raster_size(&tree)?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(target_w, target_h)
        .ok_or_else(|| anyhow!("创建 SVG 渲染画布失败 ({target_w}x{target_h})"))?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Convert premultiplied RGBA from tiny-skia to straight RGBA8 for DynamicImage.
    let mut rgba = Vec::with_capacity((target_w as usize) * (target_h as usize) * 4);
    for px in pixmap.pixels() {
        let demul = px.demultiply();
        rgba.push(demul.red());
        rgba.push(demul.green());
        rgba.push(demul.blue());
        rgba.push(demul.alpha());
    }
    let image = RgbaImage::from_raw(target_w, target_h, rgba)
        .ok_or_else(|| anyhow!("构建 SVG 位图缓冲区失败"))?;
    Ok(DynamicImage::ImageRgba8(image))
}

fn heic_cache_dir() -> PathBuf {
    std::env::temp_dir().join("docsy-heic-cache")
}

fn prune_heic_cache(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, SystemTime)> = entries
        .flatten()
        .filter_map(|entry| {
            let p = entry.path();
            if !p.is_file() {
                return None;
            }
            let modified = entry.metadata().ok()?.modified().unwrap_or(UNIX_EPOCH);
            Some((p, modified))
        })
        .collect();
    if files.len() <= MAX_HEIC_CACHE_FILES {
        return;
    }
    files.sort_by_key(|(_, modified)| *modified);
    let remove_count = files.len().saturating_sub(MAX_HEIC_CACHE_FILES);
    for (old_path, _) in files.into_iter().take(remove_count) {
        let _ = fs::remove_file(old_path);
    }
}

fn decode_heic_to_cached_png(path: &Path) -> Result<PathBuf> {
    let meta = fs::metadata(path).with_context(|| format!("无法读取 HEIC/HEIF 文件: {}", path.display()))?;
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mtime_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let mut hasher = Sha256::new();
    hasher.update(canonical.to_string_lossy().as_bytes());
    hasher.update(b"|");
    hasher.update(meta.len().to_le_bytes());
    hasher.update(b"|");
    hasher.update(mtime_nanos.to_le_bytes());
    let key = format!("{:x}", hasher.finalize());

    let cache_dir = heic_cache_dir();
    fs::create_dir_all(&cache_dir).context("创建 HEIC 转码缓存目录失败")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&cache_dir, fs::Permissions::from_mode(0o700));
    }
    let cached_png = cache_dir.join(format!("{key}.png"));
    if cached_png.exists() && fs::metadata(&cached_png).map(|m| m.len() > 0).unwrap_or(false) {
        return Ok(cached_png);
    }

    let ffmpeg_bin = find_ffmpeg_binary().ok_or_else(|| {
        anyhow!("处理 HEIC / HEIF 图片需要 FFmpeg，当前未检测到 FFmpeg，请先安装 FFmpeg")
    })?;

    crate::operations::check_current_cancelled()?;
    let tmp_png = crate::util::fs::sibling_temp_path(&cached_png, "docsy_heic_tmp").with_extension("png");
    let _tmp_guard = crate::util::fs::TempPathGuard::new(tmp_png.clone());

    let mut cmd = crate::external::hidden_command(&ffmpeg_bin);
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vcodec", "png"])
        .arg(&tmp_png);
    let output = if let Some(registry) = crate::get_subprocess_registry() {
        let op_id = format!("ffmpeg_heic:{}", std::process::id());
        registry
            .spawn_and_wait(&op_id, cmd)
            .with_context(|| format!("调用 FFmpeg 转码 HEIC/HEIF 失败: {}", path.display()))?
    } else {
        cmd.output()
            .with_context(|| format!("调用 FFmpeg 转码 HEIC/HEIF 失败: {}", path.display()))?
    };
    crate::operations::check_current_cancelled()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        bail!(
            "FFmpeg 转码 HEIC/HEIF 失败（{}）{}",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("heic"),
            if stderr.is_empty() {
                String::new()
            } else {
                format!(": {stderr}")
            }
        );
    }
    if !tmp_png.exists() || fs::metadata(&tmp_png).map(|m| m.len() == 0).unwrap_or(true) {
        bail!("FFmpeg 未能输出有效的 HEIC/HEIF 解码图片");
    }

    if !cached_png.exists() {
        let _ = crate::util::fs::replace_file(&tmp_png, &cached_png);
    }
    prune_heic_cache(&cache_dir);
    Ok(cached_png)
}

pub fn is_animated_image(path: &Path) -> Result<bool> {
    match extension_lower(path).as_str() {
        "gif" => {
            let file = fs::File::open(path)?;
            let decoder = image::codecs::gif::GifDecoder::new(BufReader::new(file))?;
            let mut frames = decoder.into_frames();
            let first = frames.next();
            let second = frames.next();
            Ok(first.is_some() && second.is_some())
        }
        "webp" => {
            let file = fs::File::open(path)?;
            let decoder = image::codecs::webp::WebPDecoder::new(BufReader::new(file))?;
            Ok(decoder.has_animation())
        }
        "png" => {
            let file = fs::File::open(path)?;
            let decoder = image::codecs::png::PngDecoder::new(BufReader::new(file))?;
            Ok(decoder.is_apng()?)
        }
        _ => Ok(false),
    }
}

pub fn inspect_image_import_requirements(paths: &[String]) -> ImageImportInspection {
    let mut heic_files = Vec::new();
    let mut animated_files = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut inspect_file = |file_path: &Path| {
        if !file_path.is_file() {
            return;
        }
        let path_str = file_path.to_string_lossy().to_string();
        if !seen.insert(path_str.clone()) {
            return;
        }
        let ext = extension_lower(file_path);
        if matches!(ext.as_str(), "heic" | "heif") {
            heic_files.push(path_str);
            return;
        }
        if matches!(ext.as_str(), "gif" | "webp" | "png") && is_animated_image(file_path).unwrap_or(false) {
            animated_files.push(path_str);
        }
    };

    for raw in paths {
        let p = Path::new(raw);
        if p.is_dir() {
            if let Ok(entries) = fs::read_dir(p) {
                for entry in entries.flatten() {
                    inspect_file(&entry.path());
                }
            }
        } else {
            inspect_file(p);
        }
    }

    ImageImportInspection {
        heic_files,
        animated_files,
        ffmpeg_available: find_ffmpeg_binary().is_some(),
    }
}

pub fn oriented_dimensions(path: &Path) -> Result<(u32, u32)> {
    if is_svg_path(path) {
        let tree = parse_svg_tree(path)?;
        let (w, h, _) = compute_svg_raster_size(&tree)?;
        return Ok((w, h));
    }
    if is_heic_path(path) {
        let png_path = decode_heic_to_cached_png(path)?;
        return Ok(image::image_dimensions(&png_path)?);
    }
    let mut decoder = image::ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let (w, h) = decoder.dimensions();
    Ok(match decoder.orientation()? {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (h, w),
        _ => (w, h),
    })
}

pub fn open_oriented(path: &Path) -> Result<DynamicImage> {
    if is_svg_path(path) {
        return render_svg_to_image(path);
    }
    if is_heic_path(path) {
        let png_path = decode_heic_to_cached_png(path)?;
        return Ok(image::ImageReader::open(&png_path)?.with_guessed_format()?.decode()?);
    }
    let mut decoder = image::ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

pub fn has_orientation_transform(path: &Path) -> Result<bool> {
    if is_svg_path(path) || is_heic_path(path) {
        return Ok(false);
    }
    let mut decoder = image::ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    Ok(decoder.orientation()? != Orientation::NoTransforms)
}

pub fn validate_rotation(degrees: u16) -> Result<()> {
    if ![0, 90, 180, 270].contains(&degrees) {
        bail!("图片旋转角度必须是 0、90、180 或 270 度");
    }
    Ok(())
}

/// Clockwise, in memory only. The source file is never rewritten.
pub fn rotate(image: DynamicImage, degrees: u16) -> Result<DynamicImage> {
    validate_rotation(degrees)?;
    Ok(match degrees {
        90 => image.rotate90(),
        180 => image.rotate180(),
        270 => image.rotate270(),
        _ => image,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, Rgba};

    #[test]
    fn phone_exif_orientation_matches_browser_pixels_without_rewriting_source() {
        let path = crate::util::fs::temp_named_path("docsy-exif-phone", "jpg");
        let _guard = crate::util::fs::TempPathGuard::new(path.clone());
        let source = include_bytes!("../pdf/fixtures/oriented-phone.jpg");
        std::fs::write(&path, source).unwrap();
        let corrected = open_oriented(&path).unwrap().to_rgb8();
        assert_eq!(corrected.dimensions(), (60, 120));
        assert_eq!(oriented_dimensions(&path).unwrap(), (60, 120));
        assert!(corrected.get_pixel(30, 10)[0] > 200);
        assert!(corrected.get_pixel(30, 110)[2] > 200);
        assert_eq!(std::fs::read(&path).unwrap(), source);
    }

    #[test]
    fn clockwise_rotations_preserve_pixels_and_reject_arbitrary_angles() {
        let mut src = image::RgbImage::new(2, 3);
        src.put_pixel(0, 0, image::Rgb([255, 0, 0]));
        src.put_pixel(1, 2, image::Rgb([0, 0, 255]));
        let dyn_img = DynamicImage::ImageRgb8(src.clone());
        let r90 = rotate(dyn_img.clone(), 90).unwrap().to_rgb8();
        assert_eq!(r90.dimensions(), (3, 2));
        assert_eq!(*r90.get_pixel(2, 0), image::Rgb([255, 0, 0]));
        let r180 = rotate(dyn_img.clone(), 180).unwrap().to_rgb8();
        assert_eq!(r180.dimensions(), (2, 3));
        assert_eq!(*r180.get_pixel(1, 2), image::Rgb([255, 0, 0]));
        let r270 = rotate(dyn_img.clone(), 270).unwrap().to_rgb8();
        assert_eq!(r270.dimensions(), (3, 2));
        assert_eq!(*r270.get_pixel(0, 1), image::Rgb([255, 0, 0]));
        assert!(rotate(dyn_img, 45).is_err());
    }

    #[test]
    fn renders_svg_to_crisp_rgba_image_and_reports_dimensions() {
        let path = crate::util::fs::temp_named_path("docsy-svg-test", "svg");
        let _guard = crate::util::fs::TempPathGuard::new(path.clone());
        fs::write(
            &path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100">
                <rect x="0" y="0" width="200" height="100" fill="#ff0000"/>
            </svg>"##,
        )
        .unwrap();
        let (w, h) = oriented_dimensions(&path).unwrap();
        assert!(w >= 400 && h >= 200);
        assert_eq!(w, h * 2);
        let rendered = open_oriented(&path).unwrap().to_rgba8();
        assert_eq!(rendered.dimensions(), (w, h));
        let center = rendered.get_pixel(w / 2, h / 2);
        assert!(center[0] > 240 && center[1] < 10 && center[2] < 10 && center[3] == 255);
        assert!(!is_animated_image(&path).unwrap());
    }

    #[test]
    fn detects_static_and_animated_gif_and_decodes_first_frame() {
        let static_gif = crate::util::fs::temp_named_path("docsy-static-gif", "gif");
        let anim_gif = crate::util::fs::temp_named_path("docsy-anim-gif", "gif");
        let _g1 = crate::util::fs::TempPathGuard::new(static_gif.clone());
        let _g2 = crate::util::fs::TempPathGuard::new(anim_gif.clone());

        let red = RgbaImage::from_pixel(16, 12, Rgba([255, 0, 0, 255]));
        let blue = RgbaImage::from_pixel(16, 12, Rgba([0, 0, 255, 255]));

        {
            let f = fs::File::create(&static_gif).unwrap();
            let mut enc = GifEncoder::new(f);
            enc.encode_frame(Frame::from_parts(red.clone(), 0, 0, Delay::from_numer_denom_ms(100, 1)))
                .unwrap();
        }
        {
            let f = fs::File::create(&anim_gif).unwrap();
            let mut enc = GifEncoder::new(f);
            enc.encode_frame(Frame::from_parts(red, 0, 0, Delay::from_numer_denom_ms(100, 1)))
                .unwrap();
            enc.encode_frame(Frame::from_parts(blue, 0, 0, Delay::from_numer_denom_ms(100, 1)))
                .unwrap();
        }

        assert!(!is_animated_image(&static_gif).unwrap());
        assert!(is_animated_image(&anim_gif).unwrap());
        assert_eq!(oriented_dimensions(&anim_gif).unwrap(), (16, 12));
        let first_frame = open_oriented(&anim_gif).unwrap().to_rgb8();
        assert!(first_frame.get_pixel(8, 6)[0] > 240);

        let inspection = inspect_image_import_requirements(&[
            static_gif.to_string_lossy().to_string(),
            anim_gif.to_string_lossy().to_string(),
        ]);
        assert_eq!(inspection.animated_files.len(), 1);
        assert!(inspection.animated_files[0].ends_with(".gif"));
    }
}
