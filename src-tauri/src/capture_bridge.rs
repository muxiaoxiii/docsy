//! 本机浏览器采集扩展直传通道 (`http://127.0.0.1:17654..17659`)。
//!
//! 仅允许浏览器扩展（`chrome-extension://`、`moz-extension://`、`edge-extension://`）
//! 通过 `X-Docsy-Capture: 1` 与本机回环地址向 Docsy 投递采集好的矢量 PDF 与网页元数据，
//! 自动落盘至应用数据目录并推送到前端工作台。

use anyhow::{bail, Context, Result};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::util::fs::safe_file_stem;

pub const BRIDGE_PORT_START: u16 = 17654;
pub const BRIDGE_PORT_END: u16 = 17659;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_CAPTURE_PDF_BYTES: usize = 150 * 1024 * 1024;
const MAX_CONCURRENT_BRIDGE_CONNS: usize = 4;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureMetaPayload {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub captured_at: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub headings_count: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceivedCaptureEvent {
    pub path: String,
    pub name: String,
    pub title: Option<String>,
    pub url: Option<String>,
    pub captured_at: Option<String>,
    pub headings_count: usize,
    pub action: String,
}

pub fn captures_dir() -> PathBuf {
    crate::services::history::data_dir().join("captures")
}

pub fn is_allowed_extension_origin(origin: &str) -> bool {
    let trimmed = origin.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    let rest = low
        .strip_prefix("chrome-extension://")
        .or_else(|| low.strip_prefix("moz-extension://"))
        .or_else(|| low.strip_prefix("edge-extension://"));
    let Some(host) = rest else {
        return false;
    };
    let host = host.trim_end_matches('/');
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

fn is_allowed_localhost_host(host_header: Option<&str>, port: u16) -> bool {
    let Some(raw) = host_header.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let low = raw.to_ascii_lowercase();
    low == format!("127.0.0.1:{port}")
        || low == format!("localhost:{port}")
        || low == format!("[::1]:{port}")
}

fn send_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    origin: Option<&str>,
    body: &[u8],
) -> Result<()> {
    let mut header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n",
        body.len()
    );
    if let Some(orig) = origin.filter(|o| is_allowed_extension_origin(o)) {
        header.push_str(&format!(
            "Access-Control-Allow-Origin: {orig}\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, X-Docsy-Capture, X-Docsy-Meta\r\nVary: Origin\r\n"
        ));
    }
    header.push_str("\r\n");
    stream.write_all(header.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()?;
    Ok(())
}

fn send_json(
    stream: &mut TcpStream,
    status: &str,
    origin: Option<&str>,
    value: serde_json::Value,
) -> Result<()> {
    let bytes = serde_json::to_vec(&value)?;
    send_http_response(
        stream,
        status,
        "application/json; charset=utf-8",
        origin,
        &bytes,
    )
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
        return Some((pos, pos + 4));
    }
    if let Some(pos) = buf.windows(2).position(|w| w == b"\n\n") {
        return Some((pos, pos + 2));
    }
    None
}

