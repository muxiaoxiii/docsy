use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use super::managed::{
    app_data_dir, build_github_download_urls, configured_mirror_base_url, download_package,
    download_package_to_temp_file, extract_archive, make_executable, parse_sha256_from_text,
    unique_suffix, validate_download_url, verify_sha256_file_required,
};

const MAX_EXTENSION_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_EXTENSION_EXTRACT_BYTES: u64 = 512 * 1024 * 1024;
const GITHUB_RELEASE_DOWNLOAD_BASE: &str = "https://github.com/muxiaoxiii/docsy/releases/download";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionStatus {
    pub id: String,
    pub name: String,
    pub description: String,
    pub installed: bool,
    pub version: Option<String>,
    pub install_dir: Option<String>,
    pub binary_path: Option<String>,
    pub skill_path: Option<String>,
    pub manifest_path: Option<String>,
    pub source: Option<String>,
    pub asset_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstalledExtensionRecord {
    id: String,
    version: String,
    source: String,
    asset_name: String,
}

pub fn extensions_root() -> PathBuf {
    app_data_dir().join("Docsy").join("extensions")
}

pub fn open_extensions_dir() -> Result<()> {
    let root = extensions_root();
    fs::create_dir_all(&root).context("创建扩展目录失败")?;
    open::that(&root).map_err(|e| anyhow::anyhow!(e))
}

pub fn validate_extension_id(id: &str) -> Result<&'static str> {
    match id.trim() {
        "cli" => Ok("cli"),
        "web-capture" => Ok("web-capture"),
        other => bail!("不支持的扩展标识: {other}"),
    }
}

fn cli_platform_token() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("macos-aarch64"),
        ("macos", "x86_64") => Ok("macos-x64"),
        ("windows", "x86_64") => Ok("windows-x64"),
        ("windows", "x86") => Ok("windows-x86"),
        (os, arch) => bail!("暂不支持为 {os}-{arch} 自动下载 docsy-cli"),
    }
}

pub fn extension_asset_name(id: &str, version: &str) -> Result<String> {
    match validate_extension_id(id)? {
        "cli" => {
            let platform = cli_platform_token()?;
            let ext = if platform.starts_with("windows") {
                "zip"
            } else {
                "tar.gz"
            };
            Ok(format!("docsy-cli_{version}_{platform}.{ext}"))
        }
        "web-capture" => Ok(format!("docsy-web-capture_{version}.zip")),
        _ => unreachable!(),
    }
}

fn cli_binary_filename() -> &'static str {
    if cfg!(windows) {
        "docsy-cli.exe"
    } else {
        "docsy-cli"
    }
}

