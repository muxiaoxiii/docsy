use anyhow::{bail, Context, Result};
use base64::Engine as _;
use crate::external::ExternalTool;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug)]
pub struct CliOutcome {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug)]
enum CliError {
    Usage(String),
    Runtime(anyhow::Error),
}

impl CliError {
    fn usage(msg: impl Into<String>) -> Self {
        Self::Usage(msg.into())
    }
}

impl From<anyhow::Error> for CliError {
    fn from(err: anyhow::Error) -> Self {
        Self::Runtime(err)
    }
}

impl From<serde_json::Error> for CliError {
    fn from(err: serde_json::Error) -> Self {
        Self::Runtime(err.into())
    }
}

type CliResult<T> = std::result::Result<T, CliError>;

/// Parsed CLI options and positionals after removing global flags (`--json`, `-h/--help`, `-V/--version`).
#[derive(Debug, Default)]
struct ParsedArgs {
    positionals: Vec<String>,
    options: BTreeMap<String, Vec<String>>,
    flags: std::collections::BTreeSet<String>,
}

impl ParsedArgs {
    fn parse(tokens: &[String]) -> CliResult<Self> {
        let mut out = Self::default();
        let mut i = 0;
        let mut after_double_dash = false;
        while i < tokens.len() {
            let tok = &tokens[i];
            if after_double_dash {
                out.positionals.push(tok.clone());
                i += 1;
                continue;
            }
            if tok == "--" {
                after_double_dash = true;
                i += 1;
                continue;
            }
            if let Some(raw_flag) = tok.strip_prefix("--") {
                if let Some((k, v)) = raw_flag.split_once('=') {
                    out.options.entry(k.to_string()).or_default().push(v.to_string());
                    i += 1;
                } else if is_boolean_only_flag(raw_flag) {
                    out.flags.insert(raw_flag.to_string());
                    i += 1;
                } else if i + 1 < tokens.len()
                    && tokens[i + 1] != "--"
                    && !tokens[i + 1].starts_with("--")
                {
                    out.options
                        .entry(raw_flag.to_string())
                        .or_default()
                        .push(tokens[i + 1].clone());
                    i += 2;
                } else {
                    out.flags.insert(raw_flag.to_string());
                    i += 1;
                }
                continue;
            }
            if tok.starts_with('-') && tok.len() > 1 && !tok[1..].starts_with(|c: char| c.is_ascii_digit()) {
                out.flags.insert(tok.trim_start_matches('-').to_string());
                i += 1;
                continue;
            }
            out.positionals.push(tok.clone());
            i += 1;
        }
        Ok(out)
    }

    fn has_flag(&self, name: &str) -> bool {
        if self.flags.contains(name) {
            return true;
        }
        matches!(
            self.options.get(name).and_then(|v| v.last()).map(String::as_str),
            Some("true") | Some("1") | Some("yes")
        )
    }

    fn opt(&self, name: &str) -> Option<&str> {
        self.options.get(name).and_then(|v| v.last()).map(String::as_str)
    }

    fn require_opt(&self, name: &str) -> CliResult<&str> {
        self.opt(name)
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| CliError::usage(format!("缺少必要参数 --{name}")))
    }

    fn pos(&self, idx: usize, label: &str) -> CliResult<String> {
        self.positionals
            .get(idx)
            .cloned()
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| CliError::usage(format!("缺少位置参数: {label}")))
    }

    fn opt_f64(&self, name: &str) -> CliResult<Option<f64>> {
        match self.opt(name) {
            Some(raw) => raw
                .parse::<f64>()
                .map(Some)
                .map_err(|_| CliError::usage(format!("参数 --{name} 不是合法数字: {raw}"))),
            None => Ok(None),
        }
    }

    fn opt_f32(&self, name: &str) -> CliResult<Option<f32>> {
        self.opt_f64(name).map(|v| v.map(|n| n as f32))
    }

    fn opt_u32(&self, name: &str) -> CliResult<Option<u32>> {
        match self.opt(name) {
            Some(raw) => raw
                .parse::<u32>()
                .map(Some)
                .map_err(|_| CliError::usage(format!("参数 --{name} 不是合法非负整数: {raw}"))),
            None => Ok(None),
        }
    }

    fn opt_u8(&self, name: &str) -> CliResult<Option<u8>> {
        match self.opt(name) {
            Some(raw) => raw
                .parse::<u8>()
                .map(Some)
                .map_err(|_| CliError::usage(format!("参数 --{name} 不是合法整数: {raw}"))),
            None => Ok(None),
        }
    }

    fn opt_usize(&self, name: &str) -> CliResult<Option<usize>> {
        match self.opt(name) {
            Some(raw) => raw
                .parse::<usize>()
                .map(Some)
                .map_err(|_| CliError::usage(format!("参数 --{name} 不是合法非负整数: {raw}"))),
            None => Ok(None),
        }
    }
}

fn is_boolean_only_flag(name: &str) -> bool {
    matches!(
        name,
        "json"
            | "help"
            | "version"
            | "duplex"
            | "remove"
            | "detect"
            | "remove-blank"
            | "landscape"
            | "smart-cut"
            | "no-smart-cut"
            | "header-date"
            | "no-header-date"
            | "no-footer"
            | "auto-meta"
            | "show-filename"
            | "stdin"
            | "overwrite"
            | "no-history"
            | "include-sample"
    )
}

pub fn run_from_env() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = execute_cli(&args);
    if !outcome.stdout.is_empty() {
        println!("{}", outcome.stdout);
    }
    if !outcome.stderr.is_empty() {
        eprintln!("{}", outcome.stderr);
    }
    outcome.exit_code
}

pub fn execute_cli(raw_args: &[String]) -> CliOutcome {
    let mut json_mode = false;
    let mut want_help = false;
    let mut want_version = false;
    let mut filtered = Vec::with_capacity(raw_args.len());

    let mut after_double_dash = false;
    let mut i = 0;
    while i < raw_args.len() {
        let arg = &raw_args[i];
        if after_double_dash {
            filtered.push(arg.clone());
            i += 1;
            continue;
        }
        if arg == "--" {
            after_double_dash = true;
            filtered.push(arg.clone());
            i += 1;
            continue;
        }
        match arg.as_str() {
            "--json" => {
                json_mode = true;
                i += 1;
            }
            "-h" | "--help" => {
                want_help = true;
                i += 1;
            }
            "-V" | "--version" => {
                want_version = true;
                i += 1;
            }
            _ => {
                filtered.push(arg.clone());
                if let Some(raw_flag) = arg.strip_prefix("--") {
                    if !raw_flag.contains('=')
                        && !is_boolean_only_flag(raw_flag)
                        && i + 1 < raw_args.len()
                    {
                        // Pass option value through untouched so `--text --help` is not misread as global help.
                        filtered.push(raw_args[i + 1].clone());
                        i += 2;
                        continue;
                    }
                }
                i += 1;
            }
        }
    }

    let app_version = env!("CARGO_PKG_VERSION");

    if want_version && filtered.is_empty() {
        return if json_mode {
            ok_json("version", json!({ "name": "docsy-cli", "version": app_version }))
        } else {
            CliOutcome {
                exit_code: 0,
                stdout: format!("docsy-cli {app_version}"),
                stderr: String::new(),
            }
        };
    }

    if want_help || filtered.is_empty() {
        let help = format_help(&filtered);
        return if json_mode {
            ok_json(
                "help",
                json!({
                    "help": help,
                    "capabilities": capabilities_catalog()
                }),
            )
        } else {
            CliOutcome {
                exit_code: 0,
                stdout: help,
                stderr: String::new(),
            }
        };
    }

    let command_name = command_label(&filtered);
    match dispatch_command(&filtered) {
        Ok(data) => {
            if json_mode {
                ok_json(&command_name, data)
            } else {
                CliOutcome {
                    exit_code: 0,
                    stdout: serde_json::to_string_pretty(&data).unwrap_or_else(|_| data.to_string()),
                    stderr: String::new(),
                }
            }
        }
        Err(CliError::Usage(msg)) => {
            if json_mode {
                err_json(2, &command_name, &msg)
            } else {
                CliOutcome {
                    exit_code: 2,
                    stdout: String::new(),
                    stderr: format!("参数错误: {msg}\n使用 `docsy-cli --help` 查看用法"),
                }
            }
        }
        Err(CliError::Runtime(err)) => {
            let msg = format!("{err:#}");
            if json_mode {
                err_json(1, &command_name, &msg)
            } else {
                CliOutcome {
                    exit_code: 1,
                    stdout: String::new(),
                    stderr: format!("执行失败: {msg}"),
                }
            }
        }
    }
}

