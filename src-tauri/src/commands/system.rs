use crate::error::DocsyError;

#[cfg(test)]
mod preview_tests {
    use super::preview_image_data_url;
    use base64::Engine;

    #[test]
    fn detail_preview_supports_high_resolution_and_rotation_without_modifying_source() {
        let path = crate::util::fs::temp_named_path("docsy-detail-preview", "png");
        image::RgbaImage::from_pixel(2400, 1200, image::Rgba([20, 40, 60, 80])).save(&path).unwrap();
        let original = std::fs::read(&path).unwrap();
        for (edge, angle, dimensions) in [(None, 0, (1600, 800)), (Some(4096), 90, (1200, 2400))] {
            let preview = preview_image_data_url(path.to_str().unwrap(), edge, angle).unwrap();
            let bytes = base64::engine::general_purpose::STANDARD.decode(preview.split_once(',').unwrap().1).unwrap();
            let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
            assert_eq!(decoded.dimensions(), dimensions);
            assert_eq!(decoded.get_pixel(0, 0).0, [20, 40, 60, 80]);
        }
        assert_eq!(std::fs::read(&path).unwrap(), original);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn transparent_png_preview_preserves_alpha() {
        let path = std::env::temp_dir().join(format!("docsy-alpha-{}.png", std::process::id()));
        image::RgbaImage::from_pixel(4, 4, image::Rgba([20, 40, 60, 80])).save(&path).unwrap();
        let preview = preview_image_data_url(path.to_str().unwrap(), Some(160), 0).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(preview.strip_prefix("data:image/png;base64,").unwrap()).unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0, [20, 40, 60, 80]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn open_path_rejects_unc_and_executable_files() {
        assert!(super::open_path(r"\\attacker\share\doc.pdf".into()).is_err());
        assert!(super::open_path("//attacker/share/doc.pdf".into()).is_err());

        let dir = crate::util::fs::temp_named_path("docsy-open-sec", "dir");
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let sh = dir.join("evil.sh");
        std::fs::write(&sh, b"#!/bin/sh\necho hi\n").unwrap();
        assert!(super::open_path(sh.display().to_string()).is_err());
        let exe = dir.join("evil.EXE");
        std::fs::write(&exe, b"MZ").unwrap();
        assert!(super::open_path(exe.display().to_string()).is_err());
        let app_dir = dir.join("Evil.app");
        std::fs::create_dir_all(&app_dir).unwrap();
        assert!(super::open_path(app_dir.display().to_string()).is_err());
    }
}

fn is_unc_network_path(raw: &str) -> bool {
    raw.starts_with("\\\\") || raw.starts_with("//")
}

fn is_dangerous_executable_ext(path: &std::path::Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe"
            | "bat"
            | "cmd"
            | "com"
            | "msi"
            | "msp"
            | "ps1"
            | "psm1"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "wsh"
            | "scr"
            | "pif"
            | "lnk"
            | "hta"
            | "cpl"
            | "reg"
            | "sh"
            | "bash"
            | "zsh"
            | "command"
            | "app"
            | "pkg"
            | "dmg"
            | "dll"
            | "dylib"
            | "so"
    )
}

#[tauri::command]
pub fn open_path(path: String) -> Result<(), DocsyError> {
    if is_unc_network_path(&path) {
        return Err(DocsyError::InvalidArgument {
            message: "出于安全限制，不允许直接打开网络共享（UNC）路径".into(),
        });
    }
    let path = std::path::PathBuf::from(&path);
    let meta = std::fs::metadata(&path).map_err(|_| DocsyError::FileNotFound {
        path: path.display().to_string(),
    })?;
    if (meta.is_file() || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")))
        && is_dangerous_executable_ext(&path)
    {
        return Err(DocsyError::InvalidArgument {
            message: "出于安全限制，不允许通过应用直接运行可执行程序或脚本文件".into(),
        });
    }
    open::that(&path).map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), DocsyError> {
    let parsed = reqwest::Url::parse(&url).map_err(|_| DocsyError::InvalidArgument {
        message: "下载地址无效".into(),
    })?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err(DocsyError::InvalidArgument {
            message: "只能打开 HTTPS 下载地址".into(),
        });
    }
    open::that(parsed.as_str()).map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })
}

