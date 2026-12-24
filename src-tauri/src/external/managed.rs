use anyhow::{Context, Result};
use crate::external::hidden_command;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::Emitter;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GhProxySpeedResult {
    pub name: String,
    pub proxy_url: String,
    pub latency_ms: Option<u64>,
    pub is_available: bool,
    pub is_direct: bool,
    pub is_custom: bool,
    pub error: Option<String>,
}

// TempArchive 与通用 TempPathGuard 语义相同（drop 时删除临时文件），收敛为别名。
use crate::util::fs::TempPathGuard as TempArchive;

const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/muxiaoxiii/docsy/releases/download/toolchain-v1/tools-manifest.json";
const MAX_TOOL_MANIFEST_BYTES: u64 = 10 * 1024 * 1024;
const MAX_HTTPS_REDIRECTS: usize = 5;
const MIB: u64 = 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
struct ToolManifest {
    tools: std::collections::BTreeMap<String, std::collections::BTreeMap<String, ToolPackage>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolPackage {
    version: String,
    url: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    max_bytes: Option<u64>,
    binaries: Vec<String>,
    #[serde(default)]
    mirrors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallRecord {
    name: String,
    platform: String,
    version: String,
    url: String,
    binaries: Vec<String>,
}

pub fn configured_mirror_base_url() -> Option<String> {
    let mirror_url = crate::updater::embedded_mirror_url()?;
    crate::updater::resolve_mirror_urls(&mirror_url)
        .map(|(_, _, dir)| dir)
        .ok()
}

pub fn private_supports_base_url() -> Option<String> {
    let base = configured_mirror_base_url()?;
    private_supports_base_url_for(&base)
}

pub(crate) fn private_supports_base_url_for(mirror_url: &str) -> Option<String> {
    let dir = crate::updater::resolve_mirror_urls(mirror_url)
        .map(|(_, _, d)| d)
        .ok()?;
    Some(format!("{}/supports", dir.trim_end_matches('/')))
}

pub fn tools_root() -> PathBuf {
    app_data_dir().join("Docsy").join("tools")
}

pub(crate) fn app_data_dir() -> PathBuf {
    dirs::data_dir()
        .or_else(|| dirs::home_dir().map(|dir| dir.join(".local").join("share")))
        .unwrap_or_else(std::env::temp_dir)
}

pub fn open_tools_root() -> Result<()> {
    let root = tools_root();
    fs::create_dir_all(&root).context("创建工具目录失败")?;
    open::that(&root).map_err(|e| anyhow::anyhow!(e))
}

pub fn validate_managed_tool_name(tool: &str) -> Result<()> {
    let name = tool.trim();
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains('\0')
    {
        anyhow::bail!("非法的工具名称: {tool}");
    }
    match name {
        "qpdf" | "ffmpeg" | "poppler" => Ok(()),
        _ => anyhow::bail!("不支持的托管工具: {tool}"),
    }
}

pub fn remove_managed_tool(tool: &str) -> Result<()> {
    validate_managed_tool_name(tool)?;
    let root = tools_root();
    if !root.exists() {
        anyhow::bail!("未找到 {} 的托管安装目录", tool);
    }
    let canonical_root = root
        .canonicalize()
        .with_context(|| format!("解析工具根目录失败: {}", root.display()))?;
    let dir = canonical_root.join(tool.trim());
    if !dir.exists() {
        anyhow::bail!("未找到 {} 的托管安装目录", tool);
    }
    let canonical_dir = dir
        .canonicalize()
        .with_context(|| format!("解析工具目录失败: {}", dir.display()))?;

    if canonical_dir.parent() != Some(&canonical_root) || canonical_dir == canonical_root {
        anyhow::bail!("拒绝删除非托管工具目录: {}", canonical_dir.display());
    }

    fs::remove_dir_all(&canonical_dir)
        .with_context(|| format!("清除 {} 失败，请手动删除目录：{}", tool, canonical_dir.display()))?;
    Ok(())
}

pub fn managed_binary_path(tool: &str, binary: &str) -> Option<PathBuf> {
    let root = tools_root().join(tool);
    find_binary_in_dir(&root, binary)
}

pub fn install_tool(name: &str) -> Result<String> {
    let platform = platform_key()?;
    let mut package = load_package_spec(name, &platform)?;
    let max_bytes = package_download_limit(name, &package);

    // 若本地预设清单中未固定 SHA256（如滚动发布的工具包），尝试在下载大文件前预抓取校验清单/文件
    if package.sha256.trim().is_empty() {
        if let Some(hash) = fetch_remote_sha256(&package.url, &package.mirrors) {
            log::info!("已从远程清单/校验文件获取 {name} 的 SHA256: {hash}");
            package.sha256 = hash;
        }
    }

    let archive = download_with_fallback(&package.url, &package.mirrors, max_bytes)?;
    emit_tool_progress(name, "verifying", 0, None, 0);
    verify_sha256_file_required(archive.path(), &package.sha256)?;
    emit_tool_progress(name, "extracting", 0, None, 0);
    install_package_file(name, &platform, package, archive.path())
}

fn emit_tool_progress(tool: &str, phase: &str, bytes: u64, total_bytes: Option<u64>, elapsed_ms: u64) {
    let percent = total_bytes
        .filter(|&t| t > 0)
        .map(|t| ((bytes.saturating_mul(100)) / t).min(100) as u8);
    if let Some(app) = crate::get_app_handle() {
        let _ = app.emit(
            "docsy-tool-download-progress",
            serde_json::json!({
                "tool": tool,
                "phase": phase,
                "bytes": bytes,
                "total_bytes": total_bytes,
                "percent": percent,
                "elapsed_ms": elapsed_ms,
            }),
        );
    }
}

pub fn install_tool_from_package(name: &str, package_path: &str) -> Result<String> {
    let platform = platform_key()?;
    let path = PathBuf::from(package_path);
    let max_bytes = default_package_download_limit(name);
    let package = ToolPackage {
        version: "local".into(),
        url: path.display().to_string(),
        sha256: String::new(),
        max_bytes: Some(max_bytes),
        binaries: required_binaries(name)?,
        mirrors: vec![],
    };
    if fs::metadata(&path)
        .with_context(|| format!("读取本地工具包失败: {}", path.display()))?
        .len()
        > max_bytes
    {
        anyhow::bail!("本地工具包超过当前工具的合理体积上限");
    }
    install_package_file(name, &platform, package, &path)
}

fn install_package_file(
    name: &str,
    platform: &str,
    package: ToolPackage,
    archive_path: &Path,
) -> Result<String> {
    let root = tools_root();
    fs::create_dir_all(&root).context("创建工具目录失败")?;
    let staging = root.join(format!("._install_{}_{}", name, unique_suffix()));
    if staging.exists() {
        fs::remove_dir_all(&staging).ok();
    }
    fs::create_dir_all(&staging).context("创建临时工具目录失败")?;

    if let Err(err) = extract_archive(archive_path, &staging, package_extract_limit(name)) {
        fs::remove_dir_all(&staging).ok();
        return Err(err);
    }

    for binary in &package.binaries {
        let path = find_binary_in_dir(&staging, binary)
            .with_context(|| format!("工具包中未找到可执行文件 {binary}"))?;
        make_executable(&path)?;
    }

    let install_dir = root.join(name);
    let backup = root.join(format!("._backup_{}_{}", name, unique_suffix()));
    if install_dir.exists() {
        fs::rename(&install_dir, &backup).context("备份旧工具目录失败")?;
    }
    if let Err(err) = fs::rename(&staging, &install_dir).context("安装工具目录失败") {
        if backup.exists() {
            fs::rename(&backup, &install_dir).ok();
        }
        return Err(err);
    }
    if backup.exists() {
        fs::remove_dir_all(backup).ok();
    }

    let record = InstallRecord {
        name: name.to_string(),
        platform: platform.to_string(),
        version: package.version.clone(),
        url: package.url,
        binaries: package.binaries,
    };
    let record_json = serde_json::to_vec_pretty(&record)?;
    fs::write(install_dir.join(".docsy-tool.json"), record_json).context("写入工具安装记录失败")?;

    Ok(format!("{} 已安装到 Docsy 工具目录", name))
}

fn filename_from_asset_url(url: &str) -> Option<String> {
    let no_query = url.split(['?', '#']).next().unwrap_or(url);
    let name = no_query.rsplit('/').next()?.trim();
    if name.is_empty() || name.contains(['\\', '\0']) {
        None
    } else {
        Some(name.to_string())
    }
}

fn with_private_supports_priority(mut package: ToolPackage, supports_base: &str) -> ToolPackage {
    let Some(filename) = filename_from_asset_url(&package.url) else {
        return package;
    };
    let private_url = format!("{}/{}", supports_base.trim_end_matches('/'), filename);
    if !package.url.eq_ignore_ascii_case(&private_url) {
        let old_primary = package.url;
        if !package.mirrors.iter().any(|m| m == &old_primary) {
            package.mirrors.insert(0, old_primary);
        }
        package.url = private_url;
    }
    package
}

fn load_package_spec(name: &str, platform: &str) -> Result<ToolPackage> {
    if let Ok(manifest_url) = std::env::var("DOCSY_TOOL_MANIFEST_URL") {
        if !manifest_url.trim().is_empty() {
            if let Ok(package) = fetch_manifest_package(&manifest_url, name, platform) {
                if has_sha256(&package) || !package.mirrors.is_empty() {
                    return Ok(package);
                }
            }
        }
    }

    if let Ok(settings) = crate::services::history::get_settings() {
        if let Some(manifest_url) = settings.tool_manifest_url {
            let manifest_url = manifest_url.trim();
            if !manifest_url.is_empty() {
                if let Ok(package) = fetch_manifest_package(manifest_url, name, platform) {
                    if has_sha256(&package) || !package.mirrors.is_empty() {
                        return Ok(package);
                    }
                }
            }
        }
    }

    let supports_base = private_supports_base_url();
    if let Some(ref base) = supports_base {
        let supports_manifest = format!("{base}/tools-manifest.json");
        if let Ok(package) = fetch_manifest_package(&supports_manifest, name, platform) {
            if has_sha256(&package) || !package.mirrors.is_empty() {
                return Ok(package);
            }
        }
    }

    if let Some(package) =
        embedded_package_spec(name, platform).filter(|p| has_sha256(p) || !p.mirrors.is_empty())
    {
        return Ok(match supports_base.as_deref() {
            Some(base) => with_private_supports_priority(package, base),
            None => package,
        });
    }

    if let Ok(package) = fetch_manifest_package(DEFAULT_MANIFEST_URL, name, platform) {
        if has_sha256(&package) || !package.mirrors.is_empty() {
            return Ok(match supports_base.as_deref() {
                Some(base) => with_private_supports_priority(package, base),
                None => package,
            });
        }
    }

    anyhow::bail!(
        "{}无法取得 {name} 工具包清单。请检查网络或在设置中配置可信 HTTPS 工具清单；也可以选择已下载的本地工具包安装",
        if cfg!(target_os = "macos") {
            "macOS 请优先在设置页使用 Homebrew 一键终端安装。"
        } else {
            ""
        }
    )
}

fn has_sha256(package: &ToolPackage) -> bool {
    !package.sha256.trim().is_empty()
}

fn resolve_manifest_asset_url(base_url: &reqwest::Url, raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return trimmed.to_string();
    }
    base_url
        .join(trimmed)
        .map(|u| u.to_string())
        .unwrap_or_else(|_| trimmed.to_string())
}

fn fetch_manifest_package(url: &str, name: &str, platform: &str) -> Result<ToolPackage> {
    let base_url = reqwest::Url::parse(url).with_context(|| format!("清单地址无效: {url}"))?;
    let bytes = download_package(url, MAX_TOOL_MANIFEST_BYTES)?;
    let manifest: ToolManifest = serde_json::from_slice(&bytes).context("解析工具清单失败")?;
    let mut pkg = manifest
        .tools
        .get(name)
        .and_then(|by_platform| by_platform.get(platform))
        .cloned()
        .with_context(|| format!("工具清单中没有 {name} / {platform}"))?;
    pkg.url = resolve_manifest_asset_url(&base_url, &pkg.url);
    pkg.mirrors = pkg
        .mirrors
        .into_iter()
        .map(|m| resolve_manifest_asset_url(&base_url, &m))
        .filter(|m| !m.is_empty())
        .collect();
    Ok(pkg)
}

fn embedded_package_spec(name: &str, platform: &str) -> Option<ToolPackage> {
    if platform == "windows-x86_64" {
        return embedded_windows_package_spec(name);
    }

    if name == "qpdf" {
        let asset = match platform {
            "macos-aarch64" => (
                "qpdf-12.4.2-bin-macos-arm64.zip",
                "62e46987a30ea167cbc530ccb22690aec3d8c812ed09979a941bcee92e504b79",
            ),
            "macos-x86_64" => (
                "qpdf-12.4.2-bin-macos-x86_64.zip",
                "dd3b01f4414d198529bb0f13bba59c2f016a328bb3506695087a96fb80fc1481",
            ),
            _ => return None,
        };
        let url = format!("https://github.com/qpdf/qpdf/releases/download/v12.4.2/{}", asset.0);
        return Some(ToolPackage {
            version: "12.4.2".into(),
            sha256: asset.1.into(),
            max_bytes: None,
            binaries: required_binaries("qpdf").ok()?,
            mirrors: vec![
                format!("https://gh-proxy.com/{url}"),
                format!("https://ghfast.top/{url}"),
                format!("https://gh-proxy.net/{url}"),
            ],
            url,
        });
    }

    None
}

fn embedded_windows_package_spec(name: &str) -> Option<ToolPackage> {
    match name {
        "qpdf" => Some(ToolPackage {
            version: "12.4.2".into(),
            url: "https://github.com/qpdf/qpdf/releases/download/v12.4.2/qpdf-12.4.2-msvc64.zip"
                .into(),
            sha256: "db87077e683630c1217e0e8f9a20a9749d952ab676e881c3689187763a5de25d"
                .into(),
            max_bytes: None,
            binaries: vec![binary_name("qpdf")],
            mirrors: vec![
                "https://gh-proxy.com/https://github.com/qpdf/qpdf/releases/download/v12.4.2/qpdf-12.4.2-msvc64.zip".into(),
                "https://ghfast.top/https://github.com/qpdf/qpdf/releases/download/v12.4.2/qpdf-12.4.2-msvc64.zip".into(),
                "https://gh-proxy.net/https://github.com/qpdf/qpdf/releases/download/v12.4.2/qpdf-12.4.2-msvc64.zip".into(),
            ],
        }),
        "ffmpeg" => Some(ToolPackage {
            version: "9.0-full".into(),
            url: "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip"
                .into(),
            sha256: String::new(),
            max_bytes: None,
            binaries: vec![binary_name("ffmpeg"), binary_name("ffprobe")],
            mirrors: vec![
                "https://gh-proxy.com/https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip".into(),
                "https://ghfast.top/https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip".into(),
                "https://gh-proxy.net/https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip".into(),
            ],
        }),
        "poppler" => Some(ToolPackage {
            version: "26.09.0-0".into(),
            url: "https://github.com/oschwartz10612/poppler-windows/releases/download/v26.09.0-0/Release-26.09.0-0.zip"
                .into(),
            sha256: "7a6f256a0ddf7536182246a5733331bf4677cbcc34f4663774947ad34556c8d0"
                .into(),
            max_bytes: None,
            binaries: vec![binary_name("pdftoppm"), binary_name("pdftotext")],
            mirrors: vec![
                "https://gh-proxy.com/https://github.com/oschwartz10612/poppler-windows/releases/download/v26.09.0-0/Release-26.09.0-0.zip".into(),
                "https://ghfast.top/https://github.com/oschwartz10612/poppler-windows/releases/download/v26.09.0-0/Release-26.09.0-0.zip".into(),
                "https://gh-proxy.net/https://github.com/oschwartz10612/poppler-windows/releases/download/v26.09.0-0/Release-26.09.0-0.zip".into(),
            ],
        }),
        _ => None,
    }
}

pub(crate) fn download_package(url: &str, max_bytes: u64) -> Result<Vec<u8>> {
    validate_download_url(url)?;
    let mut current =
        reqwest::Url::parse(url).with_context(|| format!("工具下载地址无效: {url}"))?;
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("初始化下载客户端失败")?;

    for redirect_count in 0..=MAX_HTTPS_REDIRECTS {
        let response = client
            .get(current.clone())
            .send()
            .with_context(|| format!("下载失败: {current}"))?;
        let status = response.status();
        if status.is_redirection() {
            if redirect_count == MAX_HTTPS_REDIRECTS {
                anyhow::bail!("工具下载重定向次数过多，已中止下载");
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .context("工具下载重定向缺少有效的 Location 地址")?;
            current = resolve_https_redirect(&current, location)?;
            continue;
        }
        if !status.is_success() {
            anyhow::bail!(
                "下载失败: {current} 返回 {status}。可在设置中改用国内镜像清单，或从本地 zip 工具包安装。"
            );
        }
        if let Some(length) = response.content_length() {
            if length > max_bytes {
                anyhow::bail!("工具包过大，已拒绝下载");
            }
        }
        let mut reader = response.take(max_bytes + 1);
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).context("读取下载内容失败")?;
        if bytes.len() as u64 > max_bytes {
            anyhow::bail!("工具包过大，已中止下载");
        }
        return Ok(bytes);
    }

    unreachable!("重定向循环必须在上方返回或报错")
}

pub fn build_github_download_urls(primary: &str, allow_proxies: bool) -> Vec<String> {
    let settings = crate::services::history::get_settings().unwrap_or_default();
    build_github_download_urls_with_settings(primary, &settings, allow_proxies)
}

fn push_unique_url(urls: &mut Vec<String>, candidate: String) {
    if !candidate.is_empty() && !urls.contains(&candidate) {
        urls.push(candidate);
    }
}

fn push_https_proxy_url(urls: &mut Vec<String>, proxy_base: &str, primary: &str) {
    let trimmed = proxy_base.trim();
    if trimmed.is_empty() {
        return;
    }
    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return;
    };
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return;
    }
    let base = trimmed.trim_end_matches('/');
    push_unique_url(urls, format!("{base}/{primary}"));
}

