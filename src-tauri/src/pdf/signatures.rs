use anyhow::{Context, Result};
use serde_json::Value;
use std::path::Path;

use crate::external::ExternalTool;

/// 检测 PDF 是否含电子签名/签章或 DocTimeStamp 对象。
/// 优先使用 `pdfcraft_cos` 扫描文件对象表，无法解析时回退至 `qpdf --json-stream-data=none`。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureInspection {
    pub has_signatures: bool,
    pub count: usize,
    /// 供 UI 提示的简短说明
    pub summary: String,
}

const MAX_NATIVE_SIGNATURE_SCAN_BYTES: u64 = 64 * 1024 * 1024;
const MAX_PDFCRAFT_RECURSION_DEPTH: usize = 64;

pub fn inspect_signatures(input: &Path) -> Result<SignatureInspection> {
    if !input.exists() {
        anyhow::bail!("PDF 不存在: {}", input.display());
    }

    let within_native_budget = std::fs::metadata(input)
        .map(|m| m.len() <= MAX_NATIVE_SIGNATURE_SCAN_BYTES)
        .unwrap_or(false);
    if within_native_budget {
        if let Ok(bytes) = std::fs::read(input) {
            if let Ok(doc) = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes)) {
                if let Ok(count) = count_signature_objects_pdfcraft_checked(&doc) {
                    return Ok(SignatureInspection {
                        has_signatures: count > 0,
                        count,
                        summary: if count > 0 {
                            format!("检测到 {count} 处电子签名/签章相关对象")
                        } else {
                            "未检测到电子签名".to_string()
                        },
                    });
                }
            }
        }
    }

    let qpdf_bin = crate::external::QpdfTool.binary_path()?;
    let output = crate::external::hidden_command(qpdf_bin)
        .arg("--json=1")
        .arg("--json-key=objects")
        .arg("--json-stream-data=none")
        .arg(input)
        .output()
        .context("读取 PDF 签名信息失败")?;
    if !super::qpdf::status_is_success(&output.status) {
        anyhow::bail!(
            "读取 PDF 签名信息失败：{}",
            crate::external::command_failure_detail(&output)
        );
    }
    let json: Value = serde_json::from_slice(&output.stdout).context("解析 PDF 签名 JSON 失败")?;
    let count = count_signature_objects(&json);
    Ok(SignatureInspection {
        has_signatures: count > 0,
        count,
        summary: if count > 0 {
            format!("检测到 {count} 处电子签名/签章相关对象")
        } else {
            "未检测到电子签名".to_string()
        },
    })
}

pub(crate) fn count_signature_objects_pdfcraft(doc: &pdfcraft_cos::Document) -> usize {
    count_signature_objects_pdfcraft_checked(doc).unwrap_or_else(|_| {
        let mut count = 0_usize;
        for (_obj_ref, obj) in doc.scan_objects() {
            count += count_signatures_in_pdfcraft_object(doc, &obj, 0);
        }
        if catalog_has_signature_markers(doc) && count == 0 {
            count = 1;
        }
        count
    })
}

fn count_signature_objects_pdfcraft_checked(doc: &pdfcraft_cos::Document) -> Result<usize> {
    let mut count = 0_usize;
    for (_obj_ref, obj_res) in doc.scan_objects_checked() {
        let obj = obj_res.map_err(|e| anyhow::anyhow!("扫描 PDF 对象失败: {e}"))?;
        count += count_signatures_in_pdfcraft_object(doc, &obj, 0);
    }
    if count == 0 && catalog_has_signature_markers(doc) {
        count = 1;
    }
    Ok(count)
}

fn catalog_has_signature_markers(doc: &pdfcraft_cos::Document) -> bool {
    let Some(root) = doc.root() else {
        return false;
    };
    let root_obj = doc.get(root);
    let Some(catalog) = root_obj.as_dict() else {
        return false;
    };
    if catalog.get(b"DSS").is_some_and(|v| !matches!(doc.resolve(v).as_ref(), pdfcraft_cos::Object::Null)) {
        return true;
    }
    if let Some(perms_val) = catalog.get(b"Perms") {
        let perms = doc.resolve(perms_val);
        if let Some(dict) = perms.as_dict() {
            if [b"DocMDP".as_slice(), b"UR3".as_slice(), b"UR".as_slice()]
                .iter()
                .any(|k| dict.get(k).is_some())
            {
                return true;
            }
        }
    }
    if let Some(acro_val) = catalog.get(b"AcroForm") {
        let acro = doc.resolve(acro_val);
        if let Some(dict) = acro.as_dict() {
            if dict
                .get(b"SigFlags")
                .and_then(|v| doc.resolve(v).as_int())
                .is_some_and(|flags| flags > 0)
            {
                return true;
            }
        }
    }
    false
}