fn read_extension_manifest_version(install_dir: &Path) -> Option<String> {
    let record_path = install_dir.join(".docsy-extension.json");
    if let Ok(raw) = fs::read_to_string(&record_path) {
        if let Ok(rec) = serde_json::from_str::<InstalledExtensionRecord>(&raw) {
            if !rec.version.trim().is_empty() {
                return Some(rec.version);
            }
        }
    }
    let manifest_path = install_dir.join("manifest.json");
    if let Ok(raw) = fs::read_to_string(manifest_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(v) = val.get("version").and_then(|s| s.as_str()) {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn read_extension_source(install_dir: &Path) -> Option<String> {
    let record_path = install_dir.join(".docsy-extension.json");
    let raw = fs::read_to_string(record_path).ok()?;
    let rec: InstalledExtensionRecord = serde_json::from_str(&raw).ok()?;
    Some(rec.source)
}

pub fn inspect_extension_status(id: &str) -> Result<ExtensionStatus> {
    inspect_extension_status_in(&extensions_root(), id)
}

pub(crate) fn inspect_extension_status_in(root: &Path, id: &str) -> Result<ExtensionStatus> {
    let id = validate_extension_id(id)?;
    let install_dir = root.join(id);
    let current_ver = env!("CARGO_PKG_VERSION");
    let asset_name = extension_asset_name(id, current_ver)
        .unwrap_or_else(|_| format!("docsy-{id}_{current_ver}.zip"));

    match id {
        "cli" => {
            let bin = install_dir.join(cli_binary_filename());
            let skill = install_dir.join("SKILL.md");
            let manifest = install_dir.join("manifest.json");
            let installed = bin.is_file() && manifest.is_file();
            Ok(ExtensionStatus {
                id: "cli".into(),
                name: "Docsy CLI & AI 扩展包".into(),
                description: "无界面全功能命令行工具与 AI Agent SKILL.md 技能包，支持 --json 结构化输出。".into(),
                installed,
                version: if installed {
                    read_extension_manifest_version(&install_dir)
                } else {
                    None
                },
                install_dir: installed.then(|| install_dir.display().to_string()),
                binary_path: bin.is_file().then(|| bin.display().to_string()),
                skill_path: skill.is_file().then(|| skill.display().to_string()),
                manifest_path: manifest.is_file().then(|| manifest.display().to_string()),
                source: installed.then(|| read_extension_source(&install_dir)).flatten(),
                asset_name,
            })
        }
        "web-capture" => {
            let manifest = install_dir.join("manifest.json");
            let installed = manifest.is_file();
            Ok(ExtensionStatus {
                id: "web-capture".into(),
                name: "Chrome / Vivaldi 网页采集扩展".into(),
                description: "纯本地 Manifest V3 矢量长图/PDF 采集插件，支持双 PPI 与可视化标注，解压后即可在浏览器开发者模式加载。".into(),
                installed,
                version: if installed {
                    read_extension_manifest_version(&install_dir)
                } else {
                    None
                },
                install_dir: installed.then(|| install_dir.display().to_string()),
                binary_path: None,
                skill_path: None,
                manifest_path: manifest.is_file().then(|| manifest.display().to_string()),
                source: installed.then(|| read_extension_source(&install_dir)).flatten(),
                asset_name,
            })
        }
        _ => unreachable!(),
    }
}

pub fn list_extensions_status() -> Vec<ExtensionStatus> {
    ["cli", "web-capture"]
        .into_iter()
        .filter_map(|id| inspect_extension_status(id).ok())
        .collect()
}

pub(crate) fn build_extension_download_urls(
    asset_name: &str,
    version: &str,
    mirror_base: Option<&str>,
    preferred_source: &str,
) -> Vec<String> {
    let base = mirror_base
        .map(|s| s.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty());
    let mirror_urls: Vec<String> = base
        .map(|b| vec![format!("{b}/{asset_name}"), format!("{b}/supports/{asset_name}")])
        .unwrap_or_default();
    let github_primary = format!("{GITHUB_RELEASE_DOWNLOAD_BASE}/v{version}/{asset_name}");
    let github_urls = build_github_download_urls(&github_primary, true);

    let mut urls = Vec::new();
    let mut push = |u: String| {
        if !u.is_empty() && !urls.contains(&u) {
            urls.push(u);
        }
    };

    if preferred_source.eq_ignore_ascii_case("github") {
        for u in github_urls {
            push(u);
        }
        for u in mirror_urls {
            push(u);
        }
    } else {
        for u in mirror_urls {
            push(u);
        }
        for u in github_urls {
            push(u);
        }
    }
    urls
}

fn is_valid_extension_version(ver: &str) -> bool {
    !ver.is_empty()
        && ver.len() <= 64
        && !ver.contains("..")
        && ver
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
}

fn discover_version_from_mirror(mirror_base: &str) -> Option<String> {
    let manifest_url = format!("{}/latest.json", mirror_base.trim_end_matches('/'));
    let bytes = download_package(&manifest_url, 512 * 1024).ok()?;
    let val: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let ver = val.get("version").and_then(|s| s.as_str())?.trim().trim_start_matches('v');
    if is_valid_extension_version(ver) {
        Some(ver.to_string())
    } else {
        None
    }
}

fn fetch_extension_sha256(
    asset_name: &str,
    version: &str,
    mirror_base: Option<&str>,
    preferred_source: &str,
) -> Option<String> {
    let base = mirror_base
        .map(|s| s.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty());
    let mirror_sums: Vec<String> = base
        .map(|b| vec![format!("{b}/SHA256SUMS.txt"), format!("{b}/supports/SHA256SUMS.txt")])
        .unwrap_or_default();
    let gh_sums = format!("{GITHUB_RELEASE_DOWNLOAD_BASE}/v{version}/SHA256SUMS.txt");
    // Only fetch integrity checksums from trusted direct GitHub or embedded private mirror,
    // never from untrusted community GitHub proxies.
    let mut sum_urls = Vec::new();
    if preferred_source.eq_ignore_ascii_case("github") {
        sum_urls.push(gh_sums);
        sum_urls.extend(mirror_sums);
    } else {
        sum_urls.extend(mirror_sums);
        sum_urls.push(gh_sums);
    }

    for url in sum_urls {
        if let Ok(bytes) = download_package(&url, 256 * 1024) {
            if let Ok(text) = String::from_utf8(bytes) {
                if let Some(hash) = parse_sha256_from_text(&text, asset_name) {
                    return Some(hash);
                }
            }
        }
    }
    None
}

pub fn install_extension(id: &str, preferred_source: Option<&str>) -> Result<ExtensionStatus> {
    let id = validate_extension_id(id)?;
    let source = match preferred_source.unwrap_or("mirror").trim() {
        "github" => "github",
        _ => "mirror",
    };
    let mirror_base = configured_mirror_base_url();

    let version = if source == "mirror" {
        mirror_base
            .as_deref()
            .and_then(discover_version_from_mirror)
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
    } else {
        env!("CARGO_PKG_VERSION").to_string()
    };

    let asset_name = extension_asset_name(id, &version)?;
    let urls = build_extension_download_urls(&asset_name, &version, mirror_base.as_deref(), source);
    let expected_sha = fetch_extension_sha256(&asset_name, &version, mirror_base.as_deref(), source);
    let sha = expected_sha
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "无法从官方源获取 {asset_name} 的 SHA-256 校验摘要，已中止自动安装（请稍后重试或改用本地导入）"
            )
        })?;

    let mut last_err = None;
    let mut downloaded = None;
    let mut used_url = String::new();
    for url in &urls {
        if validate_download_url(url).is_err() {
            continue;
        }
        match download_package_to_temp_file(url, MAX_EXTENSION_ARCHIVE_BYTES) {
            Ok(archive) => {
                downloaded = Some(archive);
                used_url = url.clone();
                break;
            }
            Err(err) => {
                log::warn!("扩展下载失败 ({url}): {err}");
                last_err = Some(err);
            }
        }
    }

    let archive = downloaded.ok_or_else(|| {
        last_err.unwrap_or_else(|| anyhow::anyhow!("无法下载扩展包 {asset_name}，请检查网络或改用本地导入"))
    })?;

    verify_sha256_file_required(archive.path(), sha)?;

    let resolved_source = if used_url.contains("github.com") {
        "github"
    } else {
        "mirror"
    };
    install_extension_archive(id, &version, resolved_source, &asset_name, archive.path())
}