pub(crate) fn build_github_download_urls_with_settings(
    primary: &str,
    settings: &crate::services::history::AppSettings,
    allow_proxies: bool,
) -> Vec<String> {
    let is_github = primary.contains("github.com") || primary.contains("githubusercontent.com");
    if !allow_proxies || !is_github {
        return vec![primary.to_string()];
    }

    let mut urls = Vec::new();
    let selected = settings
        .selected_gh_proxy
        .as_deref()
        .map(str::trim)
        .unwrap_or("");

    if selected.eq_ignore_ascii_case("direct") {
        push_unique_url(&mut urls, primary.to_string());
        for custom in &settings.custom_gh_proxies {
            push_https_proxy_url(&mut urls, custom, primary);
        }
        return urls;
    }

    if !selected.is_empty() && !selected.eq_ignore_ascii_case("auto") {
        push_https_proxy_url(&mut urls, selected, primary);
        for custom in &settings.custom_gh_proxies {
            push_https_proxy_url(&mut urls, custom, primary);
        }
        push_unique_url(&mut urls, primary.to_string());
        return urls;
    }

    // Auto mode or unset: prefer user's custom HTTPS proxies, then top 3 built-ins, then direct fallback.
    for custom in &settings.custom_gh_proxies {
        push_https_proxy_url(&mut urls, custom, primary);
    }
    for builtin in [
        "https://ghfast.top/",
        "https://gh-proxy.com/",
        "https://gh-proxy.net/",
    ] {
        push_https_proxy_url(&mut urls, builtin, primary);
    }
    push_unique_url(&mut urls, primary.to_string());
    urls
}

