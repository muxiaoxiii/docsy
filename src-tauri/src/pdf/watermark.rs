//! PDF 水印识别与对象级精准移除引擎。
//!
//! 同时支持两类检测模式：
//! - **标准检测（`standard`）**：识别标准 `/Subtype /Watermark` 批注、`/Artifact << /Subtype /Watermark >>`
//!   标记内容块、Acrobat `/PieceInfo` 水印表单以及水印可选内容图层（OCG）。
//! - **深度检测（`deep`）**：在标准检测基础上，完整解析页面 Content Stream（`q/Q`、`cm`、`gs`、
//!   `BT/ET`、`Tf`、`Tm/Td`、`Tj/TJ`、`Do`、矢量路径及 Form XObject 嵌套），按内容哈希、文本/字体、
//!   相对坐标、尺寸、旋转角、透明度（`/ca`/`/CA`）与跨页频次聚类评分，完全不依赖对象编号、资源名称或
//!   Watermark 标签。
//!
//! 移除阶段严格执行内容流指令级/对象级手术式清理，保持 `q/Q` 图形状态栈完整，绝不覆盖白框、不裁剪页面、
//! 不栅格化正文，保留可搜索文本、字体、矢量图形、书签、超链接与原始排版。

use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose, Engine as _};
use image::{DynamicImage, ImageBuffer, Rgba, RgbaImage};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use crate::external::ExternalTool;
use crate::util::fs::{sibling_temp_path, TempPathGuard};

use super::cmap::ToUnicodeCMap;
use super::preview::render_pdf_page_to_png;
use super::{same_path, temp_named_path, unique_output_path};

const MAX_WATERMARK_STREAM_DECODE_BYTES: usize = 64 * 1024 * 1024;
const MAX_THUMBNAIL_IMAGE_PIXELS: u64 = 16_000_000;

/// 基于 `pdfcraft-content` 的带精确字节区间内容流操作符（原样保留内联图像 `BI..ID..EI`）。
#[derive(Debug, Clone)]
struct SpannedOp {
    operator: String,
    operands: Vec<Object>,
    span: std::ops::Range<usize>,
    is_inline_image: bool,
}

fn cos_to_lopdf_object(obj: &pdfcraft_cos::Object, depth: u8) -> Object {
    if depth > 16 {
        return Object::Null;
    }
    match obj {
        pdfcraft_cos::Object::Null => Object::Null,
        pdfcraft_cos::Object::Bool(b) => Object::Boolean(*b),
        pdfcraft_cos::Object::Int(i) => Object::Integer(*i),
        pdfcraft_cos::Object::Real(r) => Object::Real(*r as f32),
        pdfcraft_cos::Object::Name(n) => Object::Name(n.clone()),
        pdfcraft_cos::Object::String(s) => Object::String(
            s.bytes.clone(),
            if s.hex {
                lopdf::StringFormat::Hexadecimal
            } else {
                lopdf::StringFormat::Literal
            },
        ),
        pdfcraft_cos::Object::Array(arr) => Object::Array(
            arr.iter()
                .map(|x| cos_to_lopdf_object(x, depth + 1))
                .collect(),
        ),
        pdfcraft_cos::Object::Dict(d) => {
            let mut ld = Dictionary::new();
            for (k, v) in d.iter() {
                ld.set(k.clone(), cos_to_lopdf_object(v, depth + 1));
            }
            Object::Dictionary(ld)
        }
        pdfcraft_cos::Object::Ref(r) => Object::Reference((r.num, r.generation)),
        pdfcraft_cos::Object::Stream(_) => Object::Null,
    }
}

fn parse_content_stream(raw_bytes: &[u8], strict: bool) -> Result<Vec<SpannedOp>> {
    let parsed = pdfcraft_content::parse(raw_bytes);
    if strict && (parsed.skipped > 0 || parsed.ambiguous_images > 0) {
        bail!(
            "页面内容流包含无法安全解析的指令或歧义内联图像（跳过 {} 字节，歧义图像 {} 处），已停止修改以保护正文完整",
            parsed.skipped,
            parsed.ambiguous_images
        );
    }
    Ok(parsed
        .ops
        .into_iter()
        .map(|op| {
            let is_inline_image = op.inline.is_some();
            let operator = String::from_utf8_lossy(&op.op).into_owned();
            let operands = if is_inline_image {
                Vec::new()
            } else {
                op.operands
                    .iter()
                    .map(|o| cos_to_lopdf_object(o, 0))
                    .collect()
            };
            SpannedOp {
                operator,
                operands,
                span: op.span,
                is_inline_image,
            }
        })
        .collect())
}

/// 水印检测参数
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkDetectArgs {
    #[serde(alias = "input")]
    pub input_path: String,
    /// `"standard"` 或 `"deep"`（默认 `"deep"`）
    #[serde(default = "default_detect_mode")]
    pub mode: String,
    /// 可选最大分析页数；0 或 None 表示分析全部页面
    #[serde(default)]
    pub max_pages: Option<u32>,
}

fn default_detect_mode() -> String {
    "deep".to_string()
}

/// 单个候选水印（已跨页聚类去重）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkCandidate {
    pub id: String,
    /// `"text"` | `"image"` | `"form"` | `"vector"` | `"annotation"` | `"ocg"`
    pub kind: String,
    /// `"standard"` | `"deep"`
    pub source: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail_data_url: Option<String>,
    pub position_label: String,
    /// 归一化包围盒 `[x0, y0, x1, y1]`，以左上角为原点，范围 `0.0..=1.0`
    pub bbox_norm: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    pub width_pt: f32,
    pub height_pt: f32,
    pub rotation_deg: f32,
    pub page_count: usize,
    pub total_pages: u32,
    pub occurrence_count: usize,
    pub pages: Vec<u32>,
    pub sample_pages: Vec<u32>,
    pub page_ranges: String,
    pub score: u8,
    /// `"low"` | `"medium"` | `"high"`（误删风险提示）
    pub risk_level: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlap_hint: Option<String>,
    pub default_selected: bool,
    pub reasons: Vec<String>,
}

/// 水印检测结果
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkDetectResult {
    pub input_path: String,
    pub mode: String,
    pub total_pages: u32,
    pub pages_analyzed: u32,
    pub candidates: Vec<WatermarkCandidate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scanned_pages: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_only_warning: Option<String>,
    pub has_digital_signatures: bool,
    pub warnings: Vec<String>,
}

/// 水印移除参数
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkRemoveArgs {
    #[serde(alias = "input")]
    pub input_path: String,
    #[serde(default)]
    pub output_path: Option<String>,
    #[serde(default)]
    pub output_dir: Option<String>,
    #[serde(default = "default_detect_mode")]
    pub mode: String,
    pub candidate_ids: Vec<String>,
    /// 可选 1-based 页码列表；为空或 None 表示全部页面
    #[serde(default)]
    pub pages: Option<Vec<u32>>,
}

/// 水印移除结果
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkRemoveResult {
    pub input_path: String,
    pub output_path: String,
    pub total_pages: u32,
    pub pages_modified: usize,
    pub removed_occurrences: usize,
    pub removed_candidates: usize,
    pub input_size: u64,
    pub output_size: u64,
    pub warnings: Vec<String>,
}

/// 单页移除效果预览参数
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkPreviewArgs {
    #[serde(alias = "input")]
    pub input_path: String,
    #[serde(default = "default_detect_mode")]
    pub mode: String,
    pub candidate_ids: Vec<String>,
    #[serde(default = "default_preview_page")]
    pub page: u32,
    #[serde(default = "default_preview_dpi")]
    pub dpi: u32,
}

fn default_preview_page() -> u32 {
    1
}

fn default_preview_dpi() -> u32 {
    120
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkPreviewResult {
    pub image_data_url: String,
    pub page: u32,
    pub total_pages: u32,
    pub removed_on_page: usize,
}

// ============================================================================
// 内部数据模型：解析后的文档、字体、图片、绘制观测、聚类与手术式移除目标
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DetectMode {
    Standard,
    Deep,
}

impl DetectMode {
    fn parse(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("standard") {
            Self::Standard
        } else {
            Self::Deep
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Deep => "deep",
        }
    }
}

struct LoadedPdf {
    doc: Document,
    /// qpdf 写回基准文件路径（若 lopdf 直接加载成功则为原始输入；否则为规范化临时副本）
    qpdf_base_path: PathBuf,
    _temp_guard: Option<TempPathGuard>,
}

impl LoadedPdf {
    fn open(input: &Path) -> Result<Self> {
        if !input.exists() {
            bail!("PDF 文件不存在: {}", input.display());
        }
        // 先尝试直接由 lopdf 加载（42MB PDF 通常 <0.5s，且对象 ID 与原文件一一对应）
        match Document::load(input) {
            Ok(doc) => {
                if doc.is_encrypted() || doc.trailer.get(b"Encrypt").is_ok() {
                    bail!("该 PDF 已加密，请先在「PDF 解锁」中解除加密后再进行水印检测");
                }
                return Ok(Self {
                    doc,
                    qpdf_base_path: input.to_path_buf(),
                    _temp_guard: None,
                });
            }
            Err(_) => {
                // 检查是否加密
                if let Ok(info) = super::qpdf::inspect(&input.to_string_lossy()) {
                    if info.encrypted {
                        bail!("该 PDF 已加密，请先在「PDF 解锁」中解除加密后再进行水印检测");
                    }
                }
            }
        }

        // 回退：用 qpdf 展开对象流后交由 lopdf 解析，写回也基于此结构一致文件
        let normalized = temp_named_path("docsy_wm_norm", "pdf");
        let guard = TempPathGuard::new(normalized.clone());
        let qpdf_bin = crate::external::QpdfTool.binary_path()?;
        let mut cmd = crate::external::hidden_command(&qpdf_bin);
        cmd.arg("--object-streams=disable")
            .arg(input)
            .arg(&normalized);
        let out = super::qpdf::run_cancellable("水印解析规范化", cmd)?;
        if !super::qpdf::status_is_success(&out.status) || !normalized.exists() {
            bail!(
                "无法解析 PDF 结构：{}",
                crate::external::command_failure_detail(&out)
            );
        }
        let doc = Document::load(&normalized).context("解析规范化后的 PDF 失败")?;
        if doc.is_encrypted() || doc.trailer.get(b"Encrypt").is_ok() {
            bail!("该 PDF 已加密，请先在「PDF 解锁」中解除加密后再进行水印检测");
        }
        Ok(Self {
            doc,
            qpdf_base_path: normalized,
            _temp_guard: Some(guard),
        })
    }
}

#[derive(Debug, Clone)]
struct FontDecoder {
    base_font: String,
    to_unicode: Option<ToUnicodeCMap>,
    differences: HashMap<u8, String>,
    is_mac_roman: bool,
    is_two_byte: bool,
}

impl FontDecoder {
    fn decode_bytes(&self, bytes: &[u8]) -> Option<String> {
        if bytes.is_empty() {
            return Some(String::new());
        }
        if let Some(cmap) = &self.to_unicode {
            if let Some(decoded) = cmap.decode(bytes) {
                return Some(decoded);
            }
        }
        if self.is_two_byte {
            // 无 ToUnicode 时无法安全把 CID 当 Unicode
            return None;
        }
        let mut out = String::with_capacity(bytes.len());
        for &b in bytes {
            if let Some(ch) = self.differences.get(&b) {
                out.push_str(ch);
            } else if self.is_mac_roman {
                out.push(decode_mac_roman_byte(b));
            } else {
                out.push(decode_win_ansi_byte(b));
            }
        }
        Some(out)
    }
}

#[derive(Debug, Clone)]
struct ImageFingerprint {
    width: u32,
    height: u32,
    has_smask: bool,
    content_hash: String,
    object_id: ObjectId,
}

#[derive(Debug, Clone)]
struct FormSummary {
    structural_hash: String,
    is_piece_watermark: bool,
    decoded_text: Option<String>,
    min_opacity: f32,
    first_image_id: Option<ObjectId>,
    bbox: Option<[f64; 4]>,
    matrix: [f64; 6],
    op_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum RemovalTarget {
    /// 删除单个页面内容流内的 `[start_op..=end_op]` 指令段（携带 page_id 以支持共享流 copy-on-write）
    StreamOps {
        page_id: ObjectId,
        stream_id: ObjectId,
        start_op: usize,
        end_op: usize,
        /// 是否需要在移除前保证 `q/Q` 栈净变化为 0（如 BDC..EMC 可能跨越状态）
        safe_draw_only_if_unbalanced: bool,
        /// 是否为 `BT..ET` 文本块：移除时必须保留持久化状态算子（Tf/Tr/gs/颜色等）
        preserve_text_state: bool,
    },
    /// 从页面的 `/Annots` 数组中移除某个批注对象引用
    PageAnnot {
        page_id: ObjectId,
        annot_id: ObjectId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObsKind {
    Text,
    Image,
    Form,
    Vector,
    Annotation,
    Ocg,
}

impl ObsKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
            Self::Form => "form",
            Self::Vector => "vector",
            Self::Annotation => "annotation",
            Self::Ocg => "ocg",
        }
    }

    fn default_title(self) -> &'static str {
        match self {
            Self::Text => "文字水印",
            Self::Image => "图片水印",
            Self::Form => "表单水印",
            Self::Vector => "矢量图形水印",
            Self::Annotation => "批注水印",
            Self::Ocg => "图层水印",
        }
    }
}

#[derive(Debug, Clone)]
struct Observation {
    page_num: u32,
    kind: ObsKind,
    is_standard: bool,
    standard_reason: Option<String>,
    in_header_footer_artifact: bool,
    /// 内容特征指纹（不含页码、资源名、对象编号）
    content_key: String,
    /// 位置无关的基础指纹（用于平铺水印聚类）
    base_content_key: String,
    preview_text: Option<String>,
    image_object_id: Option<ObjectId>,
    has_smask: bool,
    /// 归一化包围盒 `[x0, y0, x1, y1]`（左上角原点，0..1）
    bbox_norm: [f32; 4],
    width_pt: f32,
    height_pt: f32,
    font_size: Option<f32>,
    rotation_deg: f32,
    opacity: f32,
    blend_mode: String,
    targets: Vec<RemovalTarget>,
}

#[derive(Debug, Clone)]
struct GraphicsState {
    ctm: [f64; 6],
    fill_alpha: f32,
    stroke_alpha: f32,
    blend_mode: String,
    font_name: Option<String>,
    font_size: f64,
    text_render_mode: i64,
    q_stream_id: Option<ObjectId>,
    q_op_index: Option<usize>,
    /// 该 `q` 作用域内目前遇到的绘制事件计数（用于判断 `q ... cm /X Do Q` 是否独占）
    draw_count_in_scope: usize,
    /// 该 `q` 作用域内除了状态设置和单次 Do 之外是否包含其他复杂指令
    has_non_state_ops_before_draw: bool,
    /// 若该 `q` 作用域内仅出现一次绘制，记录其目标索引
    sole_draw_obs_index: Option<usize>,
}

impl Default for GraphicsState {
    fn default() -> Self {
        Self {
            ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            fill_alpha: 1.0,
            stroke_alpha: 1.0,
            blend_mode: "Normal".to_string(),
            font_name: None,
            font_size: 0.0,
            text_render_mode: 0,
            q_stream_id: None,
            q_op_index: None,
            draw_count_in_scope: 0,
            has_non_state_ops_before_draw: false,
            sole_draw_obs_index: None,
        }
    }
}

#[derive(Debug, Clone)]
struct ExtGStateProps {
    fill_alpha: Option<f32>,
    stroke_alpha: Option<f32>,
    blend_mode: Option<String>,
}

#[derive(Debug, Clone)]
struct MarkedContentFrame {
    tag: String,
    stream_id: ObjectId,
    start_op: usize,
    is_watermark_artifact: bool,
    is_background_artifact: bool,
    is_header_footer_artifact: bool,
    ocg_name: Option<String>,
    is_watermark_ocg: bool,
    /// 在该 BDC..EMC 内部实际采集到的真实绘制几何与文本（用于准确包围盒与预览内容）
    collected_texts: Vec<String>,
    collected_form_hashes: Vec<String>,
    collected_bbox: Option<[f32; 4]>,
    collected_font_size: Option<f32>,
    collected_rotation_deg: Option<f32>,
    collected_opacity: f32,
    collected_image_id: Option<ObjectId>,
    collected_width_pt: f32,
    collected_height_pt: f32,
}

#[derive(Debug, Clone)]
struct PageAnalysisContext {
    page_num: u32,
    page_id: ObjectId,
    media_box: [f64; 4], // [x0, y0, x1, y1]
    rotation: i64,
    stream_ids: Vec<ObjectId>,
    ext_gstates: HashMap<String, ExtGStateProps>,
    fonts: HashMap<String, ObjectId>,
    xobjects: HashMap<String, ObjectId>,
    properties: HashMap<String, Object>,
}

struct AnalysisCache {
    fonts: HashMap<ObjectId, FontDecoder>,
    images: HashMap<ObjectId, ImageFingerprint>,
    forms: HashMap<ObjectId, FormSummary>,
}

impl AnalysisCache {
    fn new() -> Self {
        Self {
            fonts: HashMap::new(),
            images: HashMap::new(),
            forms: HashMap::new(),
        }
    }
}

struct AnalyzedCluster {
    candidate: WatermarkCandidate,
    /// 该候选在每一页对应的手术式移除目标
    targets_by_page: BTreeMap<u32, Vec<RemovalTarget>>,
}

struct DocumentAnalysis {
    total_pages: u32,
    pages_analyzed: u32,
    clusters: Vec<AnalyzedCluster>,
    scanned_pages: Vec<u32>,
    scan_only_warning: Option<String>,
    warnings: Vec<String>,
}

// ============================================================================
// 公共入口函数
// ============================================================================

pub fn detect_pdf_watermarks(args: &WatermarkDetectArgs) -> Result<WatermarkDetectResult> {
    let input = Path::new(&args.input_path);
    let mode = DetectMode::parse(&args.mode);
    let loaded = LoadedPdf::open(input)?;
    let sig_info = super::signatures::inspect_signatures(input).ok();
    let has_digital_signatures = sig_info.as_ref().is_some_and(|s| s.has_signatures);

    let analysis = analyze_document(&loaded.doc, mode, args.max_pages, true)?;
    let mut warnings = analysis.warnings;
    if has_digital_signatures {
        warnings.push("该 PDF 包含电子签名/签章，移除水印后原数字签名将失效。".to_string());
    }

    Ok(WatermarkDetectResult {
        input_path: args.input_path.clone(),
        mode: mode.as_str().to_string(),
        total_pages: analysis.total_pages,
        pages_analyzed: analysis.pages_analyzed,
        candidates: analysis.clusters.into_iter().map(|c| c.candidate).collect(),
        scanned_pages: analysis.scanned_pages,
        scan_only_warning: analysis.scan_only_warning,
        has_digital_signatures,
        warnings,
    })
}

pub fn preview_pdf_watermark_removal(args: &WatermarkPreviewArgs) -> Result<WatermarkPreviewResult> {
    let input = Path::new(&args.input_path);
    if !input.exists() {
        bail!("PDF 文件不存在: {}", input.display());
    }
    let mode = DetectMode::parse(&args.mode);
    let loaded = LoadedPdf::open(input)?;
    let page_map = loaded.doc.get_pages();
    let total_pages = page_map.len() as u32;
    if total_pages == 0 {
        bail!("PDF 不包含任何页面");
    }
    let page = args.page.clamp(1, total_pages);
    let target_ids: HashSet<String> = args
        .candidate_ids
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    if target_ids.is_empty() {
        let rendered = render_pdf_page_to_png(input, page, args.dpi.clamp(72, 240))?;
        let _guard = TempPathGuard::new(rendered.clone());
        let bytes = fs::read(&rendered).context("读取预览图像失败")?;
        return Ok(WatermarkPreviewResult {
            image_data_url: format!(
                "data:image/png;base64,{}",
                general_purpose::STANDARD.encode(bytes)
            ),
            page,
            total_pages,
            removed_on_page: 0,
        });
    }

    // 针对 449 页大文件优化：仅抽取目标单页再执行同等指令级移除，预览耗时 <200ms！
    // 若用户选中的是跨页平铺候选（tiled_...），单页提取也同步匹配其基础内容键，保证效果与全量移除一致。
    let single_src = temp_named_path("docsy_wm_prev_src", "pdf");
    let _src_guard = TempPathGuard::new(single_src.clone());
    extract_single_page(&loaded.qpdf_base_path, page, &single_src)?;

    let single_loaded = LoadedPdf::open(&single_src)?;
    let analysis = analyze_document(&single_loaded.doc, mode, Some(1), false)?;

    // 同时支持按完整 ID 或按基础内容键（前缀匹配）定位单页目标，并去重防止双倍计数
    let mut single_targets = Vec::new();
    let mut seen_targets: HashSet<RemovalTarget> = HashSet::new();
    let mut matched_ids = HashSet::new();
    for cluster in &analysis.clusters {
        if target_ids.contains(&cluster.candidate.id) {
            matched_ids.insert(cluster.candidate.id.clone());
            if let Some(t) = cluster.targets_by_page.get(&1) {
                for target in t {
                    if seen_targets.insert(target.clone()) {
                        single_targets.push(target.clone());
                    }
                }
            }
        }
    }
    // 兜底：若某候选因单页聚类规则（如多页平铺 vs 单页）未命中，从完整分析的该页匹配未命中的 ID
    if matched_ids.len() < target_ids.len() {
        let single_page_map = single_loaded.doc.get_pages();
        let mut cache = AnalysisCache::new();
        let page_obs = extract_page_observations(&single_loaded.doc, &single_page_map, 1, mode, &mut cache)?;
        for obs in &page_obs.observations {
            let pos_id = build_positioned_candidate_id(obs);
            let tiled_id = build_tiled_candidate_id(obs);
            let hit_pos = target_ids.contains(&pos_id) && !matched_ids.contains(&pos_id);
            let hit_tiled = target_ids.contains(&tiled_id) && !matched_ids.contains(&tiled_id);
            if hit_pos || hit_tiled {
                for target in &obs.targets {
                    if seen_targets.insert(target.clone()) {
                        single_targets.push(target.clone());
                    }
                }
            }
        }
    }

    let removed_on_page = single_targets.len();
    let preview_pdf = if removed_on_page > 0 {
        let single_out = temp_named_path("docsy_wm_prev_out", "pdf");
        apply_removal_targets(&single_loaded, &single_targets, &single_out)?;
        single_out
    } else {
        single_src.clone()
    };
    let _out_guard = if preview_pdf != single_src {
        Some(TempPathGuard::new(preview_pdf.clone()))
    } else {
        None
    };

    let rendered = render_pdf_page_to_png(&preview_pdf, 1, args.dpi.clamp(72, 240))?;
    let _png_guard = TempPathGuard::new(rendered.clone());
    let bytes = fs::read(&rendered).context("读取去水印预览图像失败")?;

    Ok(WatermarkPreviewResult {
        image_data_url: format!(
            "data:image/png;base64,{}",
            general_purpose::STANDARD.encode(bytes)
        ),
        page,
        total_pages,
        removed_on_page,
    })
}