fn read_http_request(
    stream: &mut TcpStream,
) -> Result<(String, String, HashMap<String, String>, Vec<u8>)> {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    let (header_end, body_start) = loop {
        if std::time::Instant::now() >= deadline {
            bail!("HTTP 请求超时");
        }
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            bail!("客户端提前断开连接");
        }
        raw.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_header_end(&raw) {
            break pos;
        }
        if raw.len() > MAX_HEADER_BYTES {
            bail!("HTTP 请求头过大");
        }
    };

    let head_str = std::str::from_utf8(&raw[..header_end]).context("请求头不是有效 UTF-8")?;
    let mut lines = head_str.lines();
    let request_line = lines.next().context("缺少 HTTP 请求行")?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().context("缺少 HTTP 方法")?.to_ascii_uppercase();
    let target = parts.next().unwrap_or("/").to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    if headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        bail!("LENGTH_REQUIRED");
    }

    let content_len: usize = match headers.get("content-length") {
        Some(raw_len) => raw_len
            .trim()
            .parse::<usize>()
            .map_err(|_| anyhow::anyhow!("BAD_CONTENT_LENGTH"))?,
        None => 0,
    };
    if content_len > MAX_CAPTURE_PDF_BYTES {
        bail!("PAYLOAD_TOO_LARGE");
    }

    // Validate origin & token BEFORE allocating/reading up to 150 MiB of body bytes.
    let origin_header = headers.get("origin").map(String::as_str);
    if method != "OPTIONS" {
        if let Some(orig) = origin_header {
            if !is_allowed_extension_origin(orig) {
                return Ok((method, target, headers, Vec::new()));
            }
        } else if method == "POST" {
            // Reject POST without an allowed browser extension Origin header.
            return Ok((method, target, headers, Vec::new()));
        }
    }
    if method == "POST"
        && headers
            .get("x-docsy-capture")
            .map(|v| v.trim() != "1")
            .unwrap_or(true)
    {
        return Ok((method, target, headers, Vec::new()));
    }

    // Grow incrementally instead of pre-allocating full declared Content-Length up-front.
    let mut body = Vec::with_capacity(content_len.min(256 * 1024));
    let initial = &raw[body_start..];
    if initial.len() >= content_len {
        body.extend_from_slice(&initial[..content_len]);
    } else {
        body.extend_from_slice(initial);
        while body.len() < content_len {
            if std::time::Instant::now() >= deadline {
                bail!("HTTP 请求体超时");
            }
            let need = (content_len - body.len()).min(chunk.len());
            let n = stream.read(&mut chunk[..need])?;
            if n == 0 {
                bail!("请求体传输不完整");
            }
            body.extend_from_slice(&chunk[..n]);
        }
    }

    Ok((method, target, headers, body))
}