fn count_signatures_in_pdfcraft_object(
    doc: &pdfcraft_cos::Document,
    obj: &pdfcraft_cos::Object,
    depth: usize,
) -> usize {
    if depth >= MAX_PDFCRAFT_RECURSION_DEPTH {
        return 0;
    }
    match obj {
        pdfcraft_cos::Object::Dict(dict) => {
            if pdfcraft_dict_is_signature(doc, dict) {
                return 1;
            }
            let mut total = 0_usize;
            for (_key, value) in dict.iter() {
                // Only recurse into direct (non-Ref) children; indirect objects are visited at top level.
                if !matches!(value, pdfcraft_cos::Object::Ref(_)) {
                    total += count_signatures_in_pdfcraft_object(doc, value, depth + 1);
                }
            }
            total
        }
        pdfcraft_cos::Object::Array(items) => {
            let mut total = 0_usize;
            for item in items {
                if !matches!(item, pdfcraft_cos::Object::Ref(_)) {
                    total += count_signatures_in_pdfcraft_object(doc, item, depth + 1);
                }
            }
            total
        }
        _ => 0,
    }
}

fn pdfcraft_name_eq_ci(doc: &pdfcraft_cos::Document, dict: &pdfcraft_cos::Dict, key: &[u8], expected: &[u8]) -> bool {
    dict.get(key)
        .and_then(|v| doc.resolve(v).as_name().map(|n| n.eq_ignore_ascii_case(expected)))
        .unwrap_or(false)
}

fn pdfcraft_dict_is_signature(doc: &pdfcraft_cos::Document, dict: &pdfcraft_cos::Dict) -> bool {
    if pdfcraft_name_eq_ci(doc, dict, b"Type", b"sig")
        || pdfcraft_name_eq_ci(doc, dict, b"Type", b"doctimestamp")
    {
        return true;
    }
    if pdfcraft_name_eq_ci(doc, dict, b"FT", b"sig") {
        return true;
    }
    // ISO 32000-1 Table 252: /Type /Sig is optional in a signature dictionary; /ByteRange + /Contents identifies one.
    if dict.contains(b"ByteRange") && dict.contains(b"Contents") {
        return true;
    }
    if pdfcraft_name_eq_ci(doc, dict, b"Subtype", b"widget") {
        if let Some(v_obj) = dict.get(b"V") {
            let resolved = doc.resolve(v_obj);
            if let Some(v_dict) = resolved.as_dict() {
                if pdfcraft_name_eq_ci(doc, v_dict, b"Type", b"sig")
                    || pdfcraft_name_eq_ci(doc, v_dict, b"Type", b"doctimestamp")
                    || (v_dict.contains(b"ByteRange") && v_dict.contains(b"Contents"))
                {
                    return true;
                }
            }
        }
    }
    false
}

fn count_signature_objects(json: &Value) -> usize {
    let Some(objects) = json.get("objects").and_then(Value::as_object) else {
        return 0;
    };
    let mut count = 0_usize;
    let mut has_catalog_sig_marker = false;
    for (_key, object) in objects {
        // qpdf --json=1 gives the dict directly; JSON v2 wraps it under {"value": {...}}.
        let Some(map) = object.as_object() else {
            continue;
        };
        let dict = map
            .get("value")
            .and_then(Value::as_object)
            .unwrap_or(map);
        if object_is_signature(dict) {
            count += 1;
        } else {
            count += count_inline_signatures_json(dict, 0);
        }
        if dict_has_signature_marker_json(dict) {
            has_catalog_sig_marker = true;
        }
    }
    if count == 0 && has_catalog_sig_marker {
        1
    } else {
        count
    }
}

