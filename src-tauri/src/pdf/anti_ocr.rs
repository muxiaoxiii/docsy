use anyhow::{Context, Result};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

const FONT_BACKUP_STREAM_KEY: &[u8] = b"DocsyOriginalCMapStream";
const FONT_BACKUP_KEY: &[u8] = b"DocsyOriginalCMap";
const BACKUP_KEY: &[u8] = b"DocsyAntiCopyBackup";
const MARKER: &str = "% Docsy anti-copy protection";
const MAX_CMAP_STREAM_DECODE_BYTES: usize = 32 * 1024 * 1024;

/// Anti-copy method
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub enum AntiCopyMethod {
    /// Scramble ToUnicode CMap (map chars to PUA range)
    CmapScramble,
    /// Remove ToUnicode CMap entirely
    CmapRemove,
}

impl AntiCopyMethod {
    /// 解析前端传入的 method 字符串；未知值回退到 CmapScramble（与历史行为一致）。
    pub fn parse(method: &str) -> Self {
        match method {
            "cmap_remove" => Self::CmapRemove,
            _ => Self::CmapScramble,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AntiCopyDetection {
    pub has_protection: bool,
    pub method: Option<String>,
    pub total_fonts: usize,
    pub protected_fonts: usize,
    pub has_backup: bool,
}

#[derive(Debug, serde::Serialize)]
pub struct AntiCopyOutput {
    pub output_path: String,
    pub modified_fonts: usize,
    pub detection: AntiCopyDetection,
}

fn load_unencrypted_pdf(input: &Path) -> Result<Document> {
    crate::operations::check_current_cancelled()?;
    let doc = Document::load(input).context("读取 PDF 失败")?;
    if doc.is_encrypted() || doc.trailer.get(b"Encrypt").is_ok() {
        anyhow::bail!("该 PDF 已加密，请先在「PDF 解密」中解除密码后再执行防复制或恢复操作");
    }
    if doc.get_pages().is_empty() {
        anyhow::bail!("PDF 不包含可读取页面（可能已损坏或受密码保护）");
    }
    Ok(doc)
}

pub fn process_copy(input: &Path, requested_output: &Path, method: Option<AntiCopyMethod>) -> Result<AntiCopyOutput> {
    let mut doc = load_unencrypted_pdf(input)?;
    let before = detect_anti_copy_doc(&doc);
    if method.is_some() && before.has_protection {
        anyhow::bail!("文件已有防复制标记，请先核对或恢复，避免覆盖原始文字映射备份");
    }
    if method.is_none() && !before.has_backup {
        anyhow::bail!("文件没有可恢复的原始文字映射备份");
    }
    let parent = requested_output.parent().unwrap_or_else(|| Path::new("."));
    let stem = requested_output.file_stem().and_then(|name| name.to_str()).unwrap_or("result");
    let output = crate::util::fs::unique_output_path(parent, stem, "pdf");
    if crate::util::fs::same_path(input, &output) {
        anyhow::bail!("输出路径不能与源 PDF 相同");
    }
    let modified_fonts = match method {
        Some(method) => apply_anti_copy_doc(&mut doc, &output, method)?,
        None => remove_anti_copy_doc(&mut doc, &output)?,
    };
    let detection = detect_anti_copy_doc(&doc);
    Ok(AntiCopyOutput { output_path: output.to_string_lossy().into_owned(), modified_fonts, detection })
}

/// Detect anti-copy protection on a PDF
pub fn detect_anti_copy(input: &Path) -> Result<AntiCopyDetection> {
    let doc = load_unencrypted_pdf(input)?;
    Ok(detect_anti_copy_doc(&doc))
}

fn detect_anti_copy_doc(doc: &Document) -> AntiCopyDetection {
    let info_backup = get_backup_meta(doc);
    let mut has_backup = info_backup.is_some();

    let mut total_fonts = 0;
    let mut protected_fonts = 0;
    let mut detected_method: Option<String> = None;

    for font_id in collect_all_font_ids(doc) {
        total_fonts += 1;
        let has_font_backup = get_font_backup_bytes(doc, font_id).is_some();
        if has_font_backup {
            has_backup = true;
        }

        if let Some(cmap_bytes) = get_tounicode_cmap(doc, font_id) {
            let cmap_text = String::from_utf8_lossy(&cmap_bytes);
            if cmap_text.contains(MARKER) || has_pua_mappings(&cmap_text) {
                protected_fonts += 1;
                detected_method.get_or_insert_with(|| "CMap 篡改".to_string());
            }
        } else if has_font_backup || info_backup.is_some() {
            // No CMap but we have backup → CMap was removed
            protected_fonts += 1;
            detected_method.get_or_insert_with(|| "CMap 移除".to_string());
        }
    }

    AntiCopyDetection {
        has_protection: protected_fonts > 0 || has_backup,
        method: detected_method,
        total_fonts,
        protected_fonts,
        has_backup,
    }
}

/// Apply anti-copy protection
#[cfg(test)]
pub fn apply_anti_copy(input: &Path, output: &Path, method: AntiCopyMethod) -> Result<usize> {
    if crate::util::fs::same_path(input, output) {
        anyhow::bail!("输出路径不能与源 PDF 相同");
    }
    let mut doc = load_unencrypted_pdf(input)?;
    apply_anti_copy_doc(&mut doc, output, method)
}

fn apply_anti_copy_doc(doc: &mut Document, output: &Path, method: AntiCopyMethod) -> Result<usize> {
    let font_ids = collect_all_font_ids(doc);
    let mut modified = 0;

    for font_id in font_ids {
        crate::operations::check_current_cancelled()?;
        match method {
            AntiCopyMethod::CmapScramble => {
                if let Some(cmap_bytes) = get_tounicode_cmap(doc, font_id) {
                    let cmap_text = String::from_utf8_lossy(&cmap_bytes);
                    if !is_already_protected(&cmap_text) {
                        let (scrambled, changed_entries) = scramble_cmap_bytes(&cmap_bytes);
                        if changed_entries > 0 {
                            store_font_backup_stream(doc, font_id, &cmap_bytes);
                            set_tounicode_cmap_cow(doc, font_id, &scrambled);
                            modified += 1;
                        }
                    }
                }
            }
            AntiCopyMethod::CmapRemove => {
                if let Some(cmap_bytes) = get_tounicode_cmap(doc, font_id) {
                    store_font_backup_stream(doc, font_id, &cmap_bytes);
                    remove_tounicode_cmap(doc, font_id);
                    modified += 1;
                }
            }
        }
    }

    if modified > 0 {
        // Lightweight v2 marker in /Info so legacy detectors and qpdf backup checks recognize
        // per-font stream backups without hitting the 64KB PDF literal string limit.
        let marker = BackupData {
            version: 2,
            cmaps: BTreeMap::new(),
        };
        store_backup_meta(doc, &marker);
    }
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).context("创建输出目录失败")?;
        }
    }
    crate::operations::check_current_cancelled()?;
    let stage = crate::util::fs::sibling_temp_path(output, "docsy-anticopy");
    let _stage_guard = crate::util::fs::TempPathGuard::new(stage.clone());
    doc.save(&stage).context("保存防复制PDF失败")?;
    let _ = crate::util::fs::set_private_permissions(&stage);
    crate::util::fs::replace_file(&stage, output).context("落盘防复制PDF失败")?;
    Ok(modified)
}

