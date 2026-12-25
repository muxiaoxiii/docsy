use anyhow::{Context, Result};
use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipArchive;

use super::TemplateManifest;
use super::MANIFEST_PATH;
use super::MAX_BINARY_ENTRY_BYTES;
use super::MAX_DOCSYTPL_BYTES;
use super::MAX_DOCX_BYTES;
use super::MAX_MANIFEST_BYTES;
use super::MAX_PACKAGE_UNCOMPRESSED_BYTES;
use super::MAX_PACKAGE_XML_BYTES;
use super::MAX_XML_ENTRY_BYTES;
use super::MAX_ZIP_ENTRIES;

pub type Package = HashMap<String, Vec<u8>>;

pub fn read_docx_package(path: &Path) -> Result<Package> {
    let bytes = super::read_file_with_limit(path, MAX_DOCX_BYTES, "Word 文件")?;
    let pkg = read_zip_package(&bytes, "Word 文件")?;
    if !pkg.contains_key("word/document.xml") {
        anyhow::bail!("所选文件不是有效的 Word (.docx) 文档（缺少 word/document.xml）");
    }
    Ok(pkg)
}

pub fn write_docx_package(path: &Path, pkg: &Package) -> Result<()> {
    write_zip_entries(path, "docsy-docx", None, pkg)
}

pub fn read_docsytpl_package(path: &Path) -> Result<(TemplateManifest, Package)> {
    let bytes = super::read_file_with_limit(path, MAX_DOCSYTPL_BYTES, "Docsy 模板文件")?;
    let pkg = read_zip_package(&bytes, "Docsy 模板文件")?;

    let manifest_json = pkg
        .get(MANIFEST_PATH)
        .context("模板文件缺少 manifest.json")?;
    let manifest: TemplateManifest =
        serde_json::from_slice(manifest_json).context("manifest.json 格式不正确")?;
    if manifest.format_version == 0 || manifest.format_version > 2 {
        anyhow::bail!(
            "模板版本不兼容：当前 Docsy 支持版本 1-2，但该模板是版本 {}",
            manifest.format_version
        );
    }
    Ok((manifest, pkg))
}

pub fn write_docsytpl_package(
    path: &Path,
    manifest: &TemplateManifest,
    pkg: &Package,
) -> Result<()> {
    let manifest_bytes = serde_json::to_vec_pretty(manifest)?;
    write_zip_entries(path, "docsy-tpl", Some(manifest_bytes.as_slice()), pkg)
}

fn read_zip_package(bytes: &[u8], label: &str) -> Result<Package> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor).with_context(|| format!("读取{}失败", label))?;
    ensure_entry_count(archive.len(), label)?;

    let mut pkg = HashMap::new();
    let mut total_size = 0_u64;
    let mut total_xml_size = 0_u64;
    for idx in 0..archive.len() {
        let mut file = archive.by_index(idx)?;
        let name = file.name()?.into_owned();
        if file.is_dir() {
            continue;
        }
        let size = file.size();
        let lower_name = name.to_ascii_lowercase();
        let is_xml_part = name == MANIFEST_PATH
            || lower_name.ends_with(".xml")
            || lower_name.ends_with(".rels");
        let limit = if name == MANIFEST_PATH {
            MAX_MANIFEST_BYTES
        } else if is_xml_part {
            MAX_XML_ENTRY_BYTES
        } else {
            MAX_BINARY_ENTRY_BYTES
        };

        // Enforce limits against ACTUAL decompressed bytes rather than trusting the ZIP header's file.size().
        let remaining_total = MAX_PACKAGE_UNCOMPRESSED_BYTES.saturating_sub(total_size);
        let remaining_xml = if is_xml_part {
            MAX_PACKAGE_XML_BYTES.saturating_sub(total_xml_size)
        } else {
            u64::MAX
        };
        let effective_limit = limit.min(remaining_total).min(remaining_xml);
        let data = super::read_vec_with_limit(
            &mut file,
            size.min(effective_limit),
            effective_limit,
            &format!("{} 条目: {}", label, name),
        )?;
        let actual_len = data.len() as u64;
        total_size = total_size.saturating_add(actual_len);
        if total_size > MAX_PACKAGE_UNCOMPRESSED_BYTES {
            anyhow::bail!("{}解压后的总大小超过限制", label);
        }
        if is_xml_part {
            total_xml_size = total_xml_size.saturating_add(actual_len);
            if total_xml_size > MAX_PACKAGE_XML_BYTES {
                anyhow::bail!("{}中的 XML 总大小超过限制", label);
            }
        }
        pkg.insert(name, data);
    }
    Ok(pkg)
}

fn write_zip_entries(
    path: &Path,
    temp_prefix: &str,
    manifest_bytes: Option<&[u8]>,
    pkg: &Package,
) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp_path = crate::util::fs::sibling_temp_path(path, temp_prefix);
    let _temp_guard = crate::util::fs::TempPathGuard::new(temp_path.clone());
    let file = std::fs::File::create(&temp_path)?;
    let _ = crate::util::fs::set_private_permissions(&temp_path);
    let mut writer = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    if let Some(bytes) = manifest_bytes {
        writer.start_file(MANIFEST_PATH, options)?;
        writer.write_all(bytes)?;
    }

    let mut keys: Vec<&String> = pkg.keys().collect();
    keys.sort_unstable();
    for name in keys {
        if manifest_bytes.is_some() && name == MANIFEST_PATH {
            continue;
        }
        if let Some(data) = pkg.get(name) {
            writer.start_file(name, options)?;
            writer.write_all(data)?;
        }
    }
    let finished = writer.finish()?;
    let _ = finished.sync_all();
    drop(finished);
    crate::util::fs::replace_file(&temp_path, path)?;
    Ok(())
}

fn ensure_entry_count(count: usize, label: &str) -> Result<()> {
    if count > MAX_ZIP_ENTRIES {
        anyhow::bail!(
            "{}包含过多内部文件({} 个)，已拒绝处理（限制 {} 个）",
            label,
            count,
            MAX_ZIP_ENTRIES
        );
    }
    Ok(())
}