fn ok_json(command: &str, data: Value) -> CliOutcome {
    let envelope = json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "command": command,
        "data": data,
    });
    CliOutcome {
        exit_code: 0,
        stdout: serde_json::to_string(&envelope).unwrap_or_else(|_| "{\"ok\":true}".to_string()),
        stderr: String::new(),
    }
}

fn err_json(code: i32, command: &str, error: &str) -> CliOutcome {
    let envelope = json!({
        "ok": false,
        "version": env!("CARGO_PKG_VERSION"),
        "command": command,
        "error": error,
    });
    CliOutcome {
        exit_code: code,
        stdout: serde_json::to_string(&envelope).unwrap_or_else(|_| "{\"ok\":false}".to_string()),
        stderr: String::new(),
    }
}

fn command_label(tokens: &[String]) -> String {
    match (tokens.first(), tokens.get(1)) {
        (Some(a), Some(b)) if !b.starts_with('-') && !matches!(a.as_str(), "capabilities") => {
            format!("{a} {b}")
        }
        (Some(a), _) => a.clone(),
        _ => String::new(),
    }
}

fn dispatch_command(tokens: &[String]) -> CliResult<Value> {
    let group = tokens.first().map(String::as_str).unwrap_or("");
    match group {
        "capabilities" => Ok(capabilities_catalog()),
        "tools" => dispatch_tools(&tokens[1..]),
        "update" => dispatch_update(&tokens[1..]),
        "pdf" => dispatch_pdf(&tokens[1..]),
        "evidence" => dispatch_evidence(&tokens[1..]),
        "md" => dispatch_markdown(&tokens[1..]),
        "template" => dispatch_template(&tokens[1..]),
        "video" => dispatch_video(&tokens[1..]),
        "image" => dispatch_image(&tokens[1..]),
        other => Err(CliError::usage(format!("未知命令组: {other}"))),
    }
}

// ── Utilities ──

const MAX_EXPANDED_PAGES: usize = 100_000;

pub fn parse_page_spec(spec: &str) -> Result<Vec<u32>> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        bail!("页码范围不能为空");
    }
    let mut pages = Vec::new();
    for part in trimmed.split([',', '，']) {
        let item = part.trim();
        if item.is_empty() {
            continue;
        }
        if let Some((a, b)) = item.split_once('-').or_else(|| item.split_once('–')) {
            let start: u32 = a
                .trim()
                .parse()
                .with_context(|| format!("无效起始页码: {item}"))?;
            let end: u32 = b
                .trim()
                .parse()
                .with_context(|| format!("无效结束页码: {item}"))?;
            if start == 0 || end < start {
                bail!("页码区间无效: {item}");
            }
            let span = (end - start) as usize + 1;
            if pages.len().saturating_add(span) > MAX_EXPANDED_PAGES {
                bail!("页码范围过大（最多允许展开 {MAX_EXPANDED_PAGES} 页）: {item}");
            }
            for p in start..=end {
                pages.push(p);
            }
        } else {
            let p: u32 = item
                .parse()
                .with_context(|| format!("无效页码: {item}"))?;
            if p == 0 {
                bail!("页码必须从 1 开始: {item}");
            }
            if pages.len() >= MAX_EXPANDED_PAGES {
                bail!("页码数量超过上限（最多 {MAX_EXPANDED_PAGES} 页）");
            }
            pages.push(p);
        }
    }
    if pages.is_empty() {
        bail!("未解析到有效页码");
    }
    Ok(pages)
}

pub fn parse_split_ranges(spec: &str) -> Result<Vec<Value>> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        bail!("拆分范围不能为空");
    }
    let mut items = Vec::new();
    for (idx, chunk) in trimmed.split([';', '；', '\n']).enumerate() {
        let entry = chunk.trim();
        if entry.is_empty() {
            continue;
        }
        let (name, range_part) = if let Some((n, r)) = entry.split_once('=') {
            (n.trim().to_string(), r.trim())
        } else {
            (format!("分段_{}", idx + 1), entry)
        };
        let (start, end) = if let Some((a, b)) = range_part.split_once('-') {
            (
                a.trim()
                    .parse::<u32>()
                    .with_context(|| format!("无效起始页: {entry}"))?,
                b.trim()
                    .parse::<u32>()
                    .with_context(|| format!("无效结束页: {entry}"))?,
            )
        } else {
            let p = range_part
                .parse::<u32>()
                .with_context(|| format!("无效页码: {entry}"))?;
            (p, p)
        };
        if start == 0 || end < start {
            bail!("无效拆分范围: {entry}");
        }
        items.push(json!({
            "name": name,
            "pageStart": start,
            "pageEnd": end,
        }));
    }
    if items.is_empty() {
        bail!("未解析到有效拆分区间");
    }
    Ok(items)
}

fn read_json_arg(raw: &str) -> Result<Value> {
    let text = if raw == "-" {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .context("读取标准输入 JSON 失败")?;
        buf
    } else if let Some(path) = raw.strip_prefix('@') {
        std::fs::read_to_string(path).with_context(|| format!("读取 JSON 文件失败: {path}"))?
    } else {
        raw.to_string()
    };
    serde_json::from_str(&text).context("解析 JSON 参数失败")
}

fn merge_json_objects(base: &mut Value, overlay: Value) {
    match (base.as_object_mut(), overlay) {
        (Some(base_obj), Value::Object(over_map)) => {
            for (k, v) in over_map {
                base_obj.insert(k, v);
            }
        }
        (_, other) => {
            *base = other;
        }
    }
}

fn read_stdin_text() -> Result<String> {
    let mut buf = String::new();
    std::io::stdin()
        .read_to_string(&mut buf)
        .context("从标准输入读取文本失败")?;
    Ok(buf)
}

// ── Tools & Update Commands ──

fn dispatch_tools(tokens: &[String]) -> CliResult<Value> {
    let sub = tokens.first().map(String::as_str).unwrap_or("");
    if sub != "check" {
        return Err(CliError::usage("tools 仅支持 `docsy-cli tools check [--name <tool>]`"));
    }
    let args = ParsedArgs::parse(&tokens[1..])?;
    if let Some(name) = args.opt("name") {
        if name.eq_ignore_ascii_case("doc2x") {
            let path = crate::doc2docx::converter_path();
            return Ok(json!({
                "name": "doc2x",
                "status": {
                    "available": path.is_some(),
                    "path": path.map(|p| p.display().to_string()),
                    "source": if crate::doc2docx::converter_path().is_some() { "bundled" } else { "missing" },
                }
            }));
        }
        let status = crate::external::check_by_name(name);
        return Ok(json!({ "name": name, "status": status }));
    }
    let names = ["qpdf", "ffmpeg", "poppler", "libreoffice", "word", "wps"];
    let mut map = serde_json::Map::new();
    for name in names {
        map.insert(name.to_string(), serde_json::to_value(crate::external::check_by_name(name)).map_err(anyhow::Error::from)?);
    }
    map.insert(
        "doc2x".to_string(),
        json!({
            "available": crate::doc2docx::converter_path().is_some(),
            "path": crate::doc2docx::converter_path().map(|p| p.display().to_string()),
        }),
    );
    Ok(Value::Object(map))
}

fn dispatch_update(tokens: &[String]) -> CliResult<Value> {
    let sub = tokens.first().map(String::as_str).unwrap_or("");
    if sub != "check" {
        return Err(CliError::usage("update 目前支持 `docsy-cli update check`"));
    }
    let status = crate::updater::check_for_update()?;
    Ok(serde_json::to_value(status).map_err(anyhow::Error::from)?)
}

// ── PDF Subcommands ──