/// 打开文档预览中的安全链接：允许 http / https（需含主机名）与 mailto，拒绝 file/javascript/data 等危险协议。
#[tauri::command]
pub fn open_document_link(url: String) -> Result<(), DocsyError> {
    if url.chars().any(char::is_control) {
        return Err(DocsyError::InvalidArgument {
            message: "链接包含非法控制字符".into(),
        });
    }
    let parsed = reqwest::Url::parse(&url).map_err(|_| DocsyError::InvalidArgument {
        message: "链接地址无效".into(),
    })?;
    let allowed = match parsed.scheme() {
        "https" | "http" => parsed.host_str().is_some(),
        "mailto" => !parsed.path().trim().is_empty(),
        _ => false,
    };
    if !allowed {
        return Err(DocsyError::InvalidArgument {
            message: "仅支持打开 http、https 或 mailto 链接".into(),
        });
    }
    open::that(parsed.as_str()).map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })
}

#[tauri::command]
pub fn write_frontend_log(level: String, target: String, message: String, context: Option<String>) {
    const MAX_MSG_CHARS: usize = 4096;
    const MAX_CTX_BYTES: usize = 32 * 1024;
    let bounded_msg: String = message.chars().take(MAX_MSG_CHARS).collect();
    let bounded_target: String = target.chars().take(128).collect();
    let ctx = context
        .filter(|s| s.len() <= MAX_CTX_BYTES)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(serde_json::Value::Null);
    let _ = crate::app_log::write_frontend(crate::app_log::FrontendLogEntry {
        level,
        target: bounded_target,
        message: bounded_msg,
        context: Some(ctx),
    });
}

#[tauri::command]
pub fn open_log_file() -> Result<(), DocsyError> {
    let path = crate::app_log::log_file_path().map_err(|e| DocsyError::Unknown { message: e })?;
    open::that(&path).map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })
}

#[tauri::command]
pub fn open_log_dir() -> Result<(), DocsyError> {
    let path = crate::app_log::log_dir().map_err(|e| DocsyError::Unknown { message: e })?;
    open::that(&path).map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })
}

#[tauri::command]
pub async fn compose_log_email() -> Result<serde_json::Value, DocsyError> {
    crate::commands::run_blocking(compose_log_email_impl)
        .await
        .map_err(|message| DocsyError::Unknown { message })
}

fn compose_log_email_impl() -> anyhow::Result<serde_json::Value> {
    let source_log_path = crate::app_log::log_file_path().map_err(anyhow::Error::msg)?;
    if !source_log_path.exists() {
        anyhow::bail!("当前日志文件尚未生成");
    }
    let log_path =
        crate::app_log::create_sanitized_log_copy(&source_log_path).map_err(anyhow::Error::msg)?;

    let recipient = "oonlyxin@outlook.com";
    let subject = format!(
        "Docsy {} 运行日志（{}）",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS
    );
    let body = "你好，附件是 Docsy 自动生成的脱敏运行日志，文件路径和文件名已替换。\n\n问题描述：\n复现步骤：\n期望结果：\n实际结果：\n";

    if compose_email_with_attachment(recipient, &subject, body, &log_path).is_ok() {
        return Ok(serde_json::json!({
            "attached": true,
            "logPath": log_path.display().to_string(),
            "message": "已创建邮件草稿并附加脱敏日志，请检查后发送"
        }));
    }

    open_email_fallback(recipient, &subject, body, &log_path)?;
    Ok(serde_json::json!({
        "attached": false,
        "logPath": log_path.display().to_string(),
        "message": "邮件客户端不支持自动添加附件，已创建邮件草稿并定位脱敏日志，请手动添加后发送"
    }))
}

#[cfg(target_os = "macos")]
fn compose_email_with_attachment(
    recipient: &str,
    subject: &str,
    body: &str,
    log_path: &std::path::Path,
) -> anyhow::Result<()> {
    let script = r#"
on run argv
    set recipientAddress to item 1 of argv
    set messageSubject to item 2 of argv
    set messageBody to item 3 of argv
    set attachmentFile to POSIX file (item 4 of argv)
    tell application "Mail"
        set draftMessage to make new outgoing message with properties {subject:messageSubject, content:messageBody, visible:true}
        tell draftMessage
            make new to recipient at end of to recipients with properties {address:recipientAddress}
            tell content
                make new attachment with properties {file name:attachmentFile} at after last paragraph
            end tell
        end tell
        activate
    end tell
end run
"#;
    let mut cmd = crate::external::hidden_command("osascript");
    cmd.arg("-e")
        .arg(script)
        .arg(recipient)
        .arg(subject)
        .arg(body)
        .arg(log_path);
    let output = crate::external::command_output_with_timeout(
        &mut cmd,
        std::time::Duration::from_secs(15),
    )?;
    if !output.status.success() {
        anyhow::bail!(crate::external::command_failure_detail(&output));
    }
    Ok(())
}