pub fn install_extension_from_package(id: &str, package_path: &str) -> Result<ExtensionStatus> {
    let id = validate_extension_id(id)?;
    let path = Path::new(package_path);
    let meta = fs::metadata(path)
        .with_context(|| format!("读取本地扩展包失败: {}", path.display()))?;
    if !meta.is_file() {
        bail!("扩展包路径不是有效文件: {}", path.display());
    }
    if meta.len() > MAX_EXTENSION_ARCHIVE_BYTES {
        bail!("本地扩展包体积超出安全上限");
    }
    let asset_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("local-package")
        .to_string();
    install_extension_archive(id, env!("CARGO_PKG_VERSION"), "local", &asset_name, path)
}

fn flatten_single_subdir(staging: &Path) -> Result<PathBuf> {
    let mut visible_dirs = Vec::new();
    let mut visible_files = Vec::new();
    for entry in fs::read_dir(staging).context("读取解压扩展目录失败")? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == "__MACOSX" || name_str.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            visible_dirs.push(path);
        } else if path.is_file() {
            visible_files.push(path);
        }
    }
    if visible_files.is_empty() && visible_dirs.len() == 1 {
        Ok(visible_dirs.remove(0))
    } else {
        Ok(staging.to_path_buf())
    }
}

pub(crate) fn install_extension_archive(
    id: &str,
    version: &str,
    source: &str,
    asset_name: &str,
    archive_path: &Path,
) -> Result<ExtensionStatus> {
    install_extension_archive_into(
        &extensions_root(),
        id,
        version,
        source,
        asset_name,
        archive_path,
    )
}