fn dispatch_pdf(tokens: &[String]) -> CliResult<Value> {
    let sub = tokens.first().map(String::as_str).unwrap_or("");
    let rest = tokens.get(1..).unwrap_or(&[]);
    let args = ParsedArgs::parse(rest)?;

    match sub {
        "inspect" => pdf_inspect(&args),
        "merge" => pdf_merge(&args),
        "extract" => pdf_extract(&args),
        "split" => pdf_split(&args),
        "crop" => pdf_crop(&args),
        "compress" => pdf_compress(&args),
        "optimize" => pdf_optimize(&args),
        "unlock" => pdf_unlock(&args),
        "anti-copy" => pdf_anti_copy(&args),
        "bookmarks" => pdf_bookmarks(&args),
        "word-to-pdf" => pdf_word_to_pdf(&args),
        "image-to-pdf" => pdf_image_to_pdf(&args),
        "long-slice" => pdf_long_slice(&args),
        "long-slice-meta" => pdf_long_slice_meta(&args),
        "render-preview" => pdf_render_preview(&args),
        _ => Err(CliError::usage(format!("未知 pdf 子命令: {sub}"))),
    }
}

fn pdf_inspect(args: &ParsedArgs) -> CliResult<Value> {
    let input = args.pos(0, "<input.pdf>")?;
    let path = Path::new(&input);
    let qpdf_info = crate::pdf::qpdf::inspect(&input)?;
    let bookmarks = crate::pdf::bookmarks::has_pdf_bookmarks(path).unwrap_or(false);
    let signatures = crate::pdf::signatures::inspect_signatures(path).ok();
    let anti_copy = crate::pdf::anti_ocr::detect_anti_copy(path).ok();
    let long_slice_meta = crate::pdf::long_slice::inspect_long_slice_metadata(path).ok();
    Ok(json!({
        "inputPath": input,
        "encrypted": qpdf_info.encrypted,
        "pages": qpdf_info.pages,
        "hasBookmarks": bookmarks,
        "signatures": signatures,
        "antiCopy": anti_copy,
        "captureMeta": long_slice_meta,
    }))
}

fn pdf_merge(args: &ParsedArgs) -> CliResult<Value> {
    if args.positionals.len() < 2 {
        return Err(CliError::usage("pdf merge 需要至少 2 个输入文件"));
    }
    let output = args.require_opt("output")?;
    let duplex = args.has_flag("duplex");
    let req = crate::pdf::backend::MergeRequest {
        inputs: args.positionals.clone(),
        output_path: std::path::PathBuf::from(output),
        policy: crate::pdf::backend::OutputPolicy::for_policy(
            crate::pdf::backend::MergePolicy::Print,
            duplex,
        ),
        preferred_backend: None,
        conversion_state: Some(Arc::new(crate::ConversionState::new())),
    };
    let res = crate::pdf::backend::dispatch_merge(&req).map_err(anyhow::Error::from)?;
    Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
}

fn pdf_extract(args: &ParsedArgs) -> CliResult<Value> {
    let input = args.pos(0, "<input.pdf>")?;
    let spec = args.require_opt("pages")?;
    let pages = parse_page_spec(spec)?;
    let req = crate::pdf::backend::ExtractRequest {
        input_path: std::path::PathBuf::from(input),
        pages,
        output_dir: args.opt("output-dir").map(std::path::PathBuf::from),
        output_path: args.opt("output").map(std::path::PathBuf::from),
        preferred_backend: None,
    };
    let res = crate::pdf::backend::dispatch_extract(&req).map_err(anyhow::Error::from)?;
    Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
}

fn pdf_split(args: &ParsedArgs) -> CliResult<Value> {
    let mut payload = match args.opt("args-json") {
        Some(raw) => read_json_arg(raw)?,
        None => json!({}),
    };
    let mut overlay = serde_json::Map::new();
    if let Some(input) = args.positionals.first() {
        overlay.insert("inputPath".into(), json!(input));
    }
    if let Some(dir) = args.opt("output-dir") {
        overlay.insert("outputDir".into(), json!(dir));
    }
    if let Some(ranges) = args.opt("ranges") {
        overlay.insert("items".into(), Value::Array(parse_split_ranges(ranges)?));
    }
    if args.has_flag("remove-blank") {
        overlay.insert("removeBlankPages".into(), json!(true));
    }
    merge_json_objects(&mut payload, Value::Object(overlay));
    let parsed: crate::pdf::split::SplitMergedArgs =
        serde_json::from_value(payload).context("pdf split 参数缺失或格式无效（需要 inputPath/outputDir/items）")?;
    let res = crate::pdf::split::split_merged(&parsed)?;
    Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
}

fn pdf_crop(args: &ParsedArgs) -> CliResult<Value> {
    let mut payload = match args.opt("args-json") {
        Some(raw) => read_json_arg(raw)?,
        None => json!({}),
    };
    let mut overlay = serde_json::Map::new();
    if let Some(input) = args.positionals.first() {
        overlay.insert("inputPath".into(), json!(input));
    }
    if let Some(dir) = args.opt("output-dir") {
        overlay.insert("outputDir".into(), json!(dir));
    }
    for key in ["left", "top", "right", "bottom"] {
        if let Some(v) = args.opt_f32(key)? {
            overlay.insert(key.into(), json!(v));
        }
    }
    if let Some(ppi) = args.opt_u32("target-ppi")? {
        overlay.insert("targetPpi".into(), json!(ppi));
    }
    if let Some(q) = args.opt_u8("jpeg-quality")? {
        overlay.insert("jpegQuality".into(), json!(q));
    }
    merge_json_objects(&mut payload, Value::Object(overlay));
    if let Some(spec) = args.opt("pages") {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("pages".into(), json!(parse_page_spec(spec)?));
        }
    } else if payload.get("pages").is_none() {
        let input_path = payload
            .get("inputPath")
            .and_then(|v| v.as_str())
            .ok_or_else(|| CliError::usage("pdf crop 需要 <input.pdf> 或 args-json 中的 inputPath"))?;
        let total = crate::pdf::page_info::get_page_infos(input_path)?.len();
        let all_pages: Vec<u32> = (1..=total as u32).collect();
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("pages".into(), json!(all_pages));
        }
    }
    let parsed: crate::pdf::crop::CropArgs =
        serde_json::from_value(payload).context("pdf crop 参数无效（需要 inputPath、left、top、right、bottom）")?;
    let output_path = crate::pdf::crop::crop_pdf_pages(&parsed)?;
    Ok(json!({ "outputPath": output_path }))
}

fn pdf_compress(args: &ParsedArgs) -> CliResult<Value> {
    let input = args.pos(0, "<input.pdf>")?;
    let level = args.opt_u8("level")?;
    let output_dir = args.opt("output-dir");
    let res = crate::pdf::qpdf::compress_with_progress(&input, output_dir, level, |_| {})?;
    Ok(json!({
        "outputPath": res.output_path,
        "inputSize": res.input_size,
        "outputSize": res.output_size,
    }))
}

fn pdf_optimize(args: &ParsedArgs) -> CliResult<Value> {
    let input = args.pos(0, "<input.pdf>")?;
    let output_dir = args.opt("output-dir").map(Path::new);
    let res = crate::pdf::qpdf::optimize_lossless_to_dir(&input, output_dir)?;
    Ok(json!({
        "outputPath": res.output_path,
        "inputSize": res.input_size,
        "outputSize": res.output_size,
        "changed": res.changed,
    }))
}

fn pdf_unlock(args: &ParsedArgs) -> CliResult<Value> {
    let input = args.pos(0, "<input.pdf>")?;
    let res = crate::pdf::qpdf::unlock(Path::new(&input))?;
    Ok(json!({
        "outputPath": res.output_path,
        "skipped": res.skipped,
    }))
}

fn pdf_anti_copy(args: &ParsedArgs) -> CliResult<Value> {
    let input = args.pos(0, "<input.pdf>")?;
    if args.has_flag("detect") || (!args.has_flag("remove") && args.opt("method").is_none() && args.opt("output").is_none()) {
        let res = crate::pdf::anti_ocr::detect_anti_copy(Path::new(&input))?;
        return Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?);
    }
    let output = args.require_opt("output")?;
    let method = if args.has_flag("remove") {
        None
    } else {
        let raw_method = args.opt("method").unwrap_or("cmap_scramble");
        let parsed = match raw_method {
            "cmap_scramble" => crate::pdf::anti_ocr::AntiCopyMethod::CmapScramble,
            "cmap_remove" => crate::pdf::anti_ocr::AntiCopyMethod::CmapRemove,
            other => {
                return Err(CliError::usage(format!(
                    "不支持的防复制模式 --method {other}（仅支持 cmap_scramble 或 cmap_remove）"
                )));
            }
        };
        Some(parsed)
    };
    let res = crate::pdf::anti_ocr::process_copy(Path::new(&input), Path::new(output), method)?;
    Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
}

