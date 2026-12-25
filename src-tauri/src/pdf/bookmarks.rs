//! PDF 书签（Outlines）增删查。
//! 读侧用 qpdf JSON（不拉流）；写侧用 qpdf `--update-from-json`（JSON v2 字符串须 `u:` / `b:` 前缀）。

use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

use crate::external::ExternalTool;

use super::header_footer::BookmarkConfig;
use crate::util::fs::{replace_file, same_path, sibling_temp_path, unique_output_path, TempPathGuard};

const MAX_NATIVE_BOOKMARK_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
struct BookmarksIndex {
    catalog_ref: String,
    catalog: Map<String, Value>,
    objects: Map<String, Value>,
    page_refs: Vec<String>,
    max_obj: u32,
}

fn load_bookmarks_index(path: &Path) -> Result<BookmarksIndex> {
    let qpdf_bin = crate::external::QpdfTool.binary_path()?;
    // Use qpdf JSON v2 so strings in Catalog (e.g. /Lang) already carry valid `u:`/`b:` prefixes
    // when round-tripped into `--update-from-json` (jsonversion: 2).
    let output = crate::external::hidden_command(qpdf_bin)
        .arg("--json=2")
        .arg("--json-key=pages")
        .arg("--json-key=qpdf")
        .arg("--json-stream-data=none")
        .arg(path)
        .output()
        .with_context(|| format!("读取 PDF 书签信息失败: {}", path.display()))?;
    if !super::qpdf::status_is_success(&output.status) {
        anyhow::bail!(
            "读取 PDF 书签信息失败：{}",
            crate::external::command_failure_detail(&output)
        );
    }
    let json: Value = serde_json::from_slice(&output.stdout).context("解析 PDF 书签 JSON 失败")?;
    let objects = json
        .pointer("/qpdf/1")
        .or_else(|| json.get("objects"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let pages = json
        .get("pages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut catalog_ref = String::new();
    let mut catalog = Map::new();
    let mut max_obj = json
        .pointer("/qpdf/0/maxobjectid")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u32;
    for (key, object) in &objects {
        if let Some(num) = object_number_from_key(key) {
            max_obj = max_obj.max(num);
        }
        let Some(dict) = object_dict_of(object) else {
            continue;
        };
        if dict
            .get("/Type")
            .and_then(Value::as_str)
            .is_some_and(|t| t.trim_start_matches('/').eq_ignore_ascii_case("catalog"))
        {
            catalog_ref = object_gen_from_key(key).unwrap_or_default();
            catalog = dict.clone();
        }
    }
    if catalog_ref.is_empty() {
        anyhow::bail!("找不到 PDF Catalog");
    }

    let page_refs = pages
        .iter()
        .filter_map(|page| page.get("object").and_then(Value::as_str))
        .map(|raw| raw.trim_end_matches(" R").trim().to_string())
        .collect();

    Ok(BookmarksIndex {
        catalog_ref,
        catalog,
        objects,
        page_refs,
        max_obj,
    })
}

fn object_number_from_key(key: &str) -> Option<u32> {
    key.strip_prefix("obj:")
        .unwrap_or(key)
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// `"obj:12 0 R"` / `"12 0"` → `"12 0"`
fn object_gen_from_key(key: &str) -> Option<String> {
    let raw = key.strip_prefix("obj:").unwrap_or(key);
    let mut parts = raw.split_whitespace();
    let num = parts.next()?;
    let gen = parts.next().unwrap_or("0");
    Some(format!("{num} {gen}"))
}

fn object_dict_of(object: &Value) -> Option<&Map<String, Value>> {
    let map = object.as_object()?;
    if map.contains_key("/Type") || map.contains_key("/Outlines") || map.contains_key("/Pages") {
        return Some(map);
    }
    map.get("value").and_then(Value::as_object)
}

/// qpdf JSON v2 对象键：`obj:O G R`
fn obj_key(num: u32) -> String {
    format!("obj:{num} 0 R")
}

fn catalog_key(catalog_ref: &str) -> String {
    let trimmed = catalog_ref.trim_end_matches(" R").trim();
    format!("obj:{trimmed} R")
}

/// qpdf JSON v2：可无损表示为 Unicode 的 PDF 字符串必须加 `u:` 前缀。
fn qpdf_string(text: &str) -> String {
    format!("u:{text}")
}

fn apply_bookmarks_native(
    output: &Path,
    active: &[&BookmarkConfig],
    remove_existing: bool,
) -> Result<()> {
    crate::pdf::qpdf::validate_recovery_backup(output)?;
    if std::fs::metadata(output)
        .map(|m| m.len() > MAX_NATIVE_BOOKMARK_BYTES)
        .unwrap_or(true)
    {
        anyhow::bail!("PDF 超过原生书签写入上限，交由外置工具处理");
    }
    let bytes = std::fs::read(output)
        .with_context(|| format!("读取 PDF 文件失败: {}", output.display()))?;
    let mut doc = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes))
        .with_context(|| format!("解析 PDF 文件失败: {}", output.display()))?;
    if doc.security().is_some() {
        anyhow::bail!("加密 PDF 书签更新需保留原加密设置，交由外置工具处理");
    }

    let root = doc.root().context("找不到 PDF Catalog")?;
    let page_count = pdfcraft_organize::page_count(&doc).context("读取 PDF 页数失败")?;

    if !active.is_empty() && page_count == 0 {
        anyhow::bail!("PDF 无页面，无法写入书签");
    }

    for config in active {
        if (config.page_index as usize) >= page_count {
            anyhow::bail!("书签页码超出文档范围（{}）", config.page_index);
        }
    }

    // Clear /Outlines only when explicitly requested OR when existing /Outlines is stray (non-dict).
    let has_valid_outlines = doc
        .get(root)
        .as_dict()
        .and_then(|c| c.get(b"Outlines"))
        .is_some_and(|v| doc.resolve(v).as_dict().is_some());
    if remove_existing || !has_valid_outlines {
        doc.update_dict(root, |c| {
            c.remove(b"Outlines");
        })
        .context("清理原有 PDF Outlines 失败")?;
    }

    let base_index = if remove_existing || !has_valid_outlines {
        0
    } else {
        pdfcraft_organize::bookmarks(&doc).len()
    };

    for (idx, config) in active.iter().enumerate() {
        pdfcraft_organize::add_bookmark(
            &mut doc,
            &[],
            base_index + idx,
            &config.label,
            config.page_index as usize,
        )
        .with_context(|| format!("添加 PDF 书签失败: {}", config.label))?;
    }

    let out_bytes = pdfcraft_cos::write_full(&doc, &pdfcraft_cos::SaveOptions::default())
        .context("序列化书签 PDF 失败")?;
    let temp_out = sibling_temp_path(output, "docsy-bookmarks-native");
    let out_guard = TempPathGuard::new(temp_out.clone());
    std::fs::write(&temp_out, &out_bytes).context("写入书签临时文件失败")?;
    replace_file(&temp_out, output).context("替换书签 PDF 失败")?;
    let _ = out_guard;
    Ok(())
}

pub fn apply_bookmarks(
    output: &Path,
    bookmarks: &[BookmarkConfig],
    remove_existing: bool,
) -> Result<()> {
    let active: Vec<&BookmarkConfig> = bookmarks
        .iter()
        .filter(|b| b.enabled && !b.label.trim().is_empty())
        .collect();

    if active.is_empty() && !remove_existing {
        return Ok(());
    }

    match apply_bookmarks_native(output, &active, remove_existing) {
        Ok(()) => return Ok(()),
        Err(err) => {
            let msg = err.to_string();
            if msg.contains("书签页码超出文档范围")
                || msg.contains("PDF 无页面")
                || msg.contains("旧版防复制恢复备份")
            {
                return Err(err);
            }
        }
    }

    let index = load_bookmarks_index(output)?;
    let mut next_obj = index.max_obj.saturating_add(1);
    let mut updates: Map<String, Value> = Map::new();

    if active.is_empty() {
        let mut catalog = index.catalog.clone();
        catalog.insert("/Outlines".to_string(), Value::Null);
        updates.insert(catalog_key(&index.catalog_ref), json!({ "value": catalog }));
        return apply_qpdf_json_update(output, output, &updates);
    }

    if index.page_refs.is_empty() {
        anyhow::bail!("PDF 无页面，无法写入书签");
    }

    let mut item_nums = Vec::with_capacity(active.len());
    for config in &active {
        let page_index = config.page_index as usize;
        let page_ref = index
            .page_refs
            .get(page_index)
            .with_context(|| format!("书签页码超出文档范围（{}）", config.page_index))?;
        let item_num = next_obj;
        next_obj += 1;
        item_nums.push((item_num, config.label.clone(), page_ref.clone()));
    }

    // When remove_existing == false and a valid /Outlines tree already exists, append new items after /Last.
    let existing_outlines = if !remove_existing {
        index
            .catalog
            .get("/Outlines")
            .and_then(Value::as_str)
            .and_then(|out_ref| {
                let key = catalog_key(out_ref);
                let dict = index.objects.get(&key).and_then(object_dict_of)?.clone();
                let last_ref = dict.get("/Last").and_then(Value::as_str)?.to_string();
                let last_key = catalog_key(&last_ref);
                let last_dict = index.objects.get(&last_key).and_then(object_dict_of)?.clone();
                Some((out_ref.to_string(), key, dict, last_ref, last_key, last_dict))
            })
    } else {
        None
    };

    let count = item_nums.len();
    if let Some((outlines_ref, outlines_key, mut outlines_dict, last_ref, last_key, mut last_dict)) =
        existing_outlines
    {
        for (i, (item_num, label, page_ref)) in item_nums.iter().enumerate() {
            let mut item = Map::new();
            item.insert("/Title".to_string(), Value::String(qpdf_string(label)));
            item.insert(
                "/Dest".to_string(),
                json!([
                    format!("{page_ref} R"),
                    "/XYZ",
                    Value::Null,
                    Value::Null,
                    Value::Null
                ]),
            );
            item.insert("/Parent".to_string(), Value::String(outlines_ref.clone()));
            if i == 0 {
                item.insert("/Prev".to_string(), Value::String(last_ref.clone()));
            } else {
                item.insert(
                    "/Prev".to_string(),
                    Value::String(format!("{} 0 R", item_nums[i - 1].0)),
                );
            }
            if i + 1 < count {
                item.insert(
                    "/Next".to_string(),
                    Value::String(format!("{} 0 R", item_nums[i + 1].0)),
                );
            }
            updates.insert(obj_key(*item_num), json!({ "value": item }));
        }
        last_dict.insert(
            "/Next".to_string(),
            Value::String(format!("{} 0 R", item_nums[0].0)),
        );
        updates.insert(last_key, json!({ "value": last_dict }));
        let prev_count = outlines_dict
            .get("/Count")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .abs();
        outlines_dict.insert("/Count".to_string(), json!(prev_count + count as i64));
        outlines_dict.insert(
            "/Last".to_string(),
            Value::String(format!("{} 0 R", item_nums[count - 1].0)),
        );
        updates.insert(outlines_key, json!({ "value": outlines_dict }));
        return apply_qpdf_json_update(output, output, &updates);
    }

    let outlines_num = next_obj;
    let outlines_ref = format!("{outlines_num} 0 R");
    for (i, (item_num, label, page_ref)) in item_nums.iter().enumerate() {
        let mut item = Map::new();
        item.insert("/Title".to_string(), Value::String(qpdf_string(label)));
        item.insert(
            "/Dest".to_string(),
            json!([
                format!("{page_ref} R"),
                "/XYZ",
                Value::Null,
                Value::Null,
                Value::Null
            ]),
        );
        item.insert("/Parent".to_string(), Value::String(outlines_ref.clone()));
        if i > 0 {
            item.insert(
                "/Prev".to_string(),
                Value::String(format!("{} 0 R", item_nums[i - 1].0)),
            );
        }
        if i + 1 < count {
            item.insert(
                "/Next".to_string(),
                Value::String(format!("{} 0 R", item_nums[i + 1].0)),
            );
        }
        updates.insert(obj_key(*item_num), json!({ "value": item }));
    }

    let mut outlines = Map::new();
    outlines.insert("/Type".to_string(), Value::String("/Outlines".into()));
    outlines.insert("/Count".to_string(), json!(count as i64));
    outlines.insert(
        "/First".to_string(),
        Value::String(format!("{} 0 R", item_nums[0].0)),
    );
    outlines.insert(
        "/Last".to_string(),
        Value::String(format!("{} 0 R", item_nums[count - 1].0)),
    );
    updates.insert(obj_key(outlines_num), json!({ "value": outlines }));

    let mut catalog = index.catalog.clone();
    catalog.insert("/Outlines".to_string(), Value::String(outlines_ref));
    updates.insert(catalog_key(&index.catalog_ref), json!({ "value": catalog }));

    apply_qpdf_json_update(output, output, &updates)
}

fn remove_pdf_bookmarks_native_to(input: &Path, output: &Path) -> Result<()> {
    crate::pdf::qpdf::validate_recovery_backup(input)?;
    if std::fs::metadata(input)
        .map(|m| m.len() > MAX_NATIVE_BOOKMARK_BYTES)
        .unwrap_or(true)
    {
        anyhow::bail!("PDF 超过原生书签移除上限，交由外置工具处理");
    }
    let bytes = std::fs::read(input)
        .with_context(|| format!("读取 PDF 文件失败: {}", input.display()))?;
    let mut doc = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes))
        .with_context(|| format!("解析 PDF 文件失败: {}", input.display()))?;
    if doc.security().is_some() {
        anyhow::bail!("加密 PDF 书签移除需保留原加密设置，交由外置工具处理");
    }
    let root = doc.root().context("找不到 PDF Catalog")?;
    let has_outlines = doc
        .get(root)
        .as_dict()
        .is_some_and(|c| c.contains(b"Outlines"));
    if has_outlines {
        doc.update_dict(root, |c| {
            c.remove(b"Outlines");
        })
        .context("移除 PDF Outlines 失败")?;
    }

    let out_bytes = pdfcraft_cos::write_full(&doc, &pdfcraft_cos::SaveOptions::default())
        .context("序列化无书签 PDF 失败")?;
    let temp_out = sibling_temp_path(output, "docsy-bookmarks-remove");
    let out_guard = TempPathGuard::new(temp_out.clone());
    crate::util::fs::write_private_file(&temp_out, &out_bytes).context("写入临时文件失败")?;
    replace_file(&temp_out, output).context("保存无书签 PDF 失败")?;
    let _ = out_guard;
    Ok(())
}

