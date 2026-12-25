use crate::external::ExternalTool;
use anyhow::{Context, Result};
use base64::{engine::general_purpose, Engine as _};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Object, StringFormat};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::temp_named_path;

#[derive(Debug, Clone)]
pub(crate) struct QpdfEditableStream {
    pub dictionary: Value,
    pub operations: Vec<Operation>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct QpdfBox {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct QpdfIndexedPage {
    pub number: u32,
    pub contents: Vec<String>,
    pub fonts: BTreeMap<String, String>,
    pub xobjects: BTreeMap<String, String>,
    pub properties: Dictionary,
    pub page_box: Option<QpdfBox>,
    pub rotation: i64,
    pub user_unit: f32,
    pub safe_for_blank_removal: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct QpdfObjectIndex {
    objects: Map<String, Value>,
    pages: Vec<QpdfIndexedPage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PredefinedFontInfo {
    pub encoding: Option<String>,
    pub ordering: Option<String>,
}

impl QpdfObjectIndex {
    pub(crate) fn load(input: &Path) -> Result<Self> {
        let qpdf_bin = crate::external::QpdfTool.binary_path()?;
        let output = crate::external::hidden_command(qpdf_bin)
            .arg("--json=1")
            .arg("--json-key=pages")
            .arg("--json-key=objects")
            // 索引只需要字典/引用关系；扫描件图像流体积巨大，禁止内联以免整档进内存。
            .arg("--json-stream-data=none")
            .arg(input)
            .output()
            .context("读取 qpdf 内容流索引失败")?;
        if !super::qpdf::status_is_success(&output.status) {
            anyhow::bail!(
                "qpdf 内容流索引失败：{}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let json: Value =
            serde_json::from_slice(&output.stdout).context("解析 qpdf 内容流索引失败")?;
        let objects = json
            .get("objects")
            .and_then(Value::as_object)
            .cloned()
            .context("qpdf 内容流索引缺少 objects")?;
        let raw_pages = json
            .get("pages")
            .and_then(Value::as_array)
            .context("qpdf 内容流索引缺少 pages")?;
        let mut index = Self {
            objects,
            pages: Vec::with_capacity(raw_pages.len()),
        };
        index.pages = raw_pages
            .iter()
            .enumerate()
            .filter_map(|(page_index, page)| {
                let page_ref = page.get("object").and_then(Value::as_str)?;
                let resources = index.inherited_dictionary(page_ref, "/Resources");
                let contents: Vec<String> = page
                    .get("contents")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                Some(QpdfIndexedPage {
                    number: page_index as u32 + 1,
                    safe_for_blank_removal: index.object_dictionary(page_ref).is_some_and(|dict| {
                        let no_actions = ["/AA", "/PresSteps", "/AF"].iter().all(|key| !dict.contains_key(*key));
                        let no_annotations = match dict.get("/Annots") {
                            None => true,
                            Some(Value::Array(values)) => values.is_empty(),
                            Some(value) => index.resolve_array(value).is_some_and(Vec::is_empty),
                        };
                        let clear_contents = match dict.get("/Contents") {
                            None => true,
                            Some(Value::String(reference)) => {
                                looks_like_indirect_ref(reference) && !contents.is_empty()
                            }
                            Some(Value::Array(values)) => {
                                values.is_empty()
                                    || (values.iter().all(|v| {
                                        v.as_str().is_some_and(looks_like_indirect_ref)
                                    }) && !contents.is_empty())
                            }
                            _ => false,
                        };
                        no_actions && no_annotations && clear_contents
                    }),
                    contents,
                    fonts: index.fonts_from_resources(resources),
                    xobjects: index.xobjects_from_resources(resources),
                    properties: index.properties_from_resources(resources),
                    user_unit: index.object_dictionary(page_ref)
                        .and_then(|dict| dict.get("/UserUnit"))
                        .and_then(|value| match value {
                            Value::String(reference) if reference.ends_with(" R") => index.objects.get(reference),
                            _ => Some(value),
                        })
                        .and_then(Value::as_f64)
                        .filter(|unit| unit.is_finite() && *unit > 0.0)
                        .unwrap_or(1.0) as f32,
                    rotation: index
                        .inherited_value(page_ref, "/Rotate")
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
                        .rem_euclid(360),
                    page_box: index
                        .inherited_value(page_ref, "/CropBox")
                        .and_then(|value| index.parse_box_value(value))
                        .or_else(|| {
                            index
                                .inherited_value(page_ref, "/MediaBox")
                                .and_then(|value| index.parse_box_value(value))
                        })
                        .map(|bounds| QpdfBox {
                            x0: bounds.x0.min(bounds.x1), y0: bounds.y0.min(bounds.y1),
                            x1: bounds.x0.max(bounds.x1), y1: bounds.y0.max(bounds.y1),
                        }),
                })
            })
            .collect();
        Ok(index)
    }

    pub(crate) fn pages(&self) -> &[QpdfIndexedPage] {
        &self.pages
    }

    pub(crate) fn is_form(&self, object_ref: &str) -> bool {
        self.object_dictionary(object_ref)
            .and_then(|dict| dict.get("/Subtype"))
            .and_then(Value::as_str)
            == Some("/Form")
    }

    pub(crate) fn form_has_resources(&self, object_ref: &str) -> bool {
        self.object_dictionary(object_ref)
            .and_then(|dict| dict.get("/Resources"))
            .and_then(|value| self.resolve_dictionary(value))
            .is_some()
    }

    /// True when the font uses a standard single-byte PDF encoding (without custom /Differences),
    /// so single-byte strings decoded via standard PDF encoding are reliable even without /ToUnicode.
    pub(crate) fn is_standard_single_byte_font(&self, font_ref: &str) -> bool {
        let Some(font) = self.object_dictionary(font_ref) else {
            return false;
        };
        let subtype = font.get("/Subtype").and_then(Value::as_str);
        if !matches!(subtype, Some("/Type1" | "/TrueType" | "/MMType1")) {
            return false;
        }
        match font.get("/Encoding") {
            None => true,
            Some(Value::String(enc)) if enc.starts_with('/') => matches!(
                enc.as_str(),
                "/WinAnsiEncoding"
                    | "/MacRomanEncoding"
                    | "/MacExpertEncoding"
                    | "/StandardEncoding"
                    | "/PDFDocEncoding"
            ),
            // Encoding dict (custom /Differences) or indirect encoding dict is NOT guaranteed standard.
            _ => false,
        }
    }

    /// True only when in-place raw ASCII `Tj`/`TJ` replacement is safe for this font:
    /// standard single-byte encoding AND not a subsetted font (`ABCDEF+FontName` or embedded subset).
    pub(crate) fn is_safe_ascii_inplace_font(&self, font_ref: &str) -> bool {
        if !self.is_standard_single_byte_font(font_ref) {
            return false;
        }
        let Some(font) = self.object_dictionary(font_ref) else {
            return false;
        };
        if let Some(base_font) = font.get("/BaseFont").and_then(Value::as_str) {
            let trimmed = base_font.trim_start_matches('/');
            let bytes = trimmed.as_bytes();
            if bytes.len() > 7
                && bytes[6] == b'+'
                && bytes[..6].iter().all(|b| b.is_ascii_uppercase())
            {
                return false;
            }
        }
        if let Some(desc) = font
            .get("/FontDescriptor")
            .and_then(|v| self.resolve_dictionary(v))
        {
            if desc.contains_key("/FontFile")
                || desc.contains_key("/FontFile2")
                || desc.contains_key("/FontFile3")
            {
                return false;
            }
        }
        true
    }

    pub(crate) fn form_xobjects(&self, object_ref: &str) -> BTreeMap<String, String> {
        let resources = self
            .object_dictionary(object_ref)
            .and_then(|dict| dict.get("/Resources"))
            .and_then(|value| self.resolve_dictionary(value));
        self.xobjects_from_resources(resources)
    }

    pub(crate) fn form_fonts(&self, object_ref: &str) -> BTreeMap<String, String> {
        let resources = self
            .object_dictionary(object_ref)
            .and_then(|dict| dict.get("/Resources"))
            .and_then(|value| self.resolve_dictionary(value));
        self.fonts_from_resources(resources)
    }

    pub(crate) fn font_references(&self) -> BTreeSet<String> {
        let mut references = BTreeSet::new();
        for page in &self.pages {
            references.extend(page.fonts.values().cloned());
        }
        for (reference, object) in &self.objects {
            if object
                .as_object()
                .and_then(|dict| dict.get("/Subtype"))
                .and_then(Value::as_str)
                == Some("/Form")
            {
                references.extend(self.form_fonts(reference).into_values());
            }
        }
        references
    }

    pub(crate) fn to_unicode_stream_references(
        &self,
        font_refs: &BTreeSet<String>,
    ) -> BTreeMap<String, String> {
        font_refs
            .iter()
            .filter_map(|font_ref| {
                let cmap_ref = self
                    .object_dictionary(font_ref)?
                    .get("/ToUnicode")
                    .and_then(Value::as_str)?;
                Some((font_ref.clone(), cmap_ref.to_string()))
            })
            .collect()
    }

    /// Return embedded font streams that can safely provide a CID -> GID map.
    ///
    /// This is intentionally limited to Type0 fonts using Identity-H/V and a
    /// CIDFontType2 descendant with an identity CIDToGIDMap.  Under those
    /// conditions the CID in the content stream is the TrueType GID, so the
    /// embedded font cmap can be used as a deterministic fallback when the
    /// PDF omitted ToUnicode.
    pub(crate) fn identity_cid_font_stream_references(
        &self,
        font_refs: &BTreeSet<String>,
    ) -> BTreeMap<String, String> {
        font_refs
            .iter()
            .filter_map(|font_ref| {
                let font = self.object_dictionary(font_ref)?;
                if font.get("/Subtype").and_then(Value::as_str) != Some("/Type0") {
                    return None;
                }
                if !matches!(
                    font.get("/Encoding").and_then(Value::as_str),
                    Some("/Identity-H") | Some("/Identity-V")
                ) {
                    return None;
                }
                if font.get("/ToUnicode").is_some() {
                    return None;
                }
                let descendants = self.resolve_array(font.get("/DescendantFonts")?)?;
                let descendant_ref = descendants.first()?.as_str()?;
                let descendant = self.object_dictionary(descendant_ref)?;
                if descendant.get("/Subtype").and_then(Value::as_str) != Some("/CIDFontType2") {
                    return None;
                }
                if let Some(cid_to_gid_map) = descendant.get("/CIDToGIDMap") {
                    if cid_to_gid_map.as_str() != Some("/Identity") {
                        return None;
                    }
                }
                let descriptor = self.resolve_dictionary(descendant.get("/FontDescriptor")?)?;
                let font_file = descriptor
                    .get("/FontFile2")
                    .or_else(|| descriptor.get("/FontFile3"))
                    .and_then(Value::as_str)?;
                Some((font_ref.clone(), font_file.to_string()))
            })
            .collect()
    }

    /// Return the PDF-defined Encoding and CIDSystemInfo/Ordering for Type0
    /// fonts.  These values are metadata for selecting a predefined CMap; they
    /// are never treated as text by themselves.
    pub(crate) fn predefined_font_info(
        &self,
        font_refs: &BTreeSet<String>,
    ) -> BTreeMap<String, PredefinedFontInfo> {
        font_refs
            .iter()
            .filter_map(|font_ref| {
                let font = self.object_dictionary(font_ref)?;
                if font.get("/Subtype").and_then(Value::as_str) != Some("/Type0") {
                    return None;
                }
                let descendants = self.resolve_array(font.get("/DescendantFonts")?)?;
                let descendant_ref = descendants.first()?.as_str()?;
                let descendant = self.object_dictionary(descendant_ref)?;
                let system_info = self.resolve_dictionary(descendant.get("/CIDSystemInfo")?);
                let ordering = system_info
                    .and_then(|dict| dict.get("/Ordering"))
                    .and_then(qpdf_string)
                    .map(|value| value.trim_start_matches('/').to_string());
                let encoding = font
                    .get("/Encoding")
                    .and_then(Value::as_str)
                    .map(|value| value.trim_start_matches('/').to_string());
                if encoding.is_none() && ordering.is_none() {
                    return None;
                }
                Some((font_ref.clone(), PredefinedFontInfo { encoding, ordering }))
            })
            .collect()
    }

    pub(crate) fn form_properties(&self, object_ref: &str) -> Dictionary {
        let resources = self
            .object_dictionary(object_ref)
            .and_then(|dict| dict.get("/Resources"))
            .and_then(|value| self.resolve_dictionary(value));
        self.properties_from_resources(resources)
    }

    /// 读取 Form XObject 的 /Matrix（六位矩阵 [a b c d e f]），缺失时返回 None
    /// （调用方按 PDF 规范视为单位矩阵）。约定与 compress.rs 的 CTM 跟踪一致。
    pub(crate) fn form_matrix(&self, object_ref: &str) -> Option<[f64; 6]> {
        let value = self.object_dictionary(object_ref)?.get("/Matrix")?;
        let values = match value {
            Value::Array(values) => values,
            Value::String(reference) => self.objects.get(reference)?.as_array()?,
            _ => return None,
        };
        if values.len() != 6 {
            return None;
        }
        let mut matrix = [0.0f64; 6];
        for (i, value) in values.iter().enumerate() {
            matrix[i] = f64::from(json_number(value)?);
        }
        Some(matrix)
    }

    pub(crate) fn form_box(&self, object_ref: &str) -> Option<QpdfBox> {
        self.parse_box_value(self.object_dictionary(object_ref)?.get("/BBox")?)
    }

    fn parse_box_value(&self, value: &Value) -> Option<QpdfBox> {
        match value {
            Value::String(reference) if reference.ends_with(" R") => {
                self.objects.get(reference).and_then(parse_box)
            }
            _ => parse_box(value),
        }
    }

    fn object_dictionary(&self, object_ref: &str) -> Option<&Map<String, Value>> {
        self.objects.get(object_ref)?.as_object()
    }

    fn resolve_dictionary<'a>(&'a self, value: &'a Value) -> Option<&'a Map<String, Value>> {
        match value {
            Value::Object(dict) => Some(dict),
            Value::String(reference) => self.object_dictionary(reference),
            _ => None,
        }
    }

    fn resolve_array<'a>(&'a self, value: &'a Value) -> Option<&'a Vec<Value>> {
        match value {
            Value::Array(values) => Some(values),
            Value::String(reference) => self.objects.get(reference)?.as_array(),
            _ => None,
        }
    }

    fn inherited_dictionary(&self, object_ref: &str, key: &str) -> Option<&Map<String, Value>> {
        self.inherited_value(object_ref, key)
            .and_then(|value| self.resolve_dictionary(value))
    }

    fn inherited_value<'a>(&'a self, object_ref: &str, key: &str) -> Option<&'a Value> {
        let mut current = Some(object_ref);
        let mut remaining = self.objects.len().saturating_add(1);
        while let Some(reference) = current {
            if remaining == 0 {
                return None;
            }
            remaining -= 1;
            let dictionary = self.object_dictionary(reference)?;
            if let Some(value) = dictionary.get(key) {
                return Some(value);
            }
            current = dictionary.get("/Parent").and_then(Value::as_str);
        }
        None
    }

    fn xobjects_from_resources(
        &self,
        resources: Option<&Map<String, Value>>,
    ) -> BTreeMap<String, String> {
        let Some(xobjects) = resources
            .and_then(|resources| resources.get("/XObject"))
            .and_then(|value| self.resolve_dictionary(value))
        else {
            return BTreeMap::new();
        };
        xobjects
            .iter()
            .filter_map(|(name, value)| {
                value.as_str().map(|reference| {
                    (
                        name.trim_start_matches('/').to_string(),
                        reference.to_string(),
                    )
                })
            })
            .collect()
    }

    fn fonts_from_resources(
        &self,
        resources: Option<&Map<String, Value>>,
    ) -> BTreeMap<String, String> {
        let Some(fonts) = resources
            .and_then(|resources| resources.get("/Font"))
            .and_then(|value| self.resolve_dictionary(value))
        else {
            return BTreeMap::new();
        };
        fonts
            .iter()
            .filter_map(|(name, value)| {
                value.as_str().map(|reference| {
                    (
                        name.trim_start_matches('/').to_string(),
                        reference.to_string(),
                    )
                })
            })
            .collect()
    }

    fn properties_from_resources(&self, resources: Option<&Map<String, Value>>) -> Dictionary {
        let Some(properties) = resources
            .and_then(|resources| resources.get("/Properties"))
            .and_then(|value| self.resolve_dictionary(value))
        else {
            return Dictionary::new();
        };
        let mut output = Dictionary::new();
        for (name, value) in properties {
            if let Some(object) = json_to_lopdf_object(value, &self.objects) {
                output.set(name.trim_start_matches('/').as_bytes().to_vec(), object);
            }
        }
        output
    }
}

fn qpdf_string(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(|value| value.strip_prefix("u:").unwrap_or(value))
}

fn looks_like_indirect_ref(value: &str) -> bool {
    let Some(rest) = value.strip_suffix(" R") else {
        return false;
    };
    let mut parts = rest.split_whitespace();
    let Some(obj) = parts.next() else {
        return false;
    };
    let Some(gen) = parts.next() else {
        return false;
    };
    parts.next().is_none()
        && !obj.is_empty()
        && obj.bytes().all(|b| b.is_ascii_digit())
        && !gen.is_empty()
        && gen.bytes().all(|b| b.is_ascii_digit())
}

fn decode_qpdf_hex_string(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    for chunk in hex.as_bytes().chunks_exact(2) {
        let s = std::str::from_utf8(chunk).ok()?;
        out.push(u8::from_str_radix(s, 16).ok()?);
    }
    Some(out)
}

fn json_to_lopdf_object(value: &Value, objects: &Map<String, Value>) -> Option<Object> {
    let mut visiting = BTreeSet::new();
    json_to_lopdf_object_inner(value, objects, &mut visiting, 0)
}

fn json_to_lopdf_object_inner(
    value: &Value,
    objects: &Map<String, Value>,
    visiting: &mut BTreeSet<String>,
    depth: usize,
) -> Option<Object> {
    if depth >= 64 {
        return None;
    }
    match value {
        Value::Null => Some(Object::Null),
        Value::Bool(value) => Some(Object::Boolean(*value)),
        Value::Number(value) => value
            .as_i64()
            .map(Object::Integer)
            .or_else(|| value.as_f64().map(|value| Object::Real(value as f32))),
        Value::String(value) if value.starts_with('/') => {
            Some(Object::Name(value.as_bytes()[1..].to_vec()))
        }
        Value::String(value) if looks_like_indirect_ref(value) && objects.contains_key(value) => {
            if !visiting.insert(value.clone()) {
                return None;
            }
            let resolved = objects
                .get(value)
                .and_then(|target| json_to_lopdf_object_inner(target, objects, visiting, depth + 1));
            visiting.remove(value);
            resolved
        }
        Value::String(value) if value.starts_with("b:") => {
            let bytes = decode_qpdf_hex_string(&value[2..])
                .unwrap_or_else(|| value.as_bytes()[2..].to_vec());
            Some(Object::String(bytes, StringFormat::Hexadecimal))
        }
        Value::String(value) => Some(Object::String(
            value
                .strip_prefix("u:")
                .unwrap_or(value)
                .as_bytes()
                .to_vec(),
            StringFormat::Literal,
        )),
        Value::Array(values) => Some(Object::Array(
            values
                .iter()
                .filter_map(|value| json_to_lopdf_object_inner(value, objects, visiting, depth + 1))
                .collect(),
        )),
        Value::Object(values) => {
            let mut dictionary = Dictionary::new();
            for (name, value) in values {
                if let Some(object) = json_to_lopdf_object_inner(value, objects, visiting, depth + 1)
                {
                    dictionary.set(name.trim_start_matches('/').as_bytes().to_vec(), object);
                }
            }
            Some(Object::Dictionary(dictionary))
        }
    }
}

fn parse_box(value: &Value) -> Option<QpdfBox> {
    let values = value.as_array()?;
    if values.len() < 4 {
        return None;
    }
    Some(QpdfBox {
        x0: json_number(&values[0])?,
        y0: json_number(&values[1])?,
        x1: json_number(&values[2])?,
        y1: json_number(&values[3])?,
    })
}

fn json_number(value: &Value) -> Option<f32> {
    value
        .as_f64()
        .map(|number| number as f32)
        .or_else(|| value.as_i64().map(|number| number as f32))
}

pub(crate) fn object_selector(reference: &str) -> Option<String> {
    let mut parts = reference.split_whitespace();
    let object = parts.next()?.parse::<u32>().ok()?;
    let generation = parts.next()?.parse::<u16>().ok()?;
    Some(format!("{object},{generation}"))
}

fn blank_state_operator(operation: &Operation) -> bool {
    !super::split::operation_is_visible(operation) && matches!(operation.operator.as_str(), "q" | "Q" | "cm" | "w" | "J" | "j" | "M" | "d" | "ri" | "i" | "gs" | "CS" | "cs" | "SC" | "SCN" | "sc" | "scn" | "G" | "g" | "RG" | "rg" | "K" | "k" | "BT" | "ET" | "Tc" | "Tw" | "Tz" | "TL" | "Tf" | "Tr" | "Ts" | "Td" | "TD" | "Tm" | "T*" | "BMC" | "BDC" | "EMC" | "MP" | "DP" | "BX" | "EX")
}

const MAX_NATIVE_BLANK_CHECK_BYTES: u64 = 64 * 1024 * 1024;

/// Strictly parse concatenated page content streams for blank-page detection.
/// Uses `Content::decode_strict` (refusing unparsed trailing bytes such as `\x0c`/`\x00`/BOM/corrupt ops)
/// and guards against `lopdf` inline-image parser panics so real content is NEVER misclassified as blank.
fn decode_content_strict_for_blank_check(bytes: &[u8]) -> Option<Content> {
    std::panic::catch_unwind(|| Content::decode_strict(bytes))
        .ok()
        .and_then(std::result::Result::ok)
}

fn detect_blank_pages_native(input: &Path) -> Result<BTreeSet<u32>> {
    if std::fs::metadata(input)
        .map(|m| m.len() > MAX_NATIVE_BLANK_CHECK_BYTES)
        .unwrap_or(true)
    {
        anyhow::bail!("文件超过原生整档解析上限，改走流式空白页检测");
    }
    let bytes = std::fs::read(input)?;
    let doc = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes))
        .map_err(|e| anyhow::anyhow!("pdfcraft 解析失败: {e}"))?;
    if doc.security().is_some() {
        anyhow::bail!("受保护的 PDF 交由 qpdf 分析");
    }
    let pages = pdfcraft_organize::walk(&doc)
        .map_err(|e| anyhow::anyhow!("收集页面失败: {e}"))?;
    let mut blank = BTreeSet::new();
    for (idx, (page_ref, page_attrs)) in pages.into_iter().enumerate() {
        let number = (idx + 1) as u32;
        let page_object = doc.get(page_ref);
        let Some(page_dictionary) = page_object.as_dict() else { continue };
        if [b"AA".as_slice(), b"PresSteps", b"AF"].iter().any(|key| page_dictionary.get(key).is_some()) { continue; }
        let no_annotations = match page_dictionary.get(b"Annots") {
            None => true,
            Some(pdfcraft_cos::Object::Array(values)) => values.is_empty(),
            Some(pdfcraft_cos::Object::Ref(r)) => matches!(&*doc.get(*r), pdfcraft_cos::Object::Array(values) if values.is_empty()),
            _ => false,
        };
        if !no_annotations { continue; }
        let marked_separator = super::blank::is_docsy_separator(page_dictionary);
        let existing = page_attrs.get(b"Contents").cloned().or_else(|| {
            doc.get(page_ref)
                .as_dict()
                .and_then(|d| d.get(b"Contents").cloned())
        });
        // The marker identifies our separators; it never overrides later content.
        if marked_separator && existing.is_none() { blank.insert(number); continue; }
        let refs: Vec<pdfcraft_cos::ObjRef> = match existing {
            None => {
                blank.insert(number);
                continue;
            }
            Some(pdfcraft_cos::Object::Ref(r)) => match &*doc.get(r) {
                pdfcraft_cos::Object::Stream(_) => vec![r],
                pdfcraft_cos::Object::Array(arr) => {
                    if arr.iter().any(|v| v.as_ref().is_none()) { continue; }
                    arr.iter().filter_map(pdfcraft_cos::Object::as_ref).collect()
                }
                _ => continue,
            },
            Some(pdfcraft_cos::Object::Array(arr)) => {
                if arr.iter().any(|v| v.as_ref().is_none()) { continue; }
                arr.iter().filter_map(pdfcraft_cos::Object::as_ref).collect()
            }
            _ => continue,
        };
        if refs.is_empty() {
            blank.insert(number);
            continue;
        }
        // Concatenate multi-stream /Contents with whitespace per ISO 32000-1 §7.7.3.3
        // so tokens spanning stream boundaries are never falsely split.
        let mut combined = Vec::new();
        let mut decode_failed = false;
        for r in refs {
            let stream_obj = doc.get(r);
            let pdfcraft_cos::Object::Stream(stream) = &*stream_obj else {
                decode_failed = true;
                break;
            };
            let Ok(decoded) = stream.decoded_strict() else {
                decode_failed = true;
                break;
            };
            if !combined.is_empty() {
                combined.push(b' ');
            }
            combined.extend_from_slice(&decoded);
        }
        if decode_failed {
            continue;
        }
        let Some(content) = decode_content_strict_for_blank_check(&combined) else {
            continue;
        };
        let has_visible = content.operations.iter().any(|op| !blank_state_operator(op));
        if !has_visible {
            blank.insert(number);
        }
    }
    Ok(blank)
}

/// 空白页检测：≤64MB 时优先用原生 pdfcraft 路径；大文件或受保护文件走 qpdf 流式路径
/// （仅加载各页内容流，不载入图像/XObject 等大对象）。
/// 使用严格解析 `Content::decode_strict`：无文本/图像/矢量可见算子即空白；解析失败保守视为有内容。
pub(crate) fn detect_blank_pages_streaming(input: &Path) -> Result<BTreeSet<u32>> {
    if let Ok(blank) = detect_blank_pages_native(input) {
        return Ok(blank);
    }
    let index = QpdfObjectIndex::load(input)?;
    let pages = index.pages().iter().filter(|page| page.safe_for_blank_removal).map(|page| (page.number, page.contents.clone()));
    let mut content_refs: Vec<String> = Vec::new();
    let mut page_contents: Vec<(u32, Vec<String>)> = Vec::new();
    for (number, contents) in pages {
        for reference in &contents {
            if !content_refs.contains(reference) {
                content_refs.push(reference.clone());
            }
        }
        page_contents.push((number, contents));
    }

    let streams = load_raw_streams(input, &content_refs, "分析空白页")?;
    let mut blank = BTreeSet::new();
    for (number, contents) in page_contents {
        if contents.is_empty() {
            blank.insert(number);
            continue;
        }
        let mut combined = Vec::new();
        let mut decode_failed = false;
        for reference in &contents {
            let Some(bytes) = streams.get(reference) else {
                decode_failed = true;
                break;
            };
            if !combined.is_empty() {
                combined.push(b' ');
            }
            combined.extend_from_slice(bytes);
        }
        if decode_failed {
            continue;
        }
        let Some(content) = decode_content_strict_for_blank_check(&combined) else {
            continue;
        };
        let has_visible = content.operations.iter().any(|op| !blank_state_operator(op));
        if !has_visible {
            blank.insert(number);
        }
    }
    Ok(blank)
}

pub(crate) fn load_editable_streams(
    input: &Path,
    references: &[String],
    operation_name: &str,
) -> Result<BTreeMap<String, QpdfEditableStream>> {
    if references.is_empty() {
        return Ok(BTreeMap::new());
    }
    let qpdf_bin = crate::external::QpdfTool.binary_path()?;
    let mut result = BTreeMap::new();
    for chunk in references.chunks(128) {
        let mut command = crate::external::hidden_command(&qpdf_bin);
        command
            .arg("--json-output=2")
            .arg("--json-stream-data=inline")
            .arg("--decode-level=all");
        for reference in chunk {
            let selector = object_selector(reference)
                .with_context(|| format!("无法解析 qpdf 对象引用 {reference}"))?;
            command.arg(format!("--json-object={selector}"));
        }
        let output = command
            .arg(input)
            .output()
            .with_context(|| format!("读取待{operation_name}的 PDF 内容流失败"))?;
        if !super::qpdf::status_is_success(&output.status) {
            anyhow::bail!(
                "读取待{}的 PDF 内容流失败：{}",
                operation_name,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let json: Value = serde_json::from_slice(&output.stdout)
            .with_context(|| format!("解析待{operation_name}的 PDF 内容流失败"))?;
        let entries = json
            .get("qpdf")
            .and_then(Value::as_array)
            .context("qpdf 内容流结果缺少对象表")?;
        for objects in entries.iter().skip(1).filter_map(Value::as_object) {
            for (key, value) in objects {
                let Some(reference) = key.strip_prefix("obj:") else {
                    continue;
                };
                let Some(stream) = value.get("stream") else {
                    continue;
                };
                let dictionary = stream
                    .get("dict")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!({}));
                let data = stream
                    .get("data")
                    .and_then(Value::as_str)
                    .context("qpdf 内容流缺少内联数据")?;
                let decoded = general_purpose::STANDARD
                    .decode(data)
                    .context("解码 qpdf 内容流失败")?;
                let operations = Content::decode(&decoded)
                    .context("解析 qpdf PDF 内容流失败")?
                    .operations;
                result.insert(
                    reference.to_string(),
                    QpdfEditableStream {
                        dictionary,
                        operations,
                    },
                );
            }
        }
    }
    for reference in references {
        if !result.contains_key(reference) {
            anyhow::bail!("qpdf 未返回 PDF 内容流 {reference}");
        }
    }
    Ok(result)
}

pub(crate) fn load_raw_streams(
    input: &Path,
    references: &[String],
    operation_name: &str,
) -> Result<BTreeMap<String, Vec<u8>>> {
    if references.is_empty() {
        return Ok(BTreeMap::new());
    }
    let qpdf_bin = crate::external::QpdfTool.binary_path()?;
    let mut result = BTreeMap::new();
    for chunk in references.chunks(128) {
        let mut command = crate::external::hidden_command(&qpdf_bin);
        command
            .arg("--json-output=2")
            .arg("--json-stream-data=inline")
            .arg("--decode-level=all");
        for reference in chunk {
            let selector = object_selector(reference)
                .with_context(|| format!("无法解析 qpdf 对象引用 {reference}"))?;
            command.arg(format!("--json-object={selector}"));
        }
        let output = command
            .arg(input)
            .output()
            .with_context(|| format!("读取{operation_name}失败"))?;
        if !super::qpdf::status_is_success(&output.status) {
            anyhow::bail!(
                "读取{}失败：{}",
                operation_name,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let json: Value = serde_json::from_slice(&output.stdout)
            .with_context(|| format!("解析{}结果失败", operation_name))?;
        let entries = json
            .get("qpdf")
            .and_then(Value::as_array)
            .context("qpdf 原始流结果缺少对象表")?;
        for objects in entries.iter().skip(1).filter_map(Value::as_object) {
            for (key, value) in objects {
                let Some(reference) = key.strip_prefix("obj:") else {
                    continue;
                };
                let Some(data) = value
                    .get("stream")
                    .and_then(|stream| stream.get("data"))
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                result.insert(
                    reference.to_string(),
                    general_purpose::STANDARD
                        .decode(data)
                        .with_context(|| format!("解码{}失败", operation_name))?,
                );
            }
        }
    }
    for reference in references {
        if !result.contains_key(reference) {
            anyhow::bail!("qpdf 未返回{} {reference}", operation_name);
        }
    }
    Ok(result)
}

pub(crate) fn update_streams(
    input: &Path,
    output: &Path,
    streams: &BTreeMap<String, QpdfEditableStream>,
    operation_name: &str,
) -> Result<()> {
    let mut objects = Map::new();
    for (reference, stream) in streams {
        let data = Content {
            operations: stream.operations.clone(),
        }
        .encode()
        .with_context(|| format!("编码{operation_name}后的 PDF 内容流失败"))?;
        objects.insert(
            format!("obj:{reference}"),
            serde_json::json!({
                "stream": {
                    "dict": stream.dictionary,
                    "data": general_purpose::STANDARD.encode(data),
                }
            }),
        );
    }
    let update = serde_json::json!({
        "qpdf": [
            { "jsonversion": 2 },
            Value::Object(objects),
        ]
    });
    let update_path = temp_named_path("docsy_qpdf_stream_update", "json");
    std::fs::write(&update_path, serde_json::to_vec(&update)?)
        .with_context(|| format!("写入{operation_name}的 qpdf 更新文件失败"))?;
    let qpdf_bin = crate::external::QpdfTool.binary_path()?;
    let command_result = crate::external::hidden_command(qpdf_bin)
        .arg(input)
        .arg(format!("--update-from-json={}", update_path.display()))
        .arg(output)
        .output()
        .with_context(|| format!("qpdf 写回{operation_name}失败"));
    let command_result = command_result?;
    if !super::qpdf::status_is_success(&command_result.status) {
        let _ = std::fs::remove_file(output);
        let detail = String::from_utf8_lossy(&command_result.stderr)
            .trim()
            .to_string();
        let _ = std::fs::remove_file(&update_path);
        anyhow::bail!("qpdf 写回{}失败：{}", operation_name, detail);
    }
    let _ = std::fs::remove_file(&update_path);
    Ok(())
}

#[cfg(test)]
mod blank_safety_tests {
    use super::*;
    use lopdf::{dictionary, Stream};
    #[test]
    fn removes_only_proven_blank_pages_and_never_trusts_a_marker_over_content() {
        let input = temp_named_path("docsy-blank-safety", "pdf");
        let _guard = crate::util::fs::TempPathGuard::new(input.clone());
        let mut doc = lopdf::Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let mut pages = Vec::new();
        for kind in 0..7 {
            let mut page = dictionary! { "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()] };
            if [0, 2, 3].contains(&kind) { page.set("DocsySeparator", lopdf::Object::Name(b"V1".to_vec())); }
            if kind == 2 { page.set("Annots", vec![doc.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Rect" => vec![10.into(), 10.into(), 30.into(), 30.into()], "Contents" => lopdf::Object::string_literal("retain annotation") }).into()]); }
            if kind == 3 { page.set("Contents", doc.add_object(Stream::new(dictionary! {}, b"BT (retained) Tj ET".to_vec()))); }
            if kind == 4 { page.set("Contents", vec![lopdf::Object::Integer(8)]); }
            if kind == 5 { page.set("Contents", doc.add_object(Stream::new(dictionary! {}, b"unknown-render-op".to_vec()))); }
            if kind == 6 { page.set("Contents", doc.add_object(Stream::new(dictionary! {}, b"q 1 0 0 1 0 0 cm Q".to_vec()))); }
            pages.push(doc.add_object(page).into());
        }
        doc.objects.insert(pages_id, dictionary! { "Type" => "Pages", "Kids" => pages, "Count" => 7 }.into());
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog); doc.save(&input).unwrap();
        assert_eq!(detect_blank_pages_streaming(&input).unwrap(), BTreeSet::from([1, 2, 7]));
    }

    #[test]
    fn blank_check_never_misclassifies_form_feed_or_corrupt_prefix_before_visible_content() {
        // E1-06: lopdf::Content::decode silently stops at \x0c (PDF whitespace FF) or corrupt bytes;
        // decode_strict must treat such pages as non-blank rather than deleting scanned/text content.
        assert!(decode_content_strict_for_blank_check(b"\x0c q 100 0 0 100 0 0 cm /Im0 Do Q").is_none());
        assert!(decode_content_strict_for_blank_check(b"q 1 0 0 1 0 0 cm \x00 /Im0 Do Q").is_none());
        let ok = decode_content_strict_for_blank_check(b"q 1 0 0 1 0 0 cm Q").unwrap();
        assert!(ok.operations.iter().all(blank_state_operator));
    }

    #[test]
    fn json_to_lopdf_object_handles_cycles_literal_r_and_hex_strings() {
        let mut objects = Map::new();
        objects.insert(
            "1 0 R".to_string(),
            serde_json::json!({ "/Self": "1 0 R", "/Label": "u:Appendix R", "/Hex": "b:4869" }),
        );
        let obj = json_to_lopdf_object(&serde_json::json!("1 0 R"), &objects).unwrap();
        let dict = obj.as_dict().unwrap();
        assert!(dict.get(b"Self").is_err(), "cyclic ref must not stack overflow");
        assert_eq!(dict.get(b"Label").unwrap().as_str().unwrap(), b"Appendix R");
        assert_eq!(dict.get(b"Hex").unwrap().as_str().unwrap(), b"Hi");
    }
}
