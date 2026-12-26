//! Docsy 应用更新检测与一键安装模块。
//!
//! 优先使用构建时内嵌的发布通道检查更新，不可用时自动静默回退至 GitHub Releases。

use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use reqwest::{blocking::Client, redirect::Policy, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static INSTALL_LOCK: Mutex<()> = Mutex::new(());
static UPDATE_SUFFIX_SEQ: AtomicU64 = AtomicU64::new(0);
const MAX_REDIRECT_HOPS: usize = 10;
const MAX_MACOS_APP_UNCOMPRESSED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

mod embedded_release {
    include!(concat!(env!("OUT_DIR"), "/embedded_release.rs"));
}

pub const DEFAULT_GITHUB_REPO: &str = "muxiaoxiii/docsy";
const DOCSY_SITE_URL: &str = "https://docsy.muxiaoxi.top";
const USER_AGENT: &str = concat!("Docsy/", env!("CARGO_PKG_VERSION"));
const MAX_MANIFEST_BYTES: u64 = 10 * 1024 * 1024;
const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;

fn decode_obfuscated_endpoint(encoded: &[u8]) -> Option<String> {
    if encoded.is_empty() {
        return None;
    }
    let decoded: Vec<u8> = encoded
        .iter()
        .enumerate()
        .map(|(idx, &b)| b ^ (0xA5u8.wrapping_add((idx as u8).wrapping_mul(31))))
        .collect();
    let raw = String::from_utf8(decoded).ok()?;
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    if is_allowed_remote_url(&parsed) {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// Returns the internal release endpoint when embedded at build time (via
/// `DOCSY_RELEASE_BASE_URL` in CI). Environment-variable override is permitted
/// only in debug/test builds so release binaries cannot be hijacked via env.
pub fn embedded_mirror_url() -> Option<String> {
    #[cfg(any(debug_assertions, test))]
    if let Ok(raw) = std::env::var("DOCSY_RELEASE_BASE_URL") {
        let trimmed = raw.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            if let Ok(parsed) = Url::parse(trimmed) {
                if is_allowed_remote_url(&parsed) {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    decode_obfuscated_endpoint(embedded_release::EMBEDDED_RELEASE_XOR)
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdaterConfig {
    #[serde(default = "default_true")]
    pub auto_check: bool,
    #[serde(default)]
    pub skipped_version: String,
    #[serde(default)]
    pub last_checked_at: String,
    #[serde(default)]
    pub installed_build_sha256: String,
    #[serde(default)]
    pub installed_build_id: String,
}

impl Default for UpdaterConfig {
    fn default() -> Self {
        Self {
            auto_check: true,
            skipped_version: String::new(),
            last_checked_at: String::new(),
            installed_build_sha256: String::new(),
            installed_build_id: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveUpdaterConfigInput {
    pub auto_check: Option<bool>,
    pub skipped_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateStatus {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub published_at: Option<String>,
    #[serde(skip)]
    pub(crate) source: String,
    pub can_auto_install: bool,
    pub install_mode: String,
    pub target_path: String,
    pub release_name: String,
    pub release_notes: String,
    pub asset_name: String,
    #[serde(skip)]
    pub(crate) asset_url: String,
    pub asset_size: u64,
    pub asset_sha256: String,
    pub auto_check: bool,
    pub skipped_version: String,
    pub last_checked_at: String,
    pub installed_build_id: String,
    pub remote_build_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
    pub stage: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInstallResult {
    pub installed_version: String,
    pub target_path: String,
    pub will_relaunch: bool,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub os: String,
    pub arch: String,
    pub size: u64,
    pub sha256: String,
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MirrorManifest {
    pub version: String,
    pub build_id: String,
    pub display_version: String,
    pub release_name: String,
    pub release_notes: String,
    pub release_url: String,
    pub published_at: Option<String>,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhAssetRaw {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhReleaseRaw {
    tag_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAssetRaw>,
}

#[derive(Debug, Clone)]
pub struct InstallTarget {
    pub install_mode: String,
    pub target_path: PathBuf,
    pub supports_relaunch: bool,
}

pub fn config_path() -> PathBuf {
    crate::services::history::data_dir().join("updater_config.json")
}

fn sanitize_loaded_config(mut loaded: UpdaterConfig) -> UpdaterConfig {
    loaded.skipped_version = normalize_version_str(&loaded.skipped_version);
    loaded
}

pub fn load_updater_config_from(path: &Path) -> UpdaterConfig {
    let loaded: UpdaterConfig = fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    sanitize_loaded_config(loaded)
}

pub fn load_updater_config() -> UpdaterConfig {
    load_updater_config_from(&config_path())
}

pub fn save_updater_config_to(path: &Path, next: &UpdaterConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = crate::util::fs::sibling_temp_path(path, "updater");
    let _guard = crate::util::fs::TempPathGuard::new(temp.clone());
    let body = serde_json::to_vec_pretty(next)?;
    fs::write(&temp, &body)?;
    crate::util::fs::set_private_permissions(&temp)?;
    if path.exists() {
        crate::util::fs::replace_file(&temp, path)?;
    } else {
        fs::rename(&temp, path)?;
    }
    Ok(())
}

pub fn save_updater_config(input: SaveUpdaterConfigInput) -> Result<UpdaterConfig> {
    let path = config_path();
    let mut cur = load_updater_config_from(&path);
    if let Some(auto_check) = input.auto_check {
        cur.auto_check = auto_check;
    }
    if let Some(skipped_version) = input.skipped_version {
        cur.skipped_version = normalize_version_str(&skipped_version);
    }
    save_updater_config_to(&path, &cur)?;
    Ok(cur)
}

#[derive(Debug, Clone)]
struct SemverParts {
    major: u64,
    minor: u64,
    patch: u64,
    pre: String,
}

fn parse_semver(raw: &str) -> Option<SemverParts> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    let without_build = trimmed.split('+').next().unwrap_or("");
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => (c, p.to_string()),
        None => (without_build, String::new()),
    };
    let mut nums = core.split('.');
    let major = nums.next()?.parse::<u64>().ok()?;
    let minor = nums.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = nums.next().unwrap_or("0").parse::<u64>().ok()?;
    if nums.next().is_some() {
        return None;
    }
    Some(SemverParts {
        major,
        minor,
        patch,
        pre,
    })
}

pub fn normalize_version_str(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).to_string()
}

fn compare_prerelease(cur_pre: &str, cand_pre: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut a = cur_pre.split('.');
    let mut b = cand_pre.split('.');
    loop {
        match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ia), Some(ib)) => {
                if ia == ib {
                    continue;
                }
                let na = ia.parse::<u64>().ok();
                let nb = ib.parse::<u64>().ok();
                let ord = match (na, nb) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => ia.cmp(ib),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

pub fn is_newer_semver(current: &str, candidate: &str) -> bool {
    let Some(cur) = parse_semver(current) else {
        return false;
    };
    let Some(cand) = parse_semver(candidate) else {
        return false;
    };
    let cur_tuple = (cur.major, cur.minor, cur.patch);
    let cand_tuple = (cand.major, cand.minor, cand.patch);
    if cand_tuple != cur_tuple {
        return cand_tuple > cur_tuple;
    }
    match (cur.pre.is_empty(), cand.pre.is_empty()) {
        (false, true) => true,
        (true, false) => false,
        (true, true) => false,
        (false, false) => compare_prerelease(&cur.pre, &cand.pre) == std::cmp::Ordering::Less,
    }
}

pub fn is_same_or_newer_base_semver(current: &str, candidate: &str) -> bool {
    let Some(cur) = parse_semver(current) else {
        return false;
    };
    let Some(cand) = parse_semver(candidate) else {
        return false;
    };
    (cand.major, cand.minor, cand.patch) >= (cur.major, cur.minor, cur.patch)
}

pub fn extract_sha256_digest(digest: Option<&str>) -> String {
    let Some(raw) = digest else {
        return String::new();
    };
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))
        .unwrap_or(trimmed);
    if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        hex.to_ascii_lowercase()
    } else {
        String::new()
    }
}

#[cfg(any(debug_assertions, test))]
fn is_loopback_host(host: Option<&str>) -> bool {
    matches!(host, Some("127.0.0.1" | "localhost" | "::1" | "[::1]"))
}

fn is_allowed_remote_url(url: &Url) -> bool {
    if url.scheme() == "https" && url.host_str().is_some() {
        return true;
    }
    #[cfg(any(debug_assertions, test))]
    if url.scheme() == "http" && is_loopback_host(url.host_str()) {
        return true;
    }
    false
}

pub fn resolve_mirror_urls(feed_url: &str) -> Result<(String, Option<String>, String)> {
    let raw = feed_url.trim();
    if raw.is_empty() {
        bail!("更新服务地址为空");
    }
    let parsed = Url::parse(raw).map_err(|_| anyhow!("更新服务地址格式无效"))?;
    if !is_allowed_remote_url(&parsed) {
        bail!("更新服务地址须使用 HTTPS");
    }

    let (path_part, query_part) = match raw.split_once('?') {
        Some((p, q)) => (p.trim_end_matches('/'), Some(q)),
        None => (raw.trim_end_matches('/'), None),
    };
    let scheme_len = if path_part.starts_with("https://") {
        8
    } else {
        7
    };
    if path_part.len() <= scheme_len {
        bail!("更新服务目录地址不完整");
    }

    let query_suffix = match query_part {
        Some(q) if !q.is_empty() => format!("?{q}"),
        _ => String::new(),
    };

    if parsed.path().to_ascii_lowercase().ends_with(".json") {
        let base_dir = path_part
            .rsplit_once('/')
            .map(|(dir, _)| dir.to_string())
            .unwrap_or_else(|| path_part.to_string());
        Ok((format!("{path_part}{query_suffix}"), None, base_dir))
    } else {
        let latest = format!("{path_part}/latest.json{query_suffix}");
        let build_manifest = format!("{path_part}/BUILD-MANIFEST.json{query_suffix}");
        Ok((latest, Some(build_manifest), path_part.to_string()))
    }
}

pub fn append_cache_buster(url: &str, key: &str, val: &str) -> String {
    let v = val.trim();
    if v.is_empty() {
        return url.to_string();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}{key}={v}")
}

fn coalesce_json_str(obj: &serde_json::Map<String, serde_json::Value>, keys: &[&str]) -> String {
    for k in keys {
        if let Some(val) = obj.get(*k).and_then(|v| v.as_str()) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    String::new()
}

fn coalesce_json_opt_str(
    obj: &serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> Option<String> {
    let s = coalesce_json_str(obj, keys);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub fn parse_latest_json(raw: &str) -> Result<MirrorManifest> {
    let cleaned = raw.strip_prefix('\u{FEFF}').unwrap_or(raw).trim();
    let root: serde_json::Value =
        serde_json::from_str(cleaned).map_err(|e| anyhow!("解析 latest.json 失败: {e}"))?;
    let obj = root
        .as_object()
        .ok_or_else(|| anyhow!("解析 latest.json 失败: 根节点不是 JSON 对象"))?;

    let mut assets = Vec::new();
    if let Some(arr) = obj.get("assets").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(a) = item.as_object() else {
                continue;
            };
            let name = coalesce_json_str(a, &["name"]);
            let url = coalesce_json_str(a, &["url", "browser_download_url", "browserDownloadUrl"]);
            if name.is_empty() && url.is_empty() {
                continue;
            }
            assets.push(ReleaseAsset {
                name,
                url,
                os: coalesce_json_str(a, &["os"]),
                arch: coalesce_json_str(a, &["arch"]),
                size: a.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                sha256: coalesce_json_str(a, &["sha256"]),
                digest: coalesce_json_opt_str(a, &["digest"]),
            });
        }
    }

    if let Some(plat_obj) = obj.get("platforms").and_then(|v| v.as_object()) {
        for (plat_key, item) in plat_obj {
            let Some(p) = item.as_object() else {
                continue;
            };
            let url = coalesce_json_str(p, &["url", "browser_download_url", "browserDownloadUrl"]);
            let mut name = coalesce_json_str(p, &["name"]);
            if name.is_empty() {
                name = url
                    .split('?')
                    .next()
                    .unwrap_or(&url)
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
            }
            if name.is_empty() && url.is_empty() {
                continue;
            }
            let (p_os, p_arch) = match plat_key.split_once('-') {
                Some((o, a)) => (o.to_string(), a.to_string()),
                None => (plat_key.clone(), String::new()),
            };
            assets.push(ReleaseAsset {
                name,
                url,
                os: p_os,
                arch: p_arch,
                size: p.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                sha256: coalesce_json_str(p, &["sha256"]),
                digest: coalesce_json_opt_str(p, &["digest"]),
            });
        }
    }

    Ok(MirrorManifest {
        version: coalesce_json_str(obj, &["version", "tag_name", "tagName"]),
        build_id: coalesce_json_str(obj, &["buildId", "build_id"]),
        display_version: coalesce_json_str(obj, &["displayVersion", "display_version"]),
        release_name: coalesce_json_str(obj, &["releaseName", "release_name", "name"]),
        release_notes: coalesce_json_str(
            obj,
            &["releaseNotes", "release_notes", "notes", "body"],
        ),
        release_url: coalesce_json_str(obj, &["releaseUrl", "release_url", "html_url", "htmlUrl"]),
        published_at: coalesce_json_opt_str(
            obj,
            &["publishedAt", "published_at", "pub_date", "pubDate"],
        ),
        assets,
    })
}

pub fn parse_build_manifest_json(raw: &str) -> Result<MirrorManifest> {
    let cleaned = raw.strip_prefix('\u{FEFF}').unwrap_or(raw).trim();
    let root: serde_json::Value = serde_json::from_str(cleaned)
        .map_err(|e| anyhow!("解析 BUILD-MANIFEST.json 失败: {e}"))?;
    let obj = root
        .as_object()
        .ok_or_else(|| anyhow!("解析 BUILD-MANIFEST.json 失败: 根节点不是 JSON 对象"))?;

    let version = coalesce_json_str(obj, &["version"]);
    if version.is_empty() {
        bail!("BUILD-MANIFEST.json 缺少 version 字段");
    }

    let mut assets = Vec::new();
    if let Some(arr) = obj.get("artifacts").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(a) = item.as_object() else {
                continue;
            };
            let explicit_name = coalesce_json_str(a, &["name"]);
            let raw_path = coalesce_json_str(a, &["path"]);
            let name = if !explicit_name.is_empty() {
                explicit_name
            } else {
                raw_path
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            if name.is_empty() {
                continue;
            }
            let size = a
                .get("bytes")
                .or_else(|| a.get("size"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let sha256 = coalesce_json_str(a, &["sha256"]);
            assets.push(ReleaseAsset {
                name: name.clone(),
                url: name,
                os: String::new(),
                arch: String::new(),
                size,
                sha256,
                digest: None,
            });
        }
    }

    Ok(MirrorManifest {
        version: version.clone(),
        build_id: String::new(),
        display_version: String::new(),
        release_name: format!("Docsy v{}", normalize_version_str(&version)),
        release_notes: String::new(),
        release_url: String::new(),
        published_at: coalesce_json_opt_str(obj, &["generated_at", "generatedAt", "publishedAt"]),
        assets,
    })
}

fn normalize_os_alias(raw: &str) -> &str {
    let low = raw.trim();
    if low.eq_ignore_ascii_case("darwin") || low.eq_ignore_ascii_case("macos") {
        "macos"
    } else if low.eq_ignore_ascii_case("win32") || low.eq_ignore_ascii_case("windows") {
        "windows"
    } else if low.eq_ignore_ascii_case("linux") {
        "linux"
    } else {
        ""
    }
}

fn normalize_arch_alias(raw: &str) -> &str {
    let low = raw.trim();
    if low.eq_ignore_ascii_case("aarch64") || low.eq_ignore_ascii_case("arm64") {
        "aarch64"
    } else if low.eq_ignore_ascii_case("x86_64")
        || low.eq_ignore_ascii_case("x64")
        || low.eq_ignore_ascii_case("amd64")
    {
        "x86_64"
    } else if low.eq_ignore_ascii_case("x86") || low.eq_ignore_ascii_case("i686") {
        "x86"
    } else {
        ""
    }
}

fn is_win_x86_only_name(low: &str) -> bool {
    (low.contains("x86") && !low.contains("x86_64")) || low.contains("i686")
}

fn is_win_x64_name(low: &str) -> bool {
    (low.contains("x64") || low.contains("x86_64")) && !is_win_x86_only_name(low)
}

fn arch_matches_macos(low: &str, arch: &str) -> bool {
    if arch == "aarch64" {
        low.contains("aarch64") || low.contains("arm64")
    } else {
        (low.contains("x64") || low.contains("x86_64") || low.contains("intel"))
            && !low.contains("aarch64")
            && !low.contains("arm64")
    }
}

fn match_asset_by_filename<'a>(
    os: &str,
    arch: &str,
    assets: &[&'a ReleaseAsset],
) -> Option<(&'a ReleaseAsset, bool)> {
    match os {
        "macos" => {
            if let Some(a) = assets.iter().copied().find(|a| {
                let low = a.name.to_ascii_lowercase();
                low.ends_with(".app.tar.gz") && arch_matches_macos(&low, arch)
            }) {
                return Some((a, true));
            }
            if let Some(a) = assets.iter().copied().find(|a| {
                let low = a.name.to_ascii_lowercase();
                low.ends_with(".dmg") && arch_matches_macos(&low, arch)
            }) {
                return Some((a, false));
            }
            None
        }
        "windows" => {
            if arch == "x86" {
                if let Some(a) = assets.iter().copied().find(|a| {
                    let low = a.name.to_ascii_lowercase();
                    (low.ends_with("-setup.exe") || low.ends_with(".exe"))
                        && is_win_x86_only_name(&low)
                        && !low.contains("x64")
                }) {
                    return Some((a, true));
                }
                return assets
                    .iter()
                    .copied()
                    .find(|a| {
                        let low = a.name.to_ascii_lowercase();
                        low.ends_with(".msi") && is_win_x86_only_name(&low) && !low.contains("x64")
                    })
                    .map(|a| (a, false));
            }

            if let Some(a) = assets.iter().copied().find(|a| {
                let low = a.name.to_ascii_lowercase();
                (low.ends_with("-setup.exe") || low.ends_with(".exe")) && is_win_x64_name(&low)
            }) {
                return Some((a, true));
            }
            if let Some(a) = assets.iter().copied().find(|a| {
                let low = a.name.to_ascii_lowercase();
                low.ends_with("-setup.exe") && !is_win_x86_only_name(&low)
            }) {
                return Some((a, true));
            }
            if let Some(a) = assets.iter().copied().find(|a| {
                let low = a.name.to_ascii_lowercase();
                low.ends_with(".exe") && !is_win_x86_only_name(&low)
            }) {
                return Some((a, true));
            }
            assets
                .iter()
                .copied()
                .find(|a| {
                    let low = a.name.to_ascii_lowercase();
                    low.ends_with(".msi") && !is_win_x86_only_name(&low)
                })
                .map(|a| (a, false))
        }
        _ => None,
    }
}

pub fn select_platform_asset<'a>(
    os: &str,
    arch: &str,
    assets: &'a [ReleaseAsset],
) -> Option<(&'a ReleaseAsset, bool)> {
    let explicit: Vec<&'a ReleaseAsset> = assets
        .iter()
        .filter(|a| {
            normalize_os_alias(&a.os) == os
                && (a.arch.trim().is_empty() || normalize_arch_alias(&a.arch) == arch)
        })
        .collect();

    if !explicit.is_empty() {
        if let Some(matched) = match_asset_by_filename(os, arch, &explicit) {
            return Some(matched);
        }
    }

    let all_refs: Vec<&'a ReleaseAsset> = assets.iter().collect();
    match_asset_by_filename(os, arch, &all_refs)
}

fn resolve_asset_url(base_dir_url: &str, raw_url: &str, fallback_name: &str) -> Result<String> {
    let u = raw_url.trim();
    if u.is_empty() {
        return Ok(format!(
            "{}/{}",
            base_dir_url.trim_end_matches('/'),
            fallback_name.trim_start_matches('/')
        ));
    }
    if u.contains("://") {
        let parsed = Url::parse(u).map_err(|_| anyhow!("更新包下载地址格式无效: {u}"))?;
        if !is_allowed_remote_url(&parsed) {
            bail!("拒绝不安全的更新包下载地址: {u}");
        }
        return Ok(u.to_string());
    }
    Ok(format!(
        "{}/{}",
        base_dir_url.trim_end_matches('/'),
        u.trim_start_matches('/')
    ))
}

pub fn detect_install_target() -> InstallTarget {
    let os = std::env::consts::OS;
    let exe_opt = std::env::current_exe().ok();

    if os == "macos" {
        if let Some(exe) = &exe_opt {
            for ancestor in exe.ancestors() {
                if ancestor.extension().and_then(|e| e.to_str()) == Some("app") {
                    if ancestor.starts_with("/Volumes/") {
                        return InstallTarget {
                            install_mode: "macos_app_bundle".into(),
                            target_path: PathBuf::from("/Applications/Docsy.app"),
                            supports_relaunch: true,
                        };
                    }
                    return InstallTarget {
                        install_mode: "macos_app_bundle".into(),
                        target_path: ancestor.to_path_buf(),
                        supports_relaunch: true,
                    };
                }
            }
        }
        let sys_app = PathBuf::from("/Applications/Docsy.app");
        if sys_app.exists() {
            return InstallTarget {
                install_mode: "macos_app_bundle".into(),
                target_path: sys_app,
                supports_relaunch: false,
            };
        }
        return InstallTarget {
            install_mode: "manual_download".into(),
            target_path: PathBuf::new(),
            supports_relaunch: false,
        };
    }

    if os == "windows" {
        if let Some(exe) = exe_opt {
            return InstallTarget {
                install_mode: "windows_nsis".into(),
                target_path: exe,
                supports_relaunch: true,
            };
        }
    }

    InstallTarget {
        install_mode: "manual_download".into(),
        target_path: PathBuf::new(),
        supports_relaunch: false,
    }
}

fn default_asset_name_for_platform(os: &str, arch: &str, version: &str) -> String {
    match os {
        "macos" => {
            let tok = if arch == "aarch64" { "aarch64" } else { "x64" };
            format!("Docsy_{tok}.app.tar.gz")
        }
        "windows" => {
            let tok = if arch == "x86" { "x86" } else { "x64" };
            format!("Docsy_{version}_{tok}-setup.exe")
        }
        _ => String::new(),
    }
}

fn read_limited_text(resp: reqwest::blocking::Response, max_bytes: u64) -> Result<String> {
    let mut reader = resp.take(max_bytes.saturating_add(1));
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        bail!("远端清单体积超过限制");
    }
    String::from_utf8(buf).context("远端清单不是有效的 UTF-8 文本")
}

fn send_with_safe_redirects(
    client: &Client,
    url: &str,
    headers: &[(&str, &str)],
) -> Result<reqwest::blocking::Response> {
    let mut current = Url::parse(url).map_err(|_| anyhow!("无效的远端地址: {url}"))?;
    if !is_allowed_remote_url(&current) {
        bail!("拒绝访问非 HTTPS 地址: {current}");
    }
    for hop in 0..=MAX_REDIRECT_HOPS {
        let mut req = client.get(current.clone());
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.send()?;
        if resp.status().is_redirection() {
            if hop == MAX_REDIRECT_HOPS {
                bail!("远端重定向次数过多");
            }
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|h| h.to_str().ok())
                .ok_or_else(|| anyhow!("远端重定向缺少有效的 Location 头"))?;
            let next = current
                .join(loc)
                .map_err(|_| anyhow!("远端重定向地址无效: {loc}"))?;
            if !is_allowed_remote_url(&next) {
                bail!("远端重定向到非 HTTPS 地址: {next}");
            }
            current = next;
            continue;
        }
        return Ok(resp);
    }
    bail!("远端重定向次数过多")
}

fn fetch_text_no_cache(client: &Client, url: &str) -> Result<(u16, String)> {
    let resp = send_with_safe_redirects(
        client,
        url,
        &[("cache-control", "no-cache"), ("pragma", "no-cache")],
    )?;
    let status = resp.status().as_u16();
    let body = read_limited_text(resp, MAX_MANIFEST_BYTES)?;
    Ok((status, body))
}

fn fetch_sha256_sums_from_urls(client: &Client, urls: &[String], filename: &str) -> String {
    if filename.trim().is_empty() {
        return String::new();
    }
    for url in urls {
        if let Ok((status, text)) = fetch_text_no_cache(client, url) {
            if (200..300).contains(&status) {
                if let Some(hash) =
                    crate::external::managed::parse_sha256_from_text(&text, filename)
                {
                    return hash;
                }
            }
        }
    }
    String::new()
}

fn fetch_mirror_manifest(
    client: &Client,
    mirror_url: &str,
) -> Result<(MirrorManifest, String, String)> {
    let (primary_url, fallback_url, base_dir_url) = resolve_mirror_urls(mirror_url)?;
    let ts = Utc::now().timestamp_millis().to_string();
    let primary_req = append_cache_buster(&primary_url, "t", &ts);

    let (status, body) = fetch_text_no_cache(client, &primary_req)
        .map_err(|e| anyhow!("连接更新服务失败: {e}"))?;

    if (200..300).contains(&status) {
        if let Ok(manifest) = parse_latest_json(&body) {
            if !manifest.version.is_empty() || !manifest.assets.is_empty() {
                return Ok((manifest, primary_url, base_dir_url));
            }
        }
        let manifest = parse_build_manifest_json(&body)?;
        return Ok((manifest, primary_url, base_dir_url));
    }

    if status == 404 {
        if let Some(fb_url) = fallback_url {
            let fb_req = append_cache_buster(&fb_url, "t", &ts);
            let (fb_status, fb_body) = fetch_text_no_cache(client, &fb_req)
                .map_err(|e| anyhow!("读取更新清单失败: {e}"))?;
            if (200..300).contains(&fb_status) {
                let manifest = parse_build_manifest_json(&fb_body)?;
                return Ok((manifest, fb_url, base_dir_url));
            }
        }
        bail!("未找到可用的更新清单 (HTTP 404)");
    }

    bail!("查询更新服务失败 (HTTP {status})");
}

fn fetch_github_latest_release(repo: &str) -> Result<(GhReleaseRaw, bool)> {
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(Policy::none())
        .user_agent(USER_AGENT)
        .build()?;
    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = send_with_safe_redirects(
        &client,
        &api_url,
        &[("accept", "application/vnd.github+json")],
    );

    match resp {
        Ok(r) if r.status().is_success() => {
            let text = read_limited_text(r, MAX_MANIFEST_BYTES)?;
            let rel: GhReleaseRaw =
                serde_json::from_str(&text).context("解析 GitHub Release 元数据失败")?;
            return Ok((rel, false));
        }
        Ok(r) if r.status().as_u16() == 404 => {
            bail!("GitHub 仓库 {repo} 尚未发布正式版本 Release");
        }
        Ok(r) if matches!(r.status().as_u16(), 403 | 429) => {
            // Rate-limited on GitHub REST API -> fall through to HTTP 302 redirect discovery.
        }
        Ok(r) => {
            let code = r.status();
            let txt = r.text().unwrap_or_default();
            bail!(
                "GitHub Release 查询失败 ({code}): {}",
                txt.chars().take(180).collect::<String>()
            );
        }
        Err(e) => return Err(anyhow!("连接 GitHub Release 失败: {e}")),
    }

    let no_redir = Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(Policy::none())
        .user_agent(USER_AGENT)
        .build()?;
    let web_latest = format!("https://github.com/{repo}/releases/latest");
    let r2 = no_redir.get(&web_latest).send()?;
    let loc = r2
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let loc_path = loc.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    let tag = loc_path
        .rsplit('/')
        .next()
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
        })
        .ok_or_else(|| anyhow!("GitHub API 限流且重定向地址无有效版本标签"))?
        .to_string();
    let ver = normalize_version_str(&tag);
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let asset_name = default_asset_name_for_platform(os, arch, &ver);
    let mut assets = Vec::new();
    if !asset_name.is_empty() {
        assets.push(GhAssetRaw {
            name: asset_name.clone(),
            browser_download_url: format!(
                "https://github.com/{repo}/releases/download/{tag}/{asset_name}"
            ),
            size: 0,
            digest: None,
        });
    }
    assets.push(GhAssetRaw {
        name: "SHA256SUMS.txt".into(),
        browser_download_url: format!(
            "https://github.com/{repo}/releases/download/{tag}/SHA256SUMS.txt"
        ),
        size: 0,
        digest: None,
    });
    Ok((
        GhReleaseRaw {
            tag_name: tag.clone(),
            name: format!("Docsy {tag}"),
            body: "通过 GitHub Releases 重定向检测到新版本；详细更新说明请查看发布页。".into(),
            html_url: format!("https://github.com/{repo}/releases/tag/{tag}"),
            published_at: None,
            assets,
        },
        true,
    ))
}

fn asset_sha256(a: &ReleaseAsset) -> String {
    let direct = extract_sha256_digest(Some(a.sha256.as_str()));
    if !direct.is_empty() {
        direct
    } else {
        extract_sha256_digest(a.digest.as_deref())
    }
}

fn try_check_mirror_update(
    client: &Client,
    mirror_url: &str,
    ucfg: &UpdaterConfig,
    current_version: &str,
    target: &InstallTarget,
    os: &str,
    arch: &str,
    now_str: &str,
) -> Result<AppUpdateStatus> {
    let (manifest, _manifest_url, base_dir_url) = fetch_mirror_manifest(client, mirror_url)?;
    let base_ver = {
        let norm = normalize_version_str(&manifest.version);
        if norm.is_empty() {
            current_version.to_string()
        } else {
            norm
        }
    };
    let build_id = manifest.build_id.trim().to_string();
    let latest_version = if !manifest.display_version.trim().is_empty() {
        normalize_version_str(&manifest.display_version)
    } else if !build_id.is_empty() {
        format!("{base_ver}-test.{build_id}")
    } else {
        base_ver.clone()
    };

    let picked = select_platform_asset(os, arch, &manifest.assets);
    let (asset_name, raw_asset_url, asset_size, mut asset_sha256, asset_auto) = match picked {
        Some((asset, auto_ok)) => (
            asset.name.clone(),
            resolve_asset_url(&base_dir_url, &asset.url, &asset.name)?,
            asset.size,
            asset_sha256(asset),
            auto_ok,
        ),
        None => (String::new(), String::new(), 0, String::new(), false),
    };

    if !asset_name.is_empty() && asset_sha256.is_empty() {
        let sums_url = append_cache_buster(
            &format!("{}/SHA256SUMS.txt", base_dir_url.trim_end_matches('/')),
            "t",
            &Utc::now().timestamp_millis().to_string(),
        );
        asset_sha256 = fetch_sha256_sums_from_urls(client, &[sums_url], &asset_name);
    }

    let cache_tag = if !asset_sha256.is_empty() {
        &asset_sha256[..12.min(asset_sha256.len())]
    } else {
        build_id.as_str()
    };
    let asset_url = if !asset_name.is_empty() {
        append_cache_buster(&raw_asset_url, "v", cache_tag)
    } else {
        raw_asset_url
    };

    let has_update = if !build_id.is_empty() {
        let sha_changed = !asset_sha256.is_empty()
            && !ucfg
                .installed_build_sha256
                .eq_ignore_ascii_case(&asset_sha256);
        let build_changed = asset_sha256.is_empty() && ucfg.installed_build_id != build_id;
        is_same_or_newer_base_semver(current_version, &base_ver)
            && (is_newer_semver(current_version, &base_ver) || sha_changed || build_changed)
    } else {
        is_newer_semver(current_version, &base_ver)
    };

    let can_auto_install = has_update
        && asset_auto
        && !asset_sha256.is_empty()
        && target.install_mode != "manual_download";

    Ok(AppUpdateStatus {
        current_version: current_version.to_string(),
        latest_version: latest_version.clone(),
        has_update,
        release_url: if manifest.release_url.trim().is_empty() {
            DOCSY_SITE_URL.to_string()
        } else {
            manifest.release_url
        },
        published_at: manifest.published_at,
        source: "mirror".to_string(),
        can_auto_install,
        install_mode: target.install_mode.clone(),
        target_path: target.target_path.to_string_lossy().to_string(),
        release_name: if manifest.release_name.trim().is_empty() {
            format!("Docsy v{latest_version}")
        } else {
            manifest.release_name
        },
        release_notes: manifest.release_notes,
        asset_name,
        asset_url,
        asset_size,
        asset_sha256,
        auto_check: ucfg.auto_check,
        skipped_version: ucfg.skipped_version.clone(),
        last_checked_at: now_str.to_string(),
        installed_build_id: ucfg.installed_build_id.clone(),
        remote_build_id: build_id,
    })
}

pub fn check_for_update() -> Result<AppUpdateStatus> {
    let path = config_path();
    let mut ucfg = load_updater_config_from(&path);
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let target = detect_install_target();
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;

    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(Policy::none())
        .user_agent(USER_AGENT)
        .build()?;

    let now_str = Utc::now().format("%Y-%m-%d %H:%M:%S UTC").to_string();

    if let Some(mirror_url) = embedded_mirror_url() {
        match try_check_mirror_update(
            &client,
            &mirror_url,
            &ucfg,
            &current_version,
            &target,
            os,
            arch,
            &now_str,
        ) {
            Ok(status) => {
                ucfg.last_checked_at = now_str;
                let _ = save_updater_config_to(&path, &ucfg);
                return Ok(status);
            }
            Err(err) => {
                log::warn!("Embedded release check unavailable, falling back to GitHub Releases: {err}");
            }
        }
    }

    let repo = DEFAULT_GITHUB_REPO;
    let (rel, via_redirect) = fetch_github_latest_release(repo)
        .map_err(|err| {
            log::warn!("GitHub Releases check failed: {err}");
            anyhow!("检查更新失败，请检查网络连接后重试")
        })?;
    let latest_version = normalize_version_str(&rel.tag_name);
    let has_update = is_newer_semver(&current_version, &latest_version);

    let release_assets: Vec<ReleaseAsset> = rel
        .assets
        .iter()
        .map(|a| ReleaseAsset {
            name: a.name.clone(),
            url: a.browser_download_url.clone(),
            os: String::new(),
            arch: String::new(),
            size: a.size,
            sha256: String::new(),
            digest: a.digest.clone(),
        })
        .collect();

    let picked = select_platform_asset(os, arch, &release_assets);
    let (asset_name, asset_url, asset_size, mut asset_sha256, asset_auto) = match picked {
        Some((asset, auto_ok)) => (
            asset.name.clone(),
            asset.url.clone(),
            asset.size,
            asset_sha256(asset),
            auto_ok,
        ),
        None => (
            String::new(),
            if rel.html_url.is_empty() {
                format!("https://github.com/{repo}/releases/latest")
            } else {
                rel.html_url.clone()
            },
            0,
            String::new(),
            false,
        ),
    };

    if !asset_name.is_empty() && asset_sha256.is_empty() {
        if let Some(sums) = rel
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        {
            let candidate_urls = if via_redirect {
                crate::external::managed::build_github_download_urls(
                    &sums.browser_download_url,
                    false,
                )
            } else {
                vec![sums.browser_download_url.clone()]
            };
            asset_sha256 = fetch_sha256_sums_from_urls(&client, &candidate_urls, &asset_name);
        }
    }

    let can_auto_install = has_update
        && asset_auto
        && !asset_sha256.is_empty()
        && target.install_mode != "manual_download";
    ucfg.last_checked_at = now_str.clone();
    let _ = save_updater_config_to(&path, &ucfg);

    Ok(AppUpdateStatus {
        current_version,
        latest_version: latest_version.clone(),
        has_update,
        release_url: if rel.html_url.is_empty() {
            format!("https://github.com/{repo}/releases/latest")
        } else {
            rel.html_url
        },
        published_at: rel.published_at,
        source: "github".to_string(),
        can_auto_install,
        install_mode: target.install_mode,
        target_path: target.target_path.to_string_lossy().to_string(),
        release_name: if rel.name.trim().is_empty() {
            format!("Docsy v{latest_version}")
        } else {
            rel.name
        },
        release_notes: rel.body,
        asset_name,
        asset_url,
        asset_size,
        asset_sha256,
        auto_check: ucfg.auto_check,
        skipped_version: ucfg.skipped_version,
        last_checked_at: now_str,
        installed_build_id: ucfg.installed_build_id,
        remote_build_id: String::new(),
    })
}

fn safe_asset_filename(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.chars().any(|c| {
            c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        bail!("更新包文件名无效: {raw}");
    }
    let stem_upper = trimmed
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    if matches!(
        stem_upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    ) {
        bail!("更新包文件名命中保留设备名: {raw}");
    }
    Ok(trimmed.to_string())
}

fn download_with_progress<F>(
    urls: &[String],
    dest_path: &Path,
    expected_total: u64,
    progress_cb: &mut F,
) -> Result<String>
where
    F: FnMut(UpdateProgressEvent),
{
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let client = Client::builder()
        .timeout(Duration::from_secs(300))
        .redirect(Policy::none())
        .user_agent(USER_AGENT)
        .build()?;

    let mut last_err: Option<anyhow::Error> = None;
    for (idx, url) in urls.iter().enumerate() {
        crate::operations::check_current_cancelled()?;
        let mut resp = match send_with_safe_redirects(&client, url, &[]) {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                last_err = Some(anyhow!("下载请求失败 (HTTP {})", r.status()));
                continue;
            }
            Err(e) => {
                last_err = Some(anyhow!("下载连接失败: {e}"));
                continue;
            }
        };

        let total = resp.content_length().unwrap_or(expected_total);
        if total > MAX_INSTALLER_BYTES {
            last_err = Some(anyhow!("更新包体积超过安全上限"));
            continue;
        }

        let tmp_part = crate::util::fs::sibling_temp_path(dest_path, "docsy-dl");
        let _part_guard = crate::util::fs::TempPathGuard::new(tmp_part.clone());
        let file = crate::util::fs::open_private_new_file(&tmp_part)?;
        let mut writer = BufWriter::new(file);
        let mut hasher = Sha256::new();
        let mut downloaded: u64 = 0;
        let mut buf = [0u8; 65536];
        let mut last_emit: Option<Instant> = None;
        let mut stream_err: Option<anyhow::Error> = None;

        loop {
            crate::operations::check_current_cancelled()?;
            match resp.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if downloaded.saturating_add(n as u64) > MAX_INSTALLER_BYTES {
                        stream_err = Some(anyhow!("更新包体积超过安全上限"));
                        break;
                    }
                    writer.write_all(&buf[..n])?;
                    hasher.update(&buf[..n]);
                    downloaded += n as u64;
                    if last_emit.is_none_or(|t| t.elapsed() >= Duration::from_millis(120)) {
                        let pct = if total > 0 {
                            ((downloaded.saturating_mul(75)) / total).min(75) as u8
                        } else {
                            20
                        };
                        progress_cb(UpdateProgressEvent {
                            stage: "downloading".into(),
                            downloaded_bytes: downloaded,
                            total_bytes: total,
                            percent: 5 + pct,
                            message: if idx > 0 {
                                format!(
                                    "正在通过备用通道下载更新包（{:.1} MB）…",
                                    downloaded as f64 / 1_048_576.0
                                )
                            } else {
                                format!(
                                    "正在下载更新包（{:.1} MB）…",
                                    downloaded as f64 / 1_048_576.0
                                )
                            },
                        });
                        last_emit = Some(Instant::now());
                    }
                }
                Err(e) => {
                    stream_err = Some(anyhow!("下载流中断: {e}"));
                    break;
                }
            }
        }

        if let Some(err) = stream_err {
            last_err = Some(err);
            continue;
        }

        writer.flush()?;
        drop(writer);
        if dest_path.exists() {
            crate::util::fs::replace_file(&tmp_part, dest_path)?;
        } else {
            fs::rename(&tmp_part, dest_path)?;
        }

        let digest = hasher.finalize();
        let mut hex = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02x}");
        }
        return Ok(hex);
    }

    Err(last_err.unwrap_or_else(|| anyhow!("下载更新包失败")))
}

fn unique_update_suffix() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = UPDATE_SUFFIX_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{}", std::process::id(), ts, seq)
}

fn validate_tar_gz_entries(archive_path: &Path) -> Result<()> {
    crate::util::fs::validate_tar_gz_archive(archive_path, MAX_MACOS_APP_UNCOMPRESSED_BYTES)
}

pub fn install_macos_tar_gz_atomically(
    archive_path: &Path,
    target_app: &Path,
    stage_parent_fallback: &Path,
) -> Result<()> {
    validate_tar_gz_entries(archive_path)?;
    let suffix = unique_update_suffix();
    let stage_root = target_app
        .parent()
        .filter(|p| p.exists())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| stage_parent_fallback.to_path_buf());
    let mut stage_dir = stage_root.join(format!(".docsy-update-stage-{suffix}"));
    if fs::create_dir_all(&stage_dir).is_err() {
        stage_dir = stage_parent_fallback.join(format!("stage-{suffix}"));
        fs::create_dir_all(&stage_dir)?;
    }
    let _stage_guard = crate::util::fs::TempDirGuard::new(stage_dir.clone())?;

    let tar_out = Command::new("/usr/bin/tar")
        .arg("-xzf")
        .arg(archive_path)
        .arg("-C")
        .arg(&stage_dir)
        .output();
    match tar_out {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            bail!(
                "解压 macOS 更新包失败: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            );
        }
        Err(e) => {
            bail!("无法启动 tar 解压更新包: {e}");
        }
    }

    let mut staged_app_opt: Option<PathBuf> = None;
    for entry in fs::read_dir(&stage_dir)? {
        let entry = entry?;
        let p = entry.path();
        if p.is_dir() && p.extension().and_then(|e| e.to_str()) == Some("app") {
            staged_app_opt = Some(p);
            break;
        }
    }
    let staged_app = match staged_app_opt {
        Some(p) => p,
        None => {
            bail!("更新包内未找到有效的 .app 应用包");
        }
    };

    let has_info = staged_app.join("Contents/Info.plist").exists();
    let has_bin = staged_app.join("Contents/MacOS/docsy").exists()
        || staged_app.join("Contents/MacOS/Docsy").exists();
    if !has_info || !has_bin {
        bail!("更新包结构不完整（缺少 Info.plist 或 Docsy 主程序）");
    }

    let _ = Command::new("/usr/bin/xattr")
        .args(["-cr"])
        .arg(&staged_app)
        .output();

    if Path::new("/usr/bin/codesign").exists() {
        let sign_out = Command::new("/usr/bin/codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(&staged_app)
            .output()?;
        if !sign_out.status.success() {
            bail!(
                "本地代码签名失败: {}",
                String::from_utf8_lossy(&sign_out.stderr).trim()
            );
        }
    }

    if let Some(parent) = target_app.parent() {
        fs::create_dir_all(parent)?;
    }

    let backup_app = target_app.with_extension(format!("app.backup-{suffix}"));
    if backup_app.exists() {
        let _ = fs::remove_dir_all(&backup_app);
    }

    let had_existing = target_app.exists();
    if had_existing {
        if let Err(e) = fs::rename(target_app, &backup_app) {
            bail!("无法备份现有 Docsy.app（请确认目录可写）: {e}");
        }
    }

    let swap_ok = match fs::rename(&staged_app, target_app) {
        Ok(()) => Ok(()),
        Err(_) => {
            let ditto_out = Command::new("/usr/bin/ditto")
                .arg(&staged_app)
                .arg(target_app)
                .output();
            match ditto_out {
                Ok(o) if o.status.success() => Ok(()),
                Ok(o) => Err(anyhow!(
                    "写入新版本失败: {}",
                    String::from_utf8_lossy(&o.stderr).trim()
                )),
                Err(e) => Err(anyhow!("调用 ditto 安装新版本失败: {e}")),
            }
        }
    };

    if let Err(err) = swap_ok {
        if had_existing && backup_app.exists() {
            let _ = fs::remove_dir_all(target_app);
            let _ = fs::rename(&backup_app, target_app);
        }
        return Err(err);
    }

    if backup_app.exists() {
        let _ = fs::remove_dir_all(&backup_app);
    }
    Ok(())
}

fn record_installed_build_state(status: &AppUpdateStatus, actual_sha: &str) {
    let path = config_path();
    let mut cur = load_updater_config_from(&path);
    if !status.remote_build_id.trim().is_empty() {
        cur.installed_build_sha256 = actual_sha.to_ascii_lowercase();
        cur.installed_build_id = status.remote_build_id.clone();
    } else {
        cur.installed_build_sha256.clear();
        cur.installed_build_id.clear();
    }
    let _ = save_updater_config_to(&path, &cur);
}

pub fn install_update<F>(mut progress_cb: F) -> Result<(AppUpdateInstallResult, bool)>
where
    F: FnMut(UpdateProgressEvent),
{
    let _install_guard = INSTALL_LOCK
        .try_lock()
        .map_err(|_| anyhow!("已有更新任务正在进行中，请稍候"))?;

    progress_cb(UpdateProgressEvent {
        stage: "checking".into(),
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 2,
        message: "正在确认最新版本与校验摘要…".into(),
    });

    let status = check_for_update()?;
    if !status.has_update {
        bail!("当前 v{} 已是最新版本，无需更新", status.current_version);
    }
    if status.asset_sha256.trim().is_empty() {
        bail!("更新包缺少 SHA-256 校验摘要，已中止自动安装（请前往发布页手动核验下载）");
    }
    if !status.can_auto_install {
        bail!(
            "当前安装包（{} / {}）暂不支持应用内直接覆盖，请点击「前往发布页下载」手动安装",
            status.install_mode,
            status.asset_name
        );
    }

    let safe_name = safe_asset_filename(&status.asset_name)?;
    let urls = if status.source == "github" {
        crate::external::managed::build_github_download_urls(
            &status.asset_url,
            !status.asset_sha256.is_empty(),
        )
    } else {
        vec![status.asset_url.clone()]
    };

    let updates_dir = crate::services::history::data_dir().join("updates");
    let archive_path = updates_dir.join(&safe_name);
    let _archive_guard = crate::util::fs::TempPathGuard::new(archive_path.clone());

    let actual_sha = download_with_progress(
        &urls,
        &archive_path,
        status.asset_size,
        &mut progress_cb,
    )?;

    progress_cb(UpdateProgressEvent {
        stage: "verifying".into(),
        downloaded_bytes: status.asset_size,
        total_bytes: status.asset_size,
        percent: 84,
        message: "正在校验 SHA-256 完整性…".into(),
    });

    if status.asset_sha256.trim().is_empty()
        || !actual_sha.eq_ignore_ascii_case(&status.asset_sha256)
    {
        let _ = fs::remove_file(&archive_path);
        bail!(
            "更新包 SHA-256 校验未通过（期望 {}，实际 {}），已中止安装",
            &status.asset_sha256[..12.min(status.asset_sha256.len())],
            &actual_sha[..12.min(actual_sha.len())]
        );
    }

    progress_cb(UpdateProgressEvent {
        stage: "installing".into(),
        downloaded_bytes: status.asset_size,
        total_bytes: status.asset_size,
        percent: 92,
        message: "校验通过，正在安装新版本…".into(),
    });

    let target = detect_install_target();
    let target_path = PathBuf::from(&status.target_path);
    match status.install_mode.as_str() {
        "macos_app_bundle" => {
            install_macos_tar_gz_atomically(&archive_path, &target_path, &updates_dir)?;
            let _ = fs::remove_file(&archive_path);
            record_installed_build_state(&status, &actual_sha);
        }
        "windows_nsis" => {
            if let Ok(entries) = fs::read_dir(&updates_dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with("Docsy-setup-") && name.ends_with(".exe") {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
            let safe_ver = normalize_version_str(&status.latest_version)
                .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
            let setup_keep = updates_dir.join(format!("Docsy-setup-{safe_ver}.exe"));
            if setup_keep.exists() {
                let _ = fs::remove_file(&setup_keep);
            }
            fs::rename(&archive_path, &setup_keep)?;
            return Ok((
                AppUpdateInstallResult {
                    installed_version: status.latest_version,
                    target_path: setup_keep.to_string_lossy().to_string(),
                    will_relaunch: target.supports_relaunch,
                    message: "安装程序已下载并校验完成，即将启动升级向导。".into(),
                },
                target.supports_relaunch,
            ));
        }
        other => bail!("不支持的自动安装模式: {other}"),
    }

    progress_cb(UpdateProgressEvent {
        stage: "done".into(),
        downloaded_bytes: status.asset_size,
        total_bytes: status.asset_size,
        percent: 100,
        message: format!("v{} 已安装就绪", status.latest_version),
    });

    Ok((
        AppUpdateInstallResult {
            installed_version: status.latest_version.clone(),
            target_path: status.target_path,
            will_relaunch: target.supports_relaunch,
            message: format!("已更新至 v{}", status.latest_version),
        },
        target.supports_relaunch,
    ))
}

pub fn spawn_detached_relaunch(install_mode: &str, target_path: &str) {
    match install_mode {
        "macos_app_bundle" => {
            let _ = Command::new("/bin/sh")
                .args([
                    "-c",
                    r#"sleep 0.9 && /usr/bin/open -n "$1""#,
                    "--",
                    target_path,
                ])
                .spawn();
        }
        "windows_nsis" => {
            // Pass target_path via environment variable to PowerShell so paths containing
            // cmd.exe metacharacters (&, %, ^, |, spaces) cannot break or inject commands.
            let mut cmd = crate::external::hidden_command("powershell");
            cmd.env("DOCSY_RELAUNCH_TARGET", target_path).args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "Start-Sleep -Seconds 2; Start-Process -FilePath $env:DOCSY_RELAUNCH_TARGET",
            ]);
            let _ = cmd.spawn();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_stable_prerelease_and_v_prefix() {
        assert!(!is_newer_semver("1.2.0", "1.1.7"));
        assert!(!is_newer_semver("1.2.0", "1.2.0"));
        assert!(is_newer_semver("1.2.0", "v1.2.1"));
        assert!(is_newer_semver("1.2.0", "1.3.0"));
        assert!(is_newer_semver("1.2.1-beta.1", "1.2.1"));
        assert!(is_newer_semver("1.2.0", "1.2.1-beta.1"));
        assert!(!is_newer_semver("1.2.0", "1.2.0-beta.1"));
        assert!(is_newer_semver("1.2.0-beta.1", "1.2.0-beta.2"));
        assert!(is_newer_semver("1.5.0-beta.2", "1.5.0-beta.10"));
        assert!(!is_newer_semver("1.5.0-beta.10", "1.5.0-beta.2"));
        assert!(is_newer_semver("1.5.0-alpha", "1.5.0-alpha.1"));
        assert!(is_newer_semver("1.5.0-1", "1.5.0-alpha"));
        assert!(!is_newer_semver("1.2.0", "invalid"));
        assert!(!is_newer_semver("1.2.0", "1.2.3.4"));
    }

    #[test]
    fn parses_latest_json_and_build_manifest_json() {
        let latest = r#"{
          "version": "1.2.1",
          "releaseName": "Docsy v1.2.1",
          "releaseNotes": "- 新增应用内自动更新",
          "publishedAt": "2026-12-08T12:00:00Z",
          "releaseUrl": "https://github.com/muxiaoxiii/docsy/releases/tag/v1.2.1",
          "assets": [
            {
              "name": "Docsy_aarch64.app.tar.gz",
              "url": "Docsy_aarch64.app.tar.gz",
              "os": "macos",
              "arch": "aarch64",
              "size": 58000000,
              "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            },
            {
              "name": "Docsy_1.2.1_x86-setup.exe",
              "url": "Docsy_1.2.1_x86-setup.exe",
              "os": "windows",
              "arch": "x86",
              "size": 52000000,
              "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
            }
          ]
        }"#;
        let parsed = parse_latest_json(latest).unwrap();
        assert_eq!(parsed.version, "1.2.1");
        assert_eq!(parsed.release_name, "Docsy v1.2.1");
        assert_eq!(parsed.assets.len(), 2);

        let build_manifest = r#"{
          "version": "1.2.0",
          "status": "published",
          "generated_at": "2026-12-05T17:35:14.050548+00:00",
          "artifacts": [
            {
              "path": "/home/runner/work/docsy/docsy/release-assets/Docsy_1.2.0_aarch64.dmg",
              "bytes": 58263235,
              "sha256": "db152be3e48efb4ca0cd85e8ba97bf35881f25e9ddac79f60e757de78128c6da"
            },
            {
              "path": "C:\\runner\\release-assets\\Docsy_1.2.0_x64-setup.exe",
              "bytes": 53951777,
              "sha256": "783ef79a6da75547f20652c05f4c7a4caa66ad256f94cc70e55ec20b4e213a8f"
            }
          ]
        }"#;
        let bm = parse_build_manifest_json(build_manifest).unwrap();
        assert_eq!(bm.version, "1.2.0");
        assert_eq!(
            bm.published_at.as_deref(),
            Some("2026-12-05T17:35:14.050548+00:00")
        );
        assert_eq!(bm.assets.len(), 2);
        assert_eq!(bm.assets[0].name, "Docsy_1.2.0_aarch64.dmg");
        assert_eq!(bm.assets[0].size, 58263235);
        assert_eq!(bm.assets[1].name, "Docsy_1.2.0_x64-setup.exe");
    }

    #[test]
    fn select_platform_asset_picks_correct_arch_without_x86_x64_mixup() {
        let assets = vec![
            ReleaseAsset {
                name: "Docsy_1.2.0_aarch64.dmg".into(),
                url: "Docsy_1.2.0_aarch64.dmg".into(),
                size: 58_000_000,
                sha256: "11".repeat(32),
                ..Default::default()
            },
            ReleaseAsset {
                name: "Docsy_aarch64.app.tar.gz".into(),
                url: "Docsy_aarch64.app.tar.gz".into(),
                size: 55_000_000,
                sha256: "22".repeat(32),
                ..Default::default()
            },
            ReleaseAsset {
                name: "Docsy_1.2.0_x64.dmg".into(),
                url: "Docsy_1.2.0_x64.dmg".into(),
                size: 60_000_000,
                sha256: "33".repeat(32),
                ..Default::default()
            },
            ReleaseAsset {
                name: "Docsy_x64.app.tar.gz".into(),
                url: "Docsy_x64.app.tar.gz".into(),
                size: 57_000_000,
                sha256: "44".repeat(32),
                ..Default::default()
            },
            ReleaseAsset {
                name: "Docsy_1.2.0_x64-setup.exe".into(),
                url: "Docsy_1.2.0_x64-setup.exe".into(),
                size: 53_000_000,
                sha256: "55".repeat(32),
                ..Default::default()
            },
            ReleaseAsset {
                name: "Docsy_1.2.0_x86-setup.exe".into(),
                url: "Docsy_1.2.0_x86-setup.exe".into(),
                size: 52_000_000,
                sha256: "66".repeat(32),
                ..Default::default()
            },
        ];

        let (mac_arm, arm_auto) = select_platform_asset("macos", "aarch64", &assets).unwrap();
        assert_eq!(mac_arm.name, "Docsy_aarch64.app.tar.gz");
        assert!(arm_auto);

        let (mac_x64, x64_auto) = select_platform_asset("macos", "x86_64", &assets).unwrap();
        assert_eq!(mac_x64.name, "Docsy_x64.app.tar.gz");
        assert!(x64_auto);

        let (win_x64, win64_auto) = select_platform_asset("windows", "x86_64", &assets).unwrap();
        assert_eq!(win_x64.name, "Docsy_1.2.0_x64-setup.exe");
        assert!(win64_auto);

        let (win_x86, win86_auto) = select_platform_asset("windows", "x86", &assets).unwrap();
        assert_eq!(win_x86.name, "Docsy_1.2.0_x86-setup.exe");
        assert!(win86_auto);

        let only_dmg = vec![assets[0].clone()];
        let (dmg_fallback, dmg_auto) =
            select_platform_asset("macos", "aarch64", &only_dmg).unwrap();
        assert_eq!(dmg_fallback.name, "Docsy_1.2.0_aarch64.dmg");
        assert!(!dmg_auto);

        // Windows x86 must NEVER fall back to x64 installer.
        let only_win64 = vec![assets[4].clone()];
        assert!(select_platform_asset("windows", "x86", &only_win64).is_none());

        // Windows x86_64 must NEVER fall back to x86 installer.
        let only_win86 = vec![assets[5].clone()];
        assert!(select_platform_asset("windows", "x86_64", &only_win86).is_none());
    }

    #[test]
    fn resolve_mirror_urls_handles_directory_json_and_scheme_validation() {
        let (m1, fb1, d1) = resolve_mirror_urls("https://releases.example.com/docsy").unwrap();
        assert_eq!(m1, "https://releases.example.com/docsy/latest.json");
        assert_eq!(
            fb1.as_deref(),
            Some("https://releases.example.com/docsy/BUILD-MANIFEST.json")
        );
        assert_eq!(d1, "https://releases.example.com/docsy");

        let (m2, fb2, d2) =
            resolve_mirror_urls("https://cdn.example.com:44/docsy-test/").unwrap();
        assert_eq!(m2, "https://cdn.example.com:44/docsy-test/latest.json");
        assert_eq!(
            fb2.as_deref(),
            Some("https://cdn.example.com:44/docsy-test/BUILD-MANIFEST.json")
        );
        assert_eq!(d2, "https://cdn.example.com:44/docsy-test");

        let (m3, fb3, d3) =
            resolve_mirror_urls("https://releases.example.com/docsy/custom.json?token=1").unwrap();
        assert_eq!(
            m3,
            "https://releases.example.com/docsy/custom.json?token=1"
        );
        assert!(fb3.is_none());
        assert_eq!(d3, "https://releases.example.com/docsy");

        assert!(resolve_mirror_urls("http://127.0.0.1:8080/docsy").is_ok());
        assert!(resolve_mirror_urls("http://example.com/docsy").is_err());
        assert!(resolve_mirror_urls("ftp://releases.example.com/docsy").is_err());
        assert!(resolve_mirror_urls("").is_err());
    }

    #[test]
    fn decode_obfuscated_endpoint_validates_scheme_and_roundtrips() {
        let sample = "https://releases.example.com/docsy/";
        let encoded: Vec<u8> = sample
            .as_bytes()
            .iter()
            .enumerate()
            .map(|(idx, &b)| b ^ (0xA5u8.wrapping_add((idx as u8).wrapping_mul(31))))
            .collect();
        assert_eq!(
            decode_obfuscated_endpoint(&encoded).as_deref(),
            Some("https://releases.example.com/docsy")
        );
        assert!(decode_obfuscated_endpoint(&[]).is_none());

        let insecure = "http://releases.example.com/docsy";
        let encoded_insecure: Vec<u8> = insecure
            .as_bytes()
            .iter()
            .enumerate()
            .map(|(idx, &b)| b ^ (0xA5u8.wrapping_add((idx as u8).wrapping_mul(31))))
            .collect();
        assert!(decode_obfuscated_endpoint(&encoded_insecure).is_none());
    }

    #[test]
    fn updater_config_round_trip_and_legacy_compat() {
        let dir = crate::util::fs::temp_named_path("docsy-updater-cfg", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let cfg_file = dir.join("updater_config.json");

        // Legacy config containing obsolete source/mirrorUrl fields must still load cleanly.
        fs::write(
            &cfg_file,
            r#"{"source":"mirror","mirrorUrl":"https://releases.example.com/docsy","autoCheck":false,"skippedVersion":"v1.2.1"}"#,
        )
        .unwrap();
        let from_legacy = load_updater_config_from(&cfg_file);
        assert!(!from_legacy.auto_check);
        assert_eq!(from_legacy.skipped_version, "1.2.1");

        let cfg = UpdaterConfig {
            auto_check: false,
            skipped_version: "1.2.1".into(),
            last_checked_at: "2026-12-08 12:00:00 UTC".into(),
            installed_build_sha256: "aa".repeat(32),
            installed_build_id: "20261208-120000".into(),
        };
        save_updater_config_to(&cfg_file, &cfg).unwrap();
        let serialized = fs::read_to_string(&cfg_file).unwrap();
        assert!(!serialized.contains("mirrorUrl"));
        assert!(!serialized.contains("source"));

        let loaded = load_updater_config_from(&cfg_file);
        assert!(!loaded.auto_check);
        assert_eq!(loaded.skipped_version, "1.2.1");
        assert_eq!(loaded.installed_build_id, "20261208-120000");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn install_macos_tar_gz_atomically_replaces_app_and_cleans_up() {
        let dir = crate::util::fs::temp_named_path("docsy-updater-mac", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();

        let apps_dir = dir.join("Apps");
        let updates_dir = dir.join("updates");
        let build_dir = dir.join("build");
        fs::create_dir_all(&apps_dir).unwrap();
        fs::create_dir_all(&updates_dir).unwrap();
        fs::create_dir_all(build_dir.join("Docsy.app/Contents/MacOS")).unwrap();

        let target_app = apps_dir.join("Docsy.app");
        fs::create_dir_all(target_app.join("Contents/MacOS")).unwrap();
        fs::write(target_app.join("Contents/Info.plist"), b"<plist>old</plist>").unwrap();
        fs::write(target_app.join("Contents/MacOS/docsy"), b"old-main").unwrap();

        let src_app = build_dir.join("Docsy.app");
        fs::write(src_app.join("Contents/Info.plist"), b"<plist>1.2.1</plist>").unwrap();
        fs::write(
            src_app.join("Contents/MacOS/docsy"),
            b"#!/bin/sh\necho new\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                src_app.join("Contents/MacOS/docsy"),
                fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }

        let archive = updates_dir.join("Docsy_aarch64.app.tar.gz");
        let tar_res = Command::new("/usr/bin/tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&build_dir)
            .arg("Docsy.app")
            .output()
            .unwrap();
        assert!(tar_res.status.success());

        install_macos_tar_gz_atomically(&archive, &target_app, &updates_dir).unwrap();

        assert_eq!(
            fs::read_to_string(target_app.join("Contents/Info.plist")).unwrap(),
            "<plist>1.2.1</plist>"
        );
        let leftovers: Vec<_> = fs::read_dir(&apps_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy() != "Docsy.app")
            .collect();
        assert!(leftovers.is_empty(), "unexpected leftovers: {leftovers:?}");
    }

    #[test]
    fn safe_asset_filename_rejects_traversal_dots_control_and_reserved_names() {
        assert!(safe_asset_filename("Docsy_1.4.3_x64-setup.exe").is_ok());
        for bad in ["", ".", "..", "../a.exe", "a/b.exe", "CON.exe", "NUL", "a:b.exe", "a\nb.exe"] {
            assert!(safe_asset_filename(bad).is_err(), "expected error for {bad:?}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn validate_tar_gz_entries_rejects_escaping_symlink() {
        let dir = crate::util::fs::temp_named_path("docsy-tar-slip", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let src = dir.join("src");
        fs::create_dir_all(src.join("Docsy.app")).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", src.join("Docsy.app/evil")).unwrap();
        let archive = dir.join("evil.tar.gz");
        let tar = Command::new("/usr/bin/tar")
            .args(["-czf"])
            .arg(&archive)
            .arg("-C")
            .arg(&src)
            .arg("Docsy.app")
            .output()
            .unwrap();
        assert!(tar.status.success());
        assert!(validate_tar_gz_entries(&archive).is_err());
    }
}