/// 生成无书签副本写入 `output`：绝不修改原始文件 `input`，并完整保留所有可视元素（含电子签章外观 `/AP`）。
pub fn remove_pdf_bookmarks_to_output(input: &Path, output: &Path) -> Result<()> {
    if same_path(input, output) {
        anyhow::bail!("输出路径不能和原始 PDF 相同，已保留原文件");
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).context("创建输出目录失败")?;
    }
    crate::pdf::qpdf::validate_recovery_backup(input)?;
    if remove_pdf_bookmarks_native_to(input, output).is_ok() {
        return Ok(());
    }
    let index = load_bookmarks_index(input)?;
    if !index.catalog.contains_key("/Outlines") {
        let temp_out = sibling_temp_path(output, "docsy-bookmarks-copy");
        let out_guard = TempPathGuard::new(temp_out.clone());
        std::fs::copy(input, &temp_out).context("复制 PDF 副本失败")?;
        replace_file(&temp_out, output).context("保存 PDF 副本失败")?;
        let _ = out_guard;
        return Ok(());
    }
    let mut catalog = index.catalog.clone();
    catalog.insert("/Outlines".to_string(), Value::Null);
    let mut updates = Map::new();
    updates.insert(catalog_key(&index.catalog_ref), json!({ "value": catalog }));
    apply_qpdf_json_update(input, output, &updates)
}