#[cfg(windows)]
fn compose_email_with_attachment(
    recipient: &str,
    subject: &str,
    body: &str,
    log_path: &std::path::Path,
) -> anyhow::Result<()> {
    // Pass values through environment variables to prevent PowerShell quoting/curly-quote injection.
    let script = "$ErrorActionPreference='Stop'; \
         $outlook=New-Object -ComObject Outlook.Application; \
         $mail=$outlook.CreateItem(0); \
         $mail.To=$env:DOCSY_MAIL_TO; $mail.Subject=$env:DOCSY_MAIL_SUBJECT; $mail.Body=$env:DOCSY_MAIL_BODY; \
         [void]$mail.Attachments.Add($env:DOCSY_MAIL_ATTACHMENT); $mail.Display()";
    let mut cmd = crate::external::hidden_command("powershell");
    cmd.arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-Command")
        .arg(script)
        .env("DOCSY_MAIL_TO", recipient)
        .env("DOCSY_MAIL_SUBJECT", subject)
        .env("DOCSY_MAIL_BODY", body)
        .env("DOCSY_MAIL_ATTACHMENT", log_path);
    let output = crate::external::command_output_with_timeout(
        &mut cmd,
        std::time::Duration::from_secs(15),
    )?;
    if !output.status.success() {
        anyhow::bail!(crate::external::command_failure_detail(&output));
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn compose_email_with_attachment(
    _recipient: &str,
    _subject: &str,
    _body: &str,
    _log_path: &std::path::Path,
) -> anyhow::Result<()> {
    anyhow::bail!("当前平台不支持自动添加邮件附件")
}

fn open_email_fallback(
    recipient: &str,
    subject: &str,
    body: &str,
    log_path: &std::path::Path,
) -> anyhow::Result<()> {
    let mut mailto = reqwest::Url::parse(&format!("mailto:{recipient}"))?;
    mailto
        .query_pairs_mut()
        .append_pair("subject", subject)
        .append_pair("body", body);
    open::that(mailto.as_str())?;

    #[cfg(target_os = "macos")]
    {
        let _ = crate::external::hidden_command("open")
            .arg("-R")
            .arg(log_path)
            .spawn();
    }
    #[cfg(windows)]
    {
        let argument = format!("/select,{}", log_path.display());
        let _ = crate::external::hidden_command("explorer")
            .arg(argument)
            .spawn();
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    if let Some(parent) = log_path.parent() {
        let _ = open::that(parent);
    }
    Ok(())
}

#[tauri::command]
pub async fn export_diagnostic_report(
    frontend_snapshots: Option<serde_json::Value>,
) -> Result<serde_json::Value, DocsyError> {
    tauri::async_runtime::spawn_blocking(move || {
        let log_dir = crate::app_log::log_dir().map_err(|e| DocsyError::Unknown { message: e })?;
        std::fs::create_dir_all(&log_dir).map_err(|e| DocsyError::Unknown {
            message: format!("创建日志目录失败: {e}"),
        })?;
        let report_name = format!(
            "diagnostic-{}.json",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        );
        let report_path = log_dir.join(&report_name);

        let system_info = get_diagnostic_info_internal();
        let raw_logs = collect_recent_logs(1000);
        let recent_logs = crate::app_log::redact_log_lines(&raw_logs);
        let mut sanitized_snapshots = frontend_snapshots.unwrap_or(serde_json::Value::Null);
        crate::app_log::redact_json_value(&mut sanitized_snapshots);

        let report = serde_json::json!({
            "generated": chrono::Local::now().to_rfc3339(),
            "system": system_info,
            "recentLogs": recent_logs,
            "frontendSnapshots": sanitized_snapshots,
        });

        let content =
            serde_json::to_vec_pretty(&report).map_err(|e| DocsyError::InvalidArgument {
                message: format!("序列化诊断报告失败: {e}"),
            })?;
        crate::util::fs::write_private_file(&report_path, &content).map_err(|e| {
            DocsyError::Unknown {
                message: format!("写入诊断报告失败: {e}"),
            }
        })?;

        Ok(serde_json::json!({ "path": report_path.display().to_string() }))
    })
    .await
    .map_err(|e| DocsyError::Unknown {
        message: format!("诊断报告任务异常: {e}"),
    })?
}

fn get_diagnostic_info_internal() -> serde_json::Value {
    serde_json::json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "debug": cfg!(debug_assertions),
    })
}

fn collect_recent_logs(max_lines: usize) -> Vec<String> {
    crate::app_log::read_recent_log_lines(max_lines)
}

#[tauri::command]
pub async fn read_image_data_url(path: String, max_edge: Option<u32>, rotation_degrees: Option<u16>) -> Result<String, String> {
    crate::commands::run_blocking(move || preview_image_data_url(&path, max_edge, rotation_degrees.unwrap_or(0))).await
}

#[tauri::command]
pub async fn inspect_image_import_requirements(
    paths: Vec<String>,
) -> Result<crate::util::images::ImageImportInspection, String> {
    crate::commands::run_blocking(move || Ok(crate::util::images::inspect_image_import_requirements(&paths))).await
}

fn preview_image_data_url(path: &str, max_edge: Option<u32>, rotation_degrees: u16) -> anyhow::Result<String> {
    use base64::Engine;
    use std::io::Cursor;

    crate::util::images::validate_rotation(rotation_degrees)?;
    const DEFAULT_PREVIEW_EDGE: u32 = 1600;
    const MAX_PREVIEW_EDGE: u32 = 4096;
    const MAX_SOURCE_PIXELS: u64 = 64_000_000;
    // 源文件大小上限，防止前端传任意大文件读爆内存
    const MAX_SOURCE_BYTES: u64 = 50 * 1024 * 1024;

    let path = std::path::PathBuf::from(path);
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    // 扩展名白名单（大小写不敏感）：允许全部受支持的图片格式（含 SVG / GIF / HEIC / HEIF）
    if !crate::util::images::is_supported_image_ext(&ext) {
        anyhow::bail!("不支持的图片格式");
    }
    let meta = std::fs::metadata(&path)
        .map_err(|error| anyhow::anyhow!("无法读取图片文件: {error}"))?;
    if !meta.is_file() {
        anyhow::bail!("目标路径不是有效的图片文件");
    }
    let file_size = meta.len();
    if file_size > MAX_SOURCE_BYTES {
        anyhow::bail!("图片文件过大（超过 50MB），无法生成预览");
    }
    let (width, height) = crate::util::images::oriented_dimensions(&path)
        .map_err(|error| anyhow::anyhow!("无法读取图片尺寸: {error}"))?;
    if u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS {
        anyhow::bail!("图片像素过大，无法安全生成预览缩略图");
    }
    let image = crate::util::images::open_oriented(&path).map_err(|error| anyhow::anyhow!("读取图片失败: {error}"))?;
    let preview_edge = max_edge
        .unwrap_or(DEFAULT_PREVIEW_EDGE)
        .clamp(160, MAX_PREVIEW_EDGE)
        .min(width.max(height));
    let preview = crate::util::images::normalize_to_8bit(crate::util::images::rotate(
        image.thumbnail(preview_edge, preview_edge),
        rotation_degrees,
    )?);
    let has_alpha = preview.color().has_alpha();
    let (format, mime) = if has_alpha || ext == "png" || ext == "webp" || ext == "svg" {
        (image::ImageFormat::Png, "image/png")
    } else {
        (image::ImageFormat::Jpeg, "image/jpeg")
    };
    let mut bytes = Vec::new();
    preview
        .write_to(&mut Cursor::new(&mut bytes), format)
        .map_err(|error| anyhow::anyhow!("生成图片缩略图失败: {error}"))?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{mime};base64,{encoded}"))
}

#[tauri::command]
pub async fn get_diagnostic_info() -> Result<serde_json::Value, DocsyError> {
    tauri::async_runtime::spawn_blocking(build_diagnostic_info)
        .await
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })?
}

