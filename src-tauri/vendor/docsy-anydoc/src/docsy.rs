//! Docsy-specific Office to Markdown policy.
//!
//! The upstream parser owns the format frontends and normalized document model.
//! This module is the deliberately narrow integration boundary used by Docsy:
//! it never accepts PDFs, never executes macros, and exposes enough metadata
//! for the application to tell users when embedded material needs review.

use crate::error::ConvertError;
use crate::model::AssetId;
use crate::render::markdown::document_to_markdown_with_asset_paths;
use crate::{Format, to_document};
use std::collections::HashMap;
use std::path::Path;

/// Parsed Markdown plus document facts that Docsy uses for user-facing notices.
#[derive(Debug, Clone)]
pub struct OfficeMarkdown {
    /// Clean GitHub-Flavored Markdown representing the source document.
    pub markdown: String,
    /// Resolved source format after content-based detection with extension fallback.
    pub format: Format,
    /// Number of source assets that were referenced by the document model.
    pub asset_count: usize,
    /// Number of footnotes or endnotes represented in the document model.
    pub note_count: usize,
    /// Embedded payloads that should be written beside the Markdown output.
    pub assets: Vec<ExportAsset>,
}

/// One extracted asset prepared for a Docsy-managed output directory.
#[derive(Debug, Clone)]
pub struct ExportAsset {
    /// Relative file name referenced by the generated Markdown.
    pub file_name: String,
    /// MIME type declared by the source package.
    pub media_type: String,
    /// Original payload bytes.
    pub bytes: Vec<u8>,
}

/// Read a supported Office-like document and render it with Docsy's Markdown policy.
///
/// Unlike the generic upstream convenience function, this returns model metadata and
/// rejects PDFs. PDF conversion has its own loss-aware workflow in Docsy's PDF module.
pub fn extract_office_markdown(
    path: impl AsRef<Path>,
    asset_directory_name: &str,
) -> Result<OfficeMarkdown, ConvertError> {
    let path = path.as_ref();
    let metadata = std::fs::metadata(path)?;
    if metadata.len() > crate::package::limits::MAX_TOTAL_BYTES {
        return Err(ConvertError::ResourceLimit {
            limit: "max_total_bytes",
            detail: format!(
                "input file size ({} bytes) exceeds limit ({} bytes)",
                metadata.len(),
                crate::package::limits::MAX_TOTAL_BYTES
            ),
        });
    }
    let bytes = std::fs::read(path)?;
    let format = Format::from_bytes(&bytes)
        .or_else(|| Format::from_path(path))
        .ok_or_else(|| {
            ConvertError::Unsupported(format!(
                "unrecognized file content and extension: {}",
                path.display()
            ))
        })?;
    let document = to_document(&bytes, format)?;
    let mut asset_paths = HashMap::<AssetId, String>::new();
    let mut file_names = Vec::with_capacity(document.assets.len());
    let encoded_dir = encode_markdown_url_path(asset_directory_name);
    for (index, asset) in document.assets.iter().enumerate() {
        let file_name = format!("asset-{:03}.{}", index + 1, extension_for_media_type(&asset.media_type));
        asset_paths.insert(asset.id, format!("{encoded_dir}/{file_name}"));
        file_names.push(file_name);
    }
    // Render before moving document.assets to avoid cloning up to 128 MiB of asset bytes.
    let markdown = normalize_markdown(document_to_markdown_with_asset_paths(&document, asset_paths));
    let asset_count = document.assets.len();
    let note_count = document.notes.len();
    let assets = document
        .assets
        .into_iter()
        .zip(file_names)
        .map(|(asset, file_name)| ExportAsset {
            file_name,
            media_type: asset.media_type,
            bytes: asset.bytes,
        })
        .collect();
    Ok(OfficeMarkdown {
        markdown,
        format,
        asset_count,
        note_count,
        assets,
    })
}

fn encode_markdown_url_path(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for ch in segment.chars() {
        match ch {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '#' => out.push_str("%23"),
            '?' => out.push_str("%3F"),
            '%' => out.push_str("%25"),
            _ => out.push(ch),
        }
    }
    out
}

fn extension_for_media_type(media_type: &str) -> &'static str {
    match media_type.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        "image/svg+xml" => "svg",
        "image/x-emf" | "image/emf" => "emf",
        "image/x-wmf" | "image/wmf" => "wmf",
        _ => "bin",
    }
}

/// Classification of an OLE2 compound file when probing legacy `.doc` inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OleWordProbe {
    /// Contains a `WordDocument` root stream (and is not OLE-encrypted).
    WordDoc,
    /// Contains an `EncryptedPackage` stream or has the FIB `fEncrypted` flag set.
    Encrypted,
    /// Valid OLE2 compound file without a `WordDocument` stream (e.g., `.xls`/`.ppt`).
    NotWord,
    /// Not a valid OLE2 compound file.
    Malformed,
}

/// Inspect OLE2 root directory entries using the `cfb` parser instead of raw
/// byte scanning so body text containing `"EncryptedPackage"` never triggers a
/// false positive.
pub fn probe_ole_word(bytes: &[u8]) -> OleWordProbe {
    use std::io::{Cursor, Read};
    let Ok(mut ole) = cfb::CompoundFile::open(Cursor::new(bytes)) else {
        return OleWordProbe::Malformed;
    };
    let mut has_word_doc = false;
    let mut has_encrypted = false;
    for entry in ole.read_root_storage() {
        if !entry.is_stream() {
            continue;
        }
        let name = entry.name();
        if name.eq_ignore_ascii_case("EncryptedPackage") {
            has_encrypted = true;
        } else if name.eq_ignore_ascii_case("WordDocument") {
            has_word_doc = true;
        }
    }
    if has_encrypted {
        return OleWordProbe::Encrypted;
    }
    if !has_word_doc {
        return OleWordProbe::NotWord;
    }
    if let Ok(mut stream) = ole.open_stream("WordDocument") {
        let mut fib = [0u8; 12];
        if stream.read_exact(&mut fib).is_ok() {
            let flags = u16::from_le_bytes([fib[0x0A], fib[0x0B]]);
            if flags & 0x0100 != 0 {
                return OleWordProbe::Encrypted;
            }
        }
    }
    OleWordProbe::WordDoc
}

/// Keep the output stable across source programs without applying language-specific
/// rewrite rules. In particular, Chinese punctuation and intentional paragraph breaks
/// must remain source-owned content.
fn normalize_markdown(markdown: String) -> String {
    let normalized = markdown.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim_end();
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("{trimmed}\n")
    }
}

#[cfg(test)]
mod tests {
    use super::{extension_for_media_type, normalize_markdown};

    #[test]
    fn preserves_paragraphs_and_normalizes_line_endings() {
        assert_eq!(normalize_markdown("甲\r\n\r\n乙\r\n".to_string()), "甲\n\n乙\n");
    }

    #[test]
    fn derives_stable_asset_extensions() {
        assert_eq!(extension_for_media_type("image/png"), "png");
        assert_eq!(extension_for_media_type("IMAGE/JPEG"), "jpg");
        assert_eq!(extension_for_media_type("application/octet-stream"), "bin");
    }
}