/// 在原文件同目录生成非覆盖的 `*_无书签.pdf` 副本（原文件保持不变，含电子签章 PDF 亦可径行处理并保留全部可视外观）。
pub fn remove_pdf_bookmarks(input: &Path) -> Result<PathBuf> {
    if !input.is_file() {
        anyhow::bail!("PDF 不存在: {}", input.display());
    }
    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("document");
    let output = unique_output_path(parent, &format!("{stem}_无书签"), "pdf");
    remove_pdf_bookmarks_to_output(input, &output)?;
    Ok(output)
}

fn has_pdf_bookmarks_native(path: &Path) -> Result<bool> {
    if std::fs::metadata(path)
        .map(|m| m.len() > MAX_NATIVE_BOOKMARK_BYTES)
        .unwrap_or(true)
    {
        anyhow::bail!("PDF 超过原生书签检查上限，交由 qpdf 流式检查");
    }
    let bytes = std::fs::read(path)
        .with_context(|| format!("读取 PDF 文件失败: {}", path.display()))?;
    let doc = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes))
        .with_context(|| format!("解析 PDF 文件失败: {}", path.display()))?;
    let root = doc.root().context("找不到 PDF Catalog")?;
    let catalog_obj = doc.get(root);
    let catalog = catalog_obj.as_dict().context("Catalog 不是字典")?;
    Ok(catalog
        .get(b"Outlines")
        .is_some_and(|v| !matches!(doc.resolve(v).as_ref(), pdfcraft_cos::Object::Null)))
}