fn build_candidate_download_urls(
    primary: &str,
    mirrors: &[String],
    settings: &crate::services::history::AppSettings,
) -> Vec<String> {
    let mut urls = Vec::new();
    let mut expand_into = |candidate: &str| {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return;
        }
        let is_github = trimmed.contains("github.com") || trimmed.contains("githubusercontent.com");
        if is_github {
            for u in build_github_download_urls_with_settings(trimmed, settings, true) {
                push_unique_url(&mut urls, u);
            }
        } else {
            push_unique_url(&mut urls, trimmed.to_string());
        }
    };

    expand_into(primary);
    for m in mirrors {
        expand_into(m);
    }
    urls
}

fn download_with_fallback(
    primary: &str,
    mirrors: &[String],
    max_bytes: u64,
) -> Result<TempArchive> {
    let settings = crate::services::history::get_settings().unwrap_or_default();
    let urls = build_candidate_download_urls(primary, mirrors, &settings);

    let mut last_err = None;
    for url in &urls {
        match download_package_to_temp_file(url, max_bytes) {
            Ok(archive) => return Ok(archive),
            Err(e) => {
                log::warn!("下载失败 ({url}): {e}");
                last_err = Some(e);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("没有可用的下载地址")))
}

/// Built-in community GitHub accelerators. Availability changes over time; the
/// UI runs a short latency probe before the user selects one. Keep this list to
/// schemes that accept a full GitHub URL after the base (e.g. base/https://...).
fn default_github_proxy_candidates() -> Vec<(&'static str, &'static str)> {
    vec![
        ("直连 GitHub (Direct)", ""),
        ("gh-proxy.com", "https://gh-proxy.com/"),
        ("ghfast.top", "https://ghfast.top/"),
        ("gh-proxy.net", "https://gh-proxy.net/"),
        ("ghproxy.net", "https://ghproxy.net/"),
        ("ghproxy.cc", "https://ghproxy.cc/"),
        ("gh.llkk.cc", "https://gh.llkk.cc/"),
        ("github.moeyy.xyz", "https://github.moeyy.xyz/"),
        ("ghproxy.cn", "https://ghproxy.cn/"),
        ("gh-proxy.top", "https://gh-proxy.top/"),
        ("mirror.ghproxy.com", "https://mirror.ghproxy.com/"),
    ]
}

pub fn test_all_github_proxies() -> Vec<GhProxySpeedResult> {
    let settings = crate::services::history::get_settings().unwrap_or_default();

    struct Candidate {
        name: String,
        proxy_url: String,
        is_direct: bool,
        is_custom: bool,
    }

    let mut candidates = default_github_proxy_candidates()
        .into_iter()
        .map(|(name, proxy_url)| Candidate {
            name: name.to_string(),
            proxy_url: proxy_url.to_string(),
            is_direct: proxy_url.is_empty(),
            is_custom: false,
        })
        .collect::<Vec<_>>();

    for custom in &settings.custom_gh_proxies {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            candidates.push(Candidate {
                name: format!("自定义: {trimmed}"),
                proxy_url: trimmed.to_string(),
                is_direct: false,
                is_custom: true,
            });
        }
    }

    let handles: Vec<_> = candidates
        .into_iter()
        .map(|c| {
            std::thread::spawn(move || {
                let test_url = if c.is_direct {
                    "https://raw.githubusercontent.com/muxiaoxiii/docsy/main/README.md".to_string()
                } else {
                    let base = c.proxy_url.trim_end_matches('/');
                    format!("{base}/https://raw.githubusercontent.com/muxiaoxiii/docsy/main/README.md")
                };

                let client_res = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(4))
                    .connect_timeout(Duration::from_secs(3))
                    .redirect(reqwest::redirect::Policy::limited(2))
                    .build();

                let client = match client_res {
                    Ok(cl) => cl,
                    Err(e) => {
                        return GhProxySpeedResult {
                            name: c.name,
                            proxy_url: c.proxy_url,
                            latency_ms: None,
                            is_available: false,
                            is_direct: c.is_direct,
                            is_custom: c.is_custom,
                            error: Some(e.to_string()),
                        };
                    }
                };

                let start = Instant::now();
                let resp = client
                    .get(&test_url)
                    .header(reqwest::header::RANGE, "bytes=0-100")
                    .send();

                match resp {
                    Ok(r) if r.status().is_success() || r.status().as_u16() == 206 || r.status().as_u16() == 302 => {
                        let latency = start.elapsed().as_millis() as u64;
                        GhProxySpeedResult {
                            name: c.name,
                            proxy_url: c.proxy_url,
                            latency_ms: Some(latency),
                            is_available: true,
                            is_direct: c.is_direct,
                            is_custom: c.is_custom,
                            error: None,
                        }
                    }
                    Ok(r) => GhProxySpeedResult {
                        name: c.name,
                        proxy_url: c.proxy_url,
                        latency_ms: None,
                        is_available: false,
                        is_direct: c.is_direct,
                        is_custom: c.is_custom,
                        error: Some(format!("HTTP {}", r.status())),
                    },
                    Err(e) => GhProxySpeedResult {
                        name: c.name,
                        proxy_url: c.proxy_url,
                        latency_ms: None,
                        is_available: false,
                        is_direct: c.is_direct,
                        is_custom: c.is_custom,
                        error: Some(e.to_string()),
                    },
                }
            })
        })
        .collect();

    let mut results = Vec::new();
    for h in handles {
        if let Ok(res) = h.join() {
            results.push(res);
        }
    }

    results.sort_by(|a, b| match (a.latency_ms, b.latency_ms) {
        (Some(l1), Some(l2)) => l1.cmp(&l2),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.name.cmp(&b.name),
    });

    results
}