pub fn remove_pdf_watermarks(args: &WatermarkRemoveArgs) -> Result<WatermarkRemoveResult> {
    let input = Path::new(&args.input_path);
    if !input.exists() {
        bail!("PDF 文件不存在: {}", input.display());
    }
    let selected_ids: HashSet<String> = args
        .candidate_ids
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if selected_ids.is_empty() {
        bail!("请至少选择一个需要移除的水印候选项");
    }

    let mode = DetectMode::parse(&args.mode);
    let loaded = LoadedPdf::open(input)?;
    let input_size = fs::metadata(input).map(|m| m.len()).unwrap_or(0);

    let analysis = analyze_document(&loaded.doc, mode, None, false)?;
    let page_filter: Option<BTreeSet<u32>> = match args.pages.as_ref() {
        None => None,
        Some(list) if list.is_empty() => None,
        Some(list) => {
            let valid: BTreeSet<u32> = list
                .iter()
                .copied()
                .filter(|&p| p >= 1 && p <= analysis.total_pages)
                .collect();
            if valid.is_empty() {
                bail!(
                    "指定的页码范围无效或超出文档总页数（1-{}），未执行水印移除",
                    analysis.total_pages
                );
            }
            Some(valid)
        }
    };

    let mut all_targets = Vec::new();
    let mut pages_modified = BTreeSet::new();
    let mut removed_candidates = 0usize;

    for cluster in &analysis.clusters {
        if !selected_ids.contains(&cluster.candidate.id) {
            continue;
        }
        let mut matched_any = false;
        for (&page_num, targets) in &cluster.targets_by_page {
            if let Some(filter) = &page_filter {
                if !filter.contains(&page_num) {
                    continue;
                }
            }
            if !targets.is_empty() {
                matched_any = true;
                pages_modified.insert(page_num);
                all_targets.extend(targets.iter().cloned());
            }
        }
        if matched_any {
            removed_candidates += 1;
        }
    }

    if all_targets.is_empty() {
        bail!("在指定页码范围内未找到所选水印的可移除对象");
    }

    // 决定安全输出路径，绝不覆盖原文件
    let output_path = resolve_safe_output_path(input, args.output_path.as_deref(), args.output_dir.as_deref())?;
    if same_path(input, &output_path) {
        bail!("输出路径不能与原文件相同，避免覆盖原件");
    }
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("创建输出目录失败: {}", parent.display()))?;
        }
    }

    let sibling_tmp = sibling_temp_path(&output_path, "docsy_wm_out");
    let _tmp_guard = TempPathGuard::new(sibling_tmp.clone());

    apply_removal_targets(&loaded, &all_targets, &sibling_tmp)?;

    // 刷盘并安全替换输出文件（Windows 需以写权限打开句柄才能执行 FlushFileBuffers / sync_all）
    {
        let f = fs::OpenOptions::new()
            .write(true)
            .open(&sibling_tmp)
            .context("打开去水印临时输出文件失败")?;
        f.sync_all().context("同步去水印输出文件到磁盘失败")?;
    }
    crate::util::fs::replace_file(&sibling_tmp, &output_path)
        .context("写入去水印最终 PDF 失败")?;
    let output_size = fs::metadata(&output_path).map(|m| m.len()).unwrap_or(0);

    let mut warnings = Vec::new();
    if super::signatures::inspect_signatures(input)
        .ok()
        .is_some_and(|s| s.has_signatures)
    {
        warnings.push("原文件包含数字签名，输出副本中的签名已失效。".to_string());
    }

    Ok(WatermarkRemoveResult {
        input_path: args.input_path.clone(),
        output_path: output_path.to_string_lossy().to_string(),
        total_pages: analysis.total_pages,
        pages_modified: pages_modified.len(),
        removed_occurrences: all_targets.len(),
        removed_candidates,
        input_size,
        output_size,
        warnings,
    })
}

fn resolve_safe_output_path(
    input: &Path,
    explicit_output: Option<&str>,
    output_dir: Option<&str>,
) -> Result<PathBuf> {
    if let Some(raw) = explicit_output.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(raw));
    }
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("output");
    let base_dir = output_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| input.parent().unwrap_or_else(|| Path::new(".")).to_path_buf());
    let candidate = base_dir.join(format!("{stem}_去水印.pdf"));
    if !candidate.exists() && !same_path(input, &candidate) {
        return Ok(candidate);
    }
    Ok(unique_output_path(&base_dir, &format!("{stem}_去水印"), "pdf"))
}

// ============================================================================
// 文档分析、页面解析与跨页聚类评分
// ============================================================================

struct PageObsResult {
    observations: Vec<Observation>,
    looks_like_full_page_scan: bool,
}

fn analyze_document(
    doc: &Document,
    mode: DetectMode,
    max_pages: Option<u32>,
    generate_thumbnails: bool,
) -> Result<DocumentAnalysis> {
    let page_map = doc.get_pages();
    let total_pages = page_map.len() as u32;
    if total_pages == 0 {
        bail!("PDF 不包含任何页面");
    }
    let limit = match max_pages {
        Some(n) if n > 0 => n.min(total_pages),
        _ => total_pages,
    };

    let mut cache = AnalysisCache::new();
    let mut all_observations: Vec<Observation> = Vec::new();
    let mut scanned_pages_set = BTreeSet::new();
    let mut warnings = Vec::new();

    for page_num in 1..=limit {
        crate::operations::check_current_cancelled()?;
        match extract_page_observations(doc, &page_map, page_num, mode, &mut cache) {
            Ok(res) => {
                if res.looks_like_full_page_scan {
                    scanned_pages_set.insert(page_num);
                }
                all_observations.extend(res.observations);
            }
            Err(err) => {
                if warnings.len() < 5 {
                    warnings.push(format!("第 {page_num} 页解析跳过：{err}"));
                }
            }
        }
    }

    let clusters = cluster_and_score_observations(
        doc,
        all_observations,
        limit,
        total_pages,
        mode,
        generate_thumbnails,
    );

    let scanned_pages: Vec<u32> = scanned_pages_set.iter().copied().collect();
    let scan_ratio = scanned_pages.len() as f32 / limit.max(1) as f32;
    let scan_range_text = format_page_ranges(&scanned_pages_set);

    let scan_only_warning = if !scanned_pages.is_empty() && clusters.is_empty() && scan_ratio >= 0.5 {
        Some(format!(
            "该文档主要为扫描图片页面（第 {scan_range_text} 页，共 {} 页），未检测到可分离的对象级水印。若画面中存在已烧录进扫描图的水印，无法通过无损指令移除。",
            scanned_pages.len()
        ))
    } else if !scanned_pages.is_empty() && !clusters.is_empty() {
        Some(format!(
            "第 {scan_range_text} 页（共 {} 页）为扫描图片页，其中烧录在图像底图里的印记无法通过无损对象级移除；其余页面检出的独立水印可正常无损清除。",
            scanned_pages.len()
        ))
    } else if !scanned_pages.is_empty() && clusters.is_empty() {
        Some(format!(
            "未检测到可分离的对象级水印；其中第 {scan_range_text} 页为扫描图片页，若含烧录水印无法无损分离。"
        ))
    } else {
        None
    };

    Ok(DocumentAnalysis {
        total_pages,
        pages_analyzed: limit,
        clusters,
        scanned_pages,
        scan_only_warning,
        warnings,
    })
}

fn is_pure_q_wrapper_state_op(op: &str) -> bool {
    matches!(
        op,
        "cm" | "gs"
            | "w"
            | "J"
            | "j"
            | "M"
            | "d"
            | "ri"
            | "i"
            | "CS"
            | "cs"
            | "SC"
            | "SCN"
            | "sc"
            | "scn"
            | "G"
            | "g"
            | "RG"
            | "rg"
            | "K"
            | "k"
    )
}