pub(crate) fn install_extension_archive_into(
    root: &Path,
    id: &str,
    version: &str,
    source: &str,
    asset_name: &str,
    archive_path: &Path,
) -> Result<ExtensionStatus> {
    let id = validate_extension_id(id)?;
    fs::create_dir_all(root).context("创建扩展根目录失败")?;
    let extract_stage = root.join(format!("._extract_{}_{}", id, unique_suffix()));
    if extract_stage.exists() {
        fs::remove_dir_all(&extract_stage).ok();
    }
    fs::create_dir_all(&extract_stage).context("创建扩展解压暂存目录失败")?;
    let _extract_guard = crate::util::fs::TempDirGuard::new(extract_stage.clone())
        .context("初始化扩展暂存目录守卫失败")?;

    let install_result = (|| -> Result<PathBuf> {
        extract_archive(archive_path, &extract_stage, MAX_EXTENSION_EXTRACT_BYTES)?;
        let payload_dir = flatten_single_subdir(&extract_stage)?;

        match id {
            "cli" => {
                let bin = payload_dir.join(cli_binary_filename());
                if !bin.is_file() {
                    bail!("CLI 扩展包缺少可执行文件 {}", cli_binary_filename());
                }
                make_executable(&bin)?;
                let sh = payload_dir.join("install.sh");
                if sh.is_file() {
                    let _ = make_executable(&sh);
                }
                if !payload_dir.join("manifest.json").is_file() {
                    bail!("CLI 扩展包缺少 manifest.json");
                }
                if !payload_dir.join("SKILL.md").is_file() {
                    bail!("CLI 扩展包缺少 SKILL.md");
                }
            }
            "web-capture" => {
                if !payload_dir.join("manifest.json").is_file() {
                    bail!("网页扩展包缺少 manifest.json");
                }
            }
            _ => unreachable!(),
        }

        let detected_version = read_extension_manifest_version(&payload_dir)
            .unwrap_or_else(|| version.to_string());
        let record = InstalledExtensionRecord {
            id: id.to_string(),
            version: detected_version,
            source: source.to_string(),
            asset_name: asset_name.to_string(),
        };
        let record_json = serde_json::to_vec_pretty(&record)?;
        fs::write(payload_dir.join(".docsy-extension.json"), record_json)
            .context("写入扩展安装记录失败")?;

        let target_dir = root.join(id);
        let backup = root.join(format!("._backup_{}_{}", id, unique_suffix()));
        if target_dir.exists() {
            fs::rename(&target_dir, &backup).context("备份旧扩展目录失败")?;
        }

        let move_res = fs::rename(&payload_dir, &target_dir);
        if let Err(err) = move_res {
            if backup.exists() {
                fs::rename(&backup, &target_dir).ok();
            }
            return Err(err).context("写入扩展安装目录失败");
        }
        if backup.exists() {
            fs::remove_dir_all(backup).ok();
        }
        Ok(target_dir)
    })();

    let _ = fs::remove_dir_all(&extract_stage);
    let _target_dir = install_result?;
    inspect_extension_status_in(root, id)
}