fn build_diagnostic_info() -> Result<serde_json::Value, DocsyError> {
    let mut info = serde_json::Map::new();
    info.insert(
        "version".into(),
        serde_json::Value::String(env!("CARGO_PKG_VERSION").into()),
    );
    info.insert(
        "os".into(),
        serde_json::Value::String(std::env::consts::OS.into()),
    );
    info.insert(
        "arch".into(),
        serde_json::Value::String(std::env::consts::ARCH.into()),
    );

    Ok(serde_json::Value::Object(info))
}

/// Respond to a conversion timeout event.
/// `continue_waiting`: true = keep waiting, false = cancel the conversion.
#[tauri::command]
pub fn respond_conversion_timeout(
    state: tauri::State<'_, std::sync::Arc<crate::ConversionState>>,
    continue_waiting: bool,
) -> Result<(), DocsyError> {
    state.set_response(if continue_waiting { 1 } else { 2 });
    Ok(())
}

/// Cancel a running operation by ID.
///
/// MDG-001: 优先使用 OperationManager（CancellationToken），
/// 统一取消入口。
/// OperationManager: CancellationToken-based 异步任务取消（run_managed 注册的任务）
/// SubprocessRegistry: PID-based 外部子进程 kill（qpdf 等外部命令）
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalFileStat {
    pub exists: bool,
    pub is_file: bool,
    pub size: u64,
    pub mtime_ms: Option<u64>,
    pub birthtime_ms: Option<u64>,
}