/// Remove anti-copy protection (restore from backup)
#[cfg(test)]
pub fn remove_anti_copy(input: &Path, output: &Path) -> Result<usize> {
    if crate::util::fs::same_path(input, output) {
        anyhow::bail!("输出路径不能与源 PDF 相同");
    }
    let mut doc = load_unencrypted_pdf(input)?;
    remove_anti_copy_doc(&mut doc, output)
}

fn remove_anti_copy_doc(doc: &mut Document, output: &Path) -> Result<usize> {
    let backup = get_backup_meta(doc);
    let font_ids = collect_all_font_ids(doc);
    let mut restored = 0;

    for font_id in font_ids {
        crate::operations::check_current_cancelled()?;
        // 1. Prefer per-font backup stream (v2 stream) or legacy per-font string (v2 string, incl. UTF-16BE BOM).
        if let Some(original) = get_font_backup_bytes(doc, font_id) {
            set_tounicode_cmap_cow(doc, font_id, &original);
            if let Ok(font) = doc.get_object_mut(font_id).and_then(Object::as_dict_mut) {
                font.remove(FONT_BACKUP_STREAM_KEY);
                font.remove(FONT_BACKUP_KEY);
            }
            restored += 1;
            continue;
        }
        // 2. Fallback to legacy /Info backup (v1/v2) only when object IDs still match a font entry.
        if let Some(ref backup_data) = backup {
            let font_key = format!("{:?}", font_id);
            if let Some(original_cmap) = backup_data.cmaps.get(&font_key) {
                set_tounicode_cmap_cow(doc, font_id, original_cmap.as_bytes());
                restored += 1;
                continue;
            }
        }

        // If no backup for this font, do NOT silently delete the CMap and report restored += 1.
        // Without an original backup, deleting ToUnicode permanently destroys text extraction.
        if let Some(cmap_bytes) = get_tounicode_cmap(doc, font_id) {
            let cmap_text = String::from_utf8_lossy(&cmap_bytes);
            if is_already_protected(&cmap_text) {
                anyhow::bail!("未找到字体 {:?} 的原始 ToUnicode 备份，无法安全恢复文本层（已拒绝破坏性清除）", font_id);
            }
        }
    }

    // Remove backup metadata
    if backup.is_some() {
        remove_backup_meta(doc);
    }

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).context("创建输出目录失败")?;
        }
    }
    crate::operations::check_current_cancelled()?;
    let stage = crate::util::fs::sibling_temp_path(output, "docsy-anticopy-restore");
    let _stage_guard = crate::util::fs::TempPathGuard::new(stage.clone());
    doc.save(&stage).context("保存恢复后的PDF失败")?;
    let _ = crate::util::fs::set_private_permissions(&stage);
    crate::util::fs::replace_file(&stage, output).context("落盘恢复后的PDF失败")?;
    Ok(restored)
}

