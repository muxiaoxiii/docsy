use crate::external::ExternalTool;
use anyhow::{Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FFMPEG_EXTRACT_IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const MAX_FFMPEG_STDERR_BYTES: usize = 64 * 1024;
static FFMPEG_OP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempPrefixGuard {
    output_dir: PathBuf,
    temp_prefix: String,
    active: bool,
}

impl TempPrefixGuard {
    fn new(output_dir: PathBuf, temp_prefix: String) -> Self {
        Self {
            output_dir,
            temp_prefix,
            active: true,
        }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for TempPrefixGuard {
    fn drop(&mut self) {
        if self.active {
            cleanup_temp_files(&self.output_dir, &self.temp_prefix);
        }
    }
}

struct SubprocessPidGuard {
    op_id: String,
}

impl SubprocessPidGuard {
    fn register(pid: u32) -> Self {
        let seq = FFMPEG_OP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let op_id = format!("ffmpeg_extract:{}:{seq}", std::process::id());
        if let Some(registry) = crate::get_subprocess_registry() {
            registry.register(&op_id, pid);
        }
        Self { op_id }
    }
}

impl Drop for SubprocessPidGuard {
    fn drop(&mut self) {
        if let Some(registry) = crate::get_subprocess_registry() {
            registry.unregister(&self.op_id);
        }
    }
}

pub fn extract(
    args: &serde_json::Value,
    token: &tokio_util::sync::CancellationToken,
) -> Result<serde_json::Value> {
    let started = Instant::now();
    let ffmpeg = crate::external::FfmpegTool;

    let input = args
        .get("input")
        .and_then(|v| v.as_str())
        .filter(|v| !v.trim().is_empty())
        .context("缺少视频文件")?;
    let input_path = Path::new(input);
    if !input_path.exists() {
        anyhow::bail!("视频文件不存在: {}", input);
    }
    // Resolve absolute input path before setting child current_dir(&output_dir)
    let abs_input = std::fs::canonicalize(input_path).unwrap_or_else(|_| {
        if input_path.is_absolute() {
            input_path.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(input_path)
        }
    });

    let output_dir = output_dir_for(input_path, args)?;
    std::fs::create_dir_all(&output_dir).context("创建抽帧输出目录失败")?;

    let format = normalized_format(args);
    let prefix = output_prefix_for(input_path, args);
    let run_id = chrono::Local::now().format("%Y%m%d_%H%M%S_%3f");
    let seq = FFMPEG_OP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_prefix = format!(".docsy_tmp_{run_id}_{seq}");
    let mut temp_guard = TempPrefixGuard::new(output_dir.clone(), temp_prefix.clone());
    // Pass only a relative filename pattern with current_dir(&output_dir) so `%` in
    // parent directories or video names never breaks FFmpeg's image2 sequence muxer.
    let relative_output_pattern = format!("{temp_prefix}_%06d.{format}");
    let fps = args.get("fps").and_then(|v| v.as_f64()).unwrap_or(1.0);
    if !fps.is_finite() || fps <= 0.0 {
        anyhow::bail!("抽帧频率必须大于 0");
    }
    let time_range = time_range_args(args)?;

    let drawtext = drawtext_filter(args, time_range.start.unwrap_or(0.0));
    let bin = if drawtext.is_some() {
        ffmpeg.binary_path_with_drawtext().map_err(|error| {
            anyhow::anyhow!(
                "当前 FFmpeg 不支持 drawtext，无法添加时间戳水印。请关闭水印或安装支持 drawtext 的 FFmpeg：{error}"
            )
        })?
    } else {
        ffmpeg.binary_path()?
    };
    let mut filters = vec![format!("fps={fps}")];
    if let Some(drawtext) = drawtext {
        filters.push(drawtext);
    }

    let mut cmd = crate::external::hidden_command(&bin);
    cmd.current_dir(&output_dir);
    cmd.arg("-nostdin").arg("-hide_banner").arg("-y");
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    if let Some(start) = time_range.start {
        cmd.arg("-ss").arg(format_seconds_arg(start));
    }
    cmd.arg("-i").arg(&abs_input);
    if let Some(duration) = time_range.duration {
        cmd.arg("-t").arg(format_seconds_arg(duration));
    }
    cmd.arg("-vf").arg(filters.join(","));

    match format.as_str() {
        "jpg" => {
            let quality = args.get("quality").and_then(|v| v.as_u64()).unwrap_or(90);
            cmd.arg("-q:v").arg(jpeg_qscale(quality).to_string());
        }
        "png" => {
            cmd.arg("-compression_level").arg("6");
        }
        _ => {}
    }

    cmd.arg(&relative_output_pattern);

    let mut child = cmd.spawn().context("启动 ffmpeg 进程失败")?;
    let _pid_guard = SubprocessPidGuard::register(child.id());
    let mut stderr = child.stderr.take().context("无法捕获 ffmpeg stderr")?;

    // Raw chunk reader updates activity timestamp on `\r`-only FFmpeg progress updates
    // and tolerates non-UTF-8 bytes while capping retained stderr at 64 KiB.
    let last_activity_ms = Arc::new(AtomicU64::new(0));
    let reader_activity = Arc::clone(&last_activity_ms);
    let stderr_thread = std::thread::spawn(move || {
        let mut retained = Vec::new();
        let mut buf = [0_u8; 8192];
        loop {
            match stderr.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let elapsed_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                    reader_activity.store(elapsed_ms, Ordering::Relaxed);
                    let remaining = MAX_FFMPEG_STDERR_BYTES.saturating_sub(retained.len());
                    if remaining > 0 {
                        retained.extend_from_slice(&buf[..n.min(remaining)]);
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        retained
    });

    // Main poll loop: always checks cancel + idle timeout + try_wait (never blocks on child.wait())
    let exit_status = loop {
        if token.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_thread.join();
            return Ok(serde_json::json!({
                "cancelled": true,
                "count": 0,
                "elapsed": started.elapsed().as_millis(),
            }));
        }

        let now_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        let last_ms = last_activity_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(last_ms) > FFMPEG_EXTRACT_IDLE_TIMEOUT.as_millis() as u64 {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_thread.join();
            anyhow::bail!(
                "ffmpeg 抽帧超时：{}秒内无输出",
                FFMPEG_EXTRACT_IDLE_TIMEOUT.as_secs()
            );
        }

        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stderr_thread.join();
                anyhow::bail!("检查 ffmpeg 进程状态失败: {}", e);
            }
        }
    };

    let stderr_bytes = stderr_thread.join().unwrap_or_default();

    if !exit_status.success() {
        let stderr_text = String::from_utf8_lossy(&stderr_bytes);
        anyhow::bail!("ffmpeg 抽帧失败: {}", stderr_text.trim());
    }

    let frames = rename_extracted_frames(
        &output_dir,
        &temp_prefix,
        &prefix,
        &format,
        fps,
        time_range.start.unwrap_or(0.0),
    )?;
    temp_guard.disarm();
    Ok(serde_json::json!({
        "output_dir": output_dir.display().to_string(),
        "count": frames.len(),
        "elapsed": started.elapsed().as_millis(),
        "frames": frames,
        "cancelled": false,
    }))
}

fn cleanup_temp_files(output_dir: &Path, temp_prefix: &str) {
    if let Ok(entries) = std::fs::read_dir(output_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.starts_with(temp_prefix) {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct TimeRange {
    start: Option<f64>,
    duration: Option<f64>,
}

fn time_range_args(args: &serde_json::Value) -> Result<TimeRange> {
    let start = parse_time_arg(
        args.get("start_time").or_else(|| args.get("startTime")),
        "开始时间",
    )?;
    let end = parse_time_arg(
        args.get("end_time").or_else(|| args.get("endTime")),
        "结束时间",
    )?;
    if let Some(value) = start {
        if !value.is_finite() || value < 0.0 {
            anyhow::bail!("开始时间不能为负数");
        }
    }
    if let Some(value) = end {
        if !value.is_finite() || value <= 0.0 {
            anyhow::bail!("结束时间必须大于 0");
        }
    }
    let duration = match (start, end) {
        (Some(start), Some(end)) if end <= start => anyhow::bail!("结束时间必须晚于开始时间"),
        (Some(start), Some(end)) => Some(end - start),
        (None, Some(end)) => Some(end),
        _ => None,
    };
    Ok(TimeRange { start, duration })
}

fn parse_time_arg(value: Option<&serde_json::Value>, label: &str) -> Result<Option<f64>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if let Some(number) = value.as_f64() {
        return Ok(Some(number));
    }
    let text = value
        .as_str()
        .with_context(|| format!("{label}格式无效，请输入秒数或 HH:MM:SS"))?
        .trim();
    if text.is_empty() {
        return Ok(None);
    }
    parse_time_text(text)
        .map(Some)
        .with_context(|| format!("{label}格式无效，请输入秒数或 HH:MM:SS"))
}

fn parse_time_text(text: &str) -> Option<f64> {
    if let Ok(seconds) = text.parse::<f64>() {
        return seconds.is_finite().then_some(seconds);
    }
    let parts: Vec<&str> = text.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let values: Vec<f64> = parts
        .iter()
        .map(|part| part.parse::<f64>().ok())
        .collect::<Option<_>>()?;
    if values
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return None;
    }
    if values[values.len() - 1] >= 60.0 || values[values.len() - 2] >= 60.0 {
        return None;
    }
    Some(match values.as_slice() {
        [minutes, seconds] => minutes * 60.0 + seconds,
        [hours, minutes, seconds] => hours * 3600.0 + minutes * 60.0 + seconds,
        _ => return None,
    })
}

fn format_seconds_arg(seconds: f64) -> String {
    format!("{:.3}", seconds.max(0.0))
}

pub fn list_output_frames(dir: &str) -> Result<Vec<String>> {
    list_output_frames_path(Path::new(dir))
}

fn output_dir_for(input: &Path, args: &serde_json::Value) -> Result<PathBuf> {
    if let Some(dir) = args
        .get("output_dir")
        .and_then(|v| v.as_str())
        .filter(|v| !v.trim().is_empty())
    {
        return Ok(PathBuf::from(dir));
    }

    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
    Ok(parent
        .join("_docsy_video_frames")
        .join(format!("{}_{}", sanitize_name(stem), ts)))
}

fn output_prefix_for(input: &Path, args: &serde_json::Value) -> String {
    if let Some(prefix) = args
        .get("filename_prefix")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        return sanitize_name(prefix);
    }

    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    sanitize_name(stem)
}

fn normalized_format(args: &serde_json::Value) -> String {
    match args.get("format").and_then(|v| v.as_str()) {
        Some("png") => "png".into(),
        _ => "jpg".into(),
    }
}

fn jpeg_qscale(quality: u64) -> u64 {
    let quality = quality.clamp(1, 100);
    31 - ((quality - 1) * 29 / 99)
}

fn drawtext_filter(args: &serde_json::Value, start_offset_seconds: f64) -> Option<String> {
    let ts = args.get("timestamp")?;
    if !ts.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false) {
        return None;
    }

    let color = match ts.get("color").and_then(|v| v.as_str()).unwrap_or("white") {
        "black" => "black",
        "red" => "red",
        "yellow" => "yellow",
        "green" => "lime",
        _ => "white",
    };
    let (x, y) = match ts
        .get("position")
        .and_then(|v| v.as_str())
        .unwrap_or("top-left")
    {
        "top-right" => ("w-tw-16", "16"),
        "bottom-left" => ("16", "h-th-16"),
        "bottom-right" => ("w-tw-16", "h-th-16"),
        _ => ("16", "16"),
    };

    let pts_expr = if start_offset_seconds > 0.0 {
        format!("%{{pts\\:hms\\:{:.3}}}", start_offset_seconds)
    } else {
        "%{pts\\:hms}".to_string()
    };

    Some(format!(
        "drawtext=text='{pts_expr}':x={x}:y={y}:fontcolor={color}:fontsize=24:box=1:boxcolor=black@0.45:boxborderw=6"
    ))
}

fn list_output_frames_path(dir: &Path) -> Result<Vec<String>> {
    if !dir.is_dir() {
        anyhow::bail!("输出目录不存在: {}", dir.display());
    }

    let mut frames = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().and_then(|v| v.to_str()).unwrap_or("");
        if name.starts_with('.') {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "bmp") {
            frames.push(path.display().to_string());
        }
    }
    frames.sort_by(|a, b| crate::sort_utils::natural_cmp(a, b));
    Ok(frames)
}