pub(crate) fn download_package_to_temp_file(url: &str, max_bytes: u64) -> Result<TempArchive> {
    validate_download_url(url)?;
    let mut current =
        reqwest::Url::parse(url).with_context(|| format!("工具下载地址无效: {url}"))?;
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("初始化下载客户端失败")?;

    for redirect_count in 0..=MAX_HTTPS_REDIRECTS {
        let response = client
            .get(current.clone())
            .send()
            .with_context(|| format!("下载失败: {current}"))?;
        let status = response.status();
        if status.is_redirection() {
            if redirect_count == MAX_HTTPS_REDIRECTS {
                anyhow::bail!("工具下载重定向次数过多，已中止下载");
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .context("工具下载重定向缺少有效的 Location 地址")?;
            current = resolve_https_redirect(&current, location)?;
            continue;
        }
        if !status.is_success() {
            anyhow::bail!("下载失败: {current} 返回 {status}");
        }
        if response
            .content_length()
            .is_some_and(|length| length > max_bytes)
        {
            anyhow::bail!("工具包过大，已拒绝下载");
        }
        let lower_url = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
        let ext = if lower_url.ends_with(".tar.gz") {
            ".tar.gz"
        } else if lower_url.ends_with(".tgz") {
            ".tgz"
        } else if lower_url.ends_with(".7z") {
            ".7z"
        } else {
            ".zip"
        };
        let path = std::env::temp_dir().join(format!("docsy-tool-{}{}", unique_suffix(), ext));
        let mut output = fs::File::create(&path).context("创建工具下载临时文件失败")?;
        // 下载临时文件收紧权限（非 unix 为 no-op）
        let _ = crate::util::fs::set_private_permissions(&path);
        let total_bytes = response.content_length();
        let mut reader = response.take(max_bytes + 1);
        let mut total = 0_u64;
        let mut buffer = [0_u8; 64 * 1024];
        let download_start = std::time::Instant::now();
        let min_bytes_before_check: u64 = 512 * 1024; // 512KB
        let min_speed_bps: u64 = 30 * 1024; // 30KB/s
        let speed_check_interval = std::time::Duration::from_secs(10);
        let mut last_check_time = download_start;
        let mut last_check_bytes = 0_u64;
        let mut last_progress_emit = download_start;
        emit_tool_progress("", "downloading", 0, total_bytes, 0);
        loop {
            let count = reader.read(&mut buffer).context("读取下载内容失败")?;
            if count == 0 {
                break;
            }
            total = total.saturating_add(count as u64);
            if total > max_bytes {
                let _ = fs::remove_file(&path);
                anyhow::bail!("工具包过大，已中止下载");
            }
            std::io::Write::write_all(&mut output, &buffer[..count])
                .context("写入工具下载临时文件失败")?;

            // Speed check: if too slow after initial buffer, bail to try next mirror
            if total > min_bytes_before_check {
                let now = std::time::Instant::now();
                if now.duration_since(last_check_time) >= speed_check_interval {
                    let bytes_since = total.saturating_sub(last_check_bytes);
                    let elapsed_secs = now.duration_since(last_check_time).as_secs_f64();
                    let speed = bytes_since as f64 / elapsed_secs;
                    if speed < min_speed_bps as f64 {
                        let _ = fs::remove_file(&path);
                        anyhow::bail!("下载速度过慢 ({:.0} KB/s)，切换到其他镜像", speed / 1024.0);
                    }
                    last_check_time = now;
                    last_check_bytes = total;
                }
            }

            // Emit progress event to frontend (~4/sec for smooth progress UI)
            let now = std::time::Instant::now();
            if now.duration_since(last_progress_emit) >= std::time::Duration::from_millis(250) {
                let elapsed_ms = download_start.elapsed().as_millis() as u64;
                emit_tool_progress("", "downloading", total, total_bytes, elapsed_ms);
                last_progress_emit = now;
            }
        }
        let elapsed_ms = download_start.elapsed().as_millis() as u64;
        emit_tool_progress("", "downloading", total, total_bytes.or(Some(total)), elapsed_ms);
        return Ok(TempArchive::new(path));
    }
    unreachable!("重定向循环必须在上方返回或报错")
}

pub(crate) fn validate_download_url(url: &str) -> Result<()> {
    let parsed = reqwest::Url::parse(url).with_context(|| format!("工具下载地址无效: {url}"))?;
    validate_https_url(&parsed)
}

fn resolve_https_redirect(current: &reqwest::Url, location: &str) -> Result<reqwest::Url> {
    let target = current
        .join(location)
        .with_context(|| format!("工具下载重定向地址无效: {location}"))?;
    validate_https_url(&target)?;
    Ok(target)
}

fn validate_https_url(parsed: &reqwest::Url) -> Result<()> {
    if parsed.scheme() != "https" {
        anyhow::bail!("工具下载地址必须使用 HTTPS");
    }
    if parsed.host_str().is_none() {
        anyhow::bail!("工具下载地址缺少主机名");
    }
    Ok(())
}

fn package_download_limit(name: &str, package: &ToolPackage) -> u64 {
    package
        .max_bytes
        .unwrap_or_else(|| default_package_download_limit(name))
}

fn default_package_download_limit(name: &str) -> u64 {
    match name {
        "ffmpeg" => 2048 * MIB,
        "poppler" => 1536 * MIB,
        "qpdf" => 512 * MIB,
        _ => 1024 * MIB,
    }
}

fn package_extract_limit(name: &str) -> u64 {
    match name {
        "ffmpeg" => 4096 * MIB,
        "poppler" => 3072 * MIB,
        "qpdf" => 1024 * MIB,
        _ => 2048 * MIB,
    }
}

fn required_binaries(name: &str) -> Result<Vec<String>> {
    match name {
        "qpdf" => Ok(vec![binary_name("qpdf")]),
        "ffmpeg" => Ok(vec![binary_name("ffmpeg"), binary_name("ffprobe")]),
        "poppler" => Ok(vec![binary_name("pdftoppm"), binary_name("pdftotext")]),
        _ => anyhow::bail!("不支持安装工具 {name}"),
    }
}

fn derive_checksum_urls(package_url: &str) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some(pos) = package_url.rfind('/') {
        let base = &package_url[..pos];
        // 1. checksums.sha256 (例如 BtbN 官方 Release)
        urls.push(format!("{base}/checksums.sha256"));
        // 2. <package_url>.sha256
        urls.push(format!("{package_url}.sha256"));
        // 3. SHA256SUMS
        urls.push(format!("{base}/SHA256SUMS"));
    }
    urls
}