// --- Backup data stored in PDF metadata ---

#[derive(serde::Serialize, serde::Deserialize)]
struct BackupData {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    cmaps: BTreeMap<String, String>, // legacy "(obj_num, gen_num)" → original CMap text
}

fn store_font_backup_stream(doc: &mut Document, font_id: ObjectId, raw_cmap: &[u8]) {
    let mut stream = Stream::new(Dictionary::new(), raw_cmap.to_vec());
    let _ = stream.compress();
    let backup_stream_id = doc.add_object(Object::Stream(stream));
    if let Ok(font) = doc.get_object_mut(font_id).and_then(Object::as_dict_mut) {
        font.set(FONT_BACKUP_STREAM_KEY.to_vec(), Object::Reference(backup_stream_id));
        font.remove(FONT_BACKUP_KEY);
    }
}

fn get_font_backup_bytes(doc: &Document, font_id: ObjectId) -> Option<Vec<u8>> {
    let font = doc.get_dictionary(font_id).ok()?;
    // New format: compressed indirect stream (preserves raw bytes, no 64KB string cap)
    if let Ok(val) = font.get(FONT_BACKUP_STREAM_KEY) {
        let stream = match val {
            Object::Reference(id) => doc.get_object(*id).ok()?.as_stream().ok()?,
            Object::Stream(s) => s,
            _ => return None,
        };
        if let Ok(bytes) = decode_cmap_stream(stream) {
            return Some(bytes);
        }
    }
    // Legacy v2 format: direct string (handle UTF-16BE BOM when resaved by third-party viewers)
    if let Ok(val) = font.get(FONT_BACKUP_KEY) {
        if let Ok(raw) = val.as_str() {
            if raw.starts_with(&[0xFE, 0xFF]) && raw.len() % 2 == 0 {
                let units: Vec<u16> = raw[2..]
                    .chunks_exact(2)
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                if let Ok(decoded) = String::from_utf16(&units) {
                    return Some(decoded.into_bytes());
                }
            }
            return Some(raw.to_vec());
        }
    }
    None
}

fn store_backup_meta(doc: &mut Document, backup: &BackupData) {
    let json = serde_json::to_string(backup).unwrap_or_default();
    let json_bytes = json.as_bytes().to_vec();

    // Try to use existing Info dictionary
    let info_ref = doc.trailer.get(b"Info").ok().cloned();
    match info_ref {
        Some(Object::Reference(info_id)) => {
            if let Ok(Object::Dictionary(dict)) = doc.get_object_mut(info_id) {
                dict.set(BACKUP_KEY.to_vec(), Object::string_literal(json_bytes));
                return;
            }
        }
        Some(Object::Dictionary(mut dict)) => {
            dict.set(BACKUP_KEY.to_vec(), Object::string_literal(json_bytes));
            doc.trailer.set(b"Info", Object::Dictionary(dict));
            return;
        }
        _ => {}
    }

    // No Info dict - create one and add to trailer via indirect reference
    let mut info_dict = Dictionary::new();
    info_dict.set(BACKUP_KEY.to_vec(), Object::string_literal(json_bytes));
    let info_id = doc.add_object(Object::Dictionary(info_dict));
    // lopdf's trailer is a Dictionary - we can set directly
    doc.trailer.set(b"Info", Object::Reference(info_id));
}

fn get_backup_meta(doc: &Document) -> Option<BackupData> {
    let info_ref = doc.trailer.get(b"Info").ok()?;
    let info_dict = match info_ref {
        Object::Reference(id) => doc.get_dictionary(*id).ok()?,
        Object::Dictionary(d) => d,
        _ => return None,
    };
    let backup_obj = info_dict.get(BACKUP_KEY).ok()?;
    let json_bytes = match backup_obj {
        Object::String(bytes, _) => bytes.clone(),
        _ => return None,
    };
    let decoded = if json_bytes.starts_with(&[0xFE, 0xFF]) && json_bytes.len() % 2 == 0 {
        let units: Vec<u16> = json_bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).ok()?
    } else {
        String::from_utf8_lossy(&json_bytes).into_owned()
    };
    let json = decoded.strip_prefix("u:").unwrap_or(&decoded);
    serde_json::from_str(&json).ok()
}

fn remove_backup_meta(doc: &mut Document) {
    let info_ref = doc.trailer.get(b"Info").ok().cloned();
    match info_ref {
        Some(Object::Reference(info_id)) => {
            if let Ok(Object::Dictionary(dict)) = doc.get_object_mut(info_id) {
                dict.remove(BACKUP_KEY);
            }
        }
        Some(Object::Dictionary(mut dict)) => {
            dict.remove(BACKUP_KEY);
            doc.trailer.set(b"Info", Object::Dictionary(dict));
        }
        _ => {}
    }
}

// --- Font helpers ---