fn rename_extracted_frames(
    output_dir: &Path,
    temp_prefix: &str,
    prefix: &str,
    format: &str,
    fps: f64,
    timeline_offset_seconds: f64,
) -> Result<Vec<String>> {
    let mut temp_frames = Vec::new();
    for entry in std::fs::read_dir(output_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().and_then(|v| v.to_str()).unwrap_or("");
        if name.starts_with(temp_prefix) {
            temp_frames.push(path);
        }
    }
    temp_frames.sort();

    let mut frames = Vec::with_capacity(temp_frames.len());
    for (idx, path) in temp_frames.into_iter().enumerate() {
        let seq = idx + 1;
        let seconds = timeline_offset_seconds + idx as f64 / fps;
        let time = format_frame_time(seconds);
        let file_name = format!("{prefix}_{time}_frame_{seq:04}.{format}");
        let target = unique_frame_path(output_dir, &file_name);
        std::fs::rename(&path, &target).with_context(|| {
            format!(
                "重命名抽帧文件失败: {} -> {}",
                path.display(),
                target.display()
            )
        })?;
        frames.push(target.display().to_string());
    }
    Ok(frames)
}

fn unique_frame_path(output_dir: &Path, file_name: &str) -> PathBuf {
    let candidate = output_dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(file_name);
    let stem = path.file_stem().and_then(|v| v.to_str()).unwrap_or("frame");
    let ext = path.extension().and_then(|v| v.to_str()).unwrap_or("jpg");
    for idx in 2.. {
        let candidate = output_dir.join(format!("{stem}_{idx}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

fn format_frame_time(seconds: f64) -> String {
    let total_ms = (seconds.max(0.0) * 1000.0).round() as u64;
    let hours = total_ms / 3_600_000;
    let minutes = (total_ms % 3_600_000) / 60_000;
    let secs = (total_ms % 60_000) / 1000;
    let millis = total_ms % 1000;
    format!("{hours:02}_{minutes:02}_{secs:02}_{millis:03}")
}

fn sanitize_name(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let sanitized = sanitized.trim().trim_end_matches(['.', ' ']);
    if sanitized.is_empty() {
        "video".into()
    } else {
        sanitized.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_output_prefix_uses_video_name_without_run_timestamp() {
        let args = serde_json::json!({});
        let prefix = output_prefix_for(Path::new("/tmp/证据 视频.mp4"), &args);
        assert_eq!(prefix, "证据 视频");
    }

    #[test]
    fn output_prefix_only_replaces_cross_platform_invalid_characters() {
        assert_eq!(sanitize_name("证据（微信） 01"), "证据（微信） 01");
        assert_eq!(sanitize_name("证据:微信?.mp4 "), "证据_微信_.mp4");
    }

    #[test]
    fn frame_time_is_filename_safe_and_precise() {
        assert_eq!(format_frame_time(0.0), "00_00_00_000");
        assert_eq!(format_frame_time(3.5), "00_00_03_500");
        assert_eq!(format_frame_time(3661.25), "01_01_01_250");
    }

    #[test]
    fn parses_video_time_range() {
        let range = time_range_args(&serde_json::json!({
            "startTime": "01:30:00",
            "endTime": "01:35:30"
        }))
        .unwrap();
        assert_eq!(range.start, Some(5400.0));
        assert_eq!(range.duration, Some(330.0));
    }

    #[test]
    fn rejects_reversed_video_time_range() {
        let err = time_range_args(&serde_json::json!({
            "startTime": "10",
            "endTime": "5"
        }))
        .unwrap_err();
        assert!(err.to_string().contains("结束时间必须晚于开始时间"));
    }

    #[test]
    fn rejects_nonempty_invalid_video_time() {
        let err = time_range_args(&serde_json::json!({ "startTime": "tomorrow" })).unwrap_err();
        assert!(err.to_string().contains("开始时间格式无效"));
        let err = time_range_args(&serde_json::json!({ "endTime": "01:99" })).unwrap_err();
        assert!(err.to_string().contains("结束时间格式无效"));
    }

    #[test]
    fn lists_supported_image_frames_in_sorted_order() {
        let dir = crate::util::fs::temp_named_path("docsy-list-frames", "dir");
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["c.bmp", "a.jpg", "ignore.txt", "b.webp"] {
            std::fs::write(dir.join(name), b"stub").unwrap();
        }
        let listed = list_output_frames(dir.to_str().unwrap()).unwrap();
        assert_eq!(
            listed,
            vec![
                dir.join("a.jpg").display().to_string(),
                dir.join("b.webp").display().to_string(),
                dir.join("c.bmp").display().to_string(),
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn drawtext_filter_includes_start_offset_for_seeked_ranges() {
        let args = serde_json::json!({
            "timestamp": { "enabled": true, "position": "bottom-right", "color": "yellow" }
        });
        let zero = drawtext_filter(&args, 0.0).unwrap();
        assert!(zero.contains("%{pts\\:hms}"));
        let shifted = drawtext_filter(&args, 65.5).unwrap();
        assert!(shifted.contains("%{pts\\:hms\\:65.500}"));
    }

    #[test]
    fn list_output_frames_skips_hidden_temp_files_and_uses_natural_sort() {
        let dir = crate::util::fs::temp_named_path("docsy-list-natural", "dir");
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        for name in [".docsy_tmp_0001.jpg", "._apple.jpg", "frame_10.jpg", "frame_2.jpg"] {
            std::fs::write(dir.join(name), b"stub").unwrap();
        }
        let listed = list_output_frames(dir.to_str().unwrap()).unwrap();
        assert_eq!(
            listed,
            vec![
                dir.join("frame_2.jpg").display().to_string(),
                dir.join("frame_10.jpg").display().to_string(),
            ]
        );
    }

    #[test]
    fn rejects_zero_end_time() {
        let err = time_range_args(&serde_json::json!({ "endTime": "0" })).unwrap_err();
        assert!(err.to_string().contains("大于 0"), "{err}");
    }

    #[test]
    fn real_ffmpeg_extract_handles_percent_in_dir_and_real_sample_video() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../test-pdf/视频车速/【证据3-1】2025年12月31日被告一在抖音平台发布的《毕总爆硅宝密封胶 降成本检测含白油》之区块链取证录屏.mp4",
        );
        if !sample.is_file() || crate::external::FfmpegTool.binary_path().is_err() {
            return;
        }
        let probed = crate::ffmpeg::probe::probe_video(sample.to_str().unwrap()).unwrap();
        assert_eq!(probed["width"].as_u64(), Some(1080));
        assert_eq!(probed["height"].as_u64(), Some(1920));
        assert!(probed["duration"].as_f64().unwrap() > 190.0);
        assert!(probed["fps"].as_f64().unwrap() > 20.0);

        let root = crate::util::fs::temp_named_path("docsy-ffmpeg-100%dir", "dir");
        let out_dir = root.join("100%测试_%s_输出");
        std::fs::create_dir_all(&out_dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(root).unwrap();

        let token = tokio_util::sync::CancellationToken::new();
        let res = extract(
            &serde_json::json!({
                "input": sample.to_string_lossy(),
                "output_dir": out_dir.to_string_lossy(),
                "fps": 1.0,
                "start_time": "1.0",
                "end_time": "2.5",
                "format": "jpg",
                "quality": 85,
                "filename_prefix": "证据_100%_片段"
            }),
            &token,
        )
        .unwrap();
        assert_eq!(res["cancelled"].as_bool(), Some(false));
        let frames = res["frames"].as_array().unwrap();
        assert!(!frames.is_empty(), "expected at least 1 extracted frame");
        let first_frame = Path::new(frames[0].as_str().unwrap());
        let decoded = image::open(first_frame).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (1080, 1920));
        // Ensure zero leaked .docsy_tmp_* artifacts remain
        for entry in std::fs::read_dir(&out_dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            assert!(!name.starts_with(".docsy_tmp_"), "leaked temp file: {name}");
        }
    }
}