pub(crate) fn parse_sha256_from_text(content: &str, filename: &str) -> Option<String> {
    let filename_lower = filename.to_ascii_lowercase();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() {
            continue;
        }
        // 形式 A: `<hash>  <filename>` 或 `<hash> *<filename>`
        if parts.len() >= 2 {
            let hash_candidate = parts[0];
            let name_candidate = parts[1].trim_start_matches('*');
            if hash_candidate.len() == 64
                && hash_candidate.chars().all(|c| c.is_ascii_hexdigit())
                && (name_candidate.eq_ignore_ascii_case(&filename_lower)
                    || name_candidate.ends_with(&filename_lower))
            {
                return Some(hash_candidate.to_ascii_lowercase());
            }
        }
        // 形式 B: 独立哈希文件（仅包含 64 位十六进制哈希字符串）
        if parts.len() == 1
            && parts[0].len() == 64
            && parts[0].chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(parts[0].to_ascii_lowercase());
        }
    }
    None
}

fn is_trusted_direct_github_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    matches!(
        parsed.host_str().map(|h| h.to_ascii_lowercase()).as_deref(),
        Some("github.com") | Some("objects.githubusercontent.com")
    )
}

fn trusted_checksum_source_urls(primary_url: &str, mirrors: &[String]) -> Vec<String> {
    let mut sources = Vec::new();
    let trimmed = primary_url.trim();
    if !trimmed.is_empty() {
        sources.push(trimmed.to_string());
    }
    for mirror in mirrors {
        let candidate = mirror.trim();
        if !candidate.is_empty()
            && is_trusted_direct_github_url(candidate)
            && !sources.iter().any(|existing| existing == candidate)
        {
            sources.push(candidate.to_string());
        }
    }
    sources
}