/// Inspect basic metadata (exists / size / mtime / birthtime) for a local path
/// without depending on `@tauri-apps/plugin-fs` ACL scopes (needed for preview cache
/// and conflict checks on user-dragged files in any directory).
#[tauri::command]
pub async fn stat_local_file(path: String) -> Result<LocalFileStat, DocsyError> {
    if is_unc_network_path(&path) {
        return Ok(LocalFileStat {
            exists: false,
            is_file: false,
            size: 0,
            mtime_ms: None,
            birthtime_ms: None,
        });
    }
    tauri::async_runtime::spawn_blocking(move || {
        let p = std::path::Path::new(&path);
        match std::fs::metadata(p) {
            Ok(meta) => {
                let to_ms = |res: std::io::Result<std::time::SystemTime>| {
                    res.ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as u64)
                };
                Ok(LocalFileStat {
                    exists: true,
                    is_file: meta.is_file(),
                    size: meta.len(),
                    mtime_ms: to_ms(meta.modified()),
                    birthtime_ms: to_ms(meta.created()),
                })
            }
            Err(_) => Ok(LocalFileStat {
                exists: false,
                is_file: false,
                size: 0,
                mtime_ms: None,
                birthtime_ms: None,
            }),
        }
    })
    .await
    .map_err(|err| DocsyError::Unknown {
        message: format!("读取文件状态失败：{err}"),
    })?
}

#[tauri::command]
pub async fn cancel_operation(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    registry: tauri::State<'_, std::sync::Arc<crate::SubprocessRegistry>>,
    operation_id: String,
) -> Result<bool, DocsyError> {
    // Cancel BOTH the OperationManager token AND any registered subprocesses;
    // never short-circuit registry.cancel when manager.cancel returns true.
    let token_cancelled = manager.cancel(&operation_id);
    let registry = std::sync::Arc::clone(registry.inner());
    let op_id_for_proc = operation_id.clone();
    let proc_cancelled = tauri::async_runtime::spawn_blocking(move || registry.cancel(&op_id_for_proc))
        .await
        .map_err(|err| DocsyError::Unknown {
            message: format!("取消子进程失败：{err}"),
        })?;
    Ok(token_cancelled || proc_cancelled)
}

/// 统一取消所有活跃操作（同时取消 OperationManager 异步任务、转换超时等待与 SubprocessRegistry 外部子进程）
#[tauri::command]
pub async fn cancel_all_operations(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    registry: tauri::State<'_, std::sync::Arc<crate::SubprocessRegistry>>,
    conversion_state: tauri::State<'_, std::sync::Arc<crate::ConversionState>>,
) -> Result<(), DocsyError> {
    manager.cancel_all();
    conversion_state.set_response(2);
    let registry = std::sync::Arc::clone(registry.inner());
    tauri::async_runtime::spawn_blocking(move || registry.cancel_all())
        .await
        .map_err(|err| DocsyError::Unknown {
            message: format!("终止子进程失败：{err}"),
        })?;
    Ok(())
}

#[tauri::command]
pub fn register_close_handler(
    close_state: tauri::State<'_, std::sync::Arc<crate::CloseRequestState>>,
) {
    close_state.mark_handler_ready();
}

/// List all currently active operations with metadata (for debugging and UI).
#[tauri::command]
pub fn list_active_operations(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    registry: tauri::State<'_, std::sync::Arc<crate::SubprocessRegistry>>,
) -> Vec<crate::operations::ActiveOperation> {
    let mut list = manager.list_active();
    for (op_id, pid) in registry.list_active() {
        if !list.iter().any(|op| op.operation_id == op_id) {
            list.push(crate::operations::ActiveOperation {
                operation_id: op_id.clone(),
                command: format!("subprocess:{op_id} (PID {pid})"),
                elapsed_ms: 0,
            });
        }
    }
    list
}