fn pdf_bookmarks(args: &ParsedArgs) -> CliResult<Value> {
    let input = args.pos(0, "<input.pdf>")?;
    let path = Path::new(&input);
    if args.has_flag("remove") {
        let output_path = if let Some(out) = args.opt("output") {
            let out_path = Path::new(out);
            crate::pdf::bookmarks::remove_pdf_bookmarks_to_output(path, out_path)?;
            out_path.to_string_lossy().into_owned()
        } else {
            crate::pdf::bookmarks::remove_pdf_bookmarks(path)?
                .to_string_lossy()
                .into_owned()
        };
        return Ok(json!({ "inputPath": input, "outputPath": output_path, "removed": true }));
    }
    let has = crate::pdf::bookmarks::has_pdf_bookmarks(path)?;
    Ok(json!({ "inputPath": input, "hasBookmarks": has }))
}

fn pdf_word_to_pdf(args: &ParsedArgs) -> CliResult<Value> {
    let input = args.pos(0, "<input.doc|docx>")?;
    let state = Arc::new(crate::ConversionState::new());
    let output_path = if let Some(out) = args.opt("output") {
        crate::pdf::word_convert::convert_word_to_pdf_file(&input, Path::new(out), &state)?
    } else {
        let parent = Path::new(&input)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        crate::pdf::word_convert::convert_word_to_pdf(&input, parent, &state)?
    };
    Ok(json!({ "outputPath": output_path }))
}

fn pdf_image_to_pdf(args: &ParsedArgs) -> CliResult<Value> {
    if let Some(raw) = args.opt("args-json") {
        let mut payload = read_json_arg(raw)?;
        if let Some(dir) = args.opt("output-dir") {
            merge_json_objects(&mut payload, json!({ "output_dir": dir }));
        }
        let parsed: crate::pdf::image_convert::ImagePdfArgs = serde_json::from_value(payload)?;
        let out = crate::pdf::image_convert::export(&parsed)?;
        return Ok(json!({ "outputPath": out }));
    }
    if args.positionals.is_empty() {
        return Err(CliError::usage("pdf image-to-pdf 需要至少 1 张图片或 --args-json"));
    }
    if args.positionals.len() == 1
        && args.opt("output-dir").is_none()
        && !args.has_flag("landscape")
        && args.opt("rows").is_none()
        && args.opt("cols").is_none()
        && args.opt("margin").is_none()
        && args.opt("gap").is_none()
    {
        let out = crate::pdf::image_convert::convert_image_to_pdf(&args.positionals[0])?;
        return Ok(json!({ "outputPath": out }));
    }
    let images: Vec<crate::pdf::image_convert::ImageEdit> = args
        .positionals
        .iter()
        .map(|p| crate::pdf::image_convert::ImageEdit {
            path: p.clone(),
            reference_width: None,
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            scale: 1.0,
        })
        .collect();
    let pdf_args = crate::pdf::image_convert::ImagePdfArgs {
        images,
        page_layouts: Vec::new(),
        landscape: args.has_flag("landscape"),
        rows: args.opt_usize("rows")?.unwrap_or(1),
        cols: args.opt_usize("cols")?.unwrap_or(1),
        margin: args.opt_f64("margin")?.unwrap_or(10.0),
        gap: args.opt_f64("gap")?.unwrap_or(5.0),
        output_dir: args.opt("output-dir").map(ToString::to_string),
    };
    let out = crate::pdf::image_convert::export(&pdf_args)?;
    Ok(json!({ "outputPath": out }))
}

fn pdf_long_slice(args: &ParsedArgs) -> CliResult<Value> {
    let mut parsed: crate::pdf::long_slice::LongSliceArgs = match args.opt("args-json") {
        Some(raw) => {
            let mut payload = read_json_arg(raw)?;
            if let Some(input) = args.positionals.first() {
                if payload.get("inputPath").is_none() {
                    merge_json_objects(&mut payload, json!({ "inputPath": input }));
                }
            }
            serde_json::from_value(payload).context("long-slice --args-json 解析失败")?
        }
        None => crate::pdf::long_slice::LongSliceArgs::default(),
    };
    if let Some(input) = args.positionals.first() {
        parsed.input_path = input.clone();
    }
    if parsed.input_path.trim().is_empty() {
        return Err(CliError::usage("pdf long-slice 需要 <input> 文件路径"));
    }
    if let Some(v) = args.opt("output-dir") {
        parsed.output_dir = Some(v.to_string());
    }
    if let Some(v) = args.opt("output-name") {
        parsed.output_filename = Some(v.to_string());
    }
    if let Some(v) = args.opt("orientation") {
        parsed.orientation = v.to_string();
    }
    if let Some(v) = args.opt_f64("margin-mm")? {
        parsed.margin_mm = v;
    }
    if let Some(v) = args.opt("width-mode") {
        parsed.content_width_mode = v.to_string();
    }
    if let Some(v) = args.opt_f64("custom-width")? {
        parsed.custom_width_percent = v;
    }
    if let Some(v) = args.opt("alignment") {
        parsed.alignment = v.to_string();
    }
    if let Some(v) = args.opt("quality") {
        parsed.quality_preset = v.to_string();
    } else if args.opt("args-json").is_none() {
        parsed.quality_preset = "balanced".to_string();
    }
    if let Some(v) = args.opt("pdf-mode") {
        parsed.pdf_mode = v.to_string();
    }
    if args.has_flag("no-smart-cut") {
        parsed.smart_cut = false;
    } else if args.has_flag("smart-cut") {
        parsed.smart_cut = true;
    }
    if let Some(v) = args.opt_f64("overlap-mm")? {
        parsed.overlap_mm = v;
    }
    if let Some(v) = args.opt("header-title") {
        parsed.header_enabled = true;
        parsed.header_title = Some(v.to_string());
    }
    if args.has_flag("no-header-date") {
        parsed.header_date = false;
    } else if args.has_flag("header-date") {
        parsed.header_date = true;
    }
    if let Some(v) = args.opt("custom-date") {
        parsed.custom_date = Some(v.to_string());
    }
    if let Some(v) = args.opt("footer-text") {
        parsed.footer_text = Some(v.to_string());
    }
    if let Some(v) = args.opt("footer-style") {
        parsed.footer_page_number_style = v.to_string();
    }
    if args.has_flag("no-footer") {
        parsed.footer_enabled = false;
    }

    // Hydrate capture metadata for `{title}` / `{url}` expansion (and auto header/footer when `--auto-meta`)
    if let Ok(meta) = crate::pdf::long_slice::inspect_long_slice_metadata(Path::new(&parsed.input_path)) {
        if parsed.metadata_title.is_none() {
            parsed.metadata_title = meta.title.clone();
        }
        if parsed.metadata_url.is_none() {
            parsed.metadata_url = meta.url.clone();
        }
        if args.has_flag("auto-meta") {
            if parsed.header_title.is_none() {
                if let Some(t) = meta.title.clone().or(meta.url.clone()) {
                    parsed.header_enabled = true;
                    parsed.header_title = Some(t);
                }
            }
            if parsed.custom_date.is_none() {
                if let Some(raw_dt) = meta.captured_at.as_deref() {
                    if let Some(date_prefix) = raw_dt.get(..10) {
                        parsed.custom_date = Some(date_prefix.to_string());
                    }
                }
            }
            if parsed.footer_text.is_none() && meta.title.is_some() {
                parsed.footer_text = meta.url.clone();
            }
        }
    }

    let res = crate::pdf::long_slice::process_long_slice(&parsed)?;
    Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
}

fn pdf_long_slice_meta(args: &ParsedArgs) -> CliResult<Value> {
    let input = args.pos(0, "<input>")?;
    let meta = crate::pdf::long_slice::inspect_long_slice_metadata(Path::new(&input))?;
    Ok(serde_json::to_value(meta).map_err(anyhow::Error::from)?)
}