fn fetch_remote_sha256(primary_url: &str, mirrors: &[String]) -> Option<String> {
    let filename = filename_from_asset_url(primary_url)?;

    // Security: fetch checksum manifests from the trusted primary URL (e.g. embedded private
    // supports mirror) first, then fall back only to direct official GitHub URLs in mirrors
    // (never untrusted community proxy mirrors that also serve the binary).
    for source_url in trusted_checksum_source_urls(primary_url, mirrors) {
        for checksum_url in derive_checksum_urls(&source_url) {
            if let Ok(bytes) = download_package(&checksum_url, 128 * 1024) {
                if let Ok(text) = String::from_utf8(bytes) {
                    if let Some(hash) = parse_sha256_from_text(&text, &filename) {
                        return Some(hash);
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn verify_sha256_file_required(path: &Path, expected: &str) -> Result<()> {
    let expected = expected.trim();
    if expected.is_empty() {
        anyhow::bail!("无法获得工具包 SHA256，已停止自动安装。请稍后重试，或从官方渠道下载后使用本地工具包安装。");
    }
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    let actual = hex_lower(&hasher.finalize());
    if !actual.eq_ignore_ascii_case(expected) {
        anyhow::bail!("工具包校验失败: sha256 不匹配 (期望: {expected}, 实际: {actual})");
    }
    Ok(())
}

pub(crate) fn extract_archive(
    archive_path: &Path,
    output_dir: &Path,
    max_total_uncompressed: u64,
) -> Result<()> {
    let file_name = archive_path
        .file_name()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if file_name.ends_with(".tar.gz") || file_name.ends_with(".tgz") {
        extract_tar_gz_file(archive_path, output_dir, max_total_uncompressed)
    } else if file_name.ends_with(".7z") {
        extract_7z_file(archive_path, output_dir, max_total_uncompressed)
    } else {
        extract_zip_file(archive_path, output_dir, max_total_uncompressed)
    }
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let mut total = 0_u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = fs::read_dir(cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn extract_tar_gz_file(
    archive_path: &Path,
    output_dir: &Path,
    max_total_uncompressed: u64,
) -> Result<()> {
    let list_out = hidden_command("tar")
        .arg("-tvzf")
        .arg(archive_path)
        .output()
        .context("检查 tar.gz 压缩包条目失败")?;
    if !list_out.status.success() {
        anyhow::bail!(
            "读取 tar.gz 压缩包失败: {}",
            crate::external::command_failure_detail(&list_out)
        );
    }
    let listing = String::from_utf8_lossy(&list_out.stdout);
    let mut has_entry = false;
    for raw_line in listing.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let first = line.chars().next().unwrap_or('-');
        let (left, link_target) = match line.split_once(" -> ") {
            Some((l, r)) => (l, Some(r.trim())),
            None => (line, None),
        };
        let trimmed = left
            .split_whitespace()
            .last()
            .unwrap_or("")
            .trim_end_matches('/');
        if trimmed.is_empty() || trimmed == "." {
            continue;
        }
        has_entry = true;
        if !is_safe_archive_entry_name(trimmed) {
            anyhow::bail!("压缩包包含不安全路径: {trimmed}");
        }
        if matches!(first, 'l' | 'h') {
            let Some(target) = link_target else {
                anyhow::bail!("压缩包包含无法解析的链接条目: {trimmed}");
            };
            if target.starts_with('/') || target.contains('\0') {
                anyhow::bail!("压缩包包含指向绝对路径的链接: {trimmed} -> {target}");
            }
            let mut depth: isize = trimmed
                .trim_start_matches("./")
                .split('/')
                .filter(|s| !s.is_empty() && *s != ".")
                .count() as isize
                - 1;
            for seg in target.split('/') {
                match seg {
                    "" | "." => {}
                    ".." => {
                        depth -= 1;
                        if depth < 0 {
                            anyhow::bail!("压缩包包含越界符号链接: {trimmed} -> {target}");
                        }
                    }
                    _ => depth += 1,
                }
            }
        }
    }
    if !has_entry {
        anyhow::bail!("tar.gz 压缩包为空");
    }

    fs::create_dir_all(output_dir).context("创建解压输出目录失败")?;
    let extract_out = hidden_command("tar")
        .arg("-xzf")
        .arg(archive_path)
        .arg("-C")
        .arg(output_dir)
        .output()
        .context("解压 tar.gz 文件失败")?;
    if !extract_out.status.success() {
        anyhow::bail!(
            "解压 tar.gz 失败: {}",
            crate::external::command_failure_detail(&extract_out)
        );
    }
    if dir_size_bytes(output_dir) > max_total_uncompressed {
        anyhow::bail!("压缩包解压后体积过大，已拒绝安装");
    }
    Ok(())
}

fn extract_zip_file(
    archive_path: &Path,
    output_dir: &Path,
    max_total_uncompressed: u64,
) -> Result<()> {
    let reader = fs::File::open(archive_path).context("读取工具 zip 失败")?;
    let mut archive = zip::ZipArchive::new(reader).context("读取工具 zip 失败")?;
    let mut total_uncompressed = 0_u64;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).context("读取 zip 条目失败")?;
        let Some(enclosed) = file.enclosed_name() else {
            continue;
        };
        let output_path = output_dir.join(enclosed);
        if file.is_dir() {
            fs::create_dir_all(&output_path).context("创建 zip 目录失败")?;
            continue;
        }
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent).context("创建 zip 输出目录失败")?;
        }
        let remaining = max_total_uncompressed.saturating_sub(total_uncompressed);
        let mut output = fs::File::create(&output_path).context("创建解压文件失败")?;
        let mut limited = (&mut file).take(remaining.saturating_add(1));
        let written = std::io::copy(&mut limited, &mut output).context("解压 zip 文件失败")?;
        total_uncompressed = total_uncompressed.saturating_add(written);
        if total_uncompressed > max_total_uncompressed {
            drop(output);
            let _ = fs::remove_file(&output_path);
            anyhow::bail!("工具包实际解压体积超过上限，已拒绝解压");
        }
    }
    Ok(())
}

fn extract_7z_file(
    archive_path: &Path,
    output_dir: &Path,
    max_total_uncompressed: u64,
) -> Result<()> {
    let file = fs::File::open(archive_path).context("读取工具 7z 失败")?;
    let mut total_uncompressed = 0_u64;
    sevenz_rust::decompress_with_extract_fn(file, output_dir, |entry, reader, destination| {
        if !(is_safe_archive_entry_name(entry.name())
            || entry.is_directory() && entry.name().is_empty())
        {
            return Err(sevenz_rust::Error::other(format!(
                "工具包包含不安全路径: {}",
                entry.name()
            )));
        }
        if entry.is_directory() {
            fs::create_dir_all(destination).map_err(sevenz_rust::Error::io)?;
            return Ok(true);
        }

        let remaining = max_total_uncompressed.saturating_sub(total_uncompressed);
        if entry.size() > remaining {
            return Err(sevenz_rust::Error::other(
                "工具包解压后体积过大，已拒绝解压",
            ));
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(sevenz_rust::Error::io)?;
        }
        let output = fs::File::create(destination).map_err(sevenz_rust::Error::io)?;
        let mut writer = BufWriter::new(output);
        let written = std::io::copy(&mut reader.take(remaining.saturating_add(1)), &mut writer)
            .map_err(sevenz_rust::Error::io)?;
        if written > remaining {
            return Err(sevenz_rust::Error::other(
                "工具包解压后体积过大，已拒绝解压",
            ));
        }
        writer.flush().map_err(sevenz_rust::Error::io)?;
        total_uncompressed = total_uncompressed.saturating_add(written);
        Ok(true)
    })
    .context("解压 7z 文件失败")
}

pub(crate) fn is_safe_archive_entry_name(name: &str) -> bool {
    if name.trim().is_empty() || name.starts_with(['/', '\\']) {
        return false;
    }
    let normalized = name.replace('\\', "/");
    if normalized.as_bytes().get(1) == Some(&b':') {
        return false;
    }
    Path::new(&normalized).components().all(|component| {
        matches!(
            component,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    })
}

fn find_binary_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    if !dir.exists() {
        return None;
    }
    let candidates = [dir.join(binary), dir.join("bin").join(binary)];
    for candidate in candidates {
        if candidate.exists() {
            return Some(candidate);
        }
    }

    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = fs::read_dir(current).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.file_name().and_then(|s| s.to_str()) == Some(binary) {
                return Some(path);
            }
        }
    }
    None
}

pub(crate) fn platform_key() -> Result<String> {
    let os = match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        other => anyhow::bail!("暂不支持自动安装工具到 {other}"),
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        "x86" => "x86",
        "x86_64" => "x86_64",
        other => anyhow::bail!("暂不支持当前 CPU 架构 {other}"),
    };
    Ok(format!("{os}-{arch}"))
}

pub(crate) fn binary_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

pub(crate) fn make_executable(_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = fs::metadata(_path).context("读取工具权限失败")?;
        let mut permissions = metadata.permissions();
        permissions.set_mode(permissions.mode() | 0o755);
        fs::set_permissions(_path, permissions).context("设置工具可执行权限失败")?;
    }
    Ok(())
}