/// Close the application after the frontend has confirmed that running work
/// may be interrupted. The first native close request is always intercepted in
/// `lib.rs`; this command marks the retry as approved and performs coordinated
/// cancellation before asking the window to close again.
#[tauri::command]
pub async fn confirm_app_close(
    window: tauri::Window,
    close_state: tauri::State<'_, std::sync::Arc<crate::CloseRequestState>>,
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    registry: tauri::State<'_, std::sync::Arc<crate::SubprocessRegistry>>,
    conversion_state: tauri::State<'_, std::sync::Arc<crate::ConversionState>>,
) -> Result<(), DocsyError> {
    let close_state = std::sync::Arc::clone(close_state.inner());
    let manager = std::sync::Arc::clone(manager.inner());
    let registry = std::sync::Arc::clone(registry.inner());
    let conversion_state = std::sync::Arc::clone(conversion_state.inner());
    manager.cancel_all();
    tauri::async_runtime::spawn_blocking(move || registry.cancel_all())
        .await
        .map_err(|err| DocsyError::Unknown {
            message: format!("关闭前终止子进程失败：{err}"),
        })?;
    if conversion_state
        .timed_out
        .load(std::sync::atomic::Ordering::SeqCst)
    {
        conversion_state.set_response(2);
    }
    close_state.allow_next_close();
    if let Err(err) = window.close() {
        // Do not leave a one-shot close permission armed after a failed close.
        close_state.take_allowed_close();
        return Err(DocsyError::Unknown {
            message: format!("关闭应用失败：{err}"),
        });
    }
    Ok(())
}

#[tauri::command]
pub async fn get_update_config() -> Result<crate::updater::UpdaterConfig, DocsyError> {
    tauri::async_runtime::spawn_blocking(crate::updater::load_updater_config)
        .await
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })
}

#[tauri::command]
pub async fn save_update_config(
    input: crate::updater::SaveUpdaterConfigInput,
) -> Result<crate::updater::UpdaterConfig, DocsyError> {
    tauri::async_runtime::spawn_blocking(move || crate::updater::save_updater_config(input))
        .await
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })?
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })
}

#[tauri::command]
pub async fn check_app_update() -> Result<crate::updater::AppUpdateStatus, DocsyError> {
    tauri::async_runtime::spawn_blocking(crate::updater::check_for_update)
        .await
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })?
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })
}

#[tauri::command]
pub async fn install_app_update(
    app: tauri::AppHandle,
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    registry: tauri::State<'_, std::sync::Arc<crate::SubprocessRegistry>>,
    conversion_state: tauri::State<'_, std::sync::Arc<crate::ConversionState>>,
    auto_relaunch: Option<bool>,
) -> Result<crate::updater::AppUpdateInstallResult, DocsyError> {
    use tauri::Emitter;
    let app_emit = app.clone();
    let (mut result, supports_relaunch) = tauri::async_runtime::spawn_blocking(move || {
        crate::updater::install_update(|ev| {
            let _ = app_emit.emit("docsy:update-progress", &ev);
        })
    })
    .await
    .map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })?
    .map_err(|e| {
        let _ = app.emit(
            "docsy:update-progress",
            crate::updater::UpdateProgressEvent {
                stage: "error".into(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 0,
                message: e.to_string(),
            },
        );
        DocsyError::Unknown {
            message: e.to_string(),
        }
    })?;

    let will_relaunch = supports_relaunch && auto_relaunch.unwrap_or(true);
    result.will_relaunch = will_relaunch;
    if will_relaunch {
        let target_path = result.target_path.clone();
        let mode = crate::updater::detect_install_target().install_mode;
        let _ = app.emit(
            "docsy:update-progress",
            crate::updater::UpdateProgressEvent {
                stage: "relaunching".into(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 100,
                message: "正在重启应用以加载新版本…".into(),
            },
        );
        let app_exit = app.clone();
        let manager_exit = std::sync::Arc::clone(manager.inner());
        let registry_exit = std::sync::Arc::clone(registry.inner());
        let conversion_exit = std::sync::Arc::clone(conversion_state.inner());
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(450));
            manager_exit.cancel_all();
            conversion_exit.set_response(2);
            registry_exit.cancel_all();
            crate::updater::spawn_detached_relaunch(&mode, &target_path);
            std::thread::sleep(std::time::Duration::from_millis(200));
            app_exit.exit(0);
        });
    }
    Ok(result)
}