fn pdf_render_preview(args: &ParsedArgs) -> CliResult<Value> {
    let input = args.pos(0, "<input.pdf>")?;
    let page = args.opt_u32("page")?.unwrap_or(1);
    let dpi = args.opt_u32("dpi")?.unwrap_or(150);
    let preview_args: crate::pdf::preview::PreviewArgs = serde_json::from_value(json!({
        "inputPath": input,
        "page": page,
        "dpi": dpi,
    }))
    .context("构造 PreviewArgs 失败")?;
    let res = crate::pdf::preview::render_preview(&preview_args)?;
    let mut val = serde_json::to_value(&res).map_err(anyhow::Error::from)?;
    if let Some(out_path) = args.opt("output") {
        if let Some(data_url) = val.get("imageDataUrl").and_then(Value::as_str) {
            let b64 = data_url
                .split_once(',')
                .map(|(_, right)| right)
                .unwrap_or(data_url);
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(b64)
                .context("解码预览 PNG base64 失败")?;
            std::fs::write(out_path, bytes).with_context(|| format!("写入预览图片失败: {out_path}"))?;
            if let Some(obj) = val.as_object_mut() {
                obj.insert("savedPath".into(), json!(out_path));
                obj.remove("imageDataUrl");
            }
        }
    }
    Ok(val)
}

// ── Evidence Subcommands ──