pub fn has_pdf_bookmarks(path: &Path) -> Result<bool> {
    if let Ok(has) = has_pdf_bookmarks_native(path) {
        return Ok(has);
    }
    let index = load_bookmarks_index(path)?;
    Ok(index.catalog.contains_key("/Outlines")
        && !index.catalog.get("/Outlines").is_some_and(Value::is_null))
}

fn apply_qpdf_json_update(input: &Path, output: &Path, updates: &Map<String, Value>) -> Result<()> {
    let qpdf_bin = crate::external::QpdfTool.binary_path()?;
    // qpdf JSON v2 要求首元素含 jsonversion
    let update_doc = json!({
        "qpdf": [
            {
                "jsonversion": 2,
                "pdfversion": "1.7",
                "pushedinheritedpageresources": false,
                "calledgetallpages": false,
            },
            updates
        ]
    });

    let update_path = sibling_temp_path(output, "docsy-bookmarks-update");
    let update_guard = TempPathGuard::new(update_path.clone());
    std::fs::write(&update_path, serde_json::to_vec_pretty(&update_doc)?)
        .context("写入书签 JSON 更新失败")?;

    let temp_out = sibling_temp_path(output, "docsy-bookmarks");
    let out_guard = TempPathGuard::new(temp_out.clone());

    let result = crate::external::hidden_command(qpdf_bin)
        .arg(format!(
            "--update-from-json={}",
            update_path.to_string_lossy()
        ))
        .arg(input)
        .arg(&temp_out)
        .output()
        .context("执行 qpdf 书签更新失败")?;
    if !super::qpdf::status_is_success(&result.status) {
        anyhow::bail!(
            "qpdf 书签更新失败：{}",
            crate::external::command_failure_detail(&result)
        );
    }
    replace_file(&temp_out, output).context("替换书签 PDF 失败")?;
    drop(update_guard);
    let _ = out_guard;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::fs::temp_named_path;

    fn create_simple_test_pdf(path: &Path) {
        use lopdf::{dictionary, Document, Object, Stream};

        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
        });
        let content = lopdf::content::Content {
            operations: vec![
                lopdf::content::Operation::new("BT", vec![]),
                lopdf::content::Operation::new(
                    "Tf",
                    vec![Object::Name(b"F1".to_vec()), 12.into()],
                ),
                lopdf::content::Operation::new("Td", vec![80.into(), 500.into()]),
                lopdf::content::Operation::new("Tj", vec![Object::string_literal("body")]),
                lopdf::content::Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(path).unwrap();
    }

    #[test]
    fn qpdf_string_uses_unicode_prefix() {
        assert_eq!(qpdf_string("测试"), "u:测试");
        assert_eq!(qpdf_string(""), "u:");
    }

    #[test]
    fn bookmark_roundtrip_via_qpdf() {
        let path = temp_named_path("docsy_bookmark_rt_qpdf", "pdf");
        create_simple_test_pdf(&path);

        apply_bookmarks(
            &path,
            &[BookmarkConfig {
                enabled: true,
                label: "测试书签".to_string(),
                page_index: 0,
            }],
            false,
        )
        .unwrap();
        assert!(has_pdf_bookmarks(&path).unwrap());

        let bytes = std::fs::read(&path).unwrap();
        let doc = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes)).unwrap();
        let items = pdfcraft_organize::bookmarks(&doc);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "测试书签");
        assert_eq!(items[0].page, Some(0));

        let removed_copy = remove_pdf_bookmarks(&path).unwrap();
        assert_ne!(removed_copy, path, "remove_pdf_bookmarks must write a new copy, never overwrite original");
        assert!(has_pdf_bookmarks(&path).unwrap(), "original file must remain untouched");
        assert!(!has_pdf_bookmarks(&removed_copy).unwrap(), "new copy must have bookmarks removed");

        let _ = std::fs::remove_file(&removed_copy);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn apply_bookmarks_preserves_existing_when_remove_existing_is_false() {
        let path = temp_named_path("docsy_bookmark_append", "pdf");
        create_simple_test_pdf(&path);

        apply_bookmarks(
            &path,
            &[BookmarkConfig {
                enabled: true,
                label: "原有书签".to_string(),
                page_index: 0,
            }],
            true,
        )
        .unwrap();

        apply_bookmarks(
            &path,
            &[BookmarkConfig {
                enabled: true,
                label: "新增书签".to_string(),
                page_index: 0,
            }],
            false,
        )
        .unwrap();

        let bytes = std::fs::read(&path).unwrap();
        let doc = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes)).unwrap();
        let titles: Vec<_> = pdfcraft_organize::bookmarks(&doc)
            .into_iter()
            .map(|b| b.title)
            .collect();
        assert_eq!(titles, vec!["原有书签", "新增书签"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn out_of_range_bookmark_fails() {
        let path = temp_named_path("docsy_bookmark_range", "pdf");
        create_simple_test_pdf(&path);
        let before = std::fs::read(&path).unwrap();
        let result = apply_bookmarks(
            &path,
            &[BookmarkConfig {
                enabled: true,
                label: "越界".to_string(),
                page_index: 99,
            }],
            true,
        );
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn bookmark_operations_do_not_strip_encryption() {
        let plain_path = temp_named_path("docsy_bookmark_enc_plain", "pdf");
        let enc_path = temp_named_path("docsy_bookmark_enc_target", "pdf");
        create_simple_test_pdf(&plain_path);

        let Ok(qpdf_bin) = crate::external::QpdfTool.binary_path() else {
            let _ = std::fs::remove_file(&plain_path);
            return;
        };
        let status = crate::external::hidden_command(qpdf_bin)
            .args([
                "--encrypt",
                "",
                "owner-secret",
                "256",
                "--",
                &plain_path.to_string_lossy(),
                &enc_path.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success());

        // Native path must refuse to strip encryption, falling back to qpdf JSON update
        assert!(apply_bookmarks_native(
            &enc_path,
            &[&BookmarkConfig {
                enabled: true,
                label: "加密书签".to_string(),
                page_index: 0,
            }],
            false,
        )
        .is_err());

        apply_bookmarks(
            &enc_path,
            &[BookmarkConfig {
                enabled: true,
                label: "加密书签".to_string(),
                page_index: 0,
            }],
            false,
        )
        .unwrap();

        let after_add =
            pdfcraft_cos::Document::open(std::sync::Arc::new(std::fs::read(&enc_path).unwrap()))
                .unwrap();
        assert!(
            after_add.security().is_some(),
            "adding bookmarks must preserve PDF encryption"
        );

        let removed_enc = remove_pdf_bookmarks(&enc_path).unwrap();
        assert_ne!(removed_enc, enc_path);
        let after_remove =
            pdfcraft_cos::Document::open(std::sync::Arc::new(std::fs::read(&removed_enc).unwrap()))
                .unwrap();
        assert!(
            after_remove.security().is_some(),
            "removing bookmarks must preserve PDF encryption"
        );

        let _ = std::fs::remove_file(&removed_enc);
        let _ = std::fs::remove_file(&plain_path);
        let _ = std::fs::remove_file(&enc_path);
    }

    #[test]
    fn apply_bookmarks_native_handles_non_dict_outlines_root() {
        for stray in [lopdf::Object::Null, lopdf::Object::Array(vec![1.into(), 2.into()])] {
            let path = temp_named_path("docsy_bookmark_stray_outlines", "pdf");
            create_simple_test_pdf(&path);
            let mut doc = lopdf::Document::load(&path).unwrap();
            let stray_id = doc.add_object(stray);
            let root_id = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
            doc.get_dictionary_mut(root_id)
                .unwrap()
                .set("Outlines", lopdf::Object::Reference(stray_id));
            doc.save(&path).unwrap();

            apply_bookmarks_native(
                &path,
                &[&BookmarkConfig {
                    enabled: true,
                    label: "证据一".to_string(),
                    page_index: 0,
                }],
                false,
            )
            .expect("adding bookmark with non-dict /Outlines must succeed");

            let reopened = pdfcraft_cos::Document::open(std::sync::Arc::new(
                std::fs::read(&path).unwrap(),
            ))
            .unwrap();
            let titles: Vec<_> = pdfcraft_organize::bookmarks(&reopened)
                .into_iter()
                .map(|b| b.title)
                .collect();
            assert_eq!(titles, vec!["证据一"]);
            let _ = std::fs::remove_file(&path);
        }
    }
}