/// 收集全文档所有可达字体对象（含继承 /Resources 与嵌套 Form XObject 内字体），按稳定顺序去重。
fn collect_all_font_ids(doc: &Document) -> Vec<ObjectId> {
    let mut out = Vec::new();
    let mut seen_fonts: HashSet<ObjectId> = HashSet::new();
    let mut seen_forms: HashSet<ObjectId> = HashSet::new();

    for page_id in doc.get_pages().values() {
        let Ok((direct_res, indirect_res_ids)) = doc.get_page_resources(*page_id) else {
            continue;
        };
        if let Some(res) = direct_res {
            collect_fonts_from_resources(doc, res, 0, &mut seen_fonts, &mut seen_forms, &mut out);
        }
        for res_id in indirect_res_ids {
            if let Ok(res) = doc.get_dictionary(res_id) {
                collect_fonts_from_resources(doc, res, 0, &mut seen_fonts, &mut seen_forms, &mut out);
            }
        }
    }
    out
}

fn collect_fonts_from_resources(
    doc: &Document,
    res: &Dictionary,
    depth: u8,
    seen_fonts: &mut HashSet<ObjectId>,
    seen_forms: &mut HashSet<ObjectId>,
    out: &mut Vec<ObjectId>,
) {
    if depth > 8 {
        return;
    }
    if let Ok(font_obj) = res.get(b"Font") {
        let fd = match font_obj {
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            Object::Dictionary(d) => Some(d),
            _ => None,
        };
        if let Some(fd) = fd {
            for (_, obj) in fd.iter() {
                if let Object::Reference(id) = obj {
                    if seen_fonts.insert(*id) {
                        out.push(*id);
                    }
                }
            }
        }
    }
    if let Ok(xobj_obj) = res.get(b"XObject") {
        let xd = match xobj_obj {
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            Object::Dictionary(d) => Some(d),
            _ => None,
        };
        if let Some(xd) = xd {
            for (_, obj) in xd.iter() {
                if let Object::Reference(form_id) = obj {
                    if !seen_forms.insert(*form_id) {
                        continue;
                    }
                    if let Ok(Object::Stream(stream)) = doc.get_object(*form_id) {
                        let is_form = stream
                            .dict
                            .get(b"Subtype")
                            .ok()
                            .and_then(|v| v.as_name().ok())
                            == Some(b"Form");
                        if is_form {
                            if let Ok(form_res) = stream.dict.get_deref(b"Resources", doc) {
                                if let Ok(form_res_dict) = form_res.as_dict() {
                                    collect_fonts_from_resources(
                                        doc,
                                        form_res_dict,
                                        depth + 1,
                                        seen_fonts,
                                        seen_forms,
                                        out,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn decode_cmap_stream(stream: &Stream) -> Result<Vec<u8>> {
    if stream.dict.get(b"Filter").is_ok() {
        stream
            .decompressed_content_with_limit(MAX_CMAP_STREAM_DECODE_BYTES)
            .context("解压 CMap 流失败")
    } else if stream.content.len() <= MAX_CMAP_STREAM_DECODE_BYTES {
        Ok(stream.content.clone())
    } else {
        anyhow::bail!("CMap 流超出安全大小上限")
    }
}

fn get_tounicode_cmap(doc: &Document, font_id: ObjectId) -> Option<Vec<u8>> {
    let font_dict = doc.get_dictionary(font_id).ok()?;
    let tounicode = font_dict.get(b"ToUnicode").ok()?;
    let stream = match tounicode {
        Object::Reference(id) => doc.get_object(*id).ok()?.as_stream().ok()?,
        Object::Stream(s) => s,
        _ => return None,
    };
    decode_cmap_stream(stream).ok()
}

/// Copy-on-write 写入新 `/ToUnicode` 压缩流，绝不就地覆盖与其他字体共享的流对象。
fn set_tounicode_cmap_cow(doc: &mut Document, font_id: ObjectId, data: &[u8]) {
    let mut stream = Stream::new(Dictionary::new(), data.to_vec());
    let _ = stream.compress();
    let new_stream_id = doc.add_object(Object::Stream(stream));
    if let Ok(font_dict) = doc.get_dictionary_mut(font_id) {
        font_dict.set(b"ToUnicode", Object::Reference(new_stream_id));
    }
}

fn remove_tounicode_cmap(doc: &mut Document, font_id: ObjectId) {
    if let Ok(font_dict) = doc.get_dictionary_mut(font_id) {
        font_dict.remove(b"ToUnicode");
    }
}

// --- CMap analysis & lexical scrambling ---

fn is_already_protected(cmap_text: &str) -> bool {
    cmap_text.contains(MARKER)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CMapToken {
    Hex(String),
    ArrayStart,
    ArrayEnd,
    Word(String),
}

fn tokenize_cmap(input: &str) -> Vec<CMapToken> {
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut tokens = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0C | 0x00) {
            i += 1;
            continue;
        }
        if b == b'%' {
            while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        if b == b'<' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'<' {
                tokens.push(CMapToken::Word("<<".to_string()));
                i += 2;
                continue;
            }
            let start = i + 1;
            i = start;
            let mut hex = String::new();
            while i < bytes.len() && bytes[i] != b'>' {
                if bytes[i].is_ascii_hexdigit() {
                    hex.push((bytes[i] as char).to_ascii_uppercase());
                }
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'>' {
                i += 1;
            }
            tokens.push(CMapToken::Hex(hex));
            continue;
        }
        if b == b'>' && i + 1 < bytes.len() && bytes[i + 1] == b'>' {
            tokens.push(CMapToken::Word(">>".to_string()));
            i += 2;
            continue;
        }
        if b == b'[' {
            tokens.push(CMapToken::ArrayStart);
            i += 1;
            continue;
        }
        if b == b']' {
            tokens.push(CMapToken::ArrayEnd);
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len()
            && !matches!(
                bytes[i],
                b' ' | b'\t' | b'\r' | b'\n' | 0x0C | 0x00 | b'%' | b'<' | b'>' | b'[' | b']'
            )
        {
            i += 1;
        }
        if i > start {
            tokens.push(CMapToken::Word(input[start..i].to_string()));
        } else {
            i += 1;
        }
    }
    tokens
}

fn is_non_symbol_pua(val: u32) -> bool {
    // Exclude Microsoft Symbol / Wingdings / Webdings PUA block (0xF000..=0xF0FF)
    // commonly emitted by Word/LibreOffice PDFs so normal docs are not misclassified.
    (0xE000..=0xEFFF).contains(&val) || (0xF100..=0xF8FF).contains(&val)
}

fn has_pua_mappings(cmap_text: &str) -> bool {
    let tokens = tokenize_cmap(cmap_text);
    let mut pua_hits = 0usize;
    let mut total_mappings = 0usize;
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            CMapToken::Word(w) if w == "beginbfchar" => {
                i += 1;
                while i + 1 < tokens.len() {
                    if matches!(&tokens[i], CMapToken::Word(end) if end == "endbfchar") {
                        break;
                    }
                    if let (CMapToken::Hex(_), CMapToken::Hex(dst)) = (&tokens[i], &tokens[i + 1]) {
                        total_mappings += 1;
                        if dst.len() == 4 {
                            if let Ok(val) = u32::from_str_radix(dst, 16) {
                                if is_non_symbol_pua(val) {
                                    pua_hits += 1;
                                }
                            }
                        }
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
            CMapToken::Word(w) if w == "beginbfrange" => {
                i += 1;
                while i + 2 < tokens.len() {
                    if matches!(&tokens[i], CMapToken::Word(end) if end == "endbfrange") {
                        break;
                    }
                    if let (CMapToken::Hex(_), CMapToken::Hex(_)) = (&tokens[i], &tokens[i + 1]) {
                        match &tokens[i + 2] {
                            CMapToken::Hex(dst) => {
                                total_mappings += 1;
                                if dst.len() == 4 {
                                    if let Ok(val) = u32::from_str_radix(dst, 16) {
                                        if is_non_symbol_pua(val) {
                                            pua_hits += 1;
                                        }
                                    }
                                }
                                i += 3;
                            }
                            CMapToken::ArrayStart => {
                                i += 3;
                                while i < tokens.len() && tokens[i] != CMapToken::ArrayEnd {
                                    if let CMapToken::Hex(dst) = &tokens[i] {
                                        total_mappings += 1;
                                        if dst.len() == 4 {
                                            if let Ok(val) = u32::from_str_radix(dst, 16) {
                                                if is_non_symbol_pua(val) {
                                                    pua_hits += 1;
                                                }
                                            }
                                        }
                                    }
                                    i += 1;
                                }
                                if i < tokens.len() {
                                    i += 1;
                                }
                            }
                            _ => i += 1,
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            _ => i += 1,
        }
    }
    total_mappings > 5 && pua_hits > total_mappings / 3
}

/// 词法级 CMap 混淆：支持 `\r`/`\n`、同行多对 `bfchar`、单行块、`bfrange` 数组以及超大 `bfrange` 安全分段（防 PUA 溢出）。
fn scramble_cmap_bytes(original: &[u8]) -> (Vec<u8>, usize) {
    let text = String::from_utf8_lossy(original);
    let tokens = tokenize_cmap(&text);

    // Find every beginbfchar..endbfchar and beginbfrange..endbfrange section, rebuild cleanly while
    // preserving codespacerange and CMap header/footer intact.
    let mut header_tokens: Vec<String> = Vec::new();
    let mut bfchar_entries: Vec<(String, String)> = Vec::new();
    let mut bfrange_entries: Vec<String> = Vec::new();
    let mut changed = 0usize;

    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            CMapToken::Word(w) if w == "beginbfchar" => {
                // Pop the preceding count token if it was numeric
                if header_tokens
                    .last()
                    .is_some_and(|t| t.chars().all(|c| c.is_ascii_digit()))
                {
                    header_tokens.pop();
                }
                i += 1;
                while i < tokens.len() {
                    if matches!(&tokens[i], CMapToken::Word(end) if end == "endbfchar") {
                        i += 1;
                        break;
                    }
                    if i + 1 < tokens.len() {
                        if let (CMapToken::Hex(src), CMapToken::Hex(dst)) = (&tokens[i], &tokens[i + 1]) {
                            bfchar_entries.push((src.clone(), scramble_hex(dst)));
                            changed += 1;
                            i += 2;
                            continue;
                        }
                    }
                    i += 1;
                }
            }
            CMapToken::Word(w) if w == "beginbfrange" => {
                if header_tokens
                    .last()
                    .is_some_and(|t| t.chars().all(|c| c.is_ascii_digit()))
                {
                    header_tokens.pop();
                }
                i += 1;
                while i < tokens.len() {
                    if matches!(&tokens[i], CMapToken::Word(end) if end == "endbfrange") {
                        i += 1;
                        break;
                    }
                    if i + 2 < tokens.len() {
                        if let (CMapToken::Hex(start_hex), CMapToken::Hex(end_hex)) = (&tokens[i], &tokens[i + 1]) {
                            match &tokens[i + 2] {
                                CMapToken::Hex(dst_hex) => {
                                    let start_val = u32::from_str_radix(start_hex, 16).unwrap_or(0);
                                    let end_val = u32::from_str_radix(end_hex, 16).unwrap_or(start_val);
                                    let width = start_hex.len().max(end_hex.len()).max(2);
                                    if end_val >= start_val {
                                        // Split wide ranges so start + offset never overflows 0xE000..=0xEFFF
                                        let mut cur = start_val;
                                        const MAX_CHUNK_SPAN: u32 = 0x07FF;
                                        while cur <= end_val {
                                            let chunk_end = cur.saturating_add(MAX_CHUNK_SPAN).min(end_val);
                                            let span = chunk_end - cur;
                                            let seed = format!("{dst_hex}:{cur:X}");
                                            let max_base_offset = 0x0FFF - span;
                                            let base = scramble_pua_in_window(&seed, max_base_offset + 1);
                                            bfrange_entries.push(format!(
                                                "<{cur:0width$X}> <{chunk_end:0width$X}> <{base:04X}>"
                                            ));
                                            changed += 1;
                                            if chunk_end == u32::MAX {
                                                break;
                                            }
                                            cur = chunk_end + 1;
                                        }
                                    } else {
                                        bfrange_entries.push(format!(
                                            "<{start_hex}> <{end_hex}> <{}>",
                                            scramble_hex(dst_hex)
                                        ));
                                        changed += 1;
                                    }
                                    i += 3;
                                    continue;
                                }
                                CMapToken::ArrayStart => {
                                    i += 3;
                                    let mut arr_elems = Vec::new();
                                    while i < tokens.len() && tokens[i] != CMapToken::ArrayEnd {
                                        if let CMapToken::Hex(dst_hex) = &tokens[i] {
                                            arr_elems.push(format!("<{}>", scramble_hex(dst_hex)));
                                            changed += 1;
                                        }
                                        i += 1;
                                    }
                                    if i < tokens.len() && tokens[i] == CMapToken::ArrayEnd {
                                        i += 1;
                                    }
                                    if !arr_elems.is_empty() {
                                        bfrange_entries.push(format!(
                                            "<{start_hex}> <{end_hex}> [{}]",
                                            arr_elems.join(" ")
                                        ));
                                    }
                                    continue;
                                }
                                _ => {}
                            }
                        }
                    }
                    i += 1;
                }
            }
            CMapToken::Hex(h) => {
                header_tokens.push(format!("<{h}>"));
                i += 1;
            }
            CMapToken::ArrayStart => {
                header_tokens.push("[".to_string());
                i += 1;
            }
            CMapToken::ArrayEnd => {
                header_tokens.push("]".to_string());
                i += 1;
            }
            CMapToken::Word(w) => {
                header_tokens.push(w.clone());
                i += 1;
            }
        }
    }

    if changed == 0 {
        return (original.to_vec(), 0);
    }

    // Reassemble cleanly: insert scrambled bfchar / bfrange blocks immediately before `endcmap`.
    let endcmap_pos = header_tokens
        .iter()
        .rposition(|t| t == "endcmap")
        .unwrap_or(header_tokens.len());
    let (prefix, suffix) = header_tokens.split_at(endcmap_pos);

    let mut out = String::new();
    out.push_str(MARKER);
    out.push('\n');
    out.push_str("% Original CMap replaced with garbled mappings\n");
    write_cmap_tokens(&mut out, prefix);
    out.push('\n');

    for chunk in bfchar_entries.chunks(100) {
        out.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (src, dst) in chunk {
            out.push_str(&format!("<{src}> <{dst}>\n"));
        }
        out.push_str("endbfchar\n");
    }
    for chunk in bfrange_entries.chunks(100) {
        out.push_str(&format!("{} beginbfrange\n", chunk.len()));
        for entry in chunk {
            out.push_str(entry);
            out.push('\n');
        }
        out.push_str("endbfrange\n");
    }

    write_cmap_tokens(&mut out, suffix);
    out.push('\n');
    (out.into_bytes(), changed)
}

fn write_cmap_tokens(out: &mut String, tokens: &[String]) {
    for (idx, tok) in tokens.iter().enumerate() {
        if idx > 0 {
            let prev = tokens[idx - 1].as_str();
            if matches!(
                prev,
                "begincmap"
                    | "def"
                    | "begin"
                    | "end"
                    | "begincodespacerange"
                    | "endcodespacerange"
                    | "endcmap"
            ) {
                out.push('\n');
            } else {
                out.push(' ');
            }
        }
        out.push_str(tok);
    }
}

#[cfg(test)]
fn scramble_cmap(original: &str) -> String {
    let (bytes, _) = scramble_cmap_bytes(original.as_bytes());
    String::from_utf8_lossy(&bytes).into_owned()
}

fn scramble_pua_in_window(seed: &str, window: u32) -> u32 {
    let hash: u32 = seed
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    0xE000 + (hash % window.max(1))
}

fn scramble_hex(hex: &str) -> String {
    // Strictly map into BMP PUA 0xE000..=0xEFFF (avoids Symbol range 0xF000..=0xF0FF)
    let pua_char = scramble_pua_in_window(hex, 0x1000);
    format!("{:04X}", pua_char)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    fn create_pdf(path: &Path, with_cmap: bool) -> ObjectId {
        let mut doc = Document::with_version("1.7");
        let pages = doc.new_object_id();
        let cmap = b"begincmap\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n1 beginbfchar\n<41> <0041>\nendbfchar\nendcmap\n";
        let mut stream = Stream::new(Dictionary::new(), cmap.to_vec());
        stream.compress().unwrap();
        let cmap_id = doc.add_object(stream);
        let mut font = dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" };
        if with_cmap {
            font.set("ToUnicode", cmap_id);
        }
        let font_id = doc.add_object(font);
        let content = doc.add_object(Stream::new(Dictionary::new(), b"BT /F1 12 Tf 20 20 Td (A) Tj ET".to_vec()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
            "Contents" => content,
        });
        doc.objects.insert(pages, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        doc.save(path).unwrap();
        font_id
    }

    #[test]
    fn compressed_cmap_roundtrip_preserves_source_and_existing_outputs() {
        let directory = crate::pdf::temp_named_path("anti_copy_roundtrip", "dir");
        std::fs::create_dir_all(&directory).unwrap();
        for (index, method) in [AntiCopyMethod::CmapScramble, AntiCopyMethod::CmapRemove].into_iter().enumerate() {
            let input = directory.join(format!("source-{index}.pdf"));
            let font_id = create_pdf(&input, true);
            let original = std::fs::read(&input).unwrap();
            let original_cmap = get_tounicode_cmap(&Document::load(&input).unwrap(), font_id).unwrap();
            let protected = process_copy(&input, &input, Some(method)).unwrap();
            assert_ne!(protected.output_path, input.to_string_lossy());
            assert!(protected.detection.has_protection && protected.detection.has_backup);
            assert_eq!(protected.modified_fonts, 1);
            let protected_bytes = std::fs::read(&protected.output_path).unwrap();
            let restored = process_copy(Path::new(&protected.output_path), Path::new(&protected.output_path), None).unwrap();
            assert!(!restored.detection.has_protection);
            assert_eq!(get_tounicode_cmap(&Document::load(restored.output_path).unwrap(), font_id).unwrap(), original_cmap);
            assert_eq!(std::fs::read(&input).unwrap(), original);
            assert_eq!(std::fs::read(&protected.output_path).unwrap(), protected_bytes);
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn no_mapping_is_not_reported_as_protected_and_unbacked_restore_is_rejected() {
        let directory = crate::pdf::temp_named_path("anti_copy_empty", "dir");
        std::fs::create_dir_all(&directory).unwrap();
        let input = directory.join("source.pdf");
        create_pdf(&input, false);
        let result = process_copy(&input, &directory.join("output.pdf"), Some(AntiCopyMethod::CmapScramble)).unwrap();
        assert_eq!(result.modified_fonts, 0);
        assert!(!result.detection.has_protection);
        assert!(process_copy(&input, &directory.join("restore.pdf"), None).is_err());
        assert!(!directory.join("restore.pdf").exists());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn scramble_cmap_preserves_codespacerange_and_scrambles_bfchar() {
        let cmap = "begincmap\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n1 beginbfchar\n<0041> <0041>\nendbfchar\nendcmap\n";
        let scrambled = scramble_cmap(cmap);
        assert!(
            scrambled.contains("<0000> <FFFF>"),
            "codespacerange must remain untouched:\n{scrambled}"
        );
        assert!(
            !scrambled.contains("<0041> <0041>"),
            "bfchar mapping must be scrambled:\n{scrambled}"
        );
        assert!(scrambled.contains("<0041> <E"));
    }

    #[test]
    fn get_backup_meta_decodes_utf16be_bom_info_string() {
        let mut doc = Document::with_version("1.7");
        let payload = r#"{"version":2,"cmaps":{"(1, 0)":"begincmap"}}"#;
        let mut utf16_bytes = vec![0xFE, 0xFF];
        for unit in payload.encode_utf16() {
            utf16_bytes.extend_from_slice(&unit.to_be_bytes());
        }
        let info_id = doc.add_object(dictionary! {
            BACKUP_KEY => Object::String(utf16_bytes, lopdf::StringFormat::Hexadecimal),
        });
        doc.trailer.set("Info", info_id);
        let decoded = get_backup_meta(&doc).expect("UTF-16BE backup metadata should decode");
        assert_eq!(decoded.version, 2);
        assert_eq!(
            decoded.cmaps.get("(1, 0)").map(String::as_str),
            Some("begincmap")
        );
    }

    #[test]
    fn rejects_encrypted_pdf_in_detect_apply_and_remove() {
        let dir = crate::pdf::temp_named_path("anti_copy_enc_reject", "dir");
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("enc.pdf");
        let output = dir.join("out.pdf");
        let mut doc = Document::with_version("1.4");
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        doc.objects.insert(pages, Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
        }));
        let cat = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        let enc = doc.add_object(dictionary! {
            "Filter" => "Standard", "V" => 1, "R" => 2,
            "O" => Object::string_literal(vec![0u8; 32]),
            "U" => Object::string_literal(vec![0u8; 32]),
            "P" => -4,
        });
        doc.trailer.set("Root", cat);
        doc.trailer.set("Encrypt", enc);
        doc.save(&input).unwrap();

        assert!(detect_anti_copy(&input).is_err());
        assert!(apply_anti_copy(&input, &output, AntiCopyMethod::CmapScramble).is_err());
        assert!(remove_anti_copy(&input, &output).is_err());
        assert!(!output.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scramble_handles_cr_endings_single_line_multi_pair_and_bfrange_array() {
        let cmap = "begincmap\r1 begincodespacerange <0001> <FFFF> endcodespacerange\r\
            2 beginbfchar <0001> <0041> <0002> <0042> endbfchar\r\
            2 beginbfrange <0010> <0012> [<0051> <0052> <0053>] <0100> <1500> <4E00> endbfrange\rendcmap\r";
        let (out_bytes, changed) = scramble_cmap_bytes(cmap.as_bytes());
        assert!(changed >= 6, "expected >= 6 scrambled items, got {changed}");
        let out = String::from_utf8(out_bytes).unwrap();
        assert!(out.contains("<0001> <FFFF>"));
        assert!(!out.contains("<0041>") && !out.contains("<0042>"));
        assert!(!out.contains("<0051>") && !out.contains("<0052>") && !out.contains("<0053>"));
        assert!(out.contains("[<E"));
        // Wide range 0x0100..=0x1500 must be split safely within 0xE000..=0xEFFF (no overflow)
        assert!(out.contains("<0100> <08FF> <E"));
    }

    #[test]
    fn symbol_font_f0xx_pua_is_not_misclassified_as_protected() {
        let symbol_cmap = "begincmap\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n\
            8 beginbfchar\n\
            <21> <F021>\n<22> <F022>\n<23> <F023>\n<24> <F024>\n\
            <25> <F025>\n<26> <F026>\n<27> <F027>\n<28> <F028>\n\
            endbfchar\nendcmap\n";
        assert!(
            !has_pua_mappings(symbol_cmap),
            "Microsoft Symbol/Wingdings 0xF0xx PUA must not trigger false protection"
        );
    }

    #[test]
    fn restores_legacy_utf16be_font_backup_even_without_info_dict() {
        let dir = crate::pdf::temp_named_path("anti_copy_legacy_utf16", "dir");
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("protected.pdf");
        let restored_out = dir.join("restored.pdf");

        let mut doc = Document::with_version("1.7");
        let pages = doc.new_object_id();
        let orig_cmap = "begincmap\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n1 beginbfchar\n<41> <0041>\nendbfchar\nendcmap\n";
        let (scrambled, _) = scramble_cmap_bytes(orig_cmap.as_bytes());
        let cmap_id = doc.add_object(Stream::new(Dictionary::new(), scrambled));
        let mut utf16 = vec![0xFE, 0xFF];
        for u in orig_cmap.encode_utf16() {
            utf16.extend_from_slice(&u.to_be_bytes());
        }
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
            "ToUnicode" => cmap_id,
            FONT_BACKUP_KEY => Object::String(utf16, lopdf::StringFormat::Hexadecimal),
        });
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
        });
        doc.objects.insert(pages, Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
        }));
        let cat = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", cat);
        doc.save(&input).unwrap();

        let det = detect_anti_copy(&input).unwrap();
        assert!(det.has_backup, "font-level backup must be detected even without /Info");
        let restored = remove_anti_copy(&input, &restored_out).unwrap();
        assert_eq!(restored, 1);
        let restored_doc = Document::load(&restored_out).unwrap();
        assert_eq!(get_tounicode_cmap(&restored_doc, font_id).unwrap(), orig_cmap.as_bytes());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