fn dispatch_evidence(tokens: &[String]) -> CliResult<Value> {
    let sub = tokens.first().map(String::as_str).unwrap_or("");
    let rest = tokens.get(1..).unwrap_or(&[]);
    let args = ParsedArgs::parse(rest)?;

    match sub {
        "scan" => {
            let folder = args.pos(0, "<folder>")?;
            Ok(crate::pdf::evidence::scan_folder(&folder)?)
        }
        "build" => {
            let raw = args.require_opt("args-json")?;
            let build_args: crate::pdf::evidence::BuildGroupPdfsArgs =
                serde_json::from_value(read_json_arg(raw)?).context("evidence build 参数无效")?;
            let state = Arc::new(crate::ConversionState::new());
            Ok(crate::pdf::evidence::build_group_pdfs(&build_args, &state)?)
        }
        "apply-rules" => {
            let raw = args.require_opt("args-json")?;
            let rules_args: crate::commands::pdf::ApplyEvidencePdfRulesArgs =
                serde_json::from_value(read_json_arg(raw)?).context("evidence apply-rules 参数无效")?;
            let token = tokio_util::sync::CancellationToken::new();
            let res = crate::pdf::evidence_session::apply_rules_cancellable(&rules_args, &token, &|_| {})?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        "detect-hf" => {
            let mut payload = match args.opt("args-json") {
                Some(raw) => read_json_arg(raw)?,
                None => json!({}),
            };
            if let Some(input) = args.positionals.first() {
                merge_json_objects(&mut payload, json!({ "inputPath": input }));
            }
            let det_args: crate::pdf::detection::DetectionArgs =
                serde_json::from_value(payload).context("evidence detect-hf 参数无效（需要 inputPath）")?;
            let res = crate::pdf::detection::detect(&det_args)?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        "suggest-split" => {
            let mut payload = match args.opt("args-json") {
                Some(raw) => read_json_arg(raw)?,
                None => json!({}),
            };
            if let Some(input) = args.positionals.first() {
                merge_json_objects(&mut payload, json!({ "inputPath": input }));
            }
            let sugg_args: crate::pdf::detection::SplitSuggestionArgs =
                serde_json::from_value(payload).context("evidence suggest-split 参数无效（需要 inputPath）")?;
            let res = crate::pdf::detection::suggest_split_ranges(&sugg_args)?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        "catalog" => {
            let raw_rows = args.require_opt("rows-json")?;
            let rows: Vec<crate::commands::pdf::EvidenceCatalogRow> =
                serde_json::from_value(read_json_arg(raw_rows)?).context("rows-json 需要为证据条目数组")?;
            if let Some(merged) = args.opt("merged") {
                let path = crate::commands::pdf::write_merged_evidence_catalog(merged, &rows)?;
                Ok(json!({ "outputPath": path, "rows": rows.len() }))
            } else {
                let output = args.require_opt("output")?;
                crate::commands::pdf::write_evidence_catalog(output, &rows)?;
                Ok(json!({ "outputPath": output, "rows": rows.len() }))
            }
        }
        _ => Err(CliError::usage(format!("未知 evidence 子命令: {sub}"))),
    }
}

// ── Markdown Subcommands ──

fn dispatch_markdown(tokens: &[String]) -> CliResult<Value> {
    let sub = tokens.first().map(String::as_str).unwrap_or("");
    let rest = tokens.get(1..).unwrap_or(&[]);
    let args = ParsedArgs::parse(rest)?;

    match sub {
        "convert" => {
            let input = args.pos(0, "<input>")?;
            let res = crate::markdown::convert_with_media(
                &input,
                args.opt("output-dir"),
                args.opt("doc-engine"),
                args.opt("format"),
                args.opt("style"),
                None,
                args.opt("encoding"),
            )?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        "from-text" => {
            let text = if args.has_flag("stdin") {
                read_stdin_text()?
            } else {
                args.require_opt("text")?.to_string()
            };
            let format = args.opt("format").unwrap_or("docx");
            let res = crate::markdown::convert_text_with_media(
                &text,
                format,
                args.opt("output-dir"),
                args.opt("file-stem"),
                args.opt("style"),
                None,
            )?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        "pdf-to-md" => {
            let input = args.pos(0, "<input.pdf>")?;
            let token = tokio_util::sync::CancellationToken::new();
            let res = crate::markdown::pdf_to_md::convert_pdf_text_layer(
                &input,
                args.opt("output-dir"),
                args.opt_u32("start-page")?,
                args.opt_u32("end-page")?,
                None,
                Some(&token),
            )?;
            Ok(json!({
                "outputPath": res.output_path,
                "pagesWithText": res.pages_with_text,
                "emptyPages": res.empty_pages,
                "inputSize": res.input_size,
                "outputSize": res.output_size,
                "warning": res.warning,
            }))
        }
        _ => Err(CliError::usage(format!("未知 md 子命令: {sub}"))),
    }
}

// ── Template Subcommands ──

fn dispatch_template(tokens: &[String]) -> CliResult<Value> {
    let sub = tokens.first().map(String::as_str).unwrap_or("");
    let rest = tokens.get(1..).unwrap_or(&[]);
    let args = ParsedArgs::parse(rest)?;

    match sub {
        "list" => {
            let list = crate::docx_template::list_template_library()?;
            Ok(serde_json::to_value(list).map_err(anyhow::Error::from)?)
        }
        "inspect" => {
            let path = args.pos(0, "<template.docsytpl|source.docx>")?;
            if Path::new(&path)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("docsytpl"))
            {
                let manifest = crate::docx_template::inspect_template_package(&path)?;
                Ok(serde_json::to_value(manifest).map_err(anyhow::Error::from)?)
            } else {
                let insp = crate::docx_template::engine::inspect_docx(&path)?;
                Ok(serde_json::to_value(insp).map_err(anyhow::Error::from)?)
            }
        }
        "render" => {
            let mut payload = match args.opt("args-json") {
                Some(raw) => read_json_arg(raw)?,
                None => json!({}),
            };
            let mut overlay = serde_json::Map::new();
            if let Some(tpl) = args.positionals.first() {
                overlay.insert("templatePath".into(), json!(tpl));
            }
            if let Some(out) = args.opt("output") {
                overlay.insert("outputPath".into(), json!(out));
            }
            if let Some(vals) = args.opt("values-json") {
                overlay.insert("values".into(), read_json_arg(vals)?);
            }
            if let Some(sep) = args.opt("separator") {
                overlay.insert("itemSeparator".into(), json!(sep));
            }
            merge_json_objects(&mut payload, Value::Object(overlay));
            let render_args: crate::docx_template::RenderTemplateArgs =
                serde_json::from_value(payload).context("template render 参数无效（需要 templatePath/outputPath）")?;
            let history_source = if args.has_flag("no-history") { "" } else { "single" };
            let output_path = crate::docx_template::engine::render_docx(render_args, history_source)?;
            Ok(json!({ "outputPath": output_path }))
        }
        "export-xlsx" => {
            let tpl = args.pos(0, "<template.docsytpl>")?;
            let out = args.require_opt("output")?;
            let defaults: std::collections::HashMap<String, Value> = match args.opt("defaults-json") {
                Some(raw) => serde_json::from_value(read_json_arg(raw)?).context("defaults-json 必须为键值对象")?,
                None => std::collections::HashMap::new(),
            };
            let include_sample = !defaults.is_empty() || args.has_flag("include-sample");
            let manifest = crate::docx_template::inspect_template_package(&tpl)?;
            let path = crate::docx_template::batch::export_fields_xlsx_with_options(
                &manifest,
                &defaults,
                out,
                include_sample,
            )?;
            Ok(json!({ "outputPath": path }))
        }
        "validate-batch" => {
            let tpl = args.pos(0, "<template.docsytpl>")?;
            let xlsx = args.require_opt("xlsx")?;
            let manifest = crate::docx_template::inspect_template_package(&tpl)?;
            let res = crate::docx_template::batch::validate_imported_xlsx(&manifest, xlsx)?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        "batch-render" => {
            let tpl = args.pos(0, "<template.docsytpl>")?;
            let xlsx = args.require_opt("xlsx")?;
            let out_dir = args.require_opt("output-dir")?;
            let pattern = args.opt("name-pattern").unwrap_or("");
            let sep = args.opt("separator").unwrap_or("、");
            let skip_rows: Vec<usize> = match args.opt("skip-rows") {
                Some(raw) => raw
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.parse::<usize>().context("skip-rows 必须是逗号分隔的行号"))
                    .collect::<Result<Vec<_>>>()?,
                None => Vec::new(),
            };
            let manifest = crate::docx_template::inspect_template_package(&tpl)?;
            let empty_struct = std::collections::HashMap::new();
            let res = crate::docx_template::batch::batch_render(
                &manifest,
                xlsx,
                out_dir,
                &tpl,
                pattern,
                &skip_rows,
                &empty_struct,
                sep,
            )?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        "save" => {
            let raw = args.require_opt("args-json")?;
            let save_args: crate::docx_template::SaveTemplateArgs =
                serde_json::from_value(read_json_arg(raw)?).context("template save --args-json 参数无效")?;
            let res = crate::docx_template::engine::save_docx(save_args)?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        _ => Err(CliError::usage(format!("未知 template 子命令: {sub}"))),
    }
}

// ── Video Subcommands ──

fn dispatch_video(tokens: &[String]) -> CliResult<Value> {
    let sub = tokens.first().map(String::as_str).unwrap_or("");
    let rest = tokens.get(1..).unwrap_or(&[]);
    let args = ParsedArgs::parse(rest)?;

    match sub {
        "check-ffmpeg" => {
            let status = crate::external::FfmpegTool.check();
            let has_drawtext = crate::ffmpeg::detect::has_drawtext().unwrap_or(false);
            Ok(json!({
                "available": status.available,
                "path": status.path,
                "version": status.version,
                "hasDrawtext": has_drawtext,
            }))
        }
        "probe" => {
            let path = args.pos(0, "<video>")?;
            Ok(crate::ffmpeg::probe::probe_video(&path)?)
        }
        "extract" => {
            let mut payload = match args.opt("args-json") {
                Some(raw) => read_json_arg(raw)?,
                None => json!({}),
            };
            let mut overlay = serde_json::Map::new();
            if let Some(input) = args.positionals.first() {
                overlay.insert("input".into(), json!(input));
            }
            if let Some(dir) = args.opt("output-dir") {
                overlay.insert("output_dir".into(), json!(dir));
            }
            if let Some(fps) = args.opt_f64("fps")? {
                overlay.insert("fps".into(), json!(fps));
            }
            if let Some(s) = args.opt("start") {
                overlay.insert("start_time".into(), json!(s));
            }
            if let Some(e) = args.opt("end") {
                overlay.insert("end_time".into(), json!(e));
            }
            if let Some(fmt) = args.opt("format") {
                overlay.insert("format".into(), json!(fmt));
            }
            if let Some(prefix) = args.opt("prefix") {
                overlay.insert("filename_prefix".into(), json!(prefix));
            }
            merge_json_objects(&mut payload, Value::Object(overlay));
            let token = tokio_util::sync::CancellationToken::new();
            Ok(crate::ffmpeg::extract::extract(&payload, &token)?)
        }
        "select-frames" => {
            let mut sel_args: crate::ffmpeg::selection::FrameSelectionArgs = match args.opt("args-json") {
                Some(raw) => serde_json::from_value(read_json_arg(raw)?).context("select-frames --args-json 无效")?,
                None => crate::ffmpeg::selection::FrameSelectionArgs::default(),
            };
            if !args.positionals.is_empty() {
                let mut paths = Vec::new();
                for p in &args.positionals {
                    let meta = Path::new(p);
                    if meta.is_dir() {
                        paths.extend(crate::ffmpeg::extract::list_output_frames(p)?);
                    } else {
                        paths.push(p.clone());
                    }
                }
                sel_args.paths = paths;
            }
            if let Some(v) = args.opt_f64("dup-threshold")? {
                sel_args.duplicate_threshold = v;
            }
            if let Some(v) = args.opt_f64("scene-threshold")? {
                sel_args.scene_threshold = v;
            }
            if sel_args.paths.is_empty() {
                return Err(CliError::usage("video select-frames 未找到图片路径"));
            }
            let res = crate::ffmpeg::selection::analyze_with_progress(sel_args, || false, |_, _, _| {})?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        _ => Err(CliError::usage(format!("未知 video 子命令: {sub}"))),
    }
}

// ── Image Paddler Subcommands ──

fn dispatch_image(tokens: &[String]) -> CliResult<Value> {
    let sub = tokens.first().map(String::as_str).unwrap_or("");
    let rest = tokens.get(1..).unwrap_or(&[]);
    let args = ParsedArgs::parse(rest)?;

    match sub {
        "analyze" => {
            if args.positionals.is_empty() {
                return Err(CliError::usage("image analyze 需要图片文件夹或图片文件列表"));
            }
            let (folder, folders, image_paths) = split_image_inputs(&args.positionals);
            let res = crate::image_paddler::analyze(&crate::image_paddler::AnalyzeArgs {
                folder,
                folders,
                image_paths,
            })?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        "layout" => {
            let mut run_args: crate::image_paddler::RunArgs = match args.opt("args-json") {
                Some(raw) => serde_json::from_value(read_json_arg(raw)?).context("image layout --args-json 无效")?,
                None => crate::image_paddler::RunArgs {
                    output_format: "pdf".into(),
                    layout: "auto".into(),
                    orientation: "portrait".into(),
                    dpi: 300,
                    scale_mode: "fit".into(),
                    ..Default::default()
                },
            };
            if !args.positionals.is_empty() {
                let (folder, folders, image_paths) = split_image_inputs(&args.positionals);
                run_args.folder = folder;
                run_args.folders = folders;
                run_args.image_paths = image_paths;
            }
            if run_args.folder.is_empty()
                && run_args.folders.as_ref().is_none_or(Vec::is_empty)
                && run_args.image_paths.as_ref().is_none_or(Vec::is_empty)
            {
                return Err(CliError::usage("image layout 需要图片文件夹或图片文件列表"));
            }
            if let Some(dir) = args.opt("output-dir") {
                run_args.output_dir = Some(dir.to_string());
            }
            if let Some(fmt) = args.opt("format") {
                run_args.output_format = fmt.to_string();
            }
            if let Some(layout) = args.opt("layout") {
                run_args.layout = layout.to_string();
            }
            if let Some(ori) = args.opt("orientation") {
                run_args.orientation = ori.to_string();
            }
            if let Some(dpi) = args.opt_u32("dpi")? {
                run_args.dpi = dpi;
            }
            if let Some(sm) = args.opt("scale-mode") {
                run_args.scale_mode = sm.to_string();
            }
            if let Some(mm) = args.opt_f64("margin-mm")? {
                run_args.margin_mm = Some(mm);
            }
            if args.has_flag("show-filename") {
                run_args.show_filename = Some(true);
            }
            let res = crate::image_paddler::run(&run_args)?;
            Ok(serde_json::to_value(res).map_err(anyhow::Error::from)?)
        }
        _ => Err(CliError::usage(format!("未知 image 子命令: {sub}"))),
    }
}

fn split_image_inputs(paths: &[String]) -> (String, Option<Vec<String>>, Option<Vec<String>>) {
    if paths.len() == 1 && Path::new(&paths[0]).is_dir() {
        return (paths[0].clone(), None, None);
    }
    if paths.iter().all(|p| Path::new(p).is_dir()) {
        return (paths[0].clone(), Some(paths.to_vec()), None);
    }
    let parent = Path::new(&paths[0])
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| ".".to_string());
    (parent, None, Some(paths.to_vec()))
}

// ── Capabilities & Help Catalog ──

pub fn capabilities_catalog() -> Value {
    json!({
        "name": "docsy-cli",
        "version": env!("CARGO_PKG_VERSION"),
        "globalFlags": ["--json", "-h/--help", "-V/--version"],
        "exitCodes": { "0": "success", "1": "runtime error", "2": "usage/argument error" },
        "groups": {
            "system": [
                { "cmd": "capabilities", "desc": "Output structured JSON specification of all CLI commands" },
                { "cmd": "tools check [--name <tool>]", "desc": "Check qpdf, ffmpeg, poppler, libreoffice, word, wps, doc2x" },
                { "cmd": "update check", "desc": "Check for desktop application updates" }
            ],
            "pdf": [
                "pdf inspect <input.pdf>",
                "pdf merge <in1> <in2>... --output <out.pdf> [--duplex]",
                "pdf extract <input.pdf> --pages <1,3-5> [--output-dir <dir>] [--output <file>]",
                "pdf split <input.pdf> --ranges <name=1-3;...> --output-dir <dir> [--remove-blank] [--args-json <...>]",
                "pdf crop <input.pdf> --left <0..1> --top <0..1> --right <0..1> --bottom <0..1> [--pages <spec>] [--target-ppi 50..600] [--jpeg-quality 30..98] [--output-dir <dir>]",
                "pdf compress <input.pdf> [--level 1..3] [--output-dir <dir>]",
                "pdf optimize <input.pdf> [--output-dir <dir>]",
                "pdf unlock <input.pdf>",
                "pdf anti-copy <input.pdf> [--detect | --output <out.pdf> [--method cmap_scramble|cmap_remove] [--remove]]",
                "pdf bookmarks <input.pdf> [--remove]",
                "pdf word-to-pdf <input.doc|docx> [--output <out.pdf>]",
                "pdf image-to-pdf <img1> [img2...] [--output-dir <dir>] [--landscape] [--rows N] [--cols N] [--margin MM] [--gap MM]",
                "pdf long-slice <input> [--orientation portrait|landscape] [--quality balanced|print|compact|lossless] [--pdf-mode vector|raster] [--auto-meta] [--header-title <t>] [--footer-text <t>] [--args-json <...>]",
                "pdf long-slice-meta <input>",
                "pdf render-preview <input.pdf> [--page 1] [--dpi 150] [--output <out.png>]"
            ],
            "evidence": [
                "evidence scan <folder>",
                "evidence build --args-json <json-or-@file>",
                "evidence apply-rules --args-json <json-or-@file>",
                "evidence detect-hf <input.pdf> [--args-json <...>]",
                "evidence suggest-split <input.pdf> [--args-json <...>]",
                "evidence catalog (--output <out.docx> | --merged <merged.pdf>) --rows-json <json-or-@file>"
            ],
            "md": [
                "md convert <input> [--format docx|xlsx|pptx|html|md] [--style legal|classic|professional|editorial|vibrant|compact] [--output-dir <dir>] [--doc-engine doc2x|extract|word] [--encoding auto|utf8|gbk|utf16]",
                "md from-text (--text <md> | --stdin) [--format docx|xlsx|pptx|html] [--style legal|classic|professional|editorial|vibrant|compact] [--output-dir <dir>] [--file-stem <name>]",
                "md pdf-to-md <input.pdf> [--output-dir <dir>] [--start-page N] [--end-page N]"
            ],
            "template": [
                "template list",
                "template inspect <file.docx|file.docsytpl>",
                "template render <template.docsytpl> --output <out.docx> (--values-json <json-or-@file> | --args-json <...>) [--separator <sep>] [--no-history]",
                "template export-xlsx <template.docsytpl> --output <fields.xlsx> [--defaults-json <...>] [--include-sample]",
                "template validate-batch <template.docsytpl> --xlsx <data.xlsx>",
                "template batch-render <template.docsytpl> --xlsx <data.xlsx> --output-dir <dir> [--name-pattern <pat>] [--separator <sep>] [--skip-rows <r1,r2>]",
                "template save --args-json <json-or-@file>"
            ],
            "video": [
                "video check-ffmpeg",
                "video probe <video>",
                "video extract <video> --output-dir <dir> [--fps 1] [--start <t>] [--end <t>] [--format jpg|png]",
                "video select-frames <dir-or-files...> [--dup-threshold 0.965] [--scene-threshold 0.55]"
            ],
            "image": [
                "image analyze <folder-or-images...>",
                "image layout <folder-or-images...> --output-dir <dir> [--format pdf|docx] [--layout auto] [--orientation portrait|landscape] [--dpi 300] [--show-filename]"
            ]
        }
    })
}

fn format_help(tokens: &[String]) -> String {
    match tokens.first().map(String::as_str) {
        Some("pdf") => concat!(
            "docsy-cli pdf <subcommand> [args]\n\n",
            "子命令:\n",
            "  inspect <input.pdf>                              检查页数/加密/书签/签名/防复制/网页采集元数据\n",
            "  merge <in...> --output <out.pdf> [--duplex]      合并 PDF/Word 文件\n",
            "  extract <input.pdf> --pages <1,3-5>              提取指定页码\n",
            "  split <input.pdf> --ranges <名=1-3;...> --output-dir <dir>\n",
            "  crop <input.pdf> --left <f> --top <f> --right <f> --bottom <f> [--target-ppi N]\n",
            "  compress <input.pdf> [--level 1..3]\n",
            "  optimize <input.pdf>                             无损压缩优化\n",
            "  unlock <input.pdf>                               解除加密/限制\n",
            "  anti-copy <input.pdf> [--detect | --output <out>]\n",
            "  bookmarks <input.pdf> [--remove]\n",
            "  word-to-pdf <input.doc|docx> [--output <out.pdf>]\n",
            "  image-to-pdf <img...> [--output-dir <dir>]\n",
            "  long-slice <input> [--quality balanced] [--pdf-mode vector] [--auto-meta]\n",
            "  long-slice-meta <input>\n",
            "  render-preview <input.pdf> [--page 1] [--dpi 150] [--output <out.png>]\n",
        )
        .to_string(),
        Some("md") => concat!(
            "docsy-cli md <subcommand> [args]\n\n",
            "子命令:\n",
            "  convert <input> [--format docx|html|md] [--style legal|classic|professional|editorial|vibrant|compact]\n",
            "  from-text (--text <md> | --stdin) [--format docx|html] [--style legal] [--output-dir <dir>]\n",
            "  pdf-to-md <input.pdf> [--output-dir <dir>] [--start-page N] [--end-page N]\n",
        )
        .to_string(),
        Some("evidence") => concat!(
            "docsy-cli evidence <subcommand> [args]\n\n",
            "子命令:\n",
            "  scan <folder>                                    扫描证据目录结构\n",
            "  build --args-json <json-or-@file>                按分组构建证据 PDF\n",
            "  apply-rules --args-json <json-or-@file>          执行页眉/页脚/批注/合并规则\n",
            "  detect-hf <input.pdf>                            检测既有页眉/页脚/水印\n",
            "  suggest-split <input.pdf>                        推测证据合并 PDF 的拆分区间\n",
            "  catalog (--output <out.docx> | --merged <pdf>) --rows-json <json-or-@file>\n",
        )
        .to_string(),
        Some("template") => concat!(
            "docsy-cli template <subcommand> [args]\n\n",
            "子命令:\n",
            "  list / inspect / render / export-xlsx / validate-batch / batch-render / save\n",
        )
        .to_string(),
        Some("video") => concat!(
            "docsy-cli video <subcommand> [args]\n\n",
            "子命令:\n",
            "  check-ffmpeg / probe / extract / select-frames\n",
        )
        .to_string(),
        Some("image") => concat!(
            "docsy-cli image <subcommand> [args]\n\n",
            "子命令:\n",
            "  analyze <folder-or-images...> / layout <folder-or-images...> --output-dir <dir>\n",
        )
        .to_string(),
        _ => format!(
            "docsy-cli {} — Docsy 全功能命令行与 AI 扩展工具\n\n\
            用法: docsy-cli [--json] <group> <subcommand> [options]\n\n\
            全局参数:\n\
              --json               输出标准机器可读 JSON 包裹 ({{ok, version, command, data|error}})\n\
              -h, --help           显示帮助信息（支持各子命令）\n\
              -V, --version        显示版本号\n\n\
            命令组:\n\
              capabilities         输出完整命令目录 JSON（供 AI/Agent 工具发现）\n\
              tools check          检查外部依赖状态（qpdf/ffmpeg/poppler/libreoffice/doc2x）\n\
              update check         检查软件更新源状态\n\
              pdf                  PDF 检查、合并、拆分、提取、裁剪、压缩、防复制、长图矢量切片\n\
              evidence             证据文件夹扫描、分组打包、页眉页脚与目录 Word 生成\n\
              md                   Markdown / Word / HTML / PDF 文本层互转（默认法律文书仿宋排版）\n\
              template             .docsytpl 模板检查、单份填充、Excel 批量校验与生成\n\
              video                视频探测、抽帧与智能判重筛选\n\
              image                证据图片分析与 A4 拼图网格排版\n",
            env!("CARGO_PKG_VERSION")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::fs::{temp_named_path, TempDirGuard};

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn parse_page_spec_and_split_ranges_handle_valid_and_invalid_inputs() {
        assert_eq!(parse_page_spec("1, 3-5, 8").unwrap(), vec![1, 3, 4, 5, 8]);
        assert!(parse_page_spec("0").is_err());
        assert!(parse_page_spec("5-2").is_err());
        assert!(parse_page_spec("1-999999999").is_err());

        let parsed = ParsedArgs::parse(&s(&[
            "--no-history",
            "tpl.docsytpl",
            "--text",
            "- item 1",
        ]))
        .unwrap();
        assert!(parsed.has_flag("no-history"));
        assert_eq!(parsed.positionals, vec!["tpl.docsytpl"]);
        assert_eq!(parsed.opt("text"), Some("- item 1"));

        let bad_method = execute_cli(&s(&[
            "--json",
            "pdf",
            "anti-copy",
            "in.pdf",
            "--output",
            "out.pdf",
            "--method",
            "bogus_mode",
        ]));
        assert_eq!(bad_method.exit_code, 2);

        let ranges = parse_split_ranges("证据一=1-3;证据二=4-6").unwrap();
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0]["name"], "证据一");
        assert_eq!(ranges[1]["pageStart"], 4);
        assert!(parse_split_ranges("").is_err());
    }

    #[test]
    fn cli_version_capabilities_and_tools_return_valid_json() {
        let ver = execute_cli(&s(&["--version", "--json"]));
        assert_eq!(ver.exit_code, 0);
        let ver_json: Value = serde_json::from_str(&ver.stdout).unwrap();
        assert_eq!(ver_json["ok"], true);
        assert_eq!(ver_json["data"]["name"], "docsy-cli");

        let cap = execute_cli(&s(&["capabilities", "--json"]));
        assert_eq!(cap.exit_code, 0);
        let cap_json: Value = serde_json::from_str(&cap.stdout).unwrap();
        assert!(cap_json["data"]["groups"]["pdf"].is_array());
        assert!(cap_json["data"]["groups"]["evidence"].is_array());

        let tools = execute_cli(&s(&["tools", "check", "--name", "qpdf", "--json"]));
        assert_eq!(tools.exit_code, 0);
        let tools_json: Value = serde_json::from_str(&tools.stdout).unwrap();
        assert_eq!(tools_json["data"]["name"], "qpdf");
    }

    #[test]
    fn cli_md_from_text_long_slice_inspect_and_evidence_catalog_work_end_to_end() {
        let dir = temp_named_path("docsy_cli_e2e", "dir");
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = TempDirGuard::new(dir.clone()).unwrap();
        let dir_str = dir.display().to_string();

        // 1. md from-text -> legal fangsong docx
        let md_out = execute_cli(&s(&[
            "--json",
            "md",
            "from-text",
            "--text",
            "# 法律意见书\n\n第一条 事实查明。",
            "--format",
            "docx",
            "--style",
            "legal",
            "--file-stem",
            "cli_legal_test",
            "--output-dir",
            &dir_str,
        ]));
        assert_eq!(md_out.exit_code, 0, "stderr={}, stdout={}", md_out.stderr, md_out.stdout);
        let md_json: Value = serde_json::from_str(&md_out.stdout).unwrap();
        let docx_path = md_json["data"]["output_path"].as_str().unwrap();
        assert!(Path::new(docx_path).is_file());

        // 2. pdf long-slice from generated tall PNG -> pdf inspect
        let img = image::RgbaImage::from_pixel(400, 1400, image::Rgba([255, 255, 255, 255]));
        let png_path = dir.join("tall.png");
        img.save(&png_path).unwrap();
        let png_str = png_path.display().to_string();

        let slice_res = execute_cli(&s(&[
            "--json",
            "pdf",
            "long-slice",
            &png_str,
            "--output-dir",
            &dir_str,
            "--quality",
            "balanced",
            "--header-title",
            "网页存证测试",
        ]));
        assert_eq!(slice_res.exit_code, 0, "stdout={}, stderr={}", slice_res.stdout, slice_res.stderr);
        let slice_json: Value = serde_json::from_str(&slice_res.stdout).unwrap();
        let pdf_path = slice_json["data"]["outputPath"].as_str().unwrap();
        assert!(Path::new(pdf_path).is_file());

        let inspect_res = execute_cli(&s(&["--json", "pdf", "inspect", pdf_path]));
        assert_eq!(inspect_res.exit_code, 0, "stdout={}, stderr={}", inspect_res.stdout, inspect_res.stderr);
        let inspect_json: Value = serde_json::from_str(&inspect_res.stdout).unwrap();
        assert!(inspect_json["data"]["pages"].as_u64().unwrap_or(0) >= 1);

        // 2b. pdf crop without --pages must default to all pages rather than failing
        let crop_dir = dir.join("crop_all");
        std::fs::create_dir_all(&crop_dir).unwrap();
        let crop_dir_str = crop_dir.display().to_string();
        let crop_res = execute_cli(&s(&[
            "--json",
            "pdf",
            "crop",
            pdf_path,
            "--left",
            "0.05",
            "--top",
            "0.05",
            "--right",
            "0.95",
            "--bottom",
            "0.95",
            "--output-dir",
            &crop_dir_str,
        ]));
        assert_eq!(crop_res.exit_code, 0, "stdout={}, stderr={}", crop_res.stdout, crop_res.stderr);
        let crop_json: Value = serde_json::from_str(&crop_res.stdout).unwrap();
        assert!(Path::new(crop_json["data"]["outputPath"].as_str().unwrap()).is_file());

        // 2c. pdf long-slice positional <input> must merge cleanly with --args-json omitting inputPath
        let slice_json_dir = dir.join("slice_args_json");
        std::fs::create_dir_all(&slice_json_dir).unwrap();
        let args_json_str = serde_json::json!({ "outputDir": slice_json_dir.display().to_string() }).to_string();
        let slice_json_res = execute_cli(&s(&[
            "--json",
            "pdf",
            "long-slice",
            &png_str,
            "--args-json",
            &args_json_str,
        ]));
        assert_eq!(
            slice_json_res.exit_code,
            0,
            "stdout={}, stderr={}",
            slice_json_res.stdout,
            slice_json_res.stderr
        );
        let slice_json_val: Value = serde_json::from_str(&slice_json_res.stdout).unwrap();
        assert!(Path::new(slice_json_val["data"]["outputPath"].as_str().unwrap()).is_file());

        // 3. evidence catalog -> real .docx
        let catalog_path = dir.join("evidence_catalog.docx");
        let catalog_str = catalog_path.display().to_string();
        let cat_res = execute_cli(&s(&[
            "--json",
            "evidence",
            "catalog",
            "--output",
            &catalog_str,
            "--rows-json",
            r#"[{"number":"1","name":"民事起诉状","pageRange":"1-3"}]"#,
        ]));
        assert_eq!(cat_res.exit_code, 0, "stdout={}, stderr={}", cat_res.stdout, cat_res.stderr);
        assert!(catalog_path.is_file());
    }

    #[test]
    fn cli_unknown_command_returns_usage_exit_code_2() {
        let bad = execute_cli(&s(&["--json", "nonexistent"]));
        assert_eq!(bad.exit_code, 2);
        let val: Value = serde_json::from_str(&bad.stdout).unwrap();
        assert_eq!(val["ok"], false);
    }
}