fn parse_capture_meta(header_val: Option<&String>) -> Option<CaptureMetaPayload> {
    let raw = header_val?.trim();
    if raw.is_empty() {
        return None;
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(raw.as_bytes())
        .ok()?;
    serde_json::from_slice::<CaptureMetaPayload>(&decoded).ok()
}

pub fn persist_capture_bytes(
    captures_root: &Path,
    pdf_bytes: &[u8],
    meta: Option<&CaptureMetaPayload>,
) -> Result<ReceivedCaptureEvent> {
    if !pdf_bytes.starts_with(b"%PDF-") {
        bail!("仅接收有效的 PDF 字节流");
    }
    fs::create_dir_all(captures_root)?;

    let desired_name = meta
        .and_then(|m| {
            m.filename
                .as_deref()
                .or(m.title.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("网页采集");
    let stem_input = desired_name
        .strip_suffix(".pdf")
        .or_else(|| desired_name.strip_suffix(".PDF"))
        .unwrap_or(desired_name);
    let safe_stem = safe_file_stem(stem_input);
    let temp_pdf = crate::util::fs::sibling_temp_path(&captures_root.join(format!("{safe_stem}.pdf")), "docsy-web-capture");
    let _guard = crate::util::fs::TempPathGuard::new(temp_pdf.clone());
    crate::util::fs::write_private_file(&temp_pdf, pdf_bytes)?;
    let final_path = crate::util::fs::copy_unique_with_stem(&temp_pdf, captures_root, &safe_stem, "pdf")?;

    if let Some(m) = meta {
        let sidecar_path = PathBuf::from(format!("{}.docsy-capture.json", final_path.to_string_lossy()));
        let sidecar_tmp = crate::util::fs::sibling_temp_path(&sidecar_path, "docsy-capture-meta");
        let _sidecar_guard = crate::util::fs::TempPathGuard::new(sidecar_tmp.clone());
        let sidecar_body = serde_json::to_vec_pretty(m)?;
        if crate::util::fs::write_private_file(&sidecar_tmp, &sidecar_body).is_ok() {
            let _ = crate::util::fs::replace_file(&sidecar_tmp, &sidecar_path);
        }
    }

    let name = final_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("capture.pdf")
        .to_string();
    let action = meta
        .and_then(|m| m.action.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("long-slice")
        .to_string();

    Ok(ReceivedCaptureEvent {
        path: final_path.to_string_lossy().to_string(),
        name,
        title: meta.and_then(|m| m.title.clone()),
        url: meta.and_then(|m| m.url.clone()),
        captured_at: meta.and_then(|m| m.captured_at.clone()),
        headings_count: meta.and_then(|m| m.headings_count).unwrap_or(0),
        action,
    })
}

pub fn handle_connection<F>(
    mut stream: TcpStream,
    port: u16,
    captures_root: &Path,
    on_received: &F,
) where
    F: Fn(&ReceivedCaptureEvent),
{
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let (method, target, headers, body) = match read_http_request(&mut stream) {
        Ok(req) => req,
        Err(err) if err.to_string() == "PAYLOAD_TOO_LARGE" => {
            let _ = send_json(
                &mut stream,
                "413 Payload Too Large",
                None,
                serde_json::json!({ "ok": false, "error": "采集 PDF 体积超出 150 MB 限制" }),
            );
            return;
        }
        Err(err) if err.to_string() == "LENGTH_REQUIRED" => {
            let _ = send_json(
                &mut stream,
                "411 Length Required",
                None,
                serde_json::json!({ "ok": false, "error": "不支持 chunked 传输，请携带 Content-Length" }),
            );
            return;
        }
        Err(err) if err.to_string() == "BAD_CONTENT_LENGTH" => {
            let _ = send_json(
                &mut stream,
                "400 Bad Request",
                None,
                serde_json::json!({ "ok": false, "error": "无效的 Content-Length 请求头" }),
            );
            return;
        }
        Err(_) => return,
    };

    if !is_allowed_localhost_host(headers.get("host").map(String::as_str), port) {
        let _ = send_json(
            &mut stream,
            "403 Forbidden",
            None,
            serde_json::json!({ "ok": false, "error": "仅允许本机回环 Host 访问" }),
        );
        return;
    }

    let origin = headers.get("origin").map(String::as_str);
    let path_only = target.split('?').next().unwrap_or("/");

    if method == "OPTIONS" {
        let _ = send_http_response(&mut stream, "204 No Content", "text/plain", origin, b"");
        return;
    }

    match origin {
        Some(orig) if !is_allowed_extension_origin(orig) => {
            let _ = send_json(
                &mut stream,
                "403 Forbidden",
                None,
                serde_json::json!({ "ok": false, "error": "仅允许 Docsy 浏览器扩展访问" }),
            );
            return;
        }
        None if method == "POST" => {
            let _ = send_json(
                &mut stream,
                "403 Forbidden",
                None,
                serde_json::json!({ "ok": false, "error": "缺少浏览器扩展 Origin 校验头" }),
            );
            return;
        }
        _ => {}
    }

    match (method.as_str(), path_only) {
        ("GET", "/api/health") => {
            let _ = send_json(
                &mut stream,
                "200 OK",
                origin,
                serde_json::json!({
                    "ok": true,
                    "app": "Docsy",
                    "version": env!("CARGO_PKG_VERSION"),
                    "port": port,
                }),
            );
        }
        ("POST", "/api/capture") => {
            let has_header_token = headers
                .get("x-docsy-capture")
                .is_some_and(|v| v.trim() == "1");
            if !has_header_token {
                let _ = send_json(
                    &mut stream,
                    "403 Forbidden",
                    origin,
                    serde_json::json!({ "ok": false, "error": "缺少 X-Docsy-Capture 校验头" }),
                );
                return;
            }
            if !body.starts_with(b"%PDF-") {
                let _ = send_json(
                    &mut stream,
                    "400 Bad Request",
                    origin,
                    serde_json::json!({ "ok": false, "error": "请求体不是有效的 PDF 数据" }),
                );
                return;
            }
            let meta = parse_capture_meta(headers.get("x-docsy-meta"));
            match persist_capture_bytes(captures_root, &body, meta.as_ref()) {
                Ok(saved) => {
                    on_received(&saved);
                    let _ = send_json(
                        &mut stream,
                        "200 OK",
                        origin,
                        serde_json::json!({
                            "ok": true,
                            "path": saved.path,
                            "name": saved.name,
                        }),
                    );
                }
                Err(err) => {
                    let _ = send_json(
                        &mut stream,
                        "500 Internal Server Error",
                        origin,
                        serde_json::json!({ "ok": false, "error": err.to_string() }),
                    );
                }
            }
        }
        _ => {
            let _ = send_json(
                &mut stream,
                "404 Not Found",
                origin,
                serde_json::json!({ "ok": false, "error": "未知接口" }),
            );
        }
    }
}

pub fn start(app: tauri::AppHandle) {
    let mut bound: Option<(TcpListener, u16)> = None;
    for port in BRIDGE_PORT_START..=BRIDGE_PORT_END {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
            bound = Some((listener, port));
            break;
        }
    }

    let Some((listener, port)) = bound else {
        log::warn!("Docsy 浏览器采集回环端口 ({BRIDGE_PORT_START}..={BRIDGE_PORT_END}) 均被占用，跳过启动");
        return;
    };

    log::info!("Docsy 浏览器采集接口已监听 http://127.0.0.1:{port}");
    let root = captures_dir();
    let app_arc = Arc::new(app);

    let active_conns = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    std::thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(stream) = incoming else {
                continue;
            };
            let current = active_conns.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            if current >= MAX_CONCURRENT_BRIDGE_CONNS {
                active_conns.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                drop(stream);
                continue;
            }
            let conns_ref = Arc::clone(&active_conns);
            let app_ref = Arc::clone(&app_arc);
            let captures_root = root.clone();
            std::thread::spawn(move || {
                struct ConnDropGuard(Arc<std::sync::atomic::AtomicUsize>);
                impl Drop for ConnDropGuard {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                    }
                }
                let _conn_guard = ConnDropGuard(conns_ref);
                handle_connection(stream, port, &captures_root, &move |saved| {
                    use tauri::{Emitter, Manager};
                    let _ = app_ref.emit("docsy:web-capture-received", saved);
                    if let Some(win) = app_ref.get_webview_window("main") {
                        let _ = win.unminimize();
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                });
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_origin_whitelist_rejects_ordinary_websites() {
        assert!(is_allowed_extension_origin("chrome-extension://abcdefghijklmnop"));
        assert!(is_allowed_extension_origin("EDGE-EXTENSION://xyz"));
        assert!(is_allowed_extension_origin("moz-extension://1234"));
        assert!(!is_allowed_extension_origin("https://evil.example.com"));
        assert!(!is_allowed_extension_origin("http://127.0.0.1:1420"));
        assert!(!is_allowed_extension_origin("null"));
    }

    #[test]
    fn loopback_capture_bridge_handles_health_cors_and_pdf_upload() {
        let dir = crate::util::fs::temp_named_path("docsy_bridge_test", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let root = dir.clone();
        let captured = Arc::new(std::sync::Mutex::new(Vec::<ReceivedCaptureEvent>::new()));
        let captured_bg = Arc::clone(&captured);

        std::thread::spawn(move || {
            for stream in listener.incoming().take(5).flatten() {
                handle_connection(stream, port, &root, &|ev| {
                    captured_bg.lock().unwrap().push(ev.clone());
                });
            }
        });

        let client = reqwest::blocking::Client::new();
        let base = format!("http://127.0.0.1:{port}");

        // 1. Health check from allowed extension origin
        let health = client
            .get(format!("{base}/api/health"))
            .header("Origin", "chrome-extension://testext")
            .send()
            .unwrap();
        assert_eq!(health.status().as_u16(), 200);
        assert_eq!(
            health
                .headers()
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some("chrome-extension://testext")
        );

        // 2. Reject evil website origin
        let evil = client
            .post(format!("{base}/api/capture"))
            .header("Origin", "https://evil.example")
            .header("X-Docsy-Capture", "1")
            .body(b"%PDF-1.4\ntest".to_vec())
            .send()
            .unwrap();
        assert_eq!(evil.status().as_u16(), 403);

        // 2b. Reject POST without Origin header (local script bypass)
        let missing_origin = client
            .post(format!("{base}/api/capture"))
            .header("X-Docsy-Capture", "1")
            .body(b"%PDF-1.4\ntest".to_vec())
            .send()
            .unwrap();
        assert_eq!(missing_origin.status().as_u16(), 403);

        // 3. Reject non-PDF body
        let bad = client
            .post(format!("{base}/api/capture"))
            .header("Origin", "chrome-extension://testext")
            .header("X-Docsy-Capture", "1")
            .body(b"<html>not pdf</html>".to_vec())
            .send()
            .unwrap();
        assert_eq!(bad.status().as_u16(), 400);

        // 4. Valid capture with X-Docsy-Meta writes PDF + sidecar JSON
        let meta_json = serde_json::json!({
            "title": "涉案网页详情",
            "url": "https://example.org/post/42",
            "capturedAt": "2026-12-08T12:00:00Z",
            "filename": "涉案网页详情.pdf",
            "action": "crop",
            "headingsCount": 3
        });
        let meta_b64 = base64::engine::general_purpose::STANDARD.encode(meta_json.to_string());
        let ok = client
            .post(format!("{base}/api/capture"))
            .header("Origin", "chrome-extension://testext")
            .header("X-Docsy-Capture", "1")
            .header("X-Docsy-Meta", meta_b64)
            .body(b"%PDF-1.5\n%valid".to_vec())
            .send()
            .unwrap();
        assert_eq!(ok.status().as_u16(), 200);
        let ok_json: serde_json::Value = serde_json::from_str(&ok.text().unwrap()).unwrap();
        let saved_path = PathBuf::from(ok_json["path"].as_str().unwrap());
        assert!(saved_path.is_file());
        let sidecar = PathBuf::from(format!("{}.docsy-capture.json", saved_path.to_string_lossy()));
        assert!(sidecar.is_file());

        let events = captured.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].url.as_deref(), Some("https://example.org/post/42"));
        assert_eq!(events[0].headings_count, 3);
        assert_eq!(events[0].action, "crop");
    }

    #[test]
    fn loopback_capture_bridge_rejects_bad_host_and_chunked_encoding() {
        let dir = crate::util::fs::temp_named_path("docsy_bridge_sec", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let root = dir.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(3).flatten() {
                handle_connection(stream, port, &root, &|_| {});
            }
        });

        // 1. DNS rebinding bad Host header -> 403
        {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.write_all(b"GET /api/health HTTP/1.1\r\nHost: evil.attacker.example\r\nOrigin: chrome-extension://abc\r\n\r\n").unwrap();
            let mut resp = String::new();
            s.read_to_string(&mut resp).unwrap();
            assert!(resp.starts_with("HTTP/1.1 403"), "got: {resp}");
        }
        // 2. Transfer-Encoding: chunked -> 411
        {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let req = format!(
                "POST /api/capture HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: chrome-extension://abc\r\nX-Docsy-Capture: 1\r\nTransfer-Encoding: chunked\r\n\r\n"
            );
            s.write_all(req.as_bytes()).unwrap();
            let mut resp = String::new();
            s.read_to_string(&mut resp).unwrap();
            assert!(resp.starts_with("HTTP/1.1 411"), "got: {resp}");
        }
        // 3. Invalid Content-Length -> 400
        {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let req = format!(
                "POST /api/capture HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: chrome-extension://abc\r\nX-Docsy-Capture: 1\r\nContent-Length: notanumber\r\n\r\n"
            );
            s.write_all(req.as_bytes()).unwrap();
            let mut resp = String::new();
            s.read_to_string(&mut resp).unwrap();
            assert!(resp.starts_with("HTTP/1.1 400"), "got: {resp}");
        }
    }
}
