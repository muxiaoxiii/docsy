use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::sort_utils::natural_cmp;

use super::fnv1a_hash;
use super::safe_file_stem;
use crate::ConversionState;

use super::word_convert::convert_word_to_pdf;

const SUPPORTED_EXTS: &[&str] = &[
    "pdf", "doc", "docx", "docm", "jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff", "gif", "svg",
    "heic", "heif",
];

#[derive(Debug, Clone, Copy)]
enum FileType {
    Pdf,
    Word,
    Image,
}

impl FileType {
    fn from_ext(ext: &str) -> Option<Self> {
        match ext.to_lowercase().as_str() {
            "pdf" => Some(Self::Pdf),
            "doc" | "docx" | "docm" => Some(Self::Word),
            ext if crate::util::images::is_supported_image_ext(ext) => Some(Self::Image),
            _ => None,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Word => "word",
            Self::Image => "image",
        }
    }
}

#[cfg(test)]
#[derive(Debug, Deserialize, Default)]
pub struct IdentityConfig {
    prefix: Option<String>,
    start_number: Option<u32>,
}

fn has_supported_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUPPORTED_EXTS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

fn collect_supported_files(
    dir: &Path,
    out: &mut Vec<(String, PathBuf, FileType, u64)>,
) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_symlink() {
            // Evidence folders are often assembled with Finder/Explorer aliases.
            // Never follow them: a link to an ancestor would recurse forever and
            // a link outside the selected folder should not be imported silently.
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with('_') || name.starts_with('.')) {
                continue;
            }
            collect_supported_files(&path, out)?;
            continue;
        }
        if !has_supported_ext(&path) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if let Some(ft) = FileType::from_ext(&ext) {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            out.push((name, path, ft, size));
        }
    }
    Ok(())
}

/// Evidence folder filename comparator:
/// Keeps pure-numeric-prefixed files (`01 ...`, `03 证据 3`, `04 证据 4`) grouped BEFORE
/// alphanumeric-code-prefixed files (`4W122723-请求书正文2.pdf`) so `4W...` does not wedge
/// between `03` and `04`; within each bucket falls back to natural numeric ordering.
fn evidence_name_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    fn leading_numeric_prefix_kind(name: &str) -> u8 {
        let trimmed = name.trim_start();
        let bytes = trimmed.as_bytes();
        let mut idx = 0;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            idx += 1;
        }
        if idx == 0 {
            return 2; // non-numeric start
        }
        // Pure numeric sequence prefix if digits are followed by end or non-ASCII-letter
        // (e.g. "03 证据", "04.", "12-", "01_"). Digits followed immediately by ASCII letter
        // (e.g. "4W122723") are treated as an alphanumeric case code.
        if idx == bytes.len() || !bytes[idx].is_ascii_alphabetic() {
            0
        } else {
            1
        }
    }
    let lk = leading_numeric_prefix_kind(left);
    let rk = leading_numeric_prefix_kind(right);
    if lk != rk && (lk == 0 || rk == 0) && (lk == 1 || rk == 1) {
        return lk.cmp(&rk);
    }
    natural_cmp(left, right)
}

fn collect_direct_supported_files(
    dir: &Path,
    out: &mut Vec<(String, PathBuf, FileType, u64)>,
) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() || file_type.is_dir() {
            continue;
        }
        let path = entry.path();
        if !has_supported_ext(&path) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if let Some(ft) = FileType::from_ext(&ext) {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            out.push((name, path, ft, size));
        }
    }
    Ok(())
}