fn count_inline_signatures_json(dict: &serde_json::Map<String, Value>, depth: usize) -> usize {
    if depth >= 32 {
        return 0;
    }
    let mut total = 0_usize;
    for (key, value) in dict {
        if key == "/V" {
            continue; // Already evaluated by object_is_signature for Widgets
        }
        match value {
            Value::Object(child) => {
                if object_is_signature(child) {
                    total += 1;
                } else {
                    total += count_inline_signatures_json(child, depth + 1);
                }
            }
            Value::Array(items) => {
                for item in items {
                    if let Value::Object(child) = item {
                        if object_is_signature(child) {
                            total += 1;
                        } else {
                            total += count_inline_signatures_json(child, depth + 1);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    total
}

fn dict_has_signature_marker_json(dict: &serde_json::Map<String, Value>) -> bool {
    if dict
        .get("/SigFlags")
        .and_then(Value::as_i64)
        .is_some_and(|flags| flags > 0)
    {
        return true;
    }
    if dict.get("/DSS").is_some_and(|v| !v.is_null()) {
        return true;
    }
    if ["/DocMDP", "/UR3", "/UR"].iter().any(|k| dict.contains_key(*k)) {
        return true;
    }
    false
}

fn object_is_signature(dict: &serde_json::Map<String, Value>) -> bool {
    let name_of = |key: &str| {
        dict.get(key)
            .and_then(Value::as_str)
            .map(|value| value.trim_start_matches('/').to_ascii_lowercase())
    };
    // 显式签名字典或 DocTimeStamp
    if matches!(name_of("/Type").as_deref(), Some("sig" | "doctimestamp")) {
        return true;
    }
    // 表单域类型为签名
    if name_of("/FT").as_deref() == Some("sig") {
        return true;
    }
    // 省略可选 /Type /Sig 的规范签名字典
    if dict.contains_key("/ByteRange") && dict.contains_key("/Contents") {
        return true;
    }
    // Widget 且带有内联签名值 /V（支持 Sig、DocTimeStamp 及无 /Type 的 ByteRange+Contents）
    if name_of("/Subtype").as_deref() == Some("widget") {
        if let Some(value) = dict.get("/V") {
            if value.as_object().is_some_and(|v| {
                let v_type = v
                    .get("/Type")
                    .and_then(Value::as_str)
                    .map(|t| t.trim_start_matches('/').to_ascii_lowercase());
                matches!(v_type.as_deref(), Some("sig" | "doctimestamp"))
                    || (v.contains_key("/ByteRange") && v.contains_key("/Contents"))
            }) {
                return true;
            }
            // /V 为引用字符串时，同表内已由 /Type /Sig 或 ByteRange+Contents 规则计数，避免重复
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_sig_dicts_and_ft_sig_fields() {
        let sample = json!({
            "objects": {
                "obj:1 0": { "value": { "/Type": "/Sig", "/Filter": "/Adobe.PPKLite" } },
                "obj:2 0": { "value": { "/FT": "/Sig", "/Subtype": "/Widget" } },
                "obj:3 0": { "value": { "/Type": "/Page" } },
                "obj:4 0": { "value": { "/Subtype": "/Widget", "/V": { "/Type": "/Sig" } } },
            }
        });
        assert_eq!(count_signature_objects(&sample), 3);
    }

    #[test]
    fn ordinary_widget_without_sig_is_ignored() {
        let sample = json!({
            "objects": {
                "obj:1 0": { "value": { "/Subtype": "/Widget", "/FT": "/Tx" } },
            }
        });
        assert_eq!(count_signature_objects(&sample), 0);
    }

    #[test]
    fn counts_doctimestamp_and_byterange_signature_dicts_in_json_and_pdfcraft() {
        use lopdf::dictionary;
        let sample = json!({
            "objects": {
                "obj:1 0": { "value": { "/Type": "/DocTimeStamp", "/SubFilter": "/ETSI.RFC3161" } },
                "obj:2 0": { "value": { "/ByteRange": [0, 10, 20, 30], "/Contents": "<deadbeef>" } },
            }
        });
        assert_eq!(count_signature_objects(&sample), 2);

        let mut doc = lopdf::Document::with_version("1.7");
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
        });
        doc.objects.insert(
            pages,
            lopdf::Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page.into()],
                "Count" => 1,
            }),
        );
        doc.add_object(dictionary! {
            "Type" => "DocTimeStamp",
            "SubFilter" => "ETSI.RFC3161",
        });
        doc.add_object(dictionary! {
            "ByteRange" => vec![0.into(), 10.into(), 20.into(), 30.into()],
            "Contents" => lopdf::Object::String(vec![0xde, 0xad], lopdf::StringFormat::Hexadecimal),
        });
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();

        let parsed = pdfcraft_cos::Document::open(std::sync::Arc::new(bytes)).unwrap();
        assert_eq!(count_signature_objects_pdfcraft(&parsed), 2);
    }

    #[test]
    fn counts_qpdf_json1_direct_dicts_without_type_sig_and_inline_doctimestamp() {
        // Real `qpdf --json=1` format returns direct dictionaries without a `{"value": ...}` wrapper.
        let sample = json!({
            "objects": {
                "1 0 R": { "/ByteRange": [0, 10, 20, 30], "/Contents": "deadbeef" },
                "2 0 R": { "/Subtype": "/Widget", "/V": { "/Type": "/DocTimeStamp" } },
                "3 0 R": { "/Type": "/Page", "/Annots": [ { "/FT": "/Sig", "/Subtype": "/Widget" } ] }
            }
        });
        assert_eq!(count_signature_objects(&sample), 3);

        let sigflags_only = json!({
            "objects": {
                "1 0 R": { "/Type": "/Catalog", "/AcroForm": { "/SigFlags": 3 } }
            }
        });
        assert_eq!(count_signature_objects(&sigflags_only), 0);
        let top_sigflags = json!({
            "objects": {
                "2 0 R": { "/SigFlags": 3 }
            }
        });
        assert_eq!(count_signature_objects(&top_sigflags), 1);
    }
}