pub(crate) fn unique_suffix() -> String {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    format!("{}_{}", std::process::id(), ts)
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn find_on_path(binary: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    find_in_directories(binary, std::env::split_paths(&path))
}

fn find_in_directories(
    binary: &str,
    directories: impl Iterator<Item = PathBuf>,
) -> Option<PathBuf> {
    // Do not spawn `where`/`which` for every PDF segment. A cold Windows
    // process can exceed a short probe timeout and report an installed tool
    // as missing; decoding its console output also corrupts Unicode paths.
    let mut names = vec![std::ffi::OsString::from(binary)];
    if cfg!(windows) && Path::new(binary).extension().is_none() {
        let extensions = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        names.extend(
            extensions
                .split(';')
                .filter(|ext| !ext.is_empty())
                .map(|ext| std::ffi::OsString::from(format!("{binary}{ext}"))),
        );
    }
    for directory in directories {
        for name in &names {
            let candidate = directory.join(name);
            let Ok(metadata) = fs::metadata(&candidate) else {
                continue;
            };
            if !metadata.is_file() {
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o111 == 0 {
                    continue;
                }
            }
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_lookup_preserves_unicode_order_and_skips_directories() {
        let root = crate::util::fs::temp_named_path("docsy-path-probe", "dir");
        fs::create_dir_all(&root).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(root.clone()).unwrap();
        let first = root.join("中文 工具");
        let second = root.join("second");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let binary = if cfg!(windows) { "probe.exe" } else { "probe" };
        fs::create_dir(first.join(binary)).unwrap();
        fs::write(second.join(binary), b"fixture").unwrap();
        make_executable(&second.join(binary)).unwrap();
        let search = || vec![first.clone(), second.clone()].into_iter();
        assert_eq!(
            find_in_directories(binary, search()),
            Some(second.join(binary))
        );
        fs::remove_dir(first.join(binary)).unwrap();
        fs::write(first.join(binary), b"fixture").unwrap();
        make_executable(&first.join(binary)).unwrap();
        assert_eq!(
            find_in_directories(binary, search()),
            Some(first.join(binary))
        );
        assert_eq!(find_in_directories("missing-tool", search()), None);
        #[cfg(windows)]
        assert_eq!(
            find_in_directories("probe", search()).map(|path| path.canonicalize().unwrap()),
            Some(first.join(binary).canonicalize().unwrap())
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(first.join(binary), fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(find_in_directories(binary, vec![first].into_iter()), None);
        }
    }

    #[test]
    fn builds_platform_binary_name() {
        let name = binary_name("qpdf");
        if cfg!(windows) {
            assert_eq!(name, "qpdf.exe");
        } else {
            assert_eq!(name, "qpdf");
        }
    }

    #[test]
    fn hex_encodes_lowercase() {
        assert_eq!(hex_lower(&[0, 15, 255]), "000fff");
    }

    #[test]
    fn download_url_must_be_https() {
        assert!(validate_download_url("https://example.com/tools.zip").is_ok());
        assert!(validate_download_url("http://example.com/tools.zip").is_err());
        assert!(validate_download_url("file:///tmp/tools.zip").is_err());
    }

    #[test]
    fn redirects_must_remain_https() {
        let source = reqwest::Url::parse("https://example.com/tools/latest.zip").unwrap();
        let relative = resolve_https_redirect(&source, "files/tool.zip").unwrap();
        assert_eq!(
            relative.as_str(),
            "https://example.com/tools/files/tool.zip"
        );
        assert!(resolve_https_redirect(&source, "http://mirror.example.com/tool.zip").is_err());
        assert!(resolve_https_redirect(&source, "file:///tmp/tool.zip").is_err());
    }

    #[test]
    fn package_limits_are_tool_aware_and_manifest_overridable() {
        let package = ToolPackage {
            version: "test".into(),
            url: "https://example.com/tool.zip".into(),
            sha256: String::new(),
            max_bytes: Some(123),
            binaries: vec![],
            mirrors: vec![],
        };

        assert_eq!(package_download_limit("ffmpeg", &package), 123);
        let default_package = ToolPackage {
            max_bytes: None,
            ..package
        };
        assert!(package_download_limit("ffmpeg", &default_package) > 512 * MIB);
        assert!(
            package_extract_limit("ffmpeg") > package_download_limit("ffmpeg", &default_package)
        );
    }

    #[test]
    fn embedded_windows_packages_are_integrity_checked() {
        for name in ["qpdf", "ffmpeg", "poppler"] {
            let package = embedded_windows_package_spec(name).expect("Windows package must exist");
            assert!(
                has_sha256(&package) || !package.mirrors.is_empty(),
                "{name} must have a SHA256 checksum or mirror fallbacks"
            );
            assert!(package.url.starts_with("https://"));
        }
    }

    #[test]
    fn archive_entry_names_cannot_escape_staging_directory() {
        for safe in ["bin/qpdf", "./bin/qpdf.exe", "nested\\bin\\tool.exe"] {
            assert!(
                is_safe_archive_entry_name(safe),
                "expected safe path: {safe}"
            );
        }
        for unsafe_name in [
            "../outside",
            "bin/../../outside",
            "/absolute/path",
            "\\absolute\\path",
            "C:\\Windows\\tool.exe",
        ] {
            assert!(
                !is_safe_archive_entry_name(unsafe_name),
                "expected unsafe path: {unsafe_name}"
            );
        }
    }

    #[test]
    fn seven_zip_limit_is_enforced_before_large_entry_is_written() {
        let root = std::env::temp_dir().join(format!("docsy-7z-limit-test-{}", unique_suffix()));
        let source_dir = root.join("source");
        let archive = root.join("sample.7z");
        let output = root.join("output");
        fs::create_dir_all(&source_dir).unwrap();
        fs::write(source_dir.join("large.bin"), vec![0_u8; 4096]).unwrap();
        sevenz_rust::compress_to_path(&source_dir, &archive).unwrap();

        let result = extract_7z_file(&archive, &output, 1024);

        assert!(result.is_err());
        assert!(!output.join("large.bin").exists());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn validate_managed_tool_name_enforces_whitelist_and_blocks_traversal() {
        assert!(validate_managed_tool_name("qpdf").is_ok());
        assert!(validate_managed_tool_name("ffmpeg").is_ok());
        assert!(validate_managed_tool_name("poppler").is_ok());

        assert!(validate_managed_tool_name("").is_err());
        assert!(validate_managed_tool_name("  ").is_err());
        assert!(validate_managed_tool_name("unknown").is_err());
        assert!(validate_managed_tool_name("../qpdf").is_err());
        assert!(validate_managed_tool_name("qpdf/../../").is_err());
        assert!(validate_managed_tool_name("..\\qpdf").is_err());
        assert!(validate_managed_tool_name("/etc/passwd").is_err());
    }

    #[test]
    fn remove_managed_tool_rejects_traversal_attempts() {
        assert!(remove_managed_tool("../../../etc").is_err());
        assert!(remove_managed_tool("unknown_tool").is_err());
        assert!(remove_managed_tool("").is_err());
    }

    #[test]
    fn default_github_proxies_are_unique_and_https() {
        let proxies = default_github_proxy_candidates();
        assert!(proxies.len() >= 10, "应保留直连和多个公共镜像");
        let mut names = std::collections::HashSet::new();
        let mut urls = std::collections::HashSet::new();
        for (name, url) in proxies {
            assert!(names.insert(name), "镜像名称重复: {name}");
            if url.is_empty() {
                assert_eq!(name, "直连 GitHub (Direct)");
                continue;
            }
            assert!(url.starts_with("https://"), "镜像必须使用 HTTPS: {url}");
            assert!(url.ends_with('/'), "镜像基址应以 / 结尾: {url}");
            assert!(urls.insert(url), "镜像 URL 重复: {url}");
        }
    }

    #[test]
    fn parses_sha256_from_various_checksum_file_formats() {
        let btbn_content = "\
d8e8fca1234567890abcdef1234567890abcdef1234567890abcdef1234567890  other-tool.zip\n\
4063cdb1a024c6e1293eb1654e6377690a8a74300815501467a63050fcf0fdba  ffmpeg-master-latest-win64-gpl.zip\n\
11223344556677889900aabbccddeeff11223344556677889900aabbccddeeff  third-tool.tar.xz\n";
        let parsed = parse_sha256_from_text(btbn_content, "ffmpeg-master-latest-win64-gpl.zip");
        assert_eq!(
            parsed.as_deref(),
            Some("4063cdb1a024c6e1293eb1654e6377690a8a74300815501467a63050fcf0fdba")
        );

        let binary_mode_content = "4063cdb1a024c6e1293eb1654e6377690a8a74300815501467a63050fcf0fdba *ffmpeg-master-latest-win64-gpl.zip\n";
        assert_eq!(
            parse_sha256_from_text(binary_mode_content, "ffmpeg-master-latest-win64-gpl.zip").as_deref(),
            Some("4063cdb1a024c6e1293eb1654e6377690a8a74300815501467a63050fcf0fdba")
        );

        let single_hash_content = "4063cdb1a024c6e1293eb1654e6377690a8a74300815501467a63050fcf0fdba\n";
        assert_eq!(
            parse_sha256_from_text(single_hash_content, "any_filename.zip").as_deref(),
            Some("4063cdb1a024c6e1293eb1654e6377690a8a74300815501467a63050fcf0fdba")
        );

        assert_eq!(
            parse_sha256_from_text(btbn_content, "non_existent.zip"),
            None
        );
    }

    #[test]
    fn verify_sha256_file_rejects_missing_or_wrong_hash() {
        let temp_file = std::env::temp_dir().join(format!("docsy_sha_test_{}", unique_suffix()));
        fs::write(&temp_file, b"hello docsy integrity test").unwrap();

        // 空或空白 SHA256 必须 fail-closed 拒绝安装，防止无校验落盘
        assert!(verify_sha256_file_required(&temp_file, "").is_err());
        assert!(verify_sha256_file_required(&temp_file, "   ").is_err());

        // 计算正确的 hash: echo -n "hello docsy integrity test" | shasum -a 256
        let mut hasher = Sha256::new();
        hasher.update(b"hello docsy integrity test");
        let correct_hash = hex_lower(&hasher.finalize());

        assert!(verify_sha256_file_required(&temp_file, &correct_hash).is_ok());
        assert!(verify_sha256_file_required(&temp_file, "0000000000000000000000000000000000000000000000000000000000000000").is_err());

        fs::remove_file(&temp_file).ok();
    }

    #[test]
    fn build_github_download_urls_respects_policy_and_settings() {
        let primary = "https://github.com/muxiaoxiii/docsy/releases/download/v1.2.0/Docsy_1.2.0_x64-setup.exe";
        let mut settings = crate::services::history::AppSettings::default();
        settings.custom_gh_proxies = vec![
            "https://mirror.example.com/".into(),
            "http://insecure.example.com/".into(),
        ];

        assert_eq!(
            build_github_download_urls_with_settings(primary, &settings, false),
            vec![primary.to_string()]
        );

        let non_github = "https://releases.example.com/docsy/Docsy_1.2.0_x64-setup.exe";
        assert_eq!(
            build_github_download_urls_with_settings(non_github, &settings, true),
            vec![non_github.to_string()]
        );

        settings.selected_gh_proxy = Some("direct".into());
        assert_eq!(
            build_github_download_urls_with_settings(primary, &settings, true),
            vec![
                primary.to_string(),
                format!("https://mirror.example.com/{primary}"),
            ]
        );

        settings.selected_gh_proxy = Some("auto".into());
        assert_eq!(
            build_github_download_urls_with_settings(primary, &settings, true),
            vec![
                format!("https://mirror.example.com/{primary}"),
                format!("https://ghfast.top/{primary}"),
                format!("https://gh-proxy.com/{primary}"),
                format!("https://gh-proxy.net/{primary}"),
                primary.to_string(),
            ]
        );

        settings.selected_gh_proxy = Some("https://custom-selected.example.org".into());
        assert_eq!(
            build_github_download_urls_with_settings(primary, &settings, true),
            vec![
                format!("https://custom-selected.example.org/{primary}"),
                format!("https://mirror.example.com/{primary}"),
                primary.to_string(),
            ]
        );
    }

    #[test]
    fn private_supports_url_and_tar_gz_safety() {
        assert_eq!(
            private_supports_base_url_for("https://releases.example.com/docsy").as_deref(),
            Some("https://releases.example.com/docsy/supports")
        );
        assert_eq!(
            private_supports_base_url_for("https://releases.example.com/docsy-test/latest.json")
                .as_deref(),
            Some("https://releases.example.com/docsy-test/supports")
        );
        assert!(private_supports_base_url_for("").is_none());

        let pkg = ToolPackage {
            version: "12.4.2".into(),
            url: "https://github.com/qpdf/qpdf/releases/download/v12.4.2/qpdf-12.4.2-msvc64.zip".into(),
            sha256: "abc".into(),
            max_bytes: None,
            binaries: vec!["qpdf.exe".into()],
            mirrors: vec![],
        };
        let prioritized =
            with_private_supports_priority(pkg, "https://releases.example.com/docsy/supports");
        assert_eq!(
            prioritized.url,
            "https://releases.example.com/docsy/supports/qpdf-12.4.2-msvc64.zip"
        );
        assert_eq!(
            prioritized.mirrors[0],
            "https://github.com/qpdf/qpdf/releases/download/v12.4.2/qpdf-12.4.2-msvc64.zip"
        );

        let settings = crate::services::history::AppSettings::default();
        let candidates = build_candidate_download_urls(&prioritized.url, &prioritized.mirrors, &settings);
        assert_eq!(
            candidates[0],
            "https://releases.example.com/docsy/supports/qpdf-12.4.2-msvc64.zip"
        );
        assert!(candidates.iter().any(|u| u.contains("github.com/qpdf/qpdf")));

        let checksum_sources = trusted_checksum_source_urls(
            "https://releases.example.com/docsy/supports/ffmpeg-master-latest-win64-gpl.zip",
            &[
                "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip".into(),
                "https://gh-proxy.com/https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip".into(),
                "https://ghfast.top/https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip".into(),
            ],
        );
        assert_eq!(
            checksum_sources,
            vec![
                "https://releases.example.com/docsy/supports/ffmpeg-master-latest-win64-gpl.zip".to_string(),
                "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip".to_string(),
            ]
        );

        // Verify tar.gz path-traversal rejection and safe extraction
        let dir = std::env::temp_dir().join(format!("docsy_targz_test_{}", unique_suffix()));
        fs::create_dir_all(dir.join("src")).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        fs::write(dir.join("src/hello.txt"), b"ok").unwrap();
        let tar_path = dir.join("sample.tar.gz");
        let status = hidden_command("tar")
            .arg("-czf")
            .arg(&tar_path)
            .arg("-C")
            .arg(dir.join("src"))
            .arg("hello.txt")
            .status()
            .unwrap();
        assert!(status.success());
        let out_dir = dir.join("out");
        extract_archive(&tar_path, &out_dir, 1024 * 1024).unwrap();
        assert_eq!(fs::read_to_string(out_dir.join("hello.txt")).unwrap(), "ok");
        assert!(!is_safe_archive_entry_name("../evil"));
        assert!(!is_safe_archive_entry_name("/etc/passwd"));
    }
}