pub fn scan_folder(root: &str) -> Result<serde_json::Value> {
    let root_path = Path::new(root);
    if !root_path.is_dir() {
        anyhow::bail!("路径不是有效目录: {}", root);
    }

    let mut groups: BTreeMap<String, Vec<(String, PathBuf, FileType, u64)>> = BTreeMap::new();

    for entry in fs::read_dir(root_path)? {
        let entry = entry?;
        if entry.file_type()?.is_symlink() {
            continue;
        }
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let dir_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if dir_name.starts_with('_') || dir_name.starts_with('.') {
            continue;
        }

        let mut files = Vec::new();
        collect_supported_files(&path, &mut files)?;
        if files.is_empty() {
            continue;
        }
        files.sort_by(|a, b| evidence_name_cmp(&a.0, &b.0));
        groups.insert(dir_name, files);
    }

    {
        // Enumerate direct root-level files only (avoid double-recursing subdirectories).
        let mut root_files = Vec::new();
        collect_direct_supported_files(root_path, &mut root_files)?;
        root_files.sort_by(|a, b| evidence_name_cmp(&a.0, &b.0));
        if !root_files.is_empty() {
            let group_name = root_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("证据")
                .to_string();
            let group_name = format!("{group_name}（本层文件）");
            let mut unique_name = group_name.clone();
            let mut suffix = 1;
            while groups.contains_key(&unique_name) {
                unique_name = format!("{group_name}（根目录文件{suffix}）");
                suffix += 1;
            }
            groups.insert(unique_name, root_files);
        }
    }

    let mut groups_json = Vec::new();
    for (group_name, files) in &groups {
        let group_id = format!("{:016x}", fnv1a_hash(group_name));
        let files_json: Vec<serde_json::Value> = files
            .iter()
            .map(|(name, path, ft, size)| {
                let id = format!("{:016x}", fnv1a_hash(&path.display().to_string()));
                serde_json::json!({
                    "id": id,
                    "name": name,
                    "path": path.display().to_string(),
                    "fileType": ft.label(),
                    "size": size,
                })
            })
            .collect();
        groups_json.push(serde_json::json!({
            "id": group_id,
            "name": group_name,
            "files": files_json,
        }));
    }

    groups_json.sort_by(|a, b| natural_cmp(a["name"].as_str().unwrap_or(""), b["name"].as_str().unwrap_or("")));
    Ok(serde_json::json!({
        "groups": groups_json,
        "root": root,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildGroupPdfsArgs {
    pub root: String,
    #[serde(default)]
    pub groups: Vec<GroupConfig>,
    #[serde(default)] pub output_mode: String,
    #[serde(default)] pub output_dir: Option<String>,
    #[serde(default)] pub duplex_files: bool,
    #[serde(default)] pub duplex_groups: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupConfig {
    pub name: String,
    pub id: String,
    #[serde(default)]
    pub files: Vec<FileConfig>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileConfig {
    pub path: String,
    pub file_type: String,
}

pub fn build_group_pdfs(
    args: &BuildGroupPdfsArgs,
    conversion_state: &Arc<ConversionState>,
) -> Result<serde_json::Value> {
    let evidence_dir = match args.output_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => PathBuf::from(custom),
        None => Path::new(&args.root).join("_evidence_output"),
    };
    fs::create_dir_all(&evidence_dir)?;

    let mut results = Vec::new();
    let mut failed_conversions = Vec::new();
    let mut failed_groups = Vec::new();
    if !args.output_mode.is_empty() && !["per_folder", "all"].contains(&args.output_mode.as_str()) { anyhow::bail!("不支持的合并模式"); }
    let all = args.output_mode == "all";
    let staging = crate::util::fs::temp_named_path("docsy-folder-merge", "dir");
    fs::create_dir_all(&staging)?;
    let _staging_guard = crate::util::fs::TempDirGuard::new(staging.clone())?;
    let mut all_inputs = Vec::new();

    for group in &args.groups {
        crate::operations::check_current_cancelled()?;
        let group_name = &group.name;
        let group_id = &group.id;

        let mut pdf_paths: Vec<String> = Vec::new();
        let mut incomplete = false;

        for file in &group.files {
            crate::operations::check_current_cancelled()?;
            let file_path = &file.path;
            let file_type = &file.file_type;

            match file_type.as_str() {
                "pdf" => {
                    pdf_paths.push(file_path.to_string());
                }
                "word" => match convert_word_to_pdf(file_path, &staging, conversion_state) {
                    Ok(converted) => pdf_paths.push(converted),
                    Err(err) => {
                        if crate::operations::check_current_cancelled().is_err() { return Err(err); }
                        incomplete = true;
                        failed_conversions.push(serde_json::json!({
                        "groupId": group_id,
                        "groupName": group_name,
                        "path": file_path,
                        "name": Path::new(file_path)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or(file_path),
                        "reason": err.to_string(),
                        }));
                    },
                },
                "image" => {
                    incomplete = true;
                    failed_conversions.push(serde_json::json!({ "groupId": group_id, "groupName": group_name,
                        "path": file_path, "name": Path::new(file_path).file_name().and_then(|n| n.to_str()).unwrap_or(file_path),
                        "reason": "图片尚未确认排版，请先预览并转换为 PDF。" }));
                }
                _ => { incomplete = true; }
            }
        }

        if incomplete {
            failed_groups.push(serde_json::json!({
                "groupId": group_id, "name": group_name,
                "reason": "分组内存在未转换或不支持的文件，本组未生成 PDF，避免遗漏证据。请补充手动转换的 PDF 后重试。",
            }));
            continue;
        }
        if pdf_paths.is_empty() {
            continue;
        }

        if all && !args.duplex_groups { all_inputs.extend(pdf_paths); continue; }
        let group_output = if all { &staging } else { &evidence_dir }.join(format!(
            "{}-{:016x}.pdf",
            safe_file_stem(group_name),
            fnv1a_hash(group_id)
        ));
        match merge_pdfs_print(&pdf_paths, &group_output, Some(conversion_state), args.duplex_files) {
            Ok((merged_path, page_count)) => {
                if all { all_inputs.push(merged_path.display().to_string()); continue; }
                results.push(serde_json::json!({
                    "groupId": group_id,
                    "name": group_name,
                    "outputPath": merged_path.display().to_string(),
                    "pageCount": page_count,
                    "conversionFailures": failed_conversions
                        .iter()
                        .filter(|item| item["groupId"].as_str() == Some(group_id.as_str()))
                        .cloned()
                        .collect::<Vec<_>>(),
                }));
            }
            Err(err) => {
                if crate::operations::check_current_cancelled().is_err() {
                    return Err(err);
                }
                failed_groups.push(serde_json::json!({
                    "groupId": group_id,
                    "name": group_name,
                    "reason": err.to_string(),
                }));
            }
        }
    }

    if all && failed_groups.is_empty() && !all_inputs.is_empty() {
        let output = evidence_dir.join("全部证据.pdf");
        match merge_pdfs_print(&all_inputs, &output, Some(conversion_state), if args.duplex_groups { true } else { args.duplex_files }) {
            Ok((path, pages)) => results.push(serde_json::json!({ "groupId": "all", "name": "全部证据", "outputPath": path.display().to_string(), "pageCount": pages })),
            Err(err) => { crate::operations::check_current_cancelled()?; failed_groups.push(serde_json::json!({"groupId": "all", "name": "全部证据", "reason": err.to_string()})); }
        }
    }
    Ok(serde_json::json!({
        "evidenceDir": evidence_dir.display().to_string(),
        "results": results,
        "failedConversions": failed_conversions,
        "failedGroups": failed_groups,
    }))
}

fn merge_pdfs_print(
    inputs: &[String],
    output: &Path,
    conversion_state: Option<&Arc<ConversionState>>,
    duplex: bool,
) -> Result<(PathBuf, u32)> {
    if inputs.is_empty() {
        anyhow::bail!("没有可合并的 PDF");
    }

    let policy = super::backend::policy::OutputPolicy {
        merge_policy: super::backend::policy::MergePolicy::Print,
        duplex_separate: duplex,
        ..Default::default()
    };
    let req = super::backend::MergeRequest {
        inputs: inputs.to_vec(),
        output_path: output.to_path_buf(),
        policy,
        preferred_backend: None,
        conversion_state: conversion_state.cloned(),
    };
    let res = super::backend::dispatch_merge(&req).map_err(|err| anyhow::anyhow!("{err}"))?;
    let total_pages = if res.total_pages > 0 {
        res.total_pages
    } else {
        super::qpdf::page_count(&res.output_path.to_string_lossy())?
    };
    Ok((res.output_path, total_pages))
}

#[cfg(test)]
fn apply_identity_rename(
    inputs: &[String],
    output_dir: &str,
    identity: &IdentityConfig,
) -> Result<Vec<String>> {
    let raw_prefix = identity.prefix.as_deref().unwrap_or("evidence");
    let prefix = crate::util::fs::safe_file_stem(raw_prefix);
    let prefix = if prefix.is_empty() { "evidence" } else { &prefix };
    let start = identity.start_number.unwrap_or(1);

    let rename_dir = Path::new(output_dir).join("_renamed");
    fs::create_dir_all(&rename_dir)?;

    let mut result = Vec::new();
    for (i, input) in inputs.iter().enumerate() {
        let num = start.saturating_add(i as u32);
        let new_name = format!("{}{:04}.pdf", prefix, num);
        let new_path = rename_dir.join(&new_name);
        fs::copy(input, &new_path)?;
        result.push(new_path.display().to_string());
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_word_never_publishes_an_incomplete_evidence_group() {
        let root = crate::util::fs::temp_named_path("docsy-incomplete-group", "dir");
        fs::create_dir_all(&root).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(root.clone()).unwrap();
        let pdf = root.join("existing.pdf");
        fs::write(&pdf, b"original-not-to-be-merged-alone").unwrap();
        let args = BuildGroupPdfsArgs { root: root.to_string_lossy().into_owned(), output_mode: String::new(), output_dir: None, duplex_files: false, duplex_groups: false, groups: vec![GroupConfig {
            name: "证据组".into(), id: "group".into(), files: vec![
                FileConfig { path: pdf.to_string_lossy().into_owned(), file_type: "pdf".into() },
                FileConfig { path: root.join("missing.docx").to_string_lossy().into_owned(), file_type: "word".into() },
            ],
        }] };
        let result = build_group_pdfs(&args, &Arc::new(ConversionState::new())).unwrap();
        assert_eq!(result["results"].as_array().unwrap().len(), 0);
        assert_eq!(result["failedConversions"].as_array().unwrap().len(), 1);
        assert_eq!(result["failedGroups"].as_array().unwrap().len(), 1);
        assert_eq!(fs::read(&pdf).unwrap(), b"original-not-to-be-merged-alone");
    }

    #[test]
    fn folder_and_file_duplex_boundaries_are_independent() {
        let dir = crate::util::fs::temp_named_path("docsy-scan-duplex", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let image = dir.join("sample.png");
        image::RgbImage::from_pixel(120, 80, image::Rgb([10, 20, 30])).save(&image).unwrap();
        let one = crate::pdf::image_convert::convert_image_to_pdf(image.to_str().unwrap()).unwrap();
        let group = |id: &str, count: usize| GroupConfig { id: id.into(), name: id.into(), files: (0..count).map(|_| FileConfig { path: one.clone(), file_type: "pdf".into() }).collect() };
        for (mode, files, folders, expected) in [
            ("per_folder", false, false, vec![2, 1]),
            ("per_folder", true, false, vec![4, 2]),
            ("all", false, false, vec![3]),
            ("all", false, true, vec![4]),
            ("all", true, false, vec![6]),
            ("all", true, true, vec![6]),
        ] {
            let args = BuildGroupPdfsArgs { root: dir.to_string_lossy().into_owned(), groups: vec![group("first", 2), group("second", 1)], output_mode: mode.into(), output_dir: None, duplex_files: files, duplex_groups: folders };
            let result = build_group_pdfs(&args, &Arc::new(ConversionState::new())).unwrap();
            assert_eq!(result["failedGroups"].as_array().unwrap().len(), 0, "{result}");
            let results = result["results"].as_array().unwrap();
            assert_eq!(results.iter().map(|r| r["pageCount"].as_u64().unwrap()).collect::<Vec<_>>(), expected, "mode={mode}, files={files}, folders={folders}");
            for result in results {
                let path = Path::new(result["outputPath"].as_str().unwrap());
                let doc = lopdf::Document::load(path).unwrap();
                let marked = doc.get_pages().values().filter(|id| doc.get_dictionary(**id).unwrap().get(b"DocsySeparator").and_then(|v| v.as_name()).ok() == Some(b"V1".as_slice())).count();
                let expected_blanks = if files { 3 } else if folders && mode == "all" { 1 } else { 0 };
                if mode == "all" { assert_eq!(marked, expected_blanks); }
            }
        }
    }

    #[test]
    fn scan_includes_root_files_and_excludes_nested_outputs() {
        let root = super::super::temp_named_path("docsy_scan_audit", "dir");
        fs::create_dir_all(root.join("group/_evidence_output")).unwrap();
        fs::write(root.join("root.pdf"), b"fixture").unwrap();
        fs::write(root.join("root.jpg"), b"fixture").unwrap();
        fs::write(root.join("group/source.docx"), b"fixture").unwrap();
        fs::write(root.join("group/10.pdf"), b"fixture").unwrap();
        fs::write(root.join("group/2.pdf"), b"fixture").unwrap();
        fs::write(root.join("group/_evidence_output/old.pdf"), b"fixture").unwrap();
        let scanned = scan_folder(root.to_str().unwrap()).unwrap();
        let groups = scanned["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 2);
        let group = groups.iter().find(|group| group["name"] == "group").unwrap();
        assert_eq!(group["files"].as_array().unwrap().len(), 3);
        let root_group = groups.iter().find(|g| g["name"].as_str().unwrap().ends_with("（本层文件）")).unwrap();
        assert_eq!(root_group["files"].as_array().unwrap().len(), 2);
        assert!(root_group["files"].as_array().unwrap().iter().any(|f| f["fileType"] == "image"));
        assert_eq!(group["files"][0]["name"], "2.pdf");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn safe_file_stem_blocks_path_segments() {
        assert_eq!(safe_file_stem("../证据1/../../x"), "证据1_______x");
    }

    #[test]
    fn safe_file_stem_keeps_common_chinese_names() {
        assert_eq!(safe_file_stem("证据 1（聊天记录）"), "证据 1_聊天记录");
    }

    #[test]
    fn apply_identity_rename_blocks_path_traversal() {
        let temp_dir = std::env::temp_dir().join(format!("docsy_rename_test_{}", std::process::id()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let sample_pdf = temp_dir.join("sample.pdf");
        std::fs::write(&sample_pdf, b"%PDF-1.4 dummy").unwrap();

        let identity = IdentityConfig {
            prefix: Some("../../escaped".into()),
            start_number: Some(1),
            ..Default::default()
        };

        let result = apply_identity_rename(
            &[sample_pdf.display().to_string()],
            &temp_dir.display().to_string(),
            &identity,
        )
        .unwrap();

        assert_eq!(result.len(), 1);
        let path = Path::new(&result[0]);
        assert!(path.starts_with(temp_dir.join("_renamed")));
        assert_eq!(path.file_name().unwrap(), "escaped0001.pdf");
        std::fs::remove_dir_all(&temp_dir).ok();
    }

    #[test]
    fn custom_output_dir_overrides_default_evidence_folder() {
        let dir = crate::util::fs::temp_named_path("docsy-custom-ev-dir", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let image = dir.join("sample.png");
        image::RgbImage::from_pixel(100, 60, image::Rgb([30, 40, 50])).save(&image).unwrap();
        let pdf = crate::pdf::image_convert::convert_image_to_pdf(image.to_str().unwrap()).unwrap();
        let custom_out = dir.join("custom-out");
        let args = BuildGroupPdfsArgs {
            root: dir.to_string_lossy().into_owned(),
            groups: vec![GroupConfig {
                id: "g1".into(),
                name: "组一".into(),
                files: vec![FileConfig { path: pdf, file_type: "pdf".into() }],
            }],
            output_mode: "per_folder".into(),
            output_dir: Some(custom_out.to_string_lossy().into_owned()),
            duplex_files: false,
            duplex_groups: false,
        };
        let result = build_group_pdfs(&args, &Arc::new(ConversionState::new())).unwrap();
        assert_eq!(result["evidenceDir"].as_str().unwrap(), custom_out.to_string_lossy());
        let out_path = Path::new(result["results"][0]["outputPath"].as_str().unwrap());
        assert!(out_path.starts_with(&custom_out));
        assert!(out_path.is_file());
    }

    #[test]
    fn evidence_name_cmp_keeps_numbered_evidence_before_alphanumeric_case_codes() {
        let mut names = vec![
            "04 证据 4.pdf",
            "4W122723-请求书正文2.pdf",
            "03 证据 3.pdf",
            "10 证据 10.pdf",
            "4W122724-请求书正文2.pdf",
        ];
        names.sort_by(|a, b| evidence_name_cmp(a, b));
        assert_eq!(
            names,
            vec![
                "03 证据 3.pdf",
                "04 证据 4.pdf",
                "10 证据 10.pdf",
                "4W122723-请求书正文2.pdf",
                "4W122724-请求书正文2.pdf",
            ]
        );
    }
}