pub fn remove_extension(id: &str) -> Result<()> {
    let id = validate_extension_id(id)?;
    let root = extensions_root();
    if !root.exists() {
        bail!("扩展目录尚未创建");
    }
    let canonical_root = root.canonicalize().context("解析扩展根目录失败")?;
    let target = canonical_root.join(id);
    if !target.exists() {
        bail!("未找到已安装的扩展: {id}");
    }
    let canonical_target = target.canonicalize().context("解析扩展目录失败")?;
    if canonical_target.parent() != Some(&canonical_root) || canonical_target == canonical_root {
        bail!("拒绝删除非托管扩展目录: {}", canonical_target.display());
    }
    fs::remove_dir_all(&canonical_target).context("清除扩展目录失败")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn extension_urls_prioritize_mirror_or_github_cleanly() {
        let urls_mirror = build_extension_download_urls(
            "docsy-web-capture_1.3.0.zip",
            "1.3.0",
            Some("https://releases.example.com/docsy/"),
            "mirror",
        );
        assert_eq!(
            urls_mirror[0],
            "https://releases.example.com/docsy/docsy-web-capture_1.3.0.zip"
        );
        assert_eq!(
            urls_mirror[1],
            "https://releases.example.com/docsy/supports/docsy-web-capture_1.3.0.zip"
        );
        assert!(urls_mirror.iter().any(|u| {
            u.contains("github.com/muxiaoxiii/docsy/releases/download/v1.3.0/docsy-web-capture_1.3.0.zip")
        }));

        let urls_gh = build_extension_download_urls(
            "docsy-web-capture_1.3.0.zip",
            "1.3.0",
            Some("https://releases.example.com/docsy"),
            "github",
        );
        assert!(urls_gh[0].contains("github.com") || urls_gh[0].contains("gh"));
        assert_eq!(
            urls_gh.last().map(String::as_str),
            Some("https://releases.example.com/docsy/supports/docsy-web-capture_1.3.0.zip")
        );

        let urls_no_mirror =
            build_extension_download_urls("docsy-web-capture_1.3.0.zip", "1.3.0", None, "mirror");
        assert!(urls_no_mirror.iter().all(|u| !u.starts_with('/')));
        assert!(urls_no_mirror.iter().any(|u| u.contains("github.com")));
    }

    #[test]
    fn install_extension_archive_flattens_top_dir_and_verifies_contents() {
        let tmp = std::env::temp_dir().join(format!("docsy_ext_test_{}", unique_suffix()));
        fs::create_dir_all(&tmp).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(tmp.clone()).unwrap();

        let ext_root = tmp.join("extensions");

        // Build sample web-capture zip with wrapped directory
        let web_zip = tmp.join("web-capture.zip");
        {
            let file = fs::File::create(&web_zip).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("docsy-web-capture_1.3.0/manifest.json", opts)
                .unwrap();
            zw.write_all(br#"{"manifest_version":3,"version":"1.0.0"}"#)
                .unwrap();
            zw.finish().unwrap();
        }

        let web_status = install_extension_archive_into(
            &ext_root,
            "web-capture",
            "1.3.0",
            "mirror",
            "docsy-web-capture_1.3.0.zip",
            &web_zip,
        )
        .unwrap();
        assert!(web_status.installed);
        assert_eq!(web_status.version.as_deref(), Some("1.0.0"));
        assert!(ext_root.join("web-capture/manifest.json").is_file());
        assert!(ext_root.join("web-capture/.docsy-extension.json").is_file());

        // Reject missing CLI binary
        let bad_cli_zip = tmp.join("bad-cli.zip");
        {
            let file = fs::File::create(&bad_cli_zip).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("docsy-cli_1.3.0/manifest.json", opts)
                .unwrap();
            zw.write_all(br#"{"version":"1.3.0"}"#).unwrap();
            zw.finish().unwrap();
        }
        assert!(install_extension_archive_into(
            &ext_root,
            "cli",
            "1.3.0",
            "local",
            "bad.zip",
            &bad_cli_zip,
        )
        .is_err());

        // Accept valid CLI package
        let good_cli_zip = tmp.join("good-cli.zip");
        {
            let file = fs::File::create(&good_cli_zip).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file(
                format!("docsy-cli_1.3.0/{}", cli_binary_filename()),
                opts,
            )
            .unwrap();
            zw.write_all(b"#!/bin/sh\necho ok\n").unwrap();
            zw.start_file("docsy-cli_1.3.0/manifest.json", opts)
                .unwrap();
            zw.write_all(br#"{"version":"1.3.0"}"#).unwrap();
            zw.start_file("docsy-cli_1.3.0/SKILL.md", opts).unwrap();
            zw.write_all(b"# Docsy CLI Skill\n").unwrap();
            zw.finish().unwrap();
        }
        let cli_status = install_extension_archive_into(
            &ext_root,
            "cli",
            "1.3.0",
            "local",
            "good.zip",
            &good_cli_zip,
        )
        .unwrap();
        assert!(cli_status.installed);
        assert!(cli_status.skill_path.is_some());
        assert!(ext_root.join("cli").join(cli_binary_filename()).is_file());
    }
}