fn extract_page_observations(
    doc: &Document,
    page_map: &BTreeMap<u32, ObjectId>,
    page_num: u32,
    mode: DetectMode,
    cache: &mut AnalysisCache,
) -> Result<PageObsResult> {
    let Some(&page_id) = page_map.get(&page_num) else {
        bail!("找不到第 {page_num} 页");
    };
    let page_dict = doc.get_dictionary(page_id).context("读取页面字典失败")?;
    let media_box = resolve_page_box(doc, page_id).unwrap_or([0.0, 0.0, 595.0, 842.0]);
    let rotation = resolve_page_rotation(doc, page_id);
    let raw_page_w = (media_box[2] - media_box[0]).abs().max(1.0);
    let raw_page_h = (media_box[3] - media_box[1]).abs().max(1.0);
    let (page_w, page_h) = if rotation.rem_euclid(180) == 90 {
        (raw_page_h, raw_page_w)
    } else {
        (raw_page_w, raw_page_h)
    };

    let resources = resolve_page_resources(doc, page_id);
    let ext_gstates = extract_ext_gstates(doc, &resources);
    let fonts = extract_named_refs(doc, &resources, b"Font");
    let xobjects = extract_named_refs(doc, &resources, b"XObject");
    let properties = extract_properties(doc, &resources);
    let stream_ids = collect_page_content_stream_ids(doc, page_dict);

    let ctx = PageAnalysisContext {
        page_num,
        page_id,
        media_box,
        rotation,
        stream_ids,
        ext_gstates,
        fonts,
        xobjects,
        properties,
    };

    let mut observations = Vec::new();
    let mut full_page_opaque_images = 0usize;
    let mut non_watermark_text_ops = 0usize;

    // 1. 标准检测：页面批注（/Subtype /Watermark 以及重复盖章 Stamp）
    extract_annotation_observations(doc, &ctx, page_dict, mode, &mut observations);

    // 2. 解析页面内容流（将多个 /Contents 流按顺序视作连续图形状态机，同时保留各自的 stream_id & op_index）
    let mut gstate = GraphicsState::default();
    let mut gstack: Vec<GraphicsState> = Vec::new();
    let mut mc_stack: Vec<MarkedContentFrame> = Vec::new();

    for &stream_id in &ctx.stream_ids {
        let Ok(stream_obj) = doc.get_object(stream_id) else {
            continue;
        };
        let Ok(stream) = stream_obj.as_stream() else {
            continue;
        };
        let Ok(raw_bytes) = decode_stream_bytes(stream) else {
            continue;
        };
        let Ok(ops) = parse_content_stream(&raw_bytes, false) else {
            continue;
        };

        let mut in_text = false;
        let mut text_start_op = 0usize;
        let mut text_matrix = [1.0_f64, 0.0, 0.0, 1.0, 0.0, 0.0];
        let mut text_line_matrix = [1.0_f64, 0.0, 0.0, 1.0, 0.0, 0.0];
        let mut text_leading = 0.0_f64;
        let mut text_chunks: Vec<String> = Vec::new();
        let mut text_raw_bytes: Vec<u8> = Vec::new();
        let mut text_had_show = false;
        let mut text_first_pos: Option<[f64; 6]> = None;
        let mut text_font_size = 0.0_f64;
        let mut text_base_font = String::new();
        let mut text_opacity = 1.0_f32;
        let mut text_blend = "Normal".to_string();

        // 矢量路径追踪
        let mut path_start_op: Option<usize> = None;
        let mut path_points: Vec<(f64, f64)> = Vec::new();
        let mut path_ops_sig: Vec<String> = Vec::new();
        let mut path_is_clip = false;

        for (op_idx, op) in ops.iter().enumerate() {
            if op.is_inline_image {
                gstate.draw_count_in_scope += 1;
                gstate.has_non_state_ops_before_draw = true;
                continue;
            }
            match op.operator.as_str() {
                "q" => {
                    gstack.push(gstate.clone());
                    gstate.q_stream_id = Some(stream_id);
                    gstate.q_op_index = Some(op_idx);
                    gstate.draw_count_in_scope = 0;
                    gstate.has_non_state_ops_before_draw = false;
                    gstate.sole_draw_obs_index = None;
                }
                "Q" => {
                    // 仅当最内层 `q..Q` 位于同一内容流且除目标单次 Do 外严格只含纯图形状态设置算子时才扩展，
                    // 严禁把 Tr 3 隐形 OCR 层、BMC/BDC/EMC、内层 sh 渐变或内联图像卷入删除范围！
                    if gstate.q_stream_id == Some(stream_id)
                        && gstate.draw_count_in_scope == 1
                        && !gstate.has_non_state_ops_before_draw
                    {
                        if let (Some(q_start), Some(obs_i)) =
                            (gstate.q_op_index, gstate.sole_draw_obs_index)
                        {
                            if q_start < op_idx {
                                if let Some(obs) = observations.get_mut(obs_i) {
                                    if matches!(obs.kind, ObsKind::Image | ObsKind::Form)
                                        && obs.targets.len() == 1
                                    {
                                        if let RemovalTarget::StreamOps {
                                            stream_id: tgt_stream,
                                            start_op: do_idx,
                                            end_op: do_end,
                                            ..
                                        } = obs.targets[0]
                                        {
                                            let all_inner_pure_state = tgt_stream == stream_id
                                                && do_idx == do_end
                                                && do_idx > q_start
                                                && do_idx < op_idx
                                                && ((q_start + 1)..op_idx).all(|k| {
                                                    k == do_idx
                                                        || (!ops[k].is_inline_image
                                                            && is_pure_q_wrapper_state_op(&ops[k].operator))
                                                });
                                            if all_inner_pure_state {
                                                obs.targets[0] = RemovalTarget::StreamOps {
                                                    page_id,
                                                    stream_id,
                                                    start_op: q_start,
                                                    end_op: op_idx,
                                                    safe_draw_only_if_unbalanced: false,
                                                    preserve_text_state: false,
                                                };
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let scope_draws = gstate.draw_count_in_scope;
                    let scope_has_non_state = gstate.has_non_state_ops_before_draw;
                    if let Some(prev) = gstack.pop() {
                        gstate = prev;
                        gstate.draw_count_in_scope += scope_draws;
                        gstate.has_non_state_ops_before_draw |= scope_has_non_state;
                    } else {
                        gstate = GraphicsState::default();
                    }
                }
                "cm" => {
                    if let Some(m) = parse_matrix_operands(&op.operands) {
                        gstate.ctm = mul_matrix(m, gstate.ctm);
                    }
                }
                "gs" => {
                    if let Some(name) = op.operands.first().and_then(obj_name_str) {
                        if let Some(props) = ctx.ext_gstates.get(name) {
                            if let Some(ca) = props.fill_alpha {
                                gstate.fill_alpha = ca;
                            }
                            if let Some(ca) = props.stroke_alpha {
                                gstate.stroke_alpha = ca;
                            }
                            if let Some(bm) = &props.blend_mode {
                                gstate.blend_mode = bm.clone();
                            }
                        }
                    }
                }
                "BMC" | "BDC" => {
                    gstate.has_non_state_ops_before_draw = true;
                    let tag = op
                        .operands
                        .first()
                        .and_then(obj_name_str)
                        .unwrap_or("")
                        .to_string();
                    let frame = build_marked_content_frame(
                        doc,
                        &ctx,
                        &tag,
                        op.operands.get(1),
                        stream_id,
                        op_idx,
                    );
                    mc_stack.push(frame);
                }
                "EMC" => {
                    gstate.has_non_state_ops_before_draw = true;
                    if let Some(frame) = mc_stack.pop() {
                        if frame.stream_id == stream_id
                            && frame.start_op <= op_idx
                            && op_idx < ops.len()
                            && (frame.is_watermark_artifact
                                || frame.is_watermark_ocg
                                || (mode == DetectMode::Deep && frame.is_background_artifact))
                        {
                            let is_std = frame.is_watermark_artifact || frame.is_watermark_ocg;
                            let combined_text = frame.collected_texts.join(" ").trim().to_string();
                            let (kind, reason, text) = if frame.is_watermark_ocg {
                                let label = frame.ocg_name.clone().unwrap_or_else(|| "Watermark".to_string());
                                let preview = if !combined_text.is_empty() {
                                    Some(truncate_chars(&combined_text, 96))
                                } else {
                                    Some(label.clone())
                                };
                                (
                                    ObsKind::Ocg,
                                    Some(format!("标准可选内容图层（OCG: {label}）")),
                                    preview,
                                )
                            } else if frame.is_background_artifact && !is_std {
                                (
                                    ObsKind::Form,
                                    None,
                                    if combined_text.is_empty() {
                                        Some("背景 Artifact 块（/Type /Background）".to_string())
                                    } else {
                                        Some(truncate_chars(&combined_text, 96))
                                    },
                                )
                            } else if !frame.collected_form_hashes.is_empty() && combined_text.is_empty() && frame.collected_image_id.is_none() {
                                (
                                    ObsKind::Form,
                                    Some("标准 Artifact 表单水印（/Subtype /Watermark）".to_string()),
                                    None,
                                )
                            } else if frame.collected_image_id.is_some() && combined_text.is_empty() {
                                (
                                    ObsKind::Image,
                                    Some("标准 Artifact 图片水印（/Subtype /Watermark）".to_string()),
                                    None,
                                )
                            } else {
                                (
                                    ObsKind::Text,
                                    Some("标准 Artifact 水印标记（/Subtype /Watermark）".to_string()),
                                    if combined_text.is_empty() {
                                        None
                                    } else {
                                        Some(truncate_chars(&combined_text, 96))
                                    },
                                )
                            };
                            let text_pattern = normalize_standard_watermark_pattern(&combined_text);
                            let form_hashes = frame.collected_form_hashes.join(",");
                            let sig = sha256_hex(
                                format!(
                                    "std:{}:{}:{}:{}:{}:{}",
                                    frame.tag,
                                    frame.ocg_name.as_deref().unwrap_or(""),
                                    text_pattern,
                                    form_hashes,
                                    if is_std { "wm" } else { "bg" },
                                    normalize_ops_signature(&ops[frame.start_op..=op_idx])
                                )
                                .as_bytes(),
                            );
                            let bbox_norm = frame.collected_bbox.unwrap_or([0.05, 0.05, 0.95, 0.95]);
                            let width_pt = if frame.collected_width_pt > 0.0 {
                                frame.collected_width_pt
                            } else {
                                ((bbox_norm[2] - bbox_norm[0]) as f64 * page_w) as f32
                            };
                            let height_pt = if frame.collected_height_pt > 0.0 {
                                frame.collected_height_pt
                            } else {
                                ((bbox_norm[3] - bbox_norm[1]) as f64 * page_h) as f32
                            };
                            observations.push(Observation {
                                page_num,
                                kind,
                                is_standard: is_std,
                                standard_reason: reason,
                                in_header_footer_artifact: false,
                                content_key: format!("std:{sig}"),
                                base_content_key: format!("std:{sig}"),
                                preview_text: text,
                                image_object_id: frame.collected_image_id,
                                has_smask: false,
                                bbox_norm,
                                width_pt,
                                height_pt,
                                font_size: frame.collected_font_size,
                                rotation_deg: frame.collected_rotation_deg.unwrap_or(0.0),
                                opacity: frame.collected_opacity.min(gstate.fill_alpha.min(gstate.stroke_alpha)),
                                blend_mode: gstate.blend_mode.clone(),
                                targets: vec![RemovalTarget::StreamOps {
                                    page_id,
                                    stream_id,
                                    start_op: frame.start_op,
                                    end_op: op_idx,
                                    safe_draw_only_if_unbalanced: true,
                                    preserve_text_state: false,
                                }],
                            });
                        }
                    }
                }
                "Tr" => {
                    if let Some(m) = op.operands.first().and_then(|o| o.as_i64().ok()) {
                        gstate.text_render_mode = m;
                    }
                }
                "BT" => {
                    gstate.has_non_state_ops_before_draw = true;
                    in_text = true;
                    text_start_op = op_idx;
                    text_matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                    text_line_matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                    text_leading = 0.0;
                    text_chunks.clear();
                    text_raw_bytes.clear();
                    text_had_show = false;
                    text_first_pos = None;
                    text_font_size = gstate.font_size;
                    text_base_font.clear();
                    text_opacity = gstate.fill_alpha.min(gstate.stroke_alpha);
                    text_blend = gstate.blend_mode.clone();
                }
                "ET" if in_text => {
                    in_text = false;
                    let is_invisible_ocr = gstate.text_render_mode == 3;
                    if text_had_show {
                        gstate.draw_count_in_scope += 1;
                    }
                    let in_std_mc = mc_stack
                        .iter()
                        .any(|f| f.is_watermark_artifact || f.is_watermark_ocg || f.is_background_artifact);
                    if text_had_show && !in_std_mc && !is_invisible_ocr {
                        non_watermark_text_ops += 1;
                    }
                    if text_had_show && !is_invisible_ocr {
                        let decoded = text_chunks.join("").trim().to_string();
                        if !decoded.is_empty() || !text_raw_bytes.is_empty() {
                            let eff_m = mul_matrix(
                                text_first_pos.unwrap_or(text_matrix),
                                gstate.ctm,
                            );
                            let scale_x = eff_m[0].hypot(eff_m[1]);
                            let scale_y = eff_m[2].hypot(eff_m[3]);
                            let eff_font_size = (text_font_size.abs().max(1.0)
                                * scale_y.max(scale_x).max(0.01))
                                as f32;
                            let rot_deg = eff_m[1].atan2(eff_m[0]).to_degrees() as f32;

                            // 按中英文字符宽度与页面对角线长度精确估算文本包围盒（支持横向、斜向及 90°/-90° 竖排）
                            let max_span = raw_page_w.hypot(raw_page_h);
                            let est_w = estimate_text_advance_pt(&decoded, text_raw_bytes.len(), eff_font_size as f64)
                                .clamp(eff_font_size as f64, max_span);
                            let est_h = (eff_font_size as f64 * 1.25).clamp(5.0, max_span);
                            let rad = (rot_deg as f64).to_radians();
                            let (cos_r, sin_r) = (rad.cos(), rad.sin());
                            let desc = eff_font_size as f64 * 0.22;
                            let asc = eff_font_size as f64 * 0.98;
                            let corners = [
                                (eff_m[4] + desc * sin_r, eff_m[5] - desc * cos_r),
                                (eff_m[4] + est_w * cos_r + desc * sin_r, eff_m[5] + est_w * sin_r - desc * cos_r),
                                (eff_m[4] - asc * sin_r, eff_m[5] + asc * cos_r),
                                (
                                    eff_m[4] + est_w * cos_r - asc * sin_r,
                                    eff_m[5] + est_w * sin_r + asc * cos_r,
                                ),
                            ];
                            let bbox_norm = corners_to_norm_bbox_rotated(&corners, media_box, ctx.rotation);

                            // 若位于标准 Watermark/Background BDC..EMC 内，将真实几何与文本回填到外层帧
                            if in_std_mc {
                                for frame in mc_stack.iter_mut().rev() {
                                    if frame.is_watermark_artifact
                                        || frame.is_watermark_ocg
                                        || frame.is_background_artifact
                                    {
                                        if !decoded.is_empty() {
                                            frame.collected_texts.push(decoded.clone());
                                        }
                                        frame.collected_bbox = Some(match frame.collected_bbox {
                                            Some(prev) => union_bbox(prev, bbox_norm),
                                            None => bbox_norm,
                                        });
                                        if frame.collected_font_size.is_none() {
                                            frame.collected_font_size = Some(eff_font_size);
                                        }
                                        if frame.collected_rotation_deg.is_none() {
                                            frame.collected_rotation_deg = Some(normalize_angle_deg(rot_deg));
                                        }
                                        frame.collected_opacity = frame.collected_opacity.min(text_opacity);
                                        frame.collected_width_pt = frame.collected_width_pt.max(est_w as f32);
                                        frame.collected_height_pt = frame.collected_height_pt.max(est_h as f32);
                                        break;
                                    }
                                }
                            } else if mode == DetectMode::Deep {
                                let in_hf = mc_stack.iter().any(|f| f.is_header_footer_artifact);

                                let norm_text = normalize_watermark_text(&decoded);
                                let base_key = if !norm_text.is_empty() {
                                    format!("txt:{}", sha256_hex(norm_text.as_bytes()))
                                } else {
                                    let mut h = Sha256::new();
                                    h.update(text_base_font.as_bytes());
                                    h.update(b":");
                                    h.update(&text_raw_bytes);
                                    format!("rawtxt:{}", hex_prefix(&h.finalize(), 16))
                                };

                                observations.push(Observation {
                                    page_num,
                                    kind: ObsKind::Text,
                                    is_standard: false,
                                    standard_reason: None,
                                    in_header_footer_artifact: in_hf,
                                    content_key: base_key.clone(),
                                    base_content_key: base_key,
                                    preview_text: if decoded.is_empty() {
                                        Some(format!("[字体 {} 文本]", text_base_font))
                                    } else {
                                        Some(truncate_chars(&decoded, 96))
                                    },
                                    image_object_id: None,
                                    has_smask: false,
                                    bbox_norm,
                                    width_pt: est_w as f32,
                                    height_pt: est_h as f32,
                                    font_size: Some(eff_font_size),
                                    rotation_deg: normalize_angle_deg(rot_deg),
                                    opacity: text_opacity,
                                    blend_mode: text_blend.clone(),
                                    targets: vec![RemovalTarget::StreamOps {
                                        page_id,
                                        stream_id,
                                        start_op: text_start_op,
                                        end_op: op_idx,
                                        safe_draw_only_if_unbalanced: false,
                                        preserve_text_state: true,
                                    }],
                                });
                            }
                        }
                    }
                }
                "Tf" => {
                    if let Some(name) = op.operands.first().and_then(obj_name_str) {
                        gstate.font_name = Some(name.to_string());
                    }
                    if let Some(sz) = op.operands.get(1).and_then(obj_f64) {
                        gstate.font_size = sz;
                        if in_text {
                            text_font_size = sz;
                        }
                    }
                }
                "Tm" if in_text => {
                    if let Some(m) = parse_matrix_operands(&op.operands) {
                        text_matrix = m;
                        text_line_matrix = m;
                    }
                }
                "Td" | "TD" if in_text => {
                    if let (Some(tx), Some(ty)) = (
                        op.operands.first().and_then(obj_f64),
                        op.operands.get(1).and_then(obj_f64),
                    ) {
                        if op.operator == "TD" {
                            text_leading = -ty;
                        }
                        text_line_matrix = mul_matrix([1.0, 0.0, 0.0, 1.0, tx, ty], text_line_matrix);
                        text_matrix = text_line_matrix;
                    }
                }
                "TL" if in_text => {
                    if let Some(tl) = op.operands.first().and_then(obj_f64) {
                        text_leading = tl;
                    }
                }
                "T*" if in_text => {
                    text_line_matrix = mul_matrix([1.0, 0.0, 0.0, 1.0, 0.0, -text_leading], text_line_matrix);
                    text_matrix = text_line_matrix;
                }
                "Tj" | "TJ" | "'" | "\"" if in_text => {
                    if op.operator == "'" || op.operator == "\"" {
                        text_line_matrix = mul_matrix([1.0, 0.0, 0.0, 1.0, 0.0, -text_leading], text_line_matrix);
                        text_matrix = text_line_matrix;
                    }
                    if text_first_pos.is_none() {
                        text_first_pos = Some(text_matrix);
                    }
                    text_opacity = text_opacity.min(gstate.fill_alpha.min(gstate.stroke_alpha));
                    if text_font_size == 0.0 {
                        text_font_size = gstate.font_size;
                    }
                    let font_decoder = gstate
                        .font_name
                        .as_deref()
                        .and_then(|n| ctx.fonts.get(n))
                        .map(|&fid| get_or_build_font_decoder(doc, fid, cache));
                    if let Some(fd) = &font_decoder {
                        if text_base_font.is_empty() {
                            text_base_font = fd.base_font.clone();
                        }
                    }
                    collect_text_from_op(op, font_decoder.as_ref(), &mut text_chunks, &mut text_raw_bytes);
                    text_had_show = true;
                }
                "Do" => {
                    let Some(xname) = op.operands.first().and_then(obj_name_str) else {
                        continue;
                    };
                    let Some(&xobj_id) = ctx.xobjects.get(xname) else {
                        continue;
                    };
                    let in_std_mc = mc_stack
                        .iter()
                        .any(|f| f.is_watermark_artifact || f.is_watermark_ocg || f.is_background_artifact);
                    let in_hf = mc_stack.iter().any(|f| f.is_header_footer_artifact);

                    let Ok(stream) = doc.get_object(xobj_id).and_then(Object::as_stream) else {
                        continue;
                    };
                    let subtype = stream
                        .dict
                        .get(b"Subtype")
                        .ok()
                        .and_then(obj_name_str)
                        .unwrap_or("");

                    if subtype == "Image" {
                        let fp = get_or_build_image_fingerprint(doc, xobj_id, stream, cache);
                        let corners = [
                            transform_point(gstate.ctm, 0.0, 0.0),
                            transform_point(gstate.ctm, 1.0, 0.0),
                            transform_point(gstate.ctm, 1.0, 1.0),
                            transform_point(gstate.ctm, 0.0, 1.0),
                        ];
                        let bbox_norm = corners_to_norm_bbox_rotated(&corners, media_box, ctx.rotation);
                        let w_pt = gstate.ctm[0].hypot(gstate.ctm[1]) as f32;
                        let h_pt = gstate.ctm[2].hypot(gstate.ctm[3]) as f32;
                        let rot_deg = normalize_angle_deg(gstate.ctm[1].atan2(gstate.ctm[0]).to_degrees() as f32);
                        let opacity = gstate.fill_alpha.min(gstate.stroke_alpha);
                        let coverage_w = bbox_norm[2] - bbox_norm[0];
                        let coverage_h = bbox_norm[3] - bbox_norm[1];

                        // 全页不透明扫描底图直接排除并记数，防止误删扫描页正文
                        if coverage_w >= 0.85 && coverage_h >= 0.85 && opacity >= 0.98 && !fp.has_smask {
                            full_page_opaque_images += 1;
                            gstate.draw_count_in_scope += 1;
                            continue;
                        }

                        gstate.draw_count_in_scope += 1;
                        if in_std_mc {
                            for frame in mc_stack.iter_mut().rev() {
                                if frame.is_watermark_artifact
                                    || frame.is_watermark_ocg
                                    || frame.is_background_artifact
                                {
                                    frame.collected_bbox = Some(match frame.collected_bbox {
                                        Some(prev) => union_bbox(prev, bbox_norm),
                                        None => bbox_norm,
                                    });
                                    if frame.collected_image_id.is_none() {
                                        frame.collected_image_id = Some(fp.object_id);
                                    }
                                    frame.collected_opacity = frame.collected_opacity.min(opacity);
                                    frame.collected_width_pt = frame.collected_width_pt.max(w_pt);
                                    frame.collected_height_pt = frame.collected_height_pt.max(h_pt);
                                    break;
                                }
                            }
                        } else if mode == DetectMode::Deep {
                            let obs_idx = observations.len();
                            let key = format!("img:{}", fp.content_hash);
                            observations.push(Observation {
                                page_num,
                                kind: ObsKind::Image,
                                is_standard: false,
                                standard_reason: None,
                                in_header_footer_artifact: in_hf,
                                content_key: key.clone(),
                                base_content_key: key,
                                preview_text: Some(format!("{}×{} px", fp.width, fp.height)),
                                image_object_id: Some(fp.object_id),
                                has_smask: fp.has_smask,
                                bbox_norm,
                                width_pt: w_pt,
                                height_pt: h_pt,
                                font_size: None,
                                rotation_deg: rot_deg,
                                opacity,
                                blend_mode: gstate.blend_mode.clone(),
                                targets: vec![RemovalTarget::StreamOps {
                                    page_id,
                                    stream_id,
                                    start_op: op_idx,
                                    end_op: op_idx,
                                    safe_draw_only_if_unbalanced: false,
                                    preserve_text_state: false,
                                }],
                            });
                            if gstate.draw_count_in_scope == 1 {
                                gstate.sole_draw_obs_index = Some(obs_idx);
                            }
                        }
                    } else if subtype == "Form" {
                        let summary = get_or_build_form_summary(doc, xobj_id, stream, cache);
                        let combined = mul_matrix(summary.matrix, gstate.ctm);
                        let fb = summary.bbox.unwrap_or([0.0, 0.0, raw_page_w, raw_page_h]);
                        let corners = [
                            transform_point(combined, fb[0], fb[1]),
                            transform_point(combined, fb[2], fb[1]),
                            transform_point(combined, fb[2], fb[3]),
                            transform_point(combined, fb[0], fb[3]),
                        ];
                        let bbox_norm = corners_to_norm_bbox_rotated(&corners, media_box, ctx.rotation);
                        let w_pt = ((fb[2] - fb[0]).abs() * combined[0].hypot(combined[1])) as f32;
                        let h_pt = ((fb[3] - fb[1]).abs() * combined[2].hypot(combined[3])) as f32;
                        let rot_deg = normalize_angle_deg(combined[1].atan2(combined[0]).to_degrees() as f32);
                        let outer_opacity = gstate.fill_alpha.min(gstate.stroke_alpha);
                        let opacity = outer_opacity.min(summary.min_opacity);
                        let coverage = (bbox_norm[2] - bbox_norm[0]) * (bbox_norm[3] - bbox_norm[1]);

                        gstate.draw_count_in_scope += 1;

                        // 若位于标准 Watermark/OCG/Background BDC..EMC 内，将 Form 的真实内容与指纹回填到外层帧
                        if in_std_mc {
                            for frame in mc_stack.iter_mut().rev() {
                                if frame.is_watermark_artifact
                                    || frame.is_watermark_ocg
                                    || frame.is_background_artifact
                                {
                                    if let Some(txt) = &summary.decoded_text {
                                        if !txt.is_empty() {
                                            frame.collected_texts.push(txt.clone());
                                        }
                                    }
                                    frame.collected_form_hashes.push(summary.structural_hash.clone());
                                    frame.collected_bbox = Some(match frame.collected_bbox {
                                        Some(prev) => union_bbox(prev, bbox_norm),
                                        None => bbox_norm,
                                    });
                                    if frame.collected_image_id.is_none() {
                                        frame.collected_image_id = summary.first_image_id;
                                    }
                                    if frame.collected_rotation_deg.is_none() {
                                        frame.collected_rotation_deg = Some(rot_deg);
                                    }
                                    frame.collected_opacity = frame.collected_opacity.min(opacity);
                                    frame.collected_width_pt = frame.collected_width_pt.max(w_pt);
                                    frame.collected_height_pt = frame.collected_height_pt.max(h_pt);
                                    break;
                                }
                            }
                            continue;
                        }

                        // 跳过全页正文包装型 Form（如 InDesign/Word 导出的 /Fm0）：
                        // 必须按外层 outer_opacity 判定，绝不能因为正文 Form 内部含局部半透明阴影/高亮就被误判为整页水印！
                        let is_body_wrapper = !summary.is_piece_watermark
                            && coverage >= 0.70
                            && outer_opacity >= 0.95
                            && rot_deg.abs() < 5.0
                            && gstate.blend_mode == "Normal"
                            && (summary.op_count > 12 || summary.decoded_text.is_none());

                        if !is_body_wrapper
                            && (summary.is_piece_watermark || mode == DetectMode::Deep)
                        {
                            let obs_idx = observations.len();
                            let key = format!("frm:{}", summary.structural_hash);
                            observations.push(Observation {
                                page_num,
                                kind: ObsKind::Form,
                                is_standard: summary.is_piece_watermark,
                                standard_reason: summary
                                    .is_piece_watermark
                                    .then(|| "标准 Acrobat 水印表单（/PieceInfo Watermark）".to_string()),
                                in_header_footer_artifact: in_hf,
                                content_key: key.clone(),
                                base_content_key: key,
                                preview_text: summary.decoded_text.clone(),
                                image_object_id: summary.first_image_id,
                                has_smask: false,
                                bbox_norm,
                                width_pt: w_pt,
                                height_pt: h_pt,
                                font_size: None,
                                rotation_deg: rot_deg,
                                opacity,
                                blend_mode: gstate.blend_mode.clone(),
                                targets: vec![RemovalTarget::StreamOps {
                                    page_id,
                                    stream_id,
                                    start_op: op_idx,
                                    end_op: op_idx,
                                    safe_draw_only_if_unbalanced: false,
                                    preserve_text_state: false,
                                }],
                            });
                            if gstate.draw_count_in_scope == 1 {
                                gstate.sole_draw_obs_index = Some(obs_idx);
                            }
                        }
                    }
                }
                // 矢量路径构造操作符
                "m" | "l" | "c" | "v" | "y" | "h" | "re" => {
                    gstate.has_non_state_ops_before_draw = true;
                    if path_start_op.is_none() {
                        path_start_op = Some(op_idx);
                        path_points.clear();
                        path_ops_sig.clear();
                        path_is_clip = false;
                    }
                    collect_path_points(op, gstate.ctm, &mut path_points, &mut path_ops_sig);
                }
                "W" | "W*" => {
                    gstate.has_non_state_ops_before_draw = true;
                    path_is_clip = true;
                }
                "n" => {
                    gstate.has_non_state_ops_before_draw = true;
                    path_start_op = None;
                    path_points.clear();
                    path_ops_sig.clear();
                    path_is_clip = false;
                }
                "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                    let start = path_start_op.take();
                    gstate.draw_count_in_scope += 1;
                    gstate.has_non_state_ops_before_draw = true;
                    let in_std_mc = mc_stack
                        .iter()
                        .any(|f| f.is_watermark_artifact || f.is_watermark_ocg || f.is_background_artifact);
                    let in_hf = mc_stack.iter().any(|f| f.is_header_footer_artifact);
                    if mode == DetectMode::Deep
                        && !in_std_mc
                        && !path_is_clip
                        && path_points.len() >= 2
                    {
                        if let Some(p_start) = start {
                            let opacity = gstate.fill_alpha.min(gstate.stroke_alpha);
                            let bbox_norm = corners_to_norm_bbox_rotated(&path_points, media_box, ctx.rotation);
                            let w_pt = ((bbox_norm[2] - bbox_norm[0]) as f64 * page_w) as f32;
                            let h_pt = ((bbox_norm[3] - bbox_norm[1]) as f64 * page_h) as f32;
                            // 只收集具有非平凡几何形态或半透明特征的矢量图形，跳过普通细横线/页框
                            let is_trivial_rule = (w_pt < 3.0 || h_pt < 3.0) && opacity >= 0.95;
                            let is_interesting_vector = !is_trivial_rule
                                && (opacity < 0.92
                                    || path_ops_sig.len() >= 4
                                    || gstate.blend_mode != "Normal");
                            if is_interesting_vector {
                                // 纳入量化尺寸与路径形态，避免不同表格底色/文本荧光高亮碰撞为同一候选
                                let sig = sha256_hex(
                                    format!(
                                        "{}:{}:{}x{}",
                                        path_ops_sig.join(";"),
                                        op.operator,
                                        (w_pt / 8.0).round() as i32,
                                        (h_pt / 8.0).round() as i32
                                    )
                                    .as_bytes(),
                                );
                                let key = format!("vec:{sig}");
                                observations.push(Observation {
                                    page_num,
                                    kind: ObsKind::Vector,
                                    is_standard: false,
                                    standard_reason: None,
                                    in_header_footer_artifact: in_hf,
                                    content_key: key.clone(),
                                    base_content_key: key,
                                    preview_text: Some(format!(
                                        "矢量路径（{} 段，{:.0}×{:.0} pt）",
                                        path_ops_sig.len(),
                                        w_pt,
                                        h_pt
                                    )),
                                    image_object_id: None,
                                    has_smask: false,
                                    bbox_norm,
                                    width_pt: w_pt,
                                    height_pt: h_pt,
                                    font_size: None,
                                    rotation_deg: 0.0,
                                    opacity,
                                    blend_mode: gstate.blend_mode.clone(),
                                    targets: vec![RemovalTarget::StreamOps {
                                        page_id,
                                        stream_id,
                                        start_op: p_start,
                                        end_op: op_idx,
                                        safe_draw_only_if_unbalanced: false,
                                        preserve_text_state: false,
                                    }],
                                });
                            }
                        }
                    }
                    path_points.clear();
                    path_ops_sig.clear();
                    path_is_clip = false;
                }
                "sh" => {
                    gstate.draw_count_in_scope += 1;
                    gstate.has_non_state_ops_before_draw = true;
                }
                _ => {
                    if !in_text
                        && !matches!(
                            op.operator.as_str(),
                            "w" | "J" | "j" | "M" | "d" | "ri" | "i" | "CS" | "cs" | "SC" | "SCN"
                                | "sc" | "scn" | "G" | "g" | "RG" | "rg" | "K" | "k" | "Tc" | "Tw"
                                | "Tz" | "Tr" | "Ts"
                        )
                    {
                        gstate.has_non_state_ops_before_draw = true;
                    }
                }
            }
        }
    }

    let looks_like_full_page_scan = full_page_opaque_images >= 1 && non_watermark_text_ops == 0;
    Ok(PageObsResult {
        observations,
        looks_like_full_page_scan,
    })
}

fn extract_annotation_observations(
    doc: &Document,
    ctx: &PageAnalysisContext,
    page_dict: &Dictionary,
    mode: DetectMode,
    out: &mut Vec<Observation>,
) {
    let Ok(annots_obj) = page_dict.get(b"Annots") else {
        return;
    };
    let annots = match annots_obj {
        Object::Array(arr) => arr.clone(),
        Object::Reference(id) => doc
            .get_object(*id)
            .ok()
            .and_then(|o| o.as_array().ok())
            .cloned()
            .unwrap_or_default(),
        _ => return,
    };

    for item in annots {
        let Object::Reference(annot_id) = item else {
            continue;
        };
        let Ok(dict) = doc.get_dictionary(annot_id) else {
            continue;
        };
        let subtype = dict
            .get(b"Subtype")
            .ok()
            .and_then(obj_name_str)
            .unwrap_or("");
        let is_std_watermark = subtype.eq_ignore_ascii_case("Watermark");
        let is_stamp = subtype.eq_ignore_ascii_case("Stamp");
        if !is_std_watermark && !(mode == DetectMode::Deep && is_stamp) {
            continue;
        }

        let rect = dict
            .get(b"Rect")
            .ok()
            .and_then(|o| parse_rect_obj(doc, o))
            .unwrap_or(ctx.media_box);
        let corners = [
            (rect[0], rect[1]),
            (rect[2], rect[1]),
            (rect[2], rect[3]),
            (rect[0], rect[3]),
        ];
        let bbox_norm = corners_to_norm_bbox_rotated(&corners, ctx.media_box, ctx.rotation);
        let w_pt = (rect[2] - rect[0]).abs() as f32;
        let h_pt = (rect[3] - rect[1]).abs() as f32;
        let contents = dict
            .get(b"Contents")
            .ok()
            .and_then(|o| decode_pdf_text_obj(doc, o))
            .filter(|s| !s.trim().is_empty());
        let name = dict
            .get(b"Name")
            .ok()
            .and_then(obj_name_str)
            .map(str::to_string);
        let opacity = dict
            .get(b"CA")
            .ok()
            .and_then(obj_f64)
            .map(|v| v.clamp(0.0, 1.0) as f32)
            .unwrap_or(1.0);

        let ap_hash = dict
            .get(b"AP")
            .ok()
            .and_then(|ap| hash_annot_appearance(doc, ap))
            .unwrap_or_default();
        let preview_text = contents.clone().or(name.clone());
        let sig = sha256_hex(
            format!(
                "annot:{}:{}:{}",
                subtype.to_lowercase(),
                preview_text.as_deref().unwrap_or(""),
                ap_hash
            )
            .as_bytes(),
        );
        let key = format!("ann:{sig}");
        out.push(Observation {
            page_num: ctx.page_num,
            kind: ObsKind::Annotation,
            is_standard: is_std_watermark,
            standard_reason: if is_std_watermark {
                Some("标准 Watermark 批注（/Subtype /Watermark）".to_string())
            } else {
                None
            },
            in_header_footer_artifact: false,
            content_key: key.clone(),
            base_content_key: key,
            preview_text,
            image_object_id: None,
            has_smask: false,
            bbox_norm,
            width_pt: w_pt,
            height_pt: h_pt,
            font_size: None,
            rotation_deg: 0.0,
            opacity,
            blend_mode: "Normal".to_string(),
            targets: vec![RemovalTarget::PageAnnot {
                page_id: ctx.page_id,
                annot_id,
            }],
        });
    }
}

// ============================================================================
// 聚类、评分与防误删保护
// ============================================================================

fn build_positioned_candidate_id(obs: &Observation) -> String {
    let pos_bucket = describe_position(obs.bbox_norm);
    let cx = ((obs.bbox_norm[0] + obs.bbox_norm[2]) * 0.5 * 8.0).round() as i32;
    let cy = ((obs.bbox_norm[1] + obs.bbox_norm[3]) * 0.5 * 8.0).round() as i32;
    let wp = (obs.width_pt / 40.0).round() as i32;
    let hp = (obs.height_pt / 40.0).round() as i32;
    let op = (obs.opacity * 20.0).round() as i32;
    let rot = (obs.rotation_deg / 5.0).round() as i32;
    let fs = obs.font_size.map(|f| f.round() as i32).unwrap_or(0);
    let raw = format!(
        "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
        obs.kind.as_str(),
        obs.content_key,
        pos_bucket,
        cx,
        cy,
        wp,
        hp,
        op,
        rot,
        fs
    );
    format!("wm_{}_{}", obs.kind.as_str(), sha256_hex(raw.as_bytes()))
}

fn build_tiled_candidate_id(obs: &Observation) -> String {
    let op = (obs.opacity * 20.0).round() as i32;
    let rot = (obs.rotation_deg / 5.0).round() as i32;
    let raw = format!("tiled:{}:{}:{}:{}", obs.kind.as_str(), obs.base_content_key, op, rot);
    format!("wm_{}_tiled_{}", obs.kind.as_str(), sha256_hex(raw.as_bytes()))
}

fn cluster_and_score_observations(
    doc: &Document,
    observations: Vec<Observation>,
    pages_analyzed: u32,
    total_pages: u32,
    mode: DetectMode,
    generate_thumbnails: bool,
) -> Vec<AnalyzedCluster> {
    if observations.is_empty() {
        return Vec::new();
    }

    // 第一步：检测同页重复多次的平铺水印（同一 base_content_key 在单页出现 >= 3 次且具半透明/旋转/水印特征）
    let mut base_page_counts: HashMap<String, HashMap<u32, usize>> = HashMap::new();
    for obs in &observations {
        if obs.is_standard {
            continue;
        }
        *base_page_counts
            .entry(obs.base_content_key.clone())
            .or_default()
            .entry(obs.page_num)
            .or_insert(0) += 1;
    }
    let tiled_keys: HashSet<String> = base_page_counts
        .into_iter()
        .filter_map(|(k, per_page)| {
            let tiled_pages = per_page.values().filter(|&&cnt| cnt >= 3).count();
            if tiled_pages >= 1 {
                Some(k)
            } else {
                None
            }
        })
        .collect();

    // 第二步：按规范特征键聚合成候选组
    let mut groups: BTreeMap<String, Vec<Observation>> = BTreeMap::new();
    for obs in observations {
        let is_tiled = !obs.is_standard
            && tiled_keys.contains(&obs.base_content_key)
            && (obs.opacity < 0.95 || obs.rotation_deg.abs() >= 10.0 || obs.kind == ObsKind::Image);
        let id = if is_tiled {
            build_tiled_candidate_id(&obs)
        } else {
            build_positioned_candidate_id(&obs)
        };
        groups.entry(id).or_default().push(obs);
    }

    let mut results = Vec::new();
    let mut thumb_cache: HashMap<String, Option<String>> = HashMap::new();

    for (id, group) in groups {
        let Some(rep) = group.first() else {
            continue;
        };
        let is_tiled = id.contains("_tiled_");
        let is_standard = group.iter().any(|o| o.is_standard);

        if mode == DetectMode::Standard && !is_standard {
            continue;
        }

        let mut distinct_pages = BTreeSet::new();
        let mut targets_by_page: BTreeMap<u32, Vec<RemovalTarget>> = BTreeMap::new();
        for obs in &group {
            distinct_pages.insert(obs.page_num);
            targets_by_page
                .entry(obs.page_num)
                .or_default()
                .extend(obs.targets.iter().cloned());
        }
        let page_count = distinct_pages.len();
        let occurrence_count = group.len();
        let freq = page_count as f32 / (pages_analyzed.max(1) as f32);

        // 过滤纯页码（除非是标准 Watermark 标记）
        let preview_text = group.iter().find_map(|o| o.preview_text.clone());
        if !is_standard
            && rep.kind == ObsKind::Text
            && preview_text
                .as_deref()
                .is_some_and(looks_like_pure_page_number)
        {
            continue;
        }

        // 过滤普通超长正文段落（不透明、未旋转、长度 > 120 字符）
        if !is_standard
            && rep.kind == ObsKind::Text
            && rep.opacity >= 0.95
            && rep.rotation_deg.abs() < 5.0
            && preview_text.as_deref().is_some_and(|t| t.chars().count() > 120)
        {
            continue;
        }

        // 计算聚合包围盒与位置一致性
        let avg_bbox = average_bbox(&group);
        let pos_variance = position_variance(&group);
        let opacity = rep.opacity;
        let rot = rep.rotation_deg;
        let is_diagonal = is_diagonal_angle(rot);
        let has_blend = rep.blend_mode != "Normal" && !rep.blend_mode.is_empty();
        let has_smask = group.iter().any(|o| o.has_smask);
        let in_hf_artifact = group.iter().any(|o| o.in_header_footer_artifact);
        let in_margin = is_top_or_bottom_margin(avg_bbox);
        let has_wm_keyword = preview_text
            .as_deref()
            .is_some_and(contains_generic_watermark_cue);

        // 多维评分
        let mut score: i32 = 0;
        let mut reasons = Vec::new();

        if is_standard {
            score += 65;
            if let Some(r) = group.iter().find_map(|o| o.standard_reason.clone()) {
                reasons.push(r);
            } else {
                reasons.push("包含 PDF 标准水印标记".to_string());
            }
        }

        if pages_analyzed == 1 {
            // 单页 PDF：仅当存在标准标记、半透明、斜向、平铺或水印语义时进入候选
            if opacity < 0.92 {
                score += 35;
                reasons.push(format!("不透明度 {}%", (opacity * 100.0).round() as i32));
            }
            if is_diagonal {
                score += 30;
                reasons.push(format!("倾斜绘制（{:.0}°）", rot));
            }
            if is_tiled {
                score += 30;
                reasons.push(format!("页内平铺重复 {occurrence_count} 次"));
            }
            if has_smask && opacity < 0.95 {
                score += 15;
                reasons.push("包含透明蒙版（SMask）".to_string());
            }
            if has_wm_keyword {
                score += 15;
                reasons.push("文本包含常见版权/水印特征词".to_string());
            }
        } else {
            // 多页 PDF：核心依靠跨页频次 + 透明度/旋转/蒙版/位置一致性综合判断
            if page_count >= 2 && freq >= 0.80 {
                score += 35;
                reasons.push(format!("跨页高频重复 {page_count}/{pages_analyzed} 页"));
            } else if page_count >= 2 && freq >= 0.45 {
                score += 25;
                reasons.push(format!("跨页重复 {page_count}/{pages_analyzed} 页"));
            } else if page_count >= 3 && freq >= 0.20 {
                score += 15;
                reasons.push(format!("多页重复 {page_count}/{pages_analyzed} 页"));
            } else if is_tiled && page_count >= 1 {
                score += 25;
                reasons.push(format!("页内平铺重复 {occurrence_count} 次"));
            } else if !is_standard && !(opacity <= 0.65 && is_diagonal) {
                // 在多页文档中仅出现 1 页且非标准水印、非半透明斜向，直接跳过
                continue;
            }

            if opacity <= 0.65 {
                score += 30;
                reasons.push(format!("不透明度 {}%", (opacity * 100.0).round() as i32));
            } else if opacity < 0.95 {
                score += 20;
                reasons.push(format!("不透明度 {}%", (opacity * 100.0).round() as i32));
            }

            if is_diagonal {
                score += 25;
                reasons.push(format!("斜向绘制（{:.0}°）", rot));
            }

            if has_blend {
                score += 15;
                reasons.push(format!("混合模式 {}", rep.blend_mode));
            }

            if rep.kind == ObsKind::Image && page_count >= 2 {
                if has_smask {
                    score += 15;
                    reasons.push("图片与透明蒙版内容哈希一致".to_string());
                } else {
                    score += 10;
                    reasons.push("图片内容哈希跨页一致".to_string());
                }
            }

            if pos_variance <= 0.025 && page_count >= 2 && !is_tiled {
                score += 10;
                reasons.push("跨页相对位置高度一致".to_string());
            }

            if has_wm_keyword {
                score += 10;
                reasons.push("包含常见版权/水印语义".to_string());
            }
        }

        // 防误删页眉/页脚/正常出版社抬头（含透明背景 PNG 标识）：
        // 若位于顶部/底部边缘，且主体完全不透明、无旋转、无混合模式、非标准水印
        let looks_like_normal_hf = !is_standard
            && in_margin
            && opacity >= 0.95
            && !is_diagonal
            && !has_blend
            && !is_tiled;
        if in_hf_artifact && !is_standard {
            score -= 30;
        } else if looks_like_normal_hf {
            score -= 25;
        }

        // 矢量图形若无半透明/斜向/标准标记，要求更高门槛防止误删页眉横线、表格边框
        if rep.kind == ObsKind::Vector && !is_standard && opacity >= 0.92 && !is_diagonal {
            score -= 20;
        }

        let min_threshold = if is_standard { 40 } else { 45 };
        if score < min_threshold {
            continue;
        }
        let final_score = score.clamp(0, 100) as u8;

        let avg_coverage = (avg_bbox[2] - avg_bbox[0]).max(0.0) * (avg_bbox[3] - avg_bbox[1]).max(0.0);
        let is_high_risk_stamp = !is_standard && rep.kind == ObsKind::Annotation;
        let is_high_risk_full_form = !is_standard && rep.kind == ObsKind::Form && avg_coverage >= 0.70;
        let is_high_risk_vector = !is_standard && rep.kind == ObsKind::Vector && !is_diagonal && !has_wm_keyword;

        let (risk_level, overlap_hint, default_selected) = if is_standard {
            ("low".to_string(), None, true)
        } else if is_high_risk_stamp {
            (
                "high".to_string(),
                Some("检测到重复图章批注（/Subtype /Stamp），可能是电子公章或骑缝章，请先预览确认再手动勾选".to_string()),
                false,
            )
        } else if is_high_risk_full_form {
            (
                "high".to_string(),
                Some("该表单覆盖大面积页面，可能是正文容器或背景底纹，请务必先点击「移除效果预览」确认".to_string()),
                false,
            )
        } else if is_high_risk_vector {
            (
                "high".to_string(),
                Some("检测到非斜向矢量图形，可能是表格底色、文本高亮或页眉装饰线，请先预览确认再手动勾选".to_string()),
                false,
            )
        } else if in_hf_artifact || looks_like_normal_hf {
            (
                "high".to_string(),
                Some("位于页眉/页脚区域且无半透明或斜向特征，可能是正常页眉/页脚或出版社标识，建议先对比预览再勾选".to_string()),
                false,
            )
        } else if final_score >= 70 {
            (
                "low".to_string(),
                if in_margin && opacity >= 0.85 {
                    Some("位于页面边缘区域，建议移除前通过对比预览确认".to_string())
                } else {
                    None
                },
                true,
            )
        } else {
            (
                "medium".to_string(),
                Some("置信度中等，建议先点击「移除效果预览」确认不会误删正文或页眉页脚".to_string()),
                false,
            )
        };

        // 仅对最终保留的 Image / Form 候选生成一次 PNG 缩略图
        let thumbnail_data_url = if generate_thumbnails {
            if let Some(img_id) = group.iter().find_map(|o| o.image_object_id) {
                thumb_cache
                    .entry(rep.base_content_key.clone())
                    .or_insert_with(|| render_image_xobject_thumbnail(doc, img_id))
                    .clone()
            } else {
                None
            }
        } else {
            None
        };

        let position_label = if is_tiled {
            "整页平铺".to_string()
        } else {
            describe_position(avg_bbox)
        };
        let pages: Vec<u32> = distinct_pages.iter().copied().collect();
        let sample_pages: Vec<u32> = distinct_pages.iter().copied().take(8).collect();
        let page_ranges = format_page_ranges(&distinct_pages);

        let candidate = WatermarkCandidate {
            id,
            kind: rep.kind.as_str().to_string(),
            source: if is_standard { "standard" } else { "deep" }.to_string(),
            title: rep.kind.default_title().to_string(),
            preview_text,
            thumbnail_data_url,
            position_label,
            bbox_norm: avg_bbox,
            opacity: Some((opacity * 100.0).round() / 100.0),
            font_size: rep.font_size.map(|f| (f * 10.0).round() / 10.0),
            width_pt: (rep.width_pt * 10.0).round() / 10.0,
            height_pt: (rep.height_pt * 10.0).round() / 10.0,
            rotation_deg: (rot * 10.0).round() / 10.0,
            page_count,
            total_pages,
            occurrence_count,
            pages,
            sample_pages,
            page_ranges,
            score: final_score,
            risk_level,
            overlap_hint,
            default_selected,
            reasons,
        };

        results.push(AnalyzedCluster {
            candidate,
            targets_by_page,
        });
    }

    // 排序：高置信度、默认勾选、覆盖页数多、标准标记优先
    results.sort_by(|a, b| {
        b.candidate
            .default_selected
            .cmp(&a.candidate.default_selected)
            .then_with(|| b.candidate.score.cmp(&a.candidate.score))
            .then_with(|| b.candidate.page_count.cmp(&a.candidate.page_count))
            .then_with(|| a.candidate.kind.cmp(&b.candidate.kind))
            .then_with(|| a.candidate.id.cmp(&b.candidate.id))
    });

    results
}

// ============================================================================
// 手术式移除与 qpdf 写回
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
enum OpAction {
    Keep,
    Delete,
    /// 将不平衡块内的路径绘制算子替换为无绘制终结算子 `n`，避免前导路径算子残留破坏后续正文
    ReplaceWithNoOpPath,
    /// 将 `"` 文本显示算子降级为保留字距/词距状态的 `aw Tw ac Tc`
    ReplaceBytes(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct StreamRangeEdit {
    start_op: usize,
    end_op: usize,
    safe_draw_only_if_unbalanced: bool,
    preserve_text_state: bool,
}

fn is_persistent_text_or_graphics_state_op(op: &str) -> bool {
    matches!(
        op,
        "Tf" | "Tr"
            | "Tc"
            | "Tw"
            | "Tz"
            | "TL"
            | "Ts"
            | "gs"
            | "cm"
            | "w"
            | "J"
            | "j"
            | "M"
            | "d"
            | "ri"
            | "i"
            | "CS"
            | "cs"
            | "SC"
            | "SCN"
            | "sc"
            | "scn"
            | "G"
            | "g"
            | "RG"
            | "rg"
            | "K"
            | "k"
    )
}

fn format_pdf_number(obj: &Object) -> Option<String> {
    match obj {
        Object::Integer(i) => Some(i.to_string()),
        Object::Real(r) if r.is_finite() => Some(format!("{r}")),
        _ => None,
    }
}

/// 根据待删除指令区间生成安全操作符动作序列：
/// - 严格保证 `q/Q` 图形状态栈不失衡；
/// - `BT..ET` 若含持久化状态算子（`Tf`/`Tr`/`gs`/颜色等），仅删文本绘制/定位算子而保留状态；
/// - 不平衡块内的路径绘制算子替换为 `n`（清除路径不绘制），避免残留路径污染后续图形。
fn compute_safe_removal_actions(ops: &[SpannedOp], ranges: &[StreamRangeEdit]) -> Vec<OpAction> {
    let mut actions = vec![OpAction::Keep; ops.len()];
    for edit in ranges {
        if edit.start_op >= ops.len() {
            continue;
        }
        let clamped_end = edit.end_op.min(ops.len() - 1);
        if edit.start_op > clamped_end {
            continue;
        }

        // 文本块保护：若 BT..ET 内修改了跨块持久化状态（Tf/Tr/gs/颜色等），只删除文本绘制算子
        if edit.preserve_text_state
            && ops[edit.start_op].operator == "BT"
            && ops[clamped_end].operator == "ET"
        {
            let has_persistent_state = ((edit.start_op + 1)..clamped_end).any(|i| {
                let op_name = ops[i].operator.as_str();
                is_persistent_text_or_graphics_state_op(op_name) || op_name == "\""
            });
            if has_persistent_state {
                for idx in (edit.start_op + 1)..clamped_end {
                    match ops[idx].operator.as_str() {
                        "Tj" | "TJ" | "'" | "Td" | "TD" | "Tm" | "T*" => {
                            actions[idx] = OpAction::Delete;
                        }
                        "\"" => {
                            // `aw ac string "` 等价于 `aw Tw ac Tc T* string Tj`；保留 Tw/Tc 状态修改
                            if let (Some(aw), Some(ac)) = (
                                ops[idx].operands.first().and_then(format_pdf_number),
                                ops[idx].operands.get(1).and_then(format_pdf_number),
                            ) {
                                actions[idx] = OpAction::ReplaceBytes(
                                    format!("\n{aw} Tw {ac} Tc\n").into_bytes(),
                                );
                            } else {
                                actions[idx] = OpAction::Delete;
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }
        }

        let mut q_delta: i32 = 0;
        let mut min_delta: i32 = 0;
        for op in &ops[edit.start_op..=clamped_end] {
            match op.operator.as_str() {
                "q" => q_delta += 1,
                "Q" => {
                    q_delta -= 1;
                    min_delta = min_delta.min(q_delta);
                }
                _ => {}
            }
        }
        if q_delta == 0 && min_delta >= 0 {
            for action in &mut actions[edit.start_op..=clamped_end] {
                *action = OpAction::Delete;
            }
        } else if edit.safe_draw_only_if_unbalanced {
            // 若 BDC..EMC 内部跨栈，仅删除/中和内部绘制指令，不动 q/Q 也不破坏持久状态！
            let mut in_bt = false;
            let mut bt_start = 0usize;
            for idx in edit.start_op..=clamped_end {
                match ops[idx].operator.as_str() {
                    "BT" => {
                        in_bt = true;
                        bt_start = idx;
                    }
                    "ET" if in_bt => {
                        in_bt = false;
                        let has_state = ((bt_start + 1)..idx).any(|k| {
                            let name = ops[k].operator.as_str();
                            is_persistent_text_or_graphics_state_op(name) || name == "\""
                        });
                        if has_state {
                            for k in (bt_start + 1)..idx {
                                match ops[k].operator.as_str() {
                                    "Tj" | "TJ" | "'" | "Td" | "TD" | "Tm" | "T*" => {
                                        actions[k] = OpAction::Delete;
                                    }
                                    "\"" => {
                                        if let (Some(aw), Some(ac)) = (
                                            ops[k].operands.first().and_then(format_pdf_number),
                                            ops[k].operands.get(1).and_then(format_pdf_number),
                                        ) {
                                            actions[k] = OpAction::ReplaceBytes(
                                                format!("\n{aw} Tw {ac} Tc\n").into_bytes(),
                                            );
                                        } else {
                                            actions[k] = OpAction::Delete;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        } else {
                            for action in &mut actions[bt_start..=idx] {
                                *action = OpAction::Delete;
                            }
                        }
                    }
                    "Do" | "sh" | "Tj" | "TJ" | "'" | "\"" if !in_bt => {
                        actions[idx] = OpAction::Delete;
                    }
                    "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" if !in_bt => {
                        // 替换为 `n` 路径终结无绘制算子，防止前导路径算子泄漏到后续正文路径
                        actions[idx] = OpAction::ReplaceWithNoOpPath;
                    }
                    _ => {}
                }
            }
        }
    }
    actions
}

/// 按精确字节区间手术式裁剪内容流：未修改部分（含所有 `BI..ID..EI` 内联图像、注释、原始数字格式）
/// 逐字节原样保留，绝不经由 `lopdf::Content::encode()` 重写。
fn apply_byte_span_edits(raw_bytes: &[u8], ops: &[SpannedOp], actions: &[OpAction]) -> Vec<u8> {
    let mut edits: Vec<(std::ops::Range<usize>, &[u8])> = Vec::new();
    for (op, action) in ops.iter().zip(actions.iter()) {
        if op.span.start > op.span.end || op.span.end > raw_bytes.len() {
            continue;
        }
        match action {
            OpAction::Keep => {}
            OpAction::Delete => edits.push((op.span.clone(), b"\n")),
            OpAction::ReplaceWithNoOpPath => edits.push((op.span.clone(), b"\nn\n")),
            OpAction::ReplaceBytes(bytes) => edits.push((op.span.clone(), bytes.as_slice())),
        }
    }
    if edits.is_empty() {
        return raw_bytes.to_vec();
    }
    edits.sort_by_key(|(span, _)| (span.start, span.end));
    let mut out = Vec::with_capacity(raw_bytes.len());
    let mut cursor = 0usize;
    for (span, replacement) in edits {
        if span.start < cursor {
            continue;
        }
        out.extend_from_slice(&raw_bytes[cursor..span.start]);
        out.extend_from_slice(replacement);
        cursor = span.end;
    }
    if cursor < raw_bytes.len() {
        out.extend_from_slice(&raw_bytes[cursor..]);
    }
    out
}

fn apply_removal_targets(
    loaded: &LoadedPdf,
    targets: &[RemovalTarget],
    output_path: &Path,
) -> Result<()> {
    // 按 (stream_id -> (page_id -> ranges)) 分组，确保共享 /Contents 流按页 copy-on-write
    let mut stream_edits_by_page: BTreeMap<ObjectId, BTreeMap<ObjectId, Vec<StreamRangeEdit>>> =
        BTreeMap::new();
    let mut annot_removals: BTreeMap<ObjectId, BTreeSet<ObjectId>> = BTreeMap::new();

    for target in targets {
        match target {
            RemovalTarget::StreamOps {
                page_id,
                stream_id,
                start_op,
                end_op,
                safe_draw_only_if_unbalanced,
                preserve_text_state,
            } => {
                stream_edits_by_page
                    .entry(*stream_id)
                    .or_default()
                    .entry(*page_id)
                    .or_default()
                    .push(StreamRangeEdit {
                        start_op: *start_op,
                        end_op: *end_op,
                        safe_draw_only_if_unbalanced: *safe_draw_only_if_unbalanced,
                        preserve_text_state: *preserve_text_state,
                    });
            }
            RemovalTarget::PageAnnot { page_id, annot_id } => {
                annot_removals.entry(*page_id).or_default().insert(*annot_id);
            }
        }
    }

    // 统计每个内容流被哪些页面引用，用于识别共享流
    let mut stream_owners: HashMap<ObjectId, BTreeSet<ObjectId>> = HashMap::new();
    for (_, page_id) in loaded.doc.get_pages() {
        if let Ok(page_dict) = loaded.doc.get_dictionary(page_id) {
            for sid in collect_page_content_stream_ids(&loaded.doc, page_dict) {
                stream_owners.entry(sid).or_default().insert(page_id);
            }
        }
    }

    let mut next_new_obj_num: u32 = loaded
        .doc
        .objects
        .keys()
        .map(|(n, _)| *n)
        .max()
        .unwrap_or(0)
        .max(loaded.doc.max_id)
        .saturating_add(1);

    let mut qpdf_objects = Map::new();
    // 记录需要对特定页面 /Contents 引用做 copy-on-write 替换的映射：page_id -> (old_ref -> new_ref)
    let mut page_content_rewrites: BTreeMap<ObjectId, HashMap<String, String>> = BTreeMap::new();

    // 1. 构建修改后的内容流 JSON 更新项（严格解析 + 字节区间裁剪 + 共享流 CoW）
    for (stream_id, mut by_page) in stream_edits_by_page {
        for ranges in by_page.values_mut() {
            ranges.sort();
            ranges.dedup();
        }
        let stream = loaded
            .doc
            .get_object(stream_id)
            .and_then(Object::as_stream)
            .with_context(|| format!("读取目标内容流 {:?} 失败", stream_id))?;
        let raw_bytes = decode_stream_bytes(stream)?;
        let ops = parse_content_stream(&raw_bytes, true)
            .with_context(|| format!("严格解析内容流 {:?} 操作符失败", stream_id))?;

        let owners = stream_owners.get(&stream_id);
        let all_owners_edited = owners.is_none_or(|set| {
            set.len() <= 1 || (set.len() == by_page.len() && set.iter().all(|p| by_page.contains_key(p)))
        });
        let first_ranges = by_page.values().next().cloned().unwrap_or_default();
        let all_same_edits = by_page.values().all(|r| r == &first_ranges);

        if all_owners_edited && all_same_edits {
            // 非共享流或所有共享页执行完全一致的修改：直接更新原流对象
            let actions = compute_safe_removal_actions(&ops, &first_ranges);
            let encoded = apply_byte_span_edits(&raw_bytes, &ops, &actions);
            let ref_key = format!("obj:{} {} R", stream_id.0, stream_id.1);
            qpdf_objects.insert(
                ref_key,
                serde_json::json!({
                    "stream": {
                        "dict": {},
                        "data": general_purpose::STANDARD.encode(encoded),
                    }
                }),
            );
        } else {
            // 共享内容流按页 copy-on-write：为相同编辑组合分配新流对象并仅替换目标页 /Contents 引用，
            // 未选页码和其他页面继续引用原始流，零跨页污染！
            let old_ref_str = format!("{} {} R", stream_id.0, stream_id.1);
            let mut variant_to_new_ref: HashMap<Vec<StreamRangeEdit>, String> = HashMap::new();
            for (page_id, ranges) in by_page {
                let new_ref_str = if let Some(existing) = variant_to_new_ref.get(&ranges) {
                    existing.clone()
                } else {
                    let actions = compute_safe_removal_actions(&ops, &ranges);
                    let encoded = apply_byte_span_edits(&raw_bytes, &ops, &actions);
                    let allocated = next_new_obj_num;
                    next_new_obj_num = next_new_obj_num.saturating_add(1);
                    let new_ref = format!("{allocated} 0 R");
                    qpdf_objects.insert(
                        format!("obj:{new_ref}"),
                        serde_json::json!({
                            "stream": {
                                "dict": {},
                                "data": general_purpose::STANDARD.encode(encoded),
                            }
                        }),
                    );
                    variant_to_new_ref.insert(ranges, new_ref.clone());
                    new_ref
                };
                page_content_rewrites
                    .entry(page_id)
                    .or_default()
                    .insert(old_ref_str.clone(), new_ref_str);
            }
        }
    }

    // 2. 加载需要修改页面字典的对象（共享流 CoW 重写 /Contents，或移除批注 /Annots）
    let mut pages_to_load: BTreeSet<ObjectId> = BTreeSet::new();
    pages_to_load.extend(page_content_rewrites.keys().copied());
    pages_to_load.extend(annot_removals.keys().copied());

    if !pages_to_load.is_empty() {
        let page_refs: Vec<String> = pages_to_load
            .iter()
            .map(|id| format!("{} {} R", id.0, id.1))
            .collect();
        let page_dicts = load_qpdf_object_dicts(&loaded.qpdf_base_path, &page_refs)?;

        // 收集需要更新的间接 /Contents 数组或间接 /Annots 数组引用
        let mut indirect_array_refs: BTreeSet<String> = BTreeSet::new();
        for &page_id in &pages_to_load {
            let ref_str = format!("{} {} R", page_id.0, page_id.1);
            if let Some(dict_map) = page_dicts.get(&ref_str).and_then(Value::as_object) {
                if annot_removals.contains_key(&page_id) {
                    if let Some(Value::String(annots_ref)) = dict_map.get("/Annots") {
                        if annots_ref.ends_with(" R") {
                            indirect_array_refs.insert(annots_ref.clone());
                        }
                    }
                }
                if page_content_rewrites.contains_key(&page_id) {
                    if let Some(Value::String(contents_ref)) = dict_map.get("/Contents") {
                        if contents_ref.ends_with(" R")
                            && !page_content_rewrites[&page_id].contains_key(contents_ref)
                        {
                            // /Contents 可能指向一个间接数组对象
                            indirect_array_refs.insert(contents_ref.clone());
                        }
                    }
                }
            }
        }
        let indirect_refs_vec: Vec<String> = indirect_array_refs.into_iter().collect();
        let indirect_objs = if indirect_refs_vec.is_empty() {
            BTreeMap::new()
        } else {
            load_qpdf_object_dicts(&loaded.qpdf_base_path, &indirect_refs_vec)?
        };

        for page_id in pages_to_load {
            let ref_str = format!("{} {} R", page_id.0, page_id.1);
            let Some(mut dict_val) = page_dicts.get(&ref_str).cloned() else {
                continue;
            };
            let mut page_dict_modified = false;

            if let Some(dict_map) = dict_val.as_object_mut() {
                // 2a. 共享 /Contents 流 CoW 重写
                if let Some(rewrites) = page_content_rewrites.get(&page_id) {
                    match dict_map.get_mut("/Contents") {
                        Some(Value::String(s)) => {
                            if let Some(new_ref) = rewrites.get(s.as_str()) {
                                *s = new_ref.clone();
                                page_dict_modified = true;
                            } else if let Some(Value::Array(arr)) = indirect_objs.get(s.as_str()) {
                                // 间接 /Contents 数组：直接内联新数组到该页字典，避免影响共享该数组的其他页面
                                let mut cloned_arr = arr.clone();
                                let mut changed = false;
                                for elem in &mut cloned_arr {
                                    if let Some(elem_str) = elem.as_str() {
                                        if let Some(new_ref) = rewrites.get(elem_str) {
                                            *elem = Value::String(new_ref.clone());
                                            changed = true;
                                        }
                                    }
                                }
                                if changed {
                                    dict_map.insert("/Contents".to_string(), Value::Array(cloned_arr));
                                    page_dict_modified = true;
                                }
                            }
                        }
                        Some(Value::Array(arr)) => {
                            for elem in arr.iter_mut() {
                                if let Some(elem_str) = elem.as_str() {
                                    if let Some(new_ref) = rewrites.get(elem_str) {
                                        *elem = Value::String(new_ref.clone());
                                        page_dict_modified = true;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }

                // 2b. 页面 /Annots 批注移除（同时支持直接数组与间接 /Annots 42 0 R 数组）
                if let Some(to_remove) = annot_removals.get(&page_id) {
                    let remove_strs: HashSet<String> = to_remove
                        .iter()
                        .map(|id| format!("{} {} R", id.0, id.1))
                        .collect();
                    match dict_map.get_mut("/Annots") {
                        Some(Value::Array(arr)) => {
                            let before = arr.len();
                            arr.retain(|v| !v.as_str().is_some_and(|s| remove_strs.contains(s)));
                            if arr.len() != before {
                                if arr.is_empty() {
                                    dict_map.remove("/Annots");
                                }
                                page_dict_modified = true;
                            }
                        }
                        Some(Value::String(annots_ref)) => {
                            let annots_ref_owned = annots_ref.clone();
                            if let Some(Value::Array(arr)) = indirect_objs.get(&annots_ref_owned) {
                                let mut filtered = arr.clone();
                                let before = filtered.len();
                                filtered.retain(|v| {
                                    !v.as_str().is_some_and(|s| remove_strs.contains(s))
                                });
                                if filtered.len() != before {
                                    if filtered.is_empty() {
                                        dict_map.remove("/Annots");
                                        page_dict_modified = true;
                                    } else {
                                        qpdf_objects.insert(
                                            format!("obj:{annots_ref_owned}"),
                                            serde_json::json!({ "value": Value::Array(filtered) }),
                                        );
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }

            if page_dict_modified {
                qpdf_objects.insert(
                    format!("obj:{ref_str}"),
                    serde_json::json!({ "value": dict_val }),
                );
            }
        }
    }

    if qpdf_objects.is_empty() {
        bail!("未找到可安全修改的水印对象或内容流，未生成变更输出");
    }

    let update_payload = serde_json::json!({
        "qpdf": [
            { "jsonversion": 2 },
            Value::Object(qpdf_objects),
        ]
    });
    let update_json_path = temp_named_path("docsy_wm_update", "json");
    let _json_guard = TempPathGuard::new(update_json_path.clone());
    fs::write(&update_json_path, serde_json::to_vec(&update_payload)?)
        .context("写入 qpdf 水印更新描述失败")?;

    let qpdf_bin = crate::external::QpdfTool.binary_path()?;
    let mut cmd = crate::external::hidden_command(&qpdf_bin);
    cmd.arg(&loaded.qpdf_base_path)
        .arg(format!("--update-from-json={}", update_json_path.display()))
        .arg(output_path);
    let out = super::qpdf::run_cancellable("写回去水印 PDF", cmd)?;
    if !super::qpdf::status_is_success(&out.status) || !output_path.exists() {
        let _ = fs::remove_file(output_path);
        bail!(
            "qpdf 写回去水印 PDF 失败：{}",
            crate::external::command_failure_detail(&out)
        );
    }
    Ok(())
}

fn extract_single_page(input: &Path, page: u32, output: &Path) -> Result<()> {
    let qpdf_bin = crate::external::QpdfTool.binary_path()?;
    let mut cmd = crate::external::hidden_command(&qpdf_bin);
    cmd.arg("--empty")
        .arg("--pages")
        .arg(input)
        .arg(page.to_string())
        .arg("--")
        .arg(output);
    let out = super::qpdf::run_cancellable("提取单页预览", cmd)?;
    if !super::qpdf::status_is_success(&out.status) || !output.exists() {
        bail!(
            "提取第 {page} 页失败：{}",
            crate::external::command_failure_detail(&out)
        );
    }
    Ok(())
}

fn load_qpdf_object_dicts(input: &Path, refs: &[String]) -> Result<BTreeMap<String, Value>> {
    let qpdf_bin = crate::external::QpdfTool.binary_path()?;
    let mut result = BTreeMap::new();
    for chunk in refs.chunks(128) {
        let mut cmd = crate::external::hidden_command(&qpdf_bin);
        cmd.arg("--json-output=2").arg("--json-stream-data=none");
        for r in chunk {
            if let Some(sel) = super::qpdf_stream::object_selector(r) {
                cmd.arg(format!("--json-object={sel}"));
            }
        }
        cmd.arg(input);
        let out = super::qpdf::run_cancellable("读取页面批注字典", cmd)?;
        if !super::qpdf::status_is_success(&out.status) {
            bail!(
                "读取页面批注字典失败：{}",
                crate::external::command_failure_detail(&out)
            );
        }
        let json: Value = serde_json::from_slice(&out.stdout).context("解析页面字典 JSON 失败")?;
        if let Some(entries) = json.get("qpdf").and_then(Value::as_array) {
            for objs in entries.iter().skip(1).filter_map(Value::as_object) {
                for (k, v) in objs {
                    if let Some(r) = k.strip_prefix("obj:") {
                        if let Some(val) = v.get("value") {
                            result.insert(r.to_string(), val.clone());
                        }
                    }
                }
            }
        }
    }
    Ok(result)
}

// ============================================================================
// PDF 资源解析、字体解码、图片指纹与缩略图渲染辅助函数
// ============================================================================

fn resolve_page_box(doc: &Document, page_id: ObjectId) -> Option<[f64; 4]> {
    let mut current = Some(page_id);
    let mut visited = HashSet::new();
    let mut media_fallback = None;
    while let Some(id) = current {
        if !visited.insert(id) {
            break;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            break;
        };
        if let Ok(obj) = dict.get(b"CropBox") {
            if let Some(b) = parse_rect_obj(doc, obj) {
                return Some(b);
            }
        }
        if media_fallback.is_none() {
            if let Ok(obj) = dict.get(b"MediaBox") {
                media_fallback = parse_rect_obj(doc, obj);
            }
        }
        current = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    media_fallback
}

fn resolve_page_resources(doc: &Document, page_id: ObjectId) -> Dictionary {
    let mut current = Some(page_id);
    let mut visited = HashSet::new();
    while let Some(id) = current {
        if !visited.insert(id) {
            break;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            break;
        };
        if let Ok(res_obj) = dict.get(b"Resources") {
            if let Some(res_dict) = resolve_dict(doc, res_obj) {
                return res_dict.clone();
            }
        }
        current = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    Dictionary::new()
}

fn resolve_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match obj {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        _ => None,
    }
}

fn extract_ext_gstates(doc: &Document, resources: &Dictionary) -> HashMap<String, ExtGStateProps> {
    let mut map = HashMap::new();
    let Some(gs_dict) = resources
        .get(b"ExtGState")
        .ok()
        .and_then(|o| resolve_dict(doc, o))
    else {
        return map;
    };
    for (k, v) in gs_dict.iter() {
        let name = String::from_utf8_lossy(k).to_string();
        let Some(d) = resolve_dict(doc, v) else {
            continue;
        };
        let fill_alpha = d
            .get(b"ca")
            .ok()
            .and_then(|o| resolve_number(doc, o))
            .map(|x| x.clamp(0.0, 1.0) as f32);
        let stroke_alpha = d
            .get(b"CA")
            .ok()
            .and_then(|o| resolve_number(doc, o))
            .map(|x| x.clamp(0.0, 1.0) as f32);
        let blend_mode = d.get(b"BM").ok().and_then(|o| match o {
            Object::Name(n) => Some(String::from_utf8_lossy(n).to_string()),
            Object::Array(arr) => arr.first().and_then(obj_name_str).map(str::to_string),
            _ => None,
        });
        map.insert(
            name,
            ExtGStateProps {
                fill_alpha,
                stroke_alpha,
                blend_mode,
            },
        );
    }
    map
}

fn extract_named_refs(doc: &Document, resources: &Dictionary, key: &[u8]) -> HashMap<String, ObjectId> {
    let mut map = HashMap::new();
    let Some(sub) = resources
        .get(key)
        .ok()
        .and_then(|o| resolve_dict(doc, o))
    else {
        return map;
    };
    for (k, v) in sub.iter() {
        if let Object::Reference(id) = v {
            map.insert(String::from_utf8_lossy(k).to_string(), *id);
        }
    }
    map
}

fn extract_properties(doc: &Document, resources: &Dictionary) -> HashMap<String, Object> {
    let mut map = HashMap::new();
    let Some(sub) = resources
        .get(b"Properties")
        .ok()
        .and_then(|o| resolve_dict(doc, o))
    else {
        return map;
    };
    for (k, v) in sub.iter() {
        map.insert(String::from_utf8_lossy(k).to_string(), v.clone());
    }
    map
}

fn collect_page_content_stream_ids(doc: &Document, page_dict: &Dictionary) -> Vec<ObjectId> {
    let Ok(contents) = page_dict.get(b"Contents") else {
        return Vec::new();
    };
    match contents {
        Object::Reference(id) => match doc.get_object(*id) {
            Ok(Object::Array(arr)) => arr
                .iter()
                .filter_map(|o| o.as_reference().ok())
                .collect(),
            Ok(Object::Stream(_)) => vec![*id],
            _ => Vec::new(),
        },
        Object::Array(arr) => arr.iter().filter_map(|o| o.as_reference().ok()).collect(),
        _ => Vec::new(),
    }
}

fn build_marked_content_frame(
    doc: &Document,
    ctx: &PageAnalysisContext,
    tag: &str,
    prop_operand: Option<&Object>,
    stream_id: ObjectId,
    start_op: usize,
) -> MarkedContentFrame {
    let prop_dict: Option<Dictionary> = match prop_operand {
        Some(Object::Dictionary(d)) => Some(d.clone()),
        Some(Object::Name(n)) => {
            let key = String::from_utf8_lossy(n);
            ctx.properties
                .get(key.as_ref())
                .and_then(|o| resolve_dict(doc, o).cloned())
        }
        Some(Object::Reference(id)) => doc.get_dictionary(*id).ok().cloned(),
        _ => None,
    };

    let mut is_watermark_artifact = false;
    let mut is_background_artifact = false;
    let mut is_header_footer_artifact = false;
    let mut ocg_name = None;
    let mut is_watermark_ocg = false;

    if tag.eq_ignore_ascii_case("Artifact") {
        if let Some(d) = &prop_dict {
            let sub = d.get(b"Subtype").ok().and_then(obj_name_str).unwrap_or("");
            if sub.eq_ignore_ascii_case("Watermark") {
                is_watermark_artifact = true;
            } else if sub.eq_ignore_ascii_case("Header") || sub.eq_ignore_ascii_case("Footer") {
                is_header_footer_artifact = true;
            }
            // `/Type /Background` 可能是整页信纸或正常底纹，不直接归为低风险标准水印
            if !is_watermark_artifact {
                if let Ok(Object::Name(typ)) = d.get(b"Type") {
                    let ts = String::from_utf8_lossy(typ);
                    if ts.eq_ignore_ascii_case("Background") {
                        is_background_artifact = true;
                    }
                }
            }
        }
    } else if tag.eq_ignore_ascii_case("OC") {
        if let Some(d) = &prop_dict {
            // 同时支持直接 OCG 与 OCMD（Optional Content Membership Dictionary 的 /OCGs）
            let mut ocg_dicts: Vec<&Dictionary> = vec![d];
            if d.get(b"Type")
                .ok()
                .and_then(obj_name_str)
                .is_some_and(|t| t.eq_ignore_ascii_case("OCMD"))
            {
                if let Ok(ocgs_obj) = d.get(b"OCGs") {
                    match ocgs_obj {
                        Object::Array(arr) => {
                            for item in arr {
                                if let Some(od) = resolve_dict(doc, item) {
                                    ocg_dicts.push(od);
                                }
                            }
                        }
                        other => {
                            if let Some(od) = resolve_dict(doc, other) {
                                ocg_dicts.push(od);
                            }
                        }
                    }
                }
            }
            for od in ocg_dicts {
                if let Ok(name_obj) = od.get(b"Name") {
                    if let Some(s) = decode_pdf_text_obj(doc, name_obj) {
                        if contains_ocg_watermark_cue(&s) {
                            is_watermark_ocg = true;
                        }
                        if ocg_name.is_none() {
                            ocg_name = Some(s);
                        }
                    }
                }
                if !is_watermark_ocg {
                    if let Some(usage) = od.get(b"Usage").ok().and_then(|o| resolve_dict(doc, o)) {
                        if usage
                            .get(b"Print")
                            .ok()
                            .and_then(|o| resolve_dict(doc, o))
                            .and_then(|p| p.get(b"Subtype").ok())
                            .and_then(obj_name_str)
                            .is_some_and(|s| s.eq_ignore_ascii_case("Watermark"))
                        {
                            is_watermark_ocg = true;
                        }
                    }
                }
            }
        }
    }

    MarkedContentFrame {
        tag: tag.to_string(),
        stream_id,
        start_op,
        is_watermark_artifact,
        is_background_artifact,
        is_header_footer_artifact,
        ocg_name,
        is_watermark_ocg,
        collected_texts: Vec::new(),
        collected_form_hashes: Vec::new(),
        collected_bbox: None,
        collected_font_size: None,
        collected_rotation_deg: None,
        collected_opacity: 1.0,
        collected_image_id: None,
        collected_width_pt: 0.0,
        collected_height_pt: 0.0,
    }
}

fn get_or_build_font_decoder(
    doc: &Document,
    font_id: ObjectId,
    cache: &mut AnalysisCache,
) -> FontDecoder {
    if let Some(existing) = cache.fonts.get(&font_id) {
        return existing.clone();
    }
    let decoder = build_font_decoder(doc, font_id);
    cache.fonts.insert(font_id, decoder.clone());
    decoder
}

fn build_font_decoder(doc: &Document, font_id: ObjectId) -> FontDecoder {
    let Ok(dict) = doc.get_dictionary(font_id) else {
        return FontDecoder {
            base_font: String::new(),
            to_unicode: None,
            differences: HashMap::new(),
            is_mac_roman: false,
            is_two_byte: false,
        };
    };

    let raw_base = dict
        .get(b"BaseFont")
        .ok()
        .and_then(obj_name_str)
        .unwrap_or("");
    let base_font = strip_subset_prefix(raw_base).to_string();
    let subtype = dict
        .get(b"Subtype")
        .ok()
        .and_then(obj_name_str)
        .unwrap_or("");
    let is_two_byte = subtype.eq_ignore_ascii_case("Type0");

    let to_unicode = dict
        .get(b"ToUnicode")
        .ok()
        .and_then(|o| o.as_reference().ok())
        .and_then(|id| doc.get_object(id).ok())
        .and_then(|o| o.as_stream().ok())
        .and_then(|s| decode_stream_bytes(s).ok())
        .and_then(|bytes| ToUnicodeCMap::parse(&bytes).ok());

    let mut is_mac_roman = false;
    let mut differences = HashMap::new();
    if let Ok(enc) = dict.get(b"Encoding") {
        match enc {
            Object::Name(n) => {
                if String::from_utf8_lossy(n).eq_ignore_ascii_case("MacRomanEncoding") {
                    is_mac_roman = true;
                }
            }
            Object::Dictionary(_) | Object::Reference(_) => {
                if let Some(enc_dict) = resolve_dict(doc, enc) {
                    if enc_dict
                        .get(b"BaseEncoding")
                        .ok()
                        .and_then(obj_name_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case("MacRomanEncoding"))
                    {
                        is_mac_roman = true;
                    }
                    if let Ok(Object::Array(diffs)) = enc_dict.get(b"Differences") {
                        let mut code: u32 = 0;
                        for item in diffs {
                            match item {
                                Object::Integer(i) => code = (*i).max(0) as u32,
                                Object::Name(gname) => {
                                    if code <= 255 {
                                        let g = String::from_utf8_lossy(gname);
                                        if let Some(ch) = glyph_name_to_char(&g) {
                                            differences.insert(code as u8, ch.to_string());
                                        }
                                    }
                                    code += 1;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    FontDecoder {
        base_font,
        to_unicode,
        differences,
        is_mac_roman,
        is_two_byte,
    }
}

fn get_or_build_image_fingerprint(
    doc: &Document,
    obj_id: ObjectId,
    stream: &Stream,
    cache: &mut AnalysisCache,
) -> ImageFingerprint {
    if let Some(existing) = cache.images.get(&obj_id) {
        return existing.clone();
    }
    let width = stream
        .dict
        .get(b"Width")
        .ok()
        .and_then(|o| resolve_number(doc, o))
        .unwrap_or(0.0)
        .max(0.0) as u32;
    let height = stream
        .dict
        .get(b"Height")
        .ok()
        .and_then(|o| resolve_number(doc, o))
        .unwrap_or(0.0)
        .max(0.0) as u32;
    let bpc = stream
        .dict
        .get(b"BitsPerComponent")
        .ok()
        .and_then(|o| resolve_number(doc, o))
        .unwrap_or(8.0) as u32;
    let cs_sig = describe_colorspace_sig(doc, stream.dict.get(b"ColorSpace").ok());

    let mut hasher = Sha256::new();
    hasher.update(width.to_le_bytes());
    hasher.update(height.to_le_bytes());
    hasher.update(bpc.to_le_bytes());
    hasher.update(cs_sig.as_bytes());
    hasher.update(b"|img|");
    hasher.update(&stream.content);

    let mut has_smask = false;
    if let Ok(smask_ref) = stream.dict.get(b"SMask").and_then(Object::as_reference) {
        if let Ok(smask_stream) = doc.get_object(smask_ref).and_then(Object::as_stream) {
            has_smask = true;
            let sw = smask_stream
                .dict
                .get(b"Width")
                .ok()
                .and_then(|o| resolve_number(doc, o))
                .unwrap_or(0.0) as u32;
            let sh = smask_stream
                .dict
                .get(b"Height")
                .ok()
                .and_then(|o| resolve_number(doc, o))
                .unwrap_or(0.0) as u32;
            hasher.update(b"|smask|");
            hasher.update(sw.to_le_bytes());
            hasher.update(sh.to_le_bytes());
            hasher.update(&smask_stream.content);
        }
    }

    let fp = ImageFingerprint {
        width,
        height,
        has_smask,
        content_hash: hex_prefix(&hasher.finalize(), 20),
        object_id: obj_id,
    };
    cache.images.insert(obj_id, fp.clone());
    fp
}

fn get_or_build_form_summary(
    doc: &Document,
    form_id: ObjectId,
    stream: &Stream,
    cache: &mut AnalysisCache,
) -> FormSummary {
    if let Some(existing) = cache.forms.get(&form_id) {
        return existing.clone();
    }

    let is_piece_watermark = stream
        .dict
        .get(b"PieceInfo")
        .ok()
        .and_then(|o| resolve_dict(doc, o))
        .is_some_and(|pi| {
            pi.get(b"ADBE_CompoundType")
                .ok()
                .and_then(|o| resolve_dict(doc, o))
                .and_then(|adbe| adbe.get(b"Private").ok())
                .and_then(obj_name_str)
                .is_some_and(|s| s.eq_ignore_ascii_case("Watermark"))
        });

    let bbox = stream
        .dict
        .get(b"BBox")
        .ok()
        .and_then(|o| parse_rect_obj(doc, o));
    let matrix = stream
        .dict
        .get(b"Matrix")
        .ok()
        .and_then(|o| o.as_array().ok())
        .and_then(|arr| parse_matrix_operands(arr))
        .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    let resources = stream
        .dict
        .get(b"Resources")
        .ok()
        .and_then(|o| resolve_dict(doc, o))
        .cloned()
        .unwrap_or_default();
    let ext_gs = extract_ext_gstates(doc, &resources);
    let fonts = extract_named_refs(doc, &resources, b"Font");
    let xobjects = extract_named_refs(doc, &resources, b"XObject");

    let mut min_opacity = 1.0_f32;
    let mut first_image_id = None;
    let mut text_parts = Vec::new();
    let mut raw_text = Vec::new();
    let mut img_hashes = Vec::new();
    let mut op_count = 0usize;
    let mut content_hasher = Sha256::new();

    if let Ok(bytes) = decode_stream_bytes(stream) {
        if let Ok(ops) = parse_content_stream(&bytes, false) {
            op_count = ops.len();
            let mut cur_font: Option<String> = None;
            for op in &ops {
                content_hasher.update(op.operator.as_bytes());
                content_hasher.update(b";");
                if op.is_inline_image {
                    if op.span.end <= bytes.len() {
                        content_hasher.update(&bytes[op.span.clone()]);
                    }
                    continue;
                }
                // 忽略依赖局部资源名的 Do/Tf/gs 名称，但哈希所有其他操作数，
                // 保证跨页不同资源名的相同水印可聚类，而不同正文页面 Form 绝不碰撞！
                if !matches!(op.operator.as_str(), "Do" | "Tf" | "gs") {
                    for operand in &op.operands {
                        hash_lopdf_operand(operand, &mut content_hasher);
                    }
                } else if op.operator == "Tf" {
                    if let Some(sz) = op.operands.get(1).and_then(obj_f64) {
                        content_hasher.update((sz * 100.0).round().to_bits().to_le_bytes());
                    }
                }
                match op.operator.as_str() {
                    "gs" => {
                        if let Some(n) = op.operands.first().and_then(obj_name_str) {
                            if let Some(p) = ext_gs.get(n) {
                                if let Some(ca) = p.fill_alpha {
                                    min_opacity = min_opacity.min(ca);
                                    content_hasher.update((ca * 100.0).round().to_bits().to_le_bytes());
                                }
                                if let Some(ca) = p.stroke_alpha {
                                    min_opacity = min_opacity.min(ca);
                                    content_hasher.update((ca * 100.0).round().to_bits().to_le_bytes());
                                }
                            }
                        }
                    }
                    "Tf" => {
                        cur_font = op.operands.first().and_then(obj_name_str).map(str::to_string);
                    }
                    "Tj" | "TJ" | "'" | "\"" => {
                        let fd = cur_font
                            .as_deref()
                            .and_then(|n| fonts.get(n))
                            .map(|&fid| get_or_build_font_decoder(doc, fid, cache));
                        collect_text_from_op(op, fd.as_ref(), &mut text_parts, &mut raw_text);
                    }
                    "Do" => {
                        if let Some(xn) = op.operands.first().and_then(obj_name_str) {
                            if let Some(&xid) = xobjects.get(xn) {
                                if let Ok(xs) = doc.get_object(xid).and_then(Object::as_stream) {
                                    if xs
                                        .dict
                                        .get(b"Subtype")
                                        .ok()
                                        .and_then(obj_name_str)
                                        == Some("Image")
                                    {
                                        let fp = get_or_build_image_fingerprint(doc, xid, xs, cache);
                                        if first_image_id.is_none() {
                                            first_image_id = Some(fp.object_id);
                                        }
                                        content_hasher.update(fp.content_hash.as_bytes());
                                        img_hashes.push(fp.content_hash);
                                    } else {
                                        content_hasher.update(&xs.content);
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let decoded_str = text_parts.join("").trim().to_string();
    let mut h = Sha256::new();
    h.update(content_hasher.finalize());
    h.update(b"|t|");
    h.update(normalize_watermark_text(&decoded_str).as_bytes());
    h.update(b"|r|");
    h.update(&raw_text);
    h.update(b"|i|");
    h.update(img_hashes.join(",").as_bytes());

    let summary = FormSummary {
        structural_hash: hex_prefix(&h.finalize(), 20),
        is_piece_watermark,
        decoded_text: if decoded_str.is_empty() {
            None
        } else {
            Some(truncate_chars(&decoded_str, 80))
        },
        min_opacity,
        first_image_id,
        bbox,
        matrix,
        op_count,
    };
    cache.forms.insert(form_id, summary.clone());
    summary
}

fn hash_lopdf_operand(operand: &Object, hasher: &mut Sha256) {
    match operand {
        Object::Integer(i) => {
            hasher.update(b"i:");
            hasher.update(i.to_le_bytes());
        }
        Object::Real(r) => {
            hasher.update(b"r:");
            let q = ((*r as f64) * 100.0).round() as i64;
            hasher.update(q.to_le_bytes());
        }
        Object::String(bytes, _) => {
            hasher.update(b"s:");
            hasher.update(bytes);
        }
        Object::Name(n) => {
            hasher.update(b"n:");
            hasher.update(n);
        }
        Object::Boolean(b) => {
            hasher.update(if *b { b"b:1" } else { b"b:0" });
        }
        Object::Array(arr) => {
            hasher.update(b"[");
            for item in arr {
                hash_lopdf_operand(item, hasher);
            }
            hasher.update(b"]");
        }
        _ => {}
    }
}

/// 将 PDF Image XObject（含可选 `/SMask` 透明通道）渲染为轻量 PNG Base64 缩略图，供 UI 直观展示
fn render_image_xobject_thumbnail(doc: &Document, obj_id: ObjectId) -> Option<String> {
    let stream = doc.get_object(obj_id).ok()?.as_stream().ok()?;
    let width = stream
        .dict
        .get(b"Width")
        .ok()
        .and_then(|o| resolve_number(doc, o))? as u32;
    let height = stream
        .dict
        .get(b"Height")
        .ok()
        .and_then(|o| resolve_number(doc, o))? as u32;
    if width == 0
        || height == 0
        || width > 10000
        || height > 10000
        || (width as u64).saturating_mul(height as u64) > MAX_THUMBNAIL_IMAGE_PIXELS
    {
        return None;
    }

    let mut rgba = decode_pdf_image_to_rgba(doc, stream, width, height)?;
    let (img_w, img_h) = rgba.dimensions();
    if img_w == 0 || img_h == 0 || (img_w as u64).saturating_mul(img_h as u64) > MAX_THUMBNAIL_IMAGE_PIXELS {
        return None;
    }

    // 合成 /SMask 灰度透明蒙版（使用实际解码后的 img_w/img_h 防止 DCTDecode 尺寸不符越界 panic）
    if let Ok(smask_ref) = stream.dict.get(b"SMask").and_then(Object::as_reference) {
        if let Ok(smask_stream) = doc.get_object(smask_ref).and_then(Object::as_stream) {
            let sw = smask_stream
                .dict
                .get(b"Width")
                .ok()
                .and_then(|o| resolve_number(doc, o))
                .unwrap_or(0.0)
                .max(0.0) as u32;
            let sh = smask_stream
                .dict
                .get(b"Height")
                .ok()
                .and_then(|o| resolve_number(doc, o))
                .unwrap_or(0.0)
                .max(0.0) as u32;
            if let Ok(smask_bytes) = decode_stream_bytes(smask_stream) {
                let needed = (sw as usize).checked_mul(sh as usize);
                if sw > 0 && sh > 0 && needed.is_some_and(|n| smask_bytes.len() >= n) {
                    for y in 0..img_h {
                        let sy = ((y as u64 * sh as u64) / img_h as u64).min(sh as u64 - 1) as usize;
                        for x in 0..img_w {
                            let sx = ((x as u64 * sw as u64) / img_w as u64).min(sw as u64 - 1) as usize;
                            if let Some(&alpha) = smask_bytes.get(sy * (sw as usize) + sx) {
                                rgba.get_pixel_mut(x, y)[3] = alpha;
                            }
                        }
                    }
                }
            }
        }
    }

    let dyn_img = DynamicImage::ImageRgba8(rgba);
    let thumb = if dyn_img.width() > 260 || dyn_img.height() > 120 {
        dyn_img.thumbnail(260, 120)
    } else {
        dyn_img
    };

    let mut png_bytes = Vec::new();
    thumb
        .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        general_purpose::STANDARD.encode(png_bytes)
    ))
}

fn decode_pdf_image_to_rgba(
    doc: &Document,
    stream: &Stream,
    width: u32,
    height: u32,
) -> Option<RgbaImage> {
    let filter = extract_first_filter_name(&stream.dict);
    if filter.eq_ignore_ascii_case("DCTDecode") {
        let img = image::load_from_memory(&stream.content).ok()?;
        return Some(img.to_rgba8());
    }

    let raw = decode_stream_bytes(stream).ok()?;
    let bpc = stream
        .dict
        .get(b"BitsPerComponent")
        .ok()
        .and_then(|o| resolve_number(doc, o))
        .unwrap_or(8.0) as u32;
    if bpc != 8 {
        return None;
    }

    let channels = detect_image_channels(doc, stream.dict.get(b"ColorSpace").ok(), width, height, raw.len());
    let pixels = (width as usize).checked_mul(height as usize)?;
    if raw.len() < pixels.checked_mul(channels)? {
        return None;
    }

    let mut img = ImageBuffer::<Rgba<u8>, Vec<u8>>::new(width, height);
    match channels {
        1 => {
            for (i, p) in img.pixels_mut().enumerate() {
                let v = raw[i];
                *p = Rgba([v, v, v, 255]);
            }
        }
        3 => {
            for (i, p) in img.pixels_mut().enumerate() {
                let off = i * 3;
                *p = Rgba([raw[off], raw[off + 1], raw[off + 2], 255]);
            }
        }
        4 => {
            // CMYK -> RGB
            for (i, p) in img.pixels_mut().enumerate() {
                let off = i * 4;
                let (c, m, y, k) = (
                    raw[off] as f32 / 255.0,
                    raw[off + 1] as f32 / 255.0,
                    raw[off + 2] as f32 / 255.0,
                    raw[off + 3] as f32 / 255.0,
                );
                let r = ((1.0 - c) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
                let g = ((1.0 - m) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
                let b = ((1.0 - y) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
                *p = Rgba([r, g, b, 255]);
            }
        }
        _ => return None,
    }
    Some(img)
}

fn detect_image_channels(
    doc: &Document,
    cs_obj: Option<&Object>,
    width: u32,
    height: u32,
    raw_len: usize,
) -> usize {
    let pixels = (width as usize).saturating_mul(height as usize).max(1);
    if let Some(obj) = cs_obj {
        let resolved = match obj {
            Object::Reference(id) => doc.get_object(*id).ok(),
            other => Some(other),
        };
        match resolved {
            Some(Object::Name(n)) => {
                let s = String::from_utf8_lossy(n);
                if s.eq_ignore_ascii_case("DeviceGray") || s.eq_ignore_ascii_case("CalGray") {
                    return 1;
                }
                if s.eq_ignore_ascii_case("DeviceRGB") || s.eq_ignore_ascii_case("CalRGB") {
                    return 3;
                }
                if s.eq_ignore_ascii_case("DeviceCMYK") {
                    return 4;
                }
            }
            Some(Object::Array(arr)) => {
                if let Some(kind) = arr.first().and_then(obj_name_str) {
                    if kind.eq_ignore_ascii_case("ICCBased") {
                        if let Some(icc_ref) = arr.get(1).and_then(|o| o.as_reference().ok()) {
                            if let Ok(icc_stream) = doc.get_object(icc_ref).and_then(Object::as_stream) {
                                if let Some(n) = icc_stream
                                    .dict
                                    .get(b"N")
                                    .ok()
                                    .and_then(|o| resolve_number(doc, o))
                                {
                                    let nc = n as usize;
                                    if matches!(nc, 1 | 3 | 4) {
                                        return nc;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let ratio = raw_len / pixels;
    match ratio {
        1 | 3 | 4 => ratio,
        _ => 3,
    }
}

fn describe_colorspace_sig(doc: &Document, cs_obj: Option<&Object>) -> String {
    let Some(obj) = cs_obj else {
        return "none".to_string();
    };
    let resolved = match obj {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    };
    match resolved {
        Some(Object::Name(n)) => String::from_utf8_lossy(n).to_string(),
        Some(Object::Array(arr)) => {
            let head = arr.first().and_then(obj_name_str).unwrap_or("arr");
            if head.eq_ignore_ascii_case("ICCBased") {
                if let Some(icc_ref) = arr.get(1).and_then(|o| o.as_reference().ok()) {
                    if let Ok(icc_stream) = doc.get_object(icc_ref).and_then(Object::as_stream) {
                        let n = icc_stream
                            .dict
                            .get(b"N")
                            .ok()
                            .and_then(|o| resolve_number(doc, o))
                            .unwrap_or(3.0) as u32;
                        return format!("ICCBased({n})");
                    }
                }
            }
            head.to_string()
        }
        _ => "other".to_string(),
    }
}

fn extract_first_filter_name(dict: &Dictionary) -> String {
    match dict.get(b"Filter").ok() {
        Some(Object::Name(n)) => String::from_utf8_lossy(n).to_string(),
        Some(Object::Array(arr)) => arr
            .first()
            .and_then(obj_name_str)
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    }
}

fn decode_stream_bytes(stream: &Stream) -> Result<Vec<u8>> {
    if stream.dict.get(b"Filter").is_err() {
        if stream.content.len() > MAX_WATERMARK_STREAM_DECODE_BYTES {
            bail!("内容流超过安全内存上限（64 MB）");
        }
        return Ok(stream.content.clone());
    }
    stream
        .decompressed_content_with_limit(MAX_WATERMARK_STREAM_DECODE_BYTES)
        .context("解压 PDF 流失败")
}

// ============================================================================
// 几何、文本与通用辅助工具
// ============================================================================

fn collect_text_from_op(
    op: &SpannedOp,
    decoder: Option<&FontDecoder>,
    out_chunks: &mut Vec<String>,
    out_raw: &mut Vec<u8>,
) {
    let mut handle_bytes = |bytes: &[u8]| {
        out_raw.extend_from_slice(bytes);
        if let Some(fd) = decoder {
            if let Some(decoded) = fd.decode_bytes(bytes) {
                out_chunks.push(decoded);
            }
        } else {
            let s: String = bytes.iter().map(|&b| decode_win_ansi_byte(b)).collect();
            out_chunks.push(s);
        }
    };
    match op.operator.as_str() {
        "Tj" | "'" => {
            if let Some(Object::String(bytes, _)) = op.operands.first() {
                handle_bytes(bytes);
            }
        }
        "\"" => {
            if let Some(Object::String(bytes, _)) = op.operands.get(2) {
                handle_bytes(bytes);
            }
        }
        "TJ" => {
            if let Some(Object::Array(arr)) = op.operands.first() {
                for item in arr {
                    if let Object::String(bytes, _) = item {
                        handle_bytes(bytes);
                    }
                }
            }
        }
        _ => {}
    }
}

fn collect_path_points(
    op: &SpannedOp,
    ctm: [f64; 6],
    pts: &mut Vec<(f64, f64)>,
    sig: &mut Vec<String>,
) {
    match op.operator.as_str() {
        "m" | "l" => {
            if let (Some(x), Some(y)) = (
                op.operands.first().and_then(obj_f64),
                op.operands.get(1).and_then(obj_f64),
            ) {
                pts.push(transform_point(ctm, x, y));
                sig.push(op.operator.clone());
            }
        }
        "c" => {
            if op.operands.len() >= 6 {
                for pair in [(0, 1), (2, 3), (4, 5)] {
                    if let (Some(x), Some(y)) = (
                        op.operands.get(pair.0).and_then(obj_f64),
                        op.operands.get(pair.1).and_then(obj_f64),
                    ) {
                        pts.push(transform_point(ctm, x, y));
                    }
                }
                sig.push("c".to_string());
            }
        }
        "v" | "y" => {
            if op.operands.len() >= 4 {
                for pair in [(0, 1), (2, 3)] {
                    if let (Some(x), Some(y)) = (
                        op.operands.get(pair.0).and_then(obj_f64),
                        op.operands.get(pair.1).and_then(obj_f64),
                    ) {
                        pts.push(transform_point(ctm, x, y));
                    }
                }
                sig.push(op.operator.clone());
            }
        }
        "re" => {
            if let (Some(x), Some(y), Some(w), Some(h)) = (
                op.operands.first().and_then(obj_f64),
                op.operands.get(1).and_then(obj_f64),
                op.operands.get(2).and_then(obj_f64),
                op.operands.get(3).and_then(obj_f64),
            ) {
                pts.push(transform_point(ctm, x, y));
                pts.push(transform_point(ctm, x + w, y));
                pts.push(transform_point(ctm, x + w, y + h));
                pts.push(transform_point(ctm, x, y + h));
                sig.push(format!("re:{}:{}", (w / 5.0).round(), (h / 5.0).round()));
            }
        }
        "h" => sig.push("h".to_string()),
        _ => {}
    }
}

fn normalize_ops_signature(ops: &[SpannedOp]) -> String {
    let mut parts = Vec::with_capacity(ops.len().min(64));
    for op in ops.iter().take(64) {
        parts.push(op.operator.as_str());
    }
    parts.join(" ")
}

fn hash_annot_appearance(doc: &Document, ap: &Object) -> Option<String> {
    let ap_dict = resolve_dict(doc, ap)?;
    let n_obj = ap_dict.get(b"N").ok()?;
    let stream = match n_obj {
        Object::Reference(id) => doc.get_object(*id).ok()?.as_stream().ok()?,
        Object::Stream(s) => s,
        _ => return None,
    };
    let bytes = decode_stream_bytes(stream).ok()?;
    Some(sha256_hex(&bytes))
}

fn decode_pdf_text_obj(doc: &Document, obj: &Object) -> Option<String> {
    let resolved = match obj {
        Object::Reference(id) => doc.get_object(*id).ok()?,
        other => other,
    };
    let Object::String(bytes, _) = resolved else {
        return None;
    };
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Some(String::from_utf8_lossy(&bytes[3..]).to_string());
    }
    Some(String::from_utf8_lossy(bytes).to_string())
}

fn parse_rect_obj(doc: &Document, obj: &Object) -> Option<[f64; 4]> {
    let arr = match obj {
        Object::Array(a) => a,
        Object::Reference(id) => doc.get_object(*id).ok()?.as_array().ok()?,
        _ => return None,
    };
    if arr.len() < 4 {
        return None;
    }
    let x0 = resolve_number(doc, &arr[0])?;
    let y0 = resolve_number(doc, &arr[1])?;
    let x1 = resolve_number(doc, &arr[2])?;
    let y1 = resolve_number(doc, &arr[3])?;
    Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
}

fn parse_matrix_operands(operands: &[Object]) -> Option<[f64; 6]> {
    if operands.len() < 6 {
        return None;
    }
    Some([
        obj_f64(&operands[0])?,
        obj_f64(&operands[1])?,
        obj_f64(&operands[2])?,
        obj_f64(&operands[3])?,
        obj_f64(&operands[4])?,
        obj_f64(&operands[5])?,
    ])
}

fn mul_matrix(m1: [f64; 6], m2: [f64; 6]) -> [f64; 6] {
    [
        m1[0] * m2[0] + m1[1] * m2[2],
        m1[0] * m2[1] + m1[1] * m2[3],
        m1[2] * m2[0] + m1[3] * m2[2],
        m1[2] * m2[1] + m1[3] * m2[3],
        m1[4] * m2[0] + m1[5] * m2[2] + m2[4],
        m1[4] * m2[1] + m1[5] * m2[3] + m2[5],
    ]
}

fn transform_point(m: [f64; 6], x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// 将 PDF 坐标点集（左下角原点）按页面 `/Rotate` 转换为前端预览归一化包围盒（左上角原点，0..1）
fn corners_to_norm_bbox_rotated(pts: &[(f64, f64)], media_box: [f64; 4], rotation: i64) -> [f32; 4] {
    let raw = corners_to_norm_bbox(pts, media_box);
    match rotation.rem_euclid(360) {
        90 => [1.0 - raw[3], raw[0], 1.0 - raw[1], raw[2]],
        180 => [1.0 - raw[2], 1.0 - raw[3], 1.0 - raw[0], 1.0 - raw[1]],
        270 => [raw[1], 1.0 - raw[2], raw[3], 1.0 - raw[0]],
        _ => raw,
    }
}

fn resolve_page_rotation(doc: &Document, page_id: ObjectId) -> i64 {
    let mut current = Some(page_id);
    let mut visited = HashSet::new();
    while let Some(id) = current {
        if !visited.insert(id) {
            break;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            break;
        };
        if let Ok(obj) = dict.get(b"Rotate") {
            if let Some(v) = resolve_number(doc, obj) {
                return (v.round() as i64).rem_euclid(360);
            }
        }
        current = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    0
}

fn union_bbox(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn estimate_text_advance_pt(decoded: &str, raw_len: usize, font_size: f64) -> f64 {
    if decoded.is_empty() {
        return (raw_len.max(2) as f64 * 0.5) * font_size * 0.6;
    }
    let units: f64 = decoded
        .chars()
        .map(|ch| {
            if ch.is_whitespace() {
                0.28
            } else if matches!(ch, 'i' | 'l' | 'I' | '1' | '.' | ',' | ':' | ';' | '|' | '!' | '\'' | '/') {
                0.30
            } else if ch.is_ascii() {
                0.50
            } else {
                1.0
            }
        })
        .sum();
    units * font_size
}

/// 标准化标准水印文本用于跨章聚类（将变动数字如章节 ID 折叠为 `#`）
fn normalize_standard_watermark_pattern(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_digits = false;
    for ch in text.trim().chars() {
        if ch.is_ascii_digit() {
            if !in_digits {
                out.push('#');
                in_digits = true;
            }
        } else {
            in_digits = false;
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

/// 将 PDF 坐标点集（左下角原点）转换为前端预览归一化包围盒（左上角原点，0..1）
fn corners_to_norm_bbox(pts: &[(f64, f64)], media_box: [f64; 4]) -> [f32; 4] {
    let w = (media_box[2] - media_box[0]).abs().max(1.0);
    let h = (media_box[3] - media_box[1]).abs().max(1.0);
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &(x, y) in pts {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let nx0 = ((min_x - media_box[0]) / w).clamp(0.0, 1.0) as f32;
    let nx1 = ((max_x - media_box[0]) / w).clamp(0.0, 1.0) as f32;
    let ny0 = ((media_box[3] - max_y) / h).clamp(0.0, 1.0) as f32;
    let ny1 = ((media_box[3] - min_y) / h).clamp(0.0, 1.0) as f32;
    [nx0.min(nx1), ny0.min(ny1), nx0.max(nx1), ny0.max(ny1)]
}

fn average_bbox(obs: &[Observation]) -> [f32; 4] {
    if obs.is_empty() {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let n = obs.len() as f32;
    let mut sum = [0.0_f32; 4];
    for o in obs {
        for i in 0..4 {
            sum[i] += o.bbox_norm[i];
        }
    }
    [sum[0] / n, sum[1] / n, sum[2] / n, sum[3] / n]
}

fn position_variance(obs: &[Observation]) -> f32 {
    if obs.len() < 2 {
        return 0.0;
    }
    let n = obs.len() as f32;
    let mean_x: f32 = obs.iter().map(|o| (o.bbox_norm[0] + o.bbox_norm[2]) * 0.5).sum::<f32>() / n;
    let mean_y: f32 = obs.iter().map(|o| (o.bbox_norm[1] + o.bbox_norm[3]) * 0.5).sum::<f32>() / n;
    let var: f32 = obs
        .iter()
        .map(|o| {
            let dx = (o.bbox_norm[0] + o.bbox_norm[2]) * 0.5 - mean_x;
            let dy = (o.bbox_norm[1] + o.bbox_norm[3]) * 0.5 - mean_y;
            (dx * dx + dy * dy).sqrt()
        })
        .sum::<f32>()
        / n;
    var
}

fn describe_position(bbox: [f32; 4]) -> String {
    let cx = (bbox[0] + bbox[2]) * 0.5;
    let cy = (bbox[1] + bbox[3]) * 0.5;
    let w = bbox[2] - bbox[0];
    let h = bbox[3] - bbox[1];
    if w >= 0.72 && h >= 0.72 {
        return "全页覆盖".to_string();
    }
    let v = if cy < 0.22 {
        "上"
    } else if cy > 0.78 {
        "下"
    } else {
        "中"
    };
    let h_pos = if cx < 0.34 {
        "左"
    } else if cx > 0.66 {
        "右"
    } else {
        "中"
    };
    match (h_pos, v) {
        ("左", "上") => "左上角".to_string(),
        ("右", "上") => "右上角".to_string(),
        ("左", "下") => "左下角".to_string(),
        ("右", "下") => "右下角".to_string(),
        ("中", "上") => "顶部居中".to_string(),
        ("中", "下") => "底部居中".to_string(),
        ("左", "中") => "左侧中部".to_string(),
        ("右", "中") => "右侧中部".to_string(),
        _ => "页面居中".to_string(),
    }
}

fn is_top_or_bottom_margin(bbox: [f32; 4]) -> bool {
    let cy = (bbox[1] + bbox[3]) * 0.5;
    cy <= 0.12 || cy >= 0.88
}

fn normalize_angle_deg(deg: f32) -> f32 {
    let mut a = deg % 360.0;
    if a > 180.0 {
        a -= 360.0;
    }
    if a < -180.0 {
        a += 360.0;
    }
    if a.abs() < 0.5 {
        0.0
    } else {
        a
    }
}

fn is_diagonal_angle(deg: f32) -> bool {
    let m = deg.abs() % 90.0;
    m >= 10.0 && m <= 80.0
}

fn looks_like_pure_page_number(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.len() > 28 {
        return false;
    }
    let stripped: String = t
        .chars()
        .filter(|c| !matches!(c, '-' | '—' | '–' | '·' | '|' | '[' | ']' | '(' | ')' | ' ' | '\t'))
        .collect();
    if stripped.is_empty() {
        return false;
    }
    if stripped.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    if stripped.chars().all(|c| matches!(c.to_ascii_lowercase(), 'i' | 'v' | 'x' | 'l' | 'c' | 'd' | 'm'))
        && stripped.len() <= 7
    {
        return true;
    }
    let low = t.to_lowercase();
    if (low.starts_with("page ") || low.starts_with("p."))
        && low.chars().any(|c| c.is_ascii_digit())
        && low.len() <= 18
    {
        return true;
    }
    if t.starts_with('第') && (t.ends_with('页') || t.contains("页/共")) && t.chars().any(|c| c.is_ascii_digit()) {
        return true;
    }
    if let Some((a, b)) = stripped.split_once('/') {
        if !a.is_empty()
            && !b.is_empty()
            && a.chars().all(|c| c.is_ascii_digit())
            && b.chars().all(|c| c.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

fn contains_generic_watermark_cue(text: &str) -> bool {
    let low = text.to_lowercase();
    [
        "水印",
        "watermark",
        "版权",
        "copyright",
        "all rights reserved",
        "机密",
        "保密",
        "confidential",
        "内部资料",
        "仅供",
        "严禁",
        "草稿",
        "draft",
        "sample",
        "do not distribute",
        "do not copy",
        "试读",
        "样章",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

fn contains_ocg_watermark_cue(name: &str) -> bool {
    let low = name.to_lowercase();
    ["watermark", "水印", "draft", "草稿", "confidential", "机密", "样章", "试读"]
        .iter()
        .any(|kw| low.contains(kw))
}

fn normalize_watermark_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn strip_subset_prefix(name: &str) -> &str {
    if name.len() > 7
        && name.as_bytes()[6] == b'+'
        && name.as_bytes()[..6].iter().all(|b| b.is_ascii_uppercase())
    {
        &name[7..]
    } else {
        name
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in s.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn format_page_ranges(pages: &BTreeSet<u32>) -> String {
    if pages.is_empty() {
        return String::new();
    }
    let mut ranges = Vec::new();
    let mut iter = pages.iter().copied();
    let mut start = iter.next().unwrap();
    let mut prev = start;
    for p in iter {
        if p == prev + 1 {
            prev = p;
        } else {
            if start == prev {
                ranges.push(start.to_string());
            } else {
                ranges.push(format!("{start}-{prev}"));
            }
            start = p;
            prev = p;
        }
    }
    if start == prev {
        ranges.push(start.to_string());
    } else {
        ranges.push(format!("{start}-{prev}"));
    }
    if ranges.len() > 5 {
        format!("{} 等", ranges[..5].join(", "))
    } else {
        ranges.join(", ")
    }
}

fn obj_name_str(obj: &Object) -> Option<&str> {
    match obj {
        Object::Name(bytes) => std::str::from_utf8(bytes).ok(),
        _ => None,
    }
}

fn obj_f64(obj: &Object) -> Option<f64> {
    match obj {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    }
}

fn resolve_number(doc: &Document, obj: &Object) -> Option<f64> {
    match obj {
        Object::Reference(id) => doc.get_object(*id).ok().and_then(obj_f64),
        other => obj_f64(other),
    }
}

fn sha256_hex(data: &[u8]) -> String {
    hex_prefix(&Sha256::digest(data), 16)
}

fn hex_prefix(bytes: &[u8], hex_chars: usize) -> String {
    let mut out = String::with_capacity(hex_chars);
    for &b in bytes {
        if out.len() >= hex_chars {
            break;
        }
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out.truncate(hex_chars);
    out
}

fn decode_win_ansi_byte(b: u8) -> char {
    match b {
        0x80 => '€',
        0x85 => '…',
        0x91 => '‘',
        0x92 => '’',
        0x93 => '“',
        0x94 => '”',
        0x95 => '•',
        0x96 => '–',
        0x97 => '—',
        0x99 => '™',
        _ => b as char,
    }
}

fn decode_mac_roman_byte(b: u8) -> char {
    match b {
        0xA9 => '©',
        0xAA => '™',
        0xC9 => '…',
        0xD0 => '–',
        0xD1 => '—',
        0xD2 => '“',
        0xD3 => '”',
        0xD4 => '‘',
        0xD5 => '’',
        _ => b as char,
    }
}

fn glyph_name_to_char(name: &str) -> Option<char> {
    match name {
        "space" => Some(' '),
        "copyright" => Some('©'),
        "registered" => Some('®'),
        "trademark" => Some('™'),
        "hyphen" | "minus" => Some('-'),
        "endash" => Some('–'),
        "emdash" => Some('—'),
        "period" => Some('.'),
        "comma" => Some(','),
        "colon" => Some(':'),
        "slash" => Some('/'),
        _ if name.len() == 1 => name.chars().next(),
        _ => None,
    }
}

// ============================================================================
// 单元测试：覆盖合成多页非标准水印、标准水印、页眉页脚保护、图形状态栈完整与独立移除
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    /// 构建 5 页 PDF：每页含独立正文、每页不同资源名的半透明文字水印 + 图片水印（带 SMask）+ 普通不透明页眉/页码
    fn build_synthetic_watermark_pdf(path: &Path) {
        let mut doc = Document::with_version("1.6");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });

        let mut kids = Vec::new();
        // 4x4 RGBA 标志像素 + 4x4 Gray SMask
        let rgb_bytes = vec![200u8; 4 * 4 * 3];
        let smask_bytes = vec![180u8; 4 * 4];

        for i in 0..5u32 {
            // 每页故意创建独立的 ExtGState 和 Image/SMask 对象，且资源名每页都不同！
            let gs_txt = doc.add_object(dictionary! { "ca" => 0.3_f32, "CA" => 0.3_f32 });
            let gs_img = doc.add_object(dictionary! { "ca" => 0.3_f32, "CA" => 0.3_f32 });
            let smask_id = doc.add_object(Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Image",
                    "Width" => 4,
                    "Height" => 4,
                    "ColorSpace" => "DeviceGray",
                    "BitsPerComponent" => 8,
                },
                smask_bytes.clone(),
            ));
            let img_id = doc.add_object(Stream::new(
                dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Image",
                    "Width" => 4,
                    "Height" => 4,
                    "ColorSpace" => "DeviceRGB",
                    "BitsPerComponent" => 8,
                    "SMask" => smask_id,
                },
                rgb_bytes.clone(),
            ));

            let gs0_name = format!("Xi{}", i * 5);
            let f_wm_name = format!("Xi{}", i * 5 + 1);
            let gs1_name = format!("Xi{}", i * 5 + 2);
            let img_name = format!("Xi{}", i * 5 + 4);

            // 模拟 iText 5.5.13 三段流结构：流0开 q，流1画正文+页码，流2先 Q 再画两个水印
            let s0 = doc.add_object(Stream::new(dictionary! {}, b"q\n".to_vec()));
            let body_stream = format!(
                "BT /F0 12 Tf 1 0 0 1 60 500 Tm (Main Body Page {}) Tj ET\n\
                 BT /F0 9 Tf 1 0 0 1 200 640 Tm (CHAPTER ONE) Tj ET\n\
                 BT /F0 9 Tf 1 0 0 1 220 20 Tm ({}) Tj ET\n",
                i + 1,
                i + 1
            );
            let s1 = doc.add_object(Stream::new(dictionary! {}, body_stream.into_bytes()));
            let wm_stream = format!(
                " Q\nq\n/{gs0_name} gs\nBT\n/{f_wm_name} 8 Tf\n1 0 0 1 0 10 Tm\n(Copyright Sample Press) Tj\nET\n\
                 /{gs1_name} gs\nq 200 0 0 50 241 0 cm /{img_name} Do Q\nQ\n"
            );
            let s2 = doc.add_object(Stream::new(dictionary! {}, wm_stream.into_bytes()));

            let mut ext_gs = Dictionary::new();
            ext_gs.set(gs0_name.as_bytes(), gs_txt);
            ext_gs.set(gs1_name.as_bytes(), gs_img);

            let mut fonts = Dictionary::new();
            fonts.set(b"F0", font_id);
            fonts.set(f_wm_name.as_bytes(), font_id);

            let mut xobjs = Dictionary::new();
            xobjs.set(img_name.as_bytes(), img_id);

            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 441.into(), 670.into()],
                "Resources" => dictionary! {
                    "ExtGState" => ext_gs,
                    "Font" => fonts,
                    "XObject" => xobjs,
                },
                "Contents" => vec![s0.into(), s1.into(), s2.into()],
            });
            kids.push(page_id.into());
        }

        doc.objects.insert(
            pages_id,
            dictionary! {
                "Type" => "Pages",
                "Kids" => kids,
                "Count" => 5,
            }
            .into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        doc.save(path).unwrap();
    }

    #[test]
    fn clusters_distinct_resource_names_and_removes_selectively_preserving_body() {
        let input = temp_named_path("docsy_wm_synth_in", "pdf");
        let out_txt_only = temp_named_path("docsy_wm_synth_txt", "pdf");
        let out_both = temp_named_path("docsy_wm_synth_both", "pdf");
        let _g1 = TempPathGuard::new(input.clone());
        let _g2 = TempPathGuard::new(out_txt_only.clone());
        let _g3 = TempPathGuard::new(out_both.clone());
        build_synthetic_watermark_pdf(&input);

        // 1. 深度检测必须将 5 页共 10 处绘制准确聚为 2 个高置信度候选项，不把页码/不透明页眉当水印
        let detected = detect_pdf_watermarks(&WatermarkDetectArgs {
            input_path: input.to_string_lossy().to_string(),
            mode: "deep".to_string(),
            max_pages: None,
        })
        .unwrap();

        let text_wm = detected
            .candidates
            .iter()
            .find(|c| c.kind == "text" && c.default_selected)
            .expect("should detect text watermark");
        let img_wm = detected
            .candidates
            .iter()
            .find(|c| c.kind == "image" && c.default_selected)
            .expect("should detect image watermark");

        assert_eq!(text_wm.page_count, 5);
        assert_eq!(img_wm.page_count, 5);
        assert_eq!(text_wm.position_label, "左下角");
        assert_eq!(img_wm.position_label, "右下角");
        assert!(img_wm.thumbnail_data_url.as_deref().is_some_and(|s| s.starts_with("data:image/png;base64,")));
        // 页码和普通不透明页眉不得默认勾选
        assert_eq!(
            detected.candidates.iter().filter(|c| c.default_selected).count(),
            2
        );

        // 2. 仅移除文字水印 -> 图片水印仍在，正文仍在，文字水印消失
        let r1 = remove_pdf_watermarks(&WatermarkRemoveArgs {
            input_path: input.to_string_lossy().to_string(),
            output_path: Some(out_txt_only.to_string_lossy().to_string()),
            output_dir: None,
            mode: "deep".to_string(),
            candidate_ids: vec![text_wm.id.clone()],
            pages: None,
        })
        .unwrap();
        assert_eq!(r1.pages_modified, 5);

        let after_txt = detect_pdf_watermarks(&WatermarkDetectArgs {
            input_path: out_txt_only.to_string_lossy().to_string(),
            mode: "deep".to_string(),
            max_pages: None,
        })
        .unwrap();
        assert!(after_txt.candidates.iter().all(|c| !(c.kind == "text" && c.default_selected)));
        assert!(after_txt.candidates.iter().any(|c| c.kind == "image" && c.page_count == 5));

        // 验证正文文本保留完整
        let doc_check = Document::load(&out_txt_only).unwrap();
        let p1_text = doc_check.extract_text(&[1]).unwrap_or_default();
        assert!(p1_text.contains("Main Body Page 1"), "body text must remain intact: {p1_text}");
        assert!(!p1_text.contains("Copyright Sample Press"), "text watermark must be removed");

        // 3. 同时移除文字和图片水印 -> 两者全部消失，正文保留，且支持指定页码范围
        let r2 = remove_pdf_watermarks(&WatermarkRemoveArgs {
            input_path: input.to_string_lossy().to_string(),
            output_path: Some(out_both.to_string_lossy().to_string()),
            output_dir: None,
            mode: "deep".to_string(),
            candidate_ids: vec![text_wm.id.clone(), img_wm.id.clone()],
            pages: Some(vec![1, 3]),
        })
        .unwrap();
        assert_eq!(r2.pages_modified, 2);

        let after_partial = detect_pdf_watermarks(&WatermarkDetectArgs {
            input_path: out_both.to_string_lossy().to_string(),
            mode: "deep".to_string(),
            max_pages: None,
        })
        .unwrap();
        for c in after_partial.candidates.iter().filter(|c| c.default_selected) {
            assert_eq!(c.page_count, 3, "only pages 2,4,5 should keep watermarks");
        }
    }

    #[test]
    fn detects_standard_watermark_annotation_and_artifact() {
        let input = temp_named_path("docsy_wm_std_in", "pdf");
        let output = temp_named_path("docsy_wm_std_out", "pdf");
        let _g1 = TempPathGuard::new(input.clone());
        let _g2 = TempPathGuard::new(output.clone());

        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let annot_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Watermark",
            "Rect" => vec![50.into(), 50.into(), 250.into(), 120.into()],
            "Contents" => Object::string_literal("CONFIDENTIAL"),
        });
        let link_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => vec![10.into(), 10.into(), 100.into(), 30.into()],
        });
        let stream_id = doc.add_object(Stream::new(
            dictionary! {},
            b"BT /F0 12 Tf 1 0 0 1 50 700 Tm (Normal Text) Tj ET\n/Artifact <</Subtype /Watermark>> BDC BT /F0 36 Tf 1 0 0 1 100 400 Tm (DRAFT) Tj ET EMC\n".to_vec(),
        ));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F0" => font_id } },
            "Contents" => stream_id,
            "Annots" => vec![annot_id.into(), link_id.into()],
        });
        doc.objects.insert(
            pages_id,
            dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 }.into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        doc.save(&input).unwrap();

        let detected = detect_pdf_watermarks(&WatermarkDetectArgs {
            input_path: input.to_string_lossy().to_string(),
            mode: "standard".to_string(),
            max_pages: None,
        })
        .unwrap();
        assert_eq!(detected.candidates.len(), 2);

        let ids: Vec<String> = detected.candidates.iter().map(|c| c.id.clone()).collect();
        remove_pdf_watermarks(&WatermarkRemoveArgs {
            input_path: input.to_string_lossy().to_string(),
            output_path: Some(output.to_string_lossy().to_string()),
            output_dir: None,
            mode: "standard".to_string(),
            candidate_ids: ids,
            pages: None,
        })
        .unwrap();

        // 验证 Link 批注和正文文字均保留，Watermark 批注与 Artifact 水印均已清除
        let cleaned = Document::load(&output).unwrap();
        let cleaned_text = cleaned.extract_text(&[1]).unwrap_or_default();
        assert!(cleaned_text.contains("Normal Text"));
        assert!(!cleaned_text.contains("DRAFT"));
        let p1_id = *cleaned.get_pages().get(&1).unwrap();
        let annots = cleaned
            .get_dictionary(p1_id)
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(annots.len(), 1, "Link annotation must be preserved while Watermark annotation is removed");
    }

    #[test]
    fn verifies_real_sample_pdf_when_env_provided() {
        let Ok(sample_path) = std::env::var("DOCSY_WATERMARK_SAMPLE_PDF") else {
            return;
        };
        let input = PathBuf::from(&sample_path);
        assert!(input.exists(), "sample PDF not found: {sample_path}");

        let t0 = std::time::Instant::now();
        let det = detect_pdf_watermarks(&WatermarkDetectArgs {
            input_path: sample_path.clone(),
            mode: "deep".to_string(),
            max_pages: None,
        })
        .unwrap();
        let detect_ms = t0.elapsed().as_millis();
        println!(
            "=== REAL SAMPLE DETECT ({} pages, {} ms) ===",
            det.total_pages, detect_ms
        );
        for c in &det.candidates {
            println!(
                "  [{}] kind={} src={} score={} risk={} sel={} pages={}/{} pos={} opacity={:?} thumb={} text={:?} reasons={:?}",
                c.id,
                c.kind,
                c.source,
                c.score,
                c.risk_level,
                c.default_selected,
                c.page_count,
                c.total_pages,
                c.position_label,
                c.opacity,
                c.thumbnail_data_url.as_ref().map(|s| s.len()).unwrap_or(0),
                c.preview_text,
                c.reasons
            );
        }

        let selected: Vec<&WatermarkCandidate> =
            det.candidates.iter().filter(|c| c.default_selected).collect();
        assert_eq!(selected.len(), 2, "expected exactly 2 default-selected watermark candidates");
        let text_c = selected.iter().find(|c| c.kind == "text").expect("text watermark");
        let img_c = selected.iter().find(|c| c.kind == "image").expect("image watermark");
        assert_eq!(text_c.page_count, 449);
        assert_eq!(img_c.page_count, 449);
        assert!(
            text_c
                .preview_text
                .as_deref()
                .is_some_and(|t| t.contains("Oxford University Press")),
            "decoded text should contain Oxford University Press, got {:?}",
            text_c.preview_text
        );
        assert!(img_c.thumbnail_data_url.is_some(), "image watermark must include thumbnail");

        // Test single-page preview speed & result
        let tp = std::time::Instant::now();
        let prev = preview_pdf_watermark_removal(&WatermarkPreviewArgs {
            input_path: sample_path.clone(),
            mode: "deep".to_string(),
            candidate_ids: vec![text_c.id.clone(), img_c.id.clone()],
            page: 10,
            dpi: 120,
        })
        .unwrap();
        println!(
            "=== SINGLE PAGE PREVIEW p10: {} ms, removed_on_page={}, png_b64_len={} ===",
            tp.elapsed().as_millis(),
            prev.removed_on_page,
            prev.image_data_url.len()
        );
        assert_eq!(prev.removed_on_page, 2);

        // Test text-only removal, image-only removal, and both removal
        let out_txt = temp_named_path("law101_no_text_wm", "pdf");
        let out_img = temp_named_path("law101_no_img_wm", "pdf");
        let out_both = temp_named_path("law101_no_both_wm", "pdf");
        let _g1 = TempPathGuard::new(out_txt.clone());
        let _g2 = TempPathGuard::new(out_img.clone());
        let _g3 = TempPathGuard::new(out_both.clone());

        let tr1 = std::time::Instant::now();
        let res_txt = remove_pdf_watermarks(&WatermarkRemoveArgs {
            input_path: sample_path.clone(),
            output_path: Some(out_txt.to_string_lossy().to_string()),
            output_dir: None,
            mode: "deep".to_string(),
            candidate_ids: vec![text_c.id.clone()],
            pages: None,
        })
        .unwrap();
        println!(
            "=== REMOVE TEXT ONLY: {} ms, pages={}, removed={} ===",
            tr1.elapsed().as_millis(),
            res_txt.pages_modified,
            res_txt.removed_occurrences
        );
        assert_eq!(res_txt.pages_modified, 449);

        let res_img = remove_pdf_watermarks(&WatermarkRemoveArgs {
            input_path: sample_path.clone(),
            output_path: Some(out_img.to_string_lossy().to_string()),
            output_dir: None,
            mode: "deep".to_string(),
            candidate_ids: vec![img_c.id.clone()],
            pages: None,
        })
        .unwrap();
        assert_eq!(res_img.pages_modified, 449);

        let res_both = remove_pdf_watermarks(&WatermarkRemoveArgs {
            input_path: sample_path.clone(),
            output_path: Some(out_both.to_string_lossy().to_string()),
            output_dir: None,
            mode: "deep".to_string(),
            candidate_ids: vec![text_c.id.clone(), img_c.id.clone()],
            pages: None,
        })
        .unwrap();
        assert_eq!(res_both.pages_modified, 449);

        // Re-detect on cleaned output -> 0 default-selected watermarks left
        let after_both = detect_pdf_watermarks(&WatermarkDetectArgs {
            input_path: out_both.to_string_lossy().to_string(),
            mode: "deep".to_string(),
            max_pages: None,
        })
        .unwrap();
        assert_eq!(after_both.total_pages, 449);
        assert_eq!(
            after_both
                .candidates
                .iter()
                .filter(|c| c.default_selected)
                .count(),
            0,
            "all watermarks should be removed"
        );

        // Verify qpdf --check passes on output
        let qpdf_bin = crate::external::QpdfTool.binary_path().unwrap();
        let chk = std::process::Command::new(qpdf_bin)
            .arg("--check")
            .arg(&out_both)
            .output()
            .unwrap();
        assert!(
            super::super::qpdf::status_is_success(&chk.status),
            "qpdf --check failed: {}",
            String::from_utf8_lossy(&chk.stderr)
        );

        // Pixel diff acceptance on page 10: top 85% (body) must have 0 changed pixels, bottom 15% must change!
        let orig_png = render_pdf_page_to_png(&input, 10, 120).unwrap();
        let clean_png = render_pdf_page_to_png(&out_both, 10, 120).unwrap();
        let _gp1 = TempPathGuard::new(orig_png.clone());
        let _gp2 = TempPathGuard::new(clean_png.clone());
        let img_a = image::open(&orig_png).unwrap().to_rgb8();
        let img_b = image::open(&clean_png).unwrap().to_rgb8();
        assert_eq!(img_a.dimensions(), img_b.dimensions());
        let (w, h) = img_a.dimensions();
        let split_y = (h as f32 * 0.85) as u32;
        let mut body_diff = 0u64;
        let mut bottom_diff = 0u64;
        for y in 0..h {
            for x in 0..w {
                if img_a.get_pixel(x, y) != img_b.get_pixel(x, y) {
                    if y < split_y {
                        body_diff += 1;
                    } else {
                        bottom_diff += 1;
                    }
                }
            }
        }
        println!("=== PIXEL DIFF p10: body_diff={body_diff}, bottom_diff={bottom_diff} ===");
        assert_eq!(body_diff, 0, "body region must be 100% visually unchanged");
        assert!(bottom_diff > 100, "watermark region must be visibly cleaned");
    }

    #[test]
    fn verifies_second_real_sample_pdf_when_env_provided() {
        let Ok(sample_path) = std::env::var("DOCSY_WATERMARK_SAMPLE_PDF_2") else {
            return;
        };
        let t0 = std::time::Instant::now();
        let det = detect_pdf_watermarks(&WatermarkDetectArgs {
            input_path: sample_path.clone(),
            mode: "deep".to_string(),
            max_pages: None,
        })
        .unwrap();
        println!(
            "=== SAMPLE 2 DETECT ({} pages, {} ms, scanned={:?}) ===",
            det.total_pages,
            t0.elapsed().as_millis(),
            det.scanned_pages
        );
        println!("scan_only_warning={:?}", det.scan_only_warning);
        for c in &det.candidates {
            println!(
                "  [{}] kind={} src={} score={} risk={} sel={} pages={}/{} ranges={} pos={} bbox={:?} rot={} fs={:?} text={:?}",
                c.id,
                c.kind,
                c.source,
                c.score,
                c.risk_level,
                c.default_selected,
                c.page_count,
                c.total_pages,
                c.page_ranges,
                c.position_label,
                c.bbox_norm,
                c.rotation_deg,
                c.font_size,
                c.preview_text
            );
        }
        assert_eq!(det.scanned_pages, vec![1, 2, 3, 4, 5, 6]);
        assert!(det.scan_only_warning.is_some());
        let wm = det
            .candidates
            .iter()
            .find(|c| c.default_selected)
            .expect("should detect right-margin OUP watermark");
        assert_eq!(wm.page_count, 552);
        assert_eq!(wm.position_label, "右侧中部");
        assert!(wm.bbox_norm[0] > 0.90, "watermark must lie on right margin, got {:?}", wm.bbox_norm);
        assert!(
            wm.preview_text
                .as_deref()
                .is_some_and(|t| t.contains("Downloaded from academic.oup.com")),
            "expected decoded OUP watermark text, got {:?}",
            wm.preview_text
        );

        // Verify surgical removal on page 7: left 90% body untouched, right 10% cleaned!
        let out = temp_named_path("amlaw_cleaned", "pdf");
        let _g = TempPathGuard::new(out.clone());
        let rem = remove_pdf_watermarks(&WatermarkRemoveArgs {
            input_path: sample_path.clone(),
            output_path: Some(out.to_string_lossy().to_string()),
            output_dir: None,
            mode: "deep".to_string(),
            candidate_ids: vec![wm.id.clone()],
            pages: None,
        })
        .unwrap();
        assert_eq!(rem.pages_modified, 552);

        let orig_png = render_pdf_page_to_png(Path::new(&sample_path), 7, 120).unwrap();
        let clean_png = render_pdf_page_to_png(&out, 7, 120).unwrap();
        let _gp1 = TempPathGuard::new(orig_png.clone());
        let _gp2 = TempPathGuard::new(clean_png.clone());
        let img_a = image::open(&orig_png).unwrap().to_rgb8();
        let img_b = image::open(&clean_png).unwrap().to_rgb8();
        let (w, h) = img_a.dimensions();
        let split_x = (w as f32 * 0.90) as u32;
        let mut body_diff = 0u64;
        let mut right_diff = 0u64;
        for y in 0..h {
            for x in 0..w {
                if img_a.get_pixel(x, y) != img_b.get_pixel(x, y) {
                    if x < split_x {
                        body_diff += 1;
                    } else {
                        right_diff += 1;
                    }
                }
            }
        }
        println!("=== SAMPLE 2 PIXEL DIFF p7: body_diff={body_diff}, right_diff={right_diff} ===");
        assert_eq!(body_diff, 0, "body text must be 100% visually unchanged");
        assert!(right_diff > 100, "right-margin watermark must be removed");
    }

    #[test]
    fn byte_span_removal_preserves_inline_image_and_bt_persistent_state() {
        // Contains an inline image (BI..ID..EI), a watermark BT..ET that sets /F1 12 Tf,
        // and a following body BT..ET that relies on /F1 12 Tf without re-calling Tf!
        let raw = b"q\n10 0 0 10 50 50 cm\nBI\n/W 1 /H 1 /CS /G /BPC 8\nID \x80\nEI\nQ\n\
            q /GS1 gs BT /F1 12 Tf 1 0 0 1 10 10 Tm (CONFIDENTIAL) Tj ET Q\n\
            BT /F1 12 Tf 1 0 0 1 10 20 Tm (WATERMARK) Tj ET\n\
            BT 1 0 0 1 10 300 Tm (Important Legal Body) Tj ET\n";
        let ops = parse_content_stream(raw, true).expect("inline image stream must parse strictly");
        assert!(ops.iter().any(|o| o.is_inline_image), "inline image must be detected");

        // Locate the second BT..ET (WATERMARK)
        let bt_positions: Vec<usize> = ops
            .iter()
            .enumerate()
            .filter_map(|(i, o)| (o.operator == "BT").then_some(i))
            .collect();
        let et_positions: Vec<usize> = ops
            .iter()
            .enumerate()
            .filter_map(|(i, o)| (o.operator == "ET").then_some(i))
            .collect();
        assert_eq!(bt_positions.len(), 3);
        let edit = StreamRangeEdit {
            start_op: bt_positions[1],
            end_op: et_positions[1],
            safe_draw_only_if_unbalanced: false,
            preserve_text_state: true,
        };
        let actions = compute_safe_removal_actions(&ops, &[edit]);
        let out = apply_byte_span_edits(raw, &ops, &actions);
        let out_str = String::from_utf8_lossy(&out);

        // 1. Inline image bytes preserved verbatim!
        assert!(out.windows(23).any(|w| w == b"BI\n/W 1 /H 1 /CS /G /BPC 8".get(..23).unwrap_or(&[])));
        assert!(out_str.contains("ID "));
        assert!(out_str.contains("\nEI\n"));
        // 2. Watermark text removed, but its persistent `/F1 12 Tf` kept for body text!
        assert!(!out_str.contains("(WATERMARK)"));
        assert!(out_str.contains("/F1 12 Tf"));
        assert!(out_str.contains("(Important Legal Body)"));
        // 3. Resulting stream still parses strictly with 0 skipped bytes
        let reparsed = parse_content_stream(&out, true).expect("output stream must remain valid");
        assert!(reparsed.iter().any(|o| o.is_inline_image));
    }

    #[test]
    fn q_wrapper_expansion_never_swallows_tr3_ocr_or_shading() {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let gs_id = doc.add_object(lopdf::dictionary! { "Type" => "ExtGState", "ca" => 0.3, "CA" => 0.3 });
        let img_id = doc.add_object(Object::Stream(Stream::new(
            lopdf::dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 20,
                "Height" => 10,
                "ColorSpace" => "DeviceGray",
                "BitsPerComponent" => 8,
            },
            vec![128u8; 200],
        )));
        let font_id = doc.add_object(lopdf::dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        // Single `q..Q` contains watermark image /Im1 Do PLUS invisible Tr 3 OCR text layer!
        let stream_bytes = b"q /GS1 gs 100 0 0 30 10 10 cm /Im1 Do BT /F1 10 Tf 3 Tr 10 200 Tm (OCR Searchable Text) Tj ET Q";
        let content_id = doc.add_object(Object::Stream(Stream::new(Dictionary::new(), stream_bytes.to_vec())));
        let page_id = doc.add_object(lopdf::dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => lopdf::dictionary! {
                "ExtGState" => lopdf::dictionary! { "GS1" => gs_id },
                "XObject" => lopdf::dictionary! { "Im1" => img_id },
                "Font" => lopdf::dictionary! { "F1" => font_id },
            },
            "Contents" => content_id,
        });
        doc.objects.insert(pages_id, Object::Dictionary(lopdf::dictionary! {
            "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
        }));
        let cat_id = doc.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", cat_id);

        let page_map = doc.get_pages();
        let mut cache = AnalysisCache::new();
        let obs = extract_page_observations(&doc, &page_map, 1, DetectMode::Deep, &mut cache).unwrap();
        let img_obs = obs.observations.iter().find(|o| o.kind == ObsKind::Image).expect("image obs");
        match &img_obs.targets[0] {
            RemovalTarget::StreamOps { start_op, end_op, .. } => {
                // Must only target the single `/Im1 Do`, NOT expand to `q..Q` (which would wipe OCR text)!
                assert_eq!(start_op, end_op, "must not expand q..Q over Tr 3 OCR text layer");
            }
            other => panic!("unexpected target: {other:?}"),
        }
    }

    #[test]
    fn full_page_body_wrapper_form_with_internal_transparency_is_not_deleted() {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let gs_half = doc.add_object(lopdf::dictionary! { "Type" => "ExtGState", "ca" => 0.5 });
        let font_id = doc.add_object(lopdf::dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });

        let mut page_refs = Vec::new();
        for p in 1..=3 {
            // Each page is wrapped in an opaque full-page Form XObject containing an internal semi-transparent shadow
            // and >12 body ops with different text per page.
            let body_ops = format!(
                "q /GS5 gs 10 10 100 20 re f Q \
                 BT /F1 12 Tf 50 700 Tm (Page {p} unique legal content paragraph A) Tj ET \
                 BT /F1 12 Tf 50 680 Tm (Page {p} unique legal content paragraph B) Tj ET \
                 BT /F1 12 Tf 50 660 Tm (Page {p} unique legal content paragraph C) Tj ET \
                 BT /F1 12 Tf 50 640 Tm (Page {p} unique legal content paragraph D) Tj ET"
            );
            let form_id = doc.add_object(Object::Stream(Stream::new(
                lopdf::dictionary! {
                    "Type" => "XObject",
                    "Subtype" => "Form",
                    "FormType" => 1,
                    "BBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                    "Resources" => lopdf::dictionary! {
                        "ExtGState" => lopdf::dictionary! { "GS5" => gs_half },
                        "Font" => lopdf::dictionary! { "F1" => font_id },
                    },
                },
                body_ops.into_bytes(),
            )));
            let content_id = doc.add_object(Object::Stream(Stream::new(
                Dictionary::new(),
                b"q /Fm0 Do Q".to_vec(),
            )));
            let page_id = doc.add_object(lopdf::dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => lopdf::dictionary! {
                    "XObject" => lopdf::dictionary! { "Fm0" => form_id },
                },
                "Contents" => content_id,
            });
            page_refs.push(Object::Reference(page_id));
        }
        doc.objects.insert(pages_id, Object::Dictionary(lopdf::dictionary! {
            "Type" => "Pages", "Kids" => page_refs, "Count" => 3,
        }));
        let cat_id = doc.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", cat_id);

        let analysis = analyze_document(&doc, DetectMode::Deep, None, false).unwrap();
        assert!(
            analysis.clusters.iter().all(|c| !c.candidate.default_selected),
            "full-page body-wrapper Form XObjects must never be default-selected as watermarks"
        );
    }

    #[test]
    fn shared_contents_stream_copy_on_write_preserves_untargeted_page_and_rejects_invalid_pages() {
        let dir = temp_named_path("wm_shared_stream_cow", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let input = dir.join("shared.pdf");
        let output = dir.join("out_p1.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let gs_id = doc.add_object(lopdf::dictionary! { "Type" => "ExtGState", "ca" => 0.3, "CA" => 0.3 });
        let font_id = doc.add_object(lopdf::dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        // Shared content stream referenced by BOTH page 1 and page 2!
        let shared_stream = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            b"BT /F1 12 Tf 50 700 Tm (Body Text) Tj ET\nq /GS1 gs BT /F1 24 Tf 100 100 Tm (DRAFT WATERMARK) Tj ET Q\n".to_vec(),
        )));
        let mut kids = Vec::new();
        for _ in 0..2 {
            let pid = doc.add_object(lopdf::dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => lopdf::dictionary! {
                    "ExtGState" => lopdf::dictionary! { "GS1" => gs_id },
                    "Font" => lopdf::dictionary! { "F1" => font_id },
                },
                "Contents" => shared_stream,
            });
            kids.push(Object::Reference(pid));
        }
        doc.objects.insert(pages_id, Object::Dictionary(lopdf::dictionary! {
            "Type" => "Pages", "Kids" => kids, "Count" => 2,
        }));
        let cat_id = doc.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", cat_id);
        doc.save(&input).unwrap();

        let det = detect_pdf_watermarks(&WatermarkDetectArgs {
            input_path: input.to_string_lossy().to_string(),
            mode: "deep".to_string(),
            max_pages: None,
        })
        .unwrap();
        let wm = det
            .candidates
            .iter()
            .find(|c| c.preview_text.as_deref().is_some_and(|t| t.contains("DRAFT WATERMARK")))
            .expect("should detect draft watermark");

        // E2-25: out-of-range page filter must return Err instead of silently removing ALL pages
        let bad_pages = remove_pdf_watermarks(&WatermarkRemoveArgs {
            input_path: input.to_string_lossy().to_string(),
            output_path: Some(output.to_string_lossy().to_string()),
            output_dir: None,
            mode: "deep".to_string(),
            candidate_ids: vec![wm.id.clone()],
            pages: Some(vec![99]),
        });
        assert!(bad_pages.is_err(), "out-of-range pages must error, not default to all pages");
        assert!(!output.exists());

        // E2-03: Remove ONLY on page 1; page 2 must still contain DRAFT WATERMARK!
        let rem = remove_pdf_watermarks(&WatermarkRemoveArgs {
            input_path: input.to_string_lossy().to_string(),
            output_path: Some(output.to_string_lossy().to_string()),
            output_dir: None,
            mode: "deep".to_string(),
            candidate_ids: vec![wm.id.clone()],
            pages: Some(vec![1]),
        })
        .unwrap();
        assert_eq!(rem.pages_modified, 1);

        let out_doc = Document::load(&output).unwrap();
        let out_pages = out_doc.get_pages();
        let p1_bytes = out_doc.get_page_content(out_pages[&1]);
        let p2_bytes = out_doc.get_page_content(out_pages[&2]);
        assert!(!String::from_utf8_lossy(&p1_bytes).contains("DRAFT WATERMARK"), "page 1 watermark should be removed");
        assert!(String::from_utf8_lossy(&p1_bytes).contains("Body Text"), "page 1 body must stay");
        assert!(String::from_utf8_lossy(&p2_bytes).contains("DRAFT WATERMARK"), "page 2 shared stream must remain untouched");
    }

    #[test]
    fn removes_indirect_annots_array_and_replaces_unbalanced_path_paint_with_n() {
        // 1. Test unbalanced path painting neutralization (E2-22)
        let raw = b"/Artifact << /Subtype /Watermark >> BDC q 0 0 100 100 re f EMC 200 200 50 50 re S Q";
        let ops = parse_content_stream(raw, true).unwrap();
        let emc_idx = ops.iter().position(|o| o.operator == "EMC").unwrap();
        let actions = compute_safe_removal_actions(
            &ops,
            &[StreamRangeEdit {
                start_op: 0,
                end_op: emc_idx,
                safe_draw_only_if_unbalanced: true,
                preserve_text_state: false,
            }],
        );
        let edited = String::from_utf8(apply_byte_span_edits(raw, &ops, &actions)).unwrap();
        assert!(edited.contains("\nn\n"), "unbalanced path fill must be neutralized with `n`");
        assert!(!edited.contains(" re f "), "watermark fill must be gone");

        // 2. Test indirect /Annots array removal (E2-21)
        let dir = temp_named_path("wm_indirect_annots", "dir");
        fs::create_dir_all(&dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let input = dir.join("indirect_annot.pdf");
        let output = dir.join("cleaned.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let wm_annot = doc.add_object(lopdf::dictionary! {
            "Type" => "Annot",
            "Subtype" => "Watermark",
            "Rect" => vec![0.into(), 0.into(), 200.into(), 80.into()],
            "Contents" => Object::string_literal("STD WATERMARK"),
        });
        let keep_annot = doc.add_object(lopdf::dictionary! {
            "Type" => "Annot",
            "Subtype" => "Text",
            "Rect" => vec![10.into(), 10.into(), 40.into(), 40.into()],
            "Contents" => Object::string_literal("Keep note"),
        });
        // Indirect /Annots array!
        let annots_arr_id = doc.add_object(Object::Array(vec![
            Object::Reference(wm_annot),
            Object::Reference(keep_annot),
        ]));
        let page_id = doc.add_object(lopdf::dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Annots" => annots_arr_id,
        });
        doc.objects.insert(pages_id, Object::Dictionary(lopdf::dictionary! {
            "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
        }));
        let cat_id = doc.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", cat_id);
        doc.save(&input).unwrap();

        let det = detect_pdf_watermarks(&WatermarkDetectArgs {
            input_path: input.to_string_lossy().to_string(),
            mode: "standard".to_string(),
            max_pages: None,
        })
        .unwrap();
        assert_eq!(det.candidates.len(), 1);
        remove_pdf_watermarks(&WatermarkRemoveArgs {
            input_path: input.to_string_lossy().to_string(),
            output_path: Some(output.to_string_lossy().to_string()),
            output_dir: None,
            mode: "standard".to_string(),
            candidate_ids: vec![det.candidates[0].id.clone()],
            pages: None,
        })
        .unwrap();

        // Re-detect on output: Watermark annot must be completely gone while Text annot stays!
        let det_after = detect_pdf_watermarks(&WatermarkDetectArgs {
            input_path: output.to_string_lossy().to_string(),
            mode: "standard".to_string(),
            max_pages: None,
        })
        .unwrap();
        assert!(det_after.candidates.is_empty(), "indirect /Annots watermark must be removed");
        let out_doc = Document::load(&output).unwrap();
        let out_page = out_doc.get_pages()[&1];
        let out_annots = out_doc.get_dictionary(out_page).unwrap().get(b"Annots").unwrap();
        let arr = match out_annots {
            Object::Array(a) => a.clone(),
            Object::Reference(r) => out_doc.get_object(*r).unwrap().as_array().unwrap().clone(),
            _ => vec![],
        };
        assert_eq!(arr.len(), 1, "non-watermark Text annot must be preserved");
    }
}
