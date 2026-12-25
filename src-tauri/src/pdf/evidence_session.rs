use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::{annotations, header_footer, qpdf, same_path};

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// 最终返回给前端的结构化结果。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyRulesResult {
    pub session: Option<Value>,
    pub results: Vec<header_footer::HeaderFooterResult>,
    pub failed: Vec<header_footer::HeaderFooterFailure>,
    pub merge: MergeResult,
    pub summary: ApplyRulesSummary,
    pub optimize: OptimizeSummary,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyRulesSummary {
    pub total: usize,
    pub success: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeResult {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed_intermediates: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl MergeResult {
    fn disabled() -> Self {
        Self {
            enabled: false,
            status: None,
            output_path: None,
            output_mode: None,
            message: None,
            removed_intermediates: None,
            warnings: Vec::new(),
        }
    }
    fn skipped(message: impl Into<String>) -> Self {
        Self {
            enabled: true,
            status: Some("skipped".into()),
            output_path: None,
            output_mode: None,
            message: Some(message.into()),
            removed_intermediates: None,
            warnings: Vec::new(),
        }
    }
    fn done(output: String, mode: String, removed: usize, warnings: Vec<String>) -> Self {
        Self {
            enabled: true,
            status: Some("done".into()),
            output_path: Some(output),
            output_mode: Some(mode),
            message: None,
            removed_intermediates: Some(removed),
            warnings,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizeSummary {
    pub count: u64,
    pub input_size: u64,
    pub output_size: u64,
}

#[derive(Debug, Clone, Default)]
struct MergeSpec {
    enabled: bool,
    output_path: String,
    output_mode: String,
    duplex_separate: bool,
    blank_page_jobs: Vec<Option<Value>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationRule {
    #[serde(default, alias = "removeAnnotations", alias = "remove")]
    pub remove: bool,
    #[serde(default)]
    pub kinds: Vec<String>,
}

// ---------------------------------------------------------------------------
// Public entry
// ---------------------------------------------------------------------------

pub fn apply_rules_cancellable(
    args: &crate::commands::pdf::ApplyEvidencePdfRulesArgs,
    token: &tokio_util::sync::CancellationToken,
    progress: &dyn Fn(String),
) -> Result<ApplyRulesResult> {
    if token.is_cancelled() {
        anyhow::bail!("操作已取消");
    }

    // Extract typed data from the args struct
    let items = extract_job_items_from_args(args)?;
    let annotation_rule = extract_annotation_rule_from_args(args)?;
    let merge = extract_merge_from_args(args);
    let optimize_output = args.optimize_output
        || args
            .extra
            .get("optimizeOutput")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

    // RAII guards guarantee intermediate PDFs containing user documents are cleaned up even on panic.
    let mut temp_guards: Vec<crate::util::fs::TempPathGuard> = Vec::new();
    let mut original_input_by_temp = BTreeMap::new();
    let mut annotation_failed: Vec<header_footer::HeaderFooterFailure> = Vec::new();
    let mut annotation_stats = BTreeMap::new();

    let (prepared_items, prep_cancelled) = prepare_items_for_processing(
        items,
        &annotation_rule,
        token,
        &mut temp_guards,
        &mut original_input_by_temp,
        &mut annotation_failed,
        &mut annotation_stats,
        progress,
    );

    if prep_cancelled || token.is_cancelled() {
        return Ok(ApplyRulesResult {
            session: args.session.clone(),
            summary: ApplyRulesSummary {
                total: annotation_failed.len(),
                success: 0,
                failed: annotation_failed.len(),
            },
            results: Vec::new(),
            failed: annotation_failed,
            merge: MergeResult::skipped("操作已取消，未合并未处理的 PDF"),
            optimize: OptimizeSummary::default(),
            cancelled: true,
        });
    }

    let batch_result: header_footer::BatchHeaderFooterResult = if prepared_items.is_empty() {
        header_footer::BatchHeaderFooterResult::empty()
    } else {
        let overlay_progress = |index: usize, total: usize, input: &str| {
            let original = original_input_by_temp
                .get(input)
                .map(String::as_str)
                .unwrap_or(input);
            progress(format!(
                "正在处理 {index}/{total}:{}",
                file_name_of(original)
            ));
        };
        header_footer::batch_overlay_cancellable(&prepared_items, token, &overlay_progress)?
    };

    let mut results = batch_result.results;
    for result in &mut results {
        if let Some((removed, pages)) = annotation_stats.get(&result.input_path) {
            result.annotations_removed = Some(*removed);
            result.annotation_pages_touched = Some(*pages);
        }
    }
    let mut results = restore_original_inputs(results, &original_input_by_temp);
    // Restore original input paths on overlay failures too so the frontend never gets stuck on deleted temp paths.
    let mut failed = restore_original_failures(batch_result.failed, &original_input_by_temp);
    failed.extend(annotation_failed);

    if batch_result.cancelled || token.is_cancelled() {
        return Ok(ApplyRulesResult {
            session: args.session.clone(),
            summary: ApplyRulesSummary {
                total: results.len() + failed.len(),
                success: results.len(),
                failed: failed.len(),
            },
            results,
            failed,
            merge: MergeResult::skipped("操作已取消，未合并未处理的 PDF"),
            optimize: OptimizeSummary::default(),
            cancelled: true,
        });
    }

    // When outputMode == "merge_only", intermediate per-file PDFs will be removed immediately after merge;
    // skip optimizing intermediates and optimize the final merged PDF instead!
    let skip_intermediate_optimize =
        merge.enabled && merge.output_mode == "merge_only" && failed.is_empty();
    let mut optimize_summary = OptimizeSummary::default();
    if optimize_output && !skip_intermediate_optimize {
        optimize_summary = optimize_result_outputs(&mut results, Some(token), progress);
        if token.is_cancelled() {
            return Ok(ApplyRulesResult {
                session: args.session.clone(),
                summary: ApplyRulesSummary {
                    total: results.len() + failed.len(),
                    success: results.len(),
                    failed: failed.len(),
                },
                results,
                failed,
                merge: MergeResult::skipped("操作已取消，未合并未处理的 PDF"),
                optimize: optimize_summary,
                cancelled: true,
            });
        }
    }

    if merge.enabled {
        progress("正在合并 PDF 并写入书签".to_string());
    }
    let mut merge_result = apply_merge_if_requested(&merge, &prepared_items, &results, &failed, Some(token))?;
    if token.is_cancelled() {
        return Ok(ApplyRulesResult {
            session: args.session.clone(),
            summary: ApplyRulesSummary {
                total: results.len() + failed.len(),
                success: results.len(),
                failed: failed.len(),
            },
            results,
            failed,
            merge: MergeResult::skipped("操作已取消，未合并未处理的 PDF"),
            optimize: optimize_summary,
            cancelled: true,
        });
    }
    if optimize_output {
        if let Some(merged_path) = merge_result.output_path.as_deref() {
            progress(format!("正在优化合并输出: {}", file_name_of(merged_path)));
            match qpdf::optimize_in_place(merged_path) {
                Ok(opt) if opt.changed => {
                    optimize_summary.count += 1;
                    optimize_summary.input_size += opt.input_size;
                    optimize_summary.output_size += opt.output_size;
                }
                Ok(_) => {}
                Err(err) => {
                    merge_result
                        .warnings
                        .push(format!("合并产物无损优化失败，已保留未优化结果: {err}"));
                }
            }
        }
    }
    drop(temp_guards);

    let session = args.session.clone();

    Ok(ApplyRulesResult {
        session,
        summary: ApplyRulesSummary {
            total: results.len() + failed.len(),
            success: results.len(),
            failed: failed.len(),
        },
        results,
        failed,
        merge: merge_result,
        optimize: optimize_summary,
        cancelled: false,
    })
}

// ---------------------------------------------------------------------------
// Extraction helpers (typed from args)
// ---------------------------------------------------------------------------

fn extract_job_items_from_args(
    args: &crate::commands::pdf::ApplyEvidencePdfRulesArgs,
) -> Result<Vec<header_footer::HeaderFooterJob>> {
    let raw_items = args
        .items
        .as_ref()
        .or(args.jobs.as_ref())
        .context("缺少证据 PDF 处理任务 items")?;
    if raw_items.is_empty() {
        anyhow::bail!("证据 PDF 处理任务为空");
    }
    Ok(raw_items.clone())
}

fn extract_annotation_rule_from_args(
    args: &crate::commands::pdf::ApplyEvidencePdfRulesArgs,
) -> Result<AnnotationRule> {
    // Try session.annotationRule first, then annotationRule
    let rule_value = args
        .session
        .as_ref()
        .and_then(|s| s.get("annotationRule"))
        .or(args.annotation_rule.as_ref());
    let Some(value) = rule_value else {
        return Ok(AnnotationRule::default());
    };
    if value.is_null() {
        return Ok(AnnotationRule::default());
    }
    serde_json::from_value(value.clone()).context("批注删除规则格式无效，已中止处理")
}

fn extract_merge_from_args(args: &crate::commands::pdf::ApplyEvidencePdfRulesArgs) -> MergeSpec {
    let Some(merge_value) = args.merge.as_ref() else {
        return MergeSpec::default();
    };
    MergeSpec {
        enabled: merge_value
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        output_path: merge_value
            .get("outputPath")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        output_mode: merge_value
            .get("outputMode")
            .or_else(|| {
                args.session
                    .as_ref()
                    .and_then(|s| s.get("outputRule"))
                    .and_then(|r| r.get("outputMode"))
            })
            .and_then(Value::as_str)
            .unwrap_or("files_and_merge")
            .to_string(),
        duplex_separate: merge_value
            .get("duplexSeparate")
            .or_else(|| {
                args.session
                    .as_ref()
                    .and_then(|s| s.get("outputRule"))
                    .and_then(|r| r.get("duplexSeparate"))
            })
            .and_then(Value::as_bool)
            .unwrap_or(false),
        blank_page_jobs: merge_value.get("blankPageJobs").and_then(Value::as_array)
            .map(|items| items.iter().map(|v| if v.is_null() { None } else { Some(v.clone()) }).collect()).unwrap_or_default(),
    }
}

// ---------------------------------------------------------------------------
// Processing pipeline
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn prepare_items_for_processing(
    items: Vec<header_footer::HeaderFooterJob>,
    rule: &AnnotationRule,
    token: &tokio_util::sync::CancellationToken,
    temp_guards: &mut Vec<crate::util::fs::TempPathGuard>,
    original_input_by_temp: &mut BTreeMap<String, String>,
    failed: &mut Vec<header_footer::HeaderFooterFailure>,
    annotation_stats: &mut BTreeMap<String, (usize, usize)>,
    progress: &dyn Fn(String),
) -> (Vec<header_footer::HeaderFooterJob>, bool) {
    if !rule.remove {
        return (items, false);
    }

    let total = items.len();
    let mut prepared = Vec::new();
    for (index, mut job) in items.into_iter().enumerate() {
        if token.is_cancelled() {
            return (prepared, true);
        }
        if job.input_path.is_empty() {
            failed.push(header_footer::HeaderFooterFailure {
                path: String::new(),
                message: "缺少批注删除输入路径".to_string(),
            });
            continue;
        }

        progress(format!(
            "正在删除批注 {}/{total}:{}",
            index + 1,
            file_name_of(&job.input_path)
        ));
        match annotations::delete_annotations_to_temp(&job.input_path, &rule.kinds) {
            Ok((temp_path, stats)) => {
                let temp_path_string = temp_path.to_string_lossy().to_string();
                annotation_stats.insert(
                    temp_path_string.clone(),
                    (stats.removed, stats.pages_touched),
                );
                original_input_by_temp.insert(temp_path_string.clone(), job.input_path.clone());
                job.input_path = temp_path_string;
                temp_guards.push(crate::util::fs::TempPathGuard::new(temp_path));
                prepared.push(job);
            }
            Err(err) => failed.push(header_footer::HeaderFooterFailure {
                path: job.input_path,
                message: format!("删除批注失败: {err}"),
            }),
        }
    }
    (prepared, false)
}

fn restore_original_inputs(
    results: Vec<header_footer::HeaderFooterResult>,
    original_input_by_temp: &BTreeMap<String, String>,
) -> Vec<header_footer::HeaderFooterResult> {
    results
        .into_iter()
        .map(|mut result| {
            if let Some(original) = original_input_by_temp.get(&result.input_path) {
                result.input_path = original.clone();
            }
            result
        })
        .collect()
}

fn restore_original_failures(
    failures: Vec<header_footer::HeaderFooterFailure>,
    original_input_by_temp: &BTreeMap<String, String>,
) -> Vec<header_footer::HeaderFooterFailure> {
    failures
        .into_iter()
        .map(|mut failure| {
            if let Some(original) = original_input_by_temp.get(&failure.path) {
                failure.path = original.clone();
            }
            failure
        })
        .collect()
}

fn optimize_result_outputs(
    results: &mut [header_footer::HeaderFooterResult],
    token: Option<&tokio_util::sync::CancellationToken>,
    progress: &dyn Fn(String),
) -> OptimizeSummary {
    let mut summary = OptimizeSummary::default();
    let total = results.len();
    for (index, result) in results.iter_mut().enumerate() {
        if token.is_some_and(|t| t.is_cancelled()) {
            break;
        }
        if result.output_path.is_empty() {
            continue;
        }
        progress(format!(
            "正在优化导出 {}/{total}:{}",
            index + 1,
            file_name_of(&result.output_path)
        ));
        match qpdf::optimize_in_place(&result.output_path) {
            Ok(opt) if opt.changed => {
                summary.count += 1;
                summary.input_size += opt.input_size;
                summary.output_size += opt.output_size;
                result.warnings.push(format!(
                    "已优化体积: {} → {}",
                    human_size(opt.input_size),
                    human_size(opt.output_size)
                ));
            }
            Ok(_) => {}
            Err(err) => {
                result
                    .warnings
                    .push(format!("体积优化失败，已保留未优化结果: {err}"));
            }
        }
    }
    summary
}

// ---------------------------------------------------------------------------
// Merge
// ---------------------------------------------------------------------------

fn apply_merge_if_requested(
    merge: &MergeSpec,
    items: &[header_footer::HeaderFooterJob],
    results: &[header_footer::HeaderFooterResult],
    failed: &[header_footer::HeaderFooterFailure],
    token: Option<&tokio_util::sync::CancellationToken>,
) -> Result<MergeResult> {
    if !merge.enabled {
        return Ok(MergeResult::disabled());
    }
    if token.is_some_and(|t| t.is_cancelled()) {
        return Ok(MergeResult::skipped("操作已取消，未合并未处理的 PDF"));
    }
    if !failed.is_empty() {
        return Ok(MergeResult::skipped("存在处理失败的 PDF，已跳过合并"));
    }
    if merge.output_path.trim().is_empty() {
        return Ok(MergeResult::skipped("未设置合并输出路径"));
    }

    let mut inputs: Vec<String> = results
        .iter()
        .map(|r| r.output_path.clone())
        .filter(|p| !p.is_empty())
        .collect();
    if inputs.is_empty() {
        return Ok(MergeResult::skipped("没有可合并的处理结果"));
    }

    if let Some(parent) = Path::new(&merge.output_path).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).context("创建合并 PDF 输出目录失败")?;
        }
    }
    let mut separator_guards = Vec::new();
    let numbered_separators = merge.duplex_separate && !merge.blank_page_jobs.is_empty();
    if numbered_separators {
        if merge.blank_page_jobs.len() != inputs.len() { anyhow::bail!("空白分隔页配置与证据数量不一致"); }
        let mut with_separators = Vec::new();
        for (index, input) in inputs.iter().enumerate() {
            if token.is_some_and(|t| t.is_cancelled()) {
                return Ok(MergeResult::skipped("操作已取消，未合并未处理的 PDF"));
            }
            with_separators.push(input.clone());
            let pages = super::qpdf::page_count(input)?;
            if pages % 2 == 0 { continue; }
            let config = merge.blank_page_jobs[index].as_ref().context("缺少空白分隔页的页码设置")?;
            let sizes = super::page_info::get_page_infos(input)?;
            let blank = super::blank::write_numbered_separator_page(sizes.last().context("无法读取证据末页尺寸")?)?;
            let target = crate::util::fs::TempPathGuard::new(super::temp_named_path("docsy-numbered-separator", "pdf"));
            let job: header_footer::HeaderFooterJob = serde_json::from_value(serde_json::json!({
                "inputPath": blank.path().to_string_lossy(), "outputPath": target.path().to_string_lossy(),
                "pageStart": config.get("pageStart"), "totalPages": config.get("totalPages"),
                "header": config.get("header"), "footer": config.get("footer"),
                "extraOverlays": config.get("extraOverlays")
            }))?;
            let result = header_footer::overlay_text(&job).context("为空白分隔页添加页码失败")?;
            if result.output_path != target.path().to_string_lossy() { anyhow::bail!("空白页输出路径异常"); }
            with_separators.push(result.output_path);
            separator_guards.push(blank);
            separator_guards.push(target);
        }
        inputs = with_separators;
    }
    let policy = super::backend::policy::OutputPolicy {
        merge_policy: super::backend::policy::MergePolicy::Print,
        duplex_separate: merge.duplex_separate && !numbered_separators,
        ..Default::default()
    };
    let req = super::backend::MergeRequest {
        inputs,
        output_path: PathBuf::from(&merge.output_path),
        policy,
        preferred_backend: None,
        conversion_state: None,
    };
    let merge_res = super::backend::dispatch_merge(&req).map_err(|err| anyhow::anyhow!("{err}"))?;
    let output = merge_res.output_path.to_string_lossy().to_string();
    let merge_warnings = merge_res
        .warnings
        .iter()
        .map(|w| format!("{w:?}"))
        .collect::<Vec<_>>();

    let merge_bookmarks = collect_merge_bookmarks(items, results, merge.duplex_separate);
    let remove_existing = items.iter().any(|j| j.bookmark_remove_existing);
    if !merge_bookmarks.is_empty() || remove_existing {
        header_footer::apply_bookmarks(Path::new(&output), &merge_bookmarks, remove_existing)
            .context("合并 PDF 写入书签失败")?;
    }

    let removed = if merge.output_mode == "merge_only" {
        remove_intermediate_outputs(results, &output)
    } else {
        0
    };

    Ok(MergeResult::done(
        output,
        merge.output_mode.clone(),
        removed,
        merge_warnings,
    ))
}

fn collect_merge_bookmarks(
    items: &[header_footer::HeaderFooterJob],
    results: &[header_footer::HeaderFooterResult],
    duplex_separate: bool,
) -> Vec<header_footer::BookmarkConfig> {
    let mut bookmarks = Vec::new();
    let mut page_offset: u32 = 0;
    let total = items.len().min(results.len());

    for (idx, (item, result)) in items.iter().zip(results.iter()).enumerate() {
        for bm in &item.bookmarks {
            if bm.enabled && !bm.label.is_empty() {
                let mut adjusted = bm.clone();
                adjusted.page_index += page_offset;
                bookmarks.push(adjusted);
            }
        }
        page_offset += result.pages;
        // Account for the blank separator page inserted after odd-page files in duplex mode.
        if duplex_separate && idx + 1 < total && result.pages % 2 == 1 {
            page_offset += 1;
        }
    }

    bookmarks
}

fn remove_intermediate_outputs(
    results: &[header_footer::HeaderFooterResult],
    merge_output_path: &str,
) -> usize {
    let mut removed = 0_usize;
    for result in results {
        if result.output_path.is_empty() {
            continue;
        }
        if same_path(Path::new(&result.output_path), Path::new(merge_output_path)) {
            continue;
        }
        if fs::remove_file(&result.output_path).is_ok() {
            removed += 1;
        }
    }
    removed
}

// ---------------------------------------------------------------------------
// Utilities
// ---------------------------------------------------------------------------

fn file_name_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbered_separator_receives_header_and_page_number_only_when_enabled() {
        // Pure-Rust verification: runs without external qpdf/pdftotext so it can never silently skip!
        let root = crate::util::fs::temp_named_path("docsy-numbered-separator-test", "dir");
        std::fs::create_dir_all(&root).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(root.clone()).unwrap();
        let size = super::super::page_info::PageSize { width_pt: 595.0, height_pt: 842.0, raw_width_pt: 595.0, raw_height_pt: 842.0, box_x0: 0.0, box_y0: 0.0, rotate: 0 };
        let input = super::super::blank::write_blank_page(&size).unwrap();
        let result = header_footer::HeaderFooterResult { input_path: input.path().to_string_lossy().into_owned(), output_path: input.path().to_string_lossy().into_owned(), pages: 1, normalized: false, cleaned: false, semantic_removed: 0, annotations_removed: None, annotation_pages_touched: None, warnings: vec![] };
        for mode in 0..3 {
            let path = root.join(format!("merged-{mode}.pdf"));
            let mut spec = MergeSpec { enabled: true, output_path: path.to_string_lossy().into_owned(), output_mode: "files_and_merge".into(), duplex_separate: mode != 0, blank_page_jobs: vec![] };
            if mode == 2 { spec.blank_page_jobs = vec![Some(json!({ "pageStart": 2, "totalPages": 2,
                "header": { "text": "TEST HEADER", "region": "header", "pageStart": 1, "pageEnd": 1 },
                "extraOverlays": [{ "text": "{page}", "region": "footer", "artifactKind": "PageNumber", "pageStart": 1, "pageEnd": 1, "numberOffset": 0, "numberTotal": 2 }]
            }))]; }
            apply_merge_if_requested(&spec, &[], &[result.clone()], &[], None).unwrap();
            let doc = lopdf::Document::load(&path).unwrap();
            let pages = doc.get_pages();
            assert_eq!(pages.len(), if mode == 0 { 1 } else { 2 });
            if mode != 0 {
                let page = pages[&2];
                let content = doc.get_page_content(page);
                if mode == 1 {
                    assert!(content.is_empty(), "unnumbered separator must remain empty");
                } else {
                    assert!(!content.is_empty(), "numbered separator must contain overlays");
                    assert!(doc.get_dictionary(page).unwrap().get(b"DocsySeparator").is_err(), "numbered page must not be marked as removable blank");
                    // Collect decoded content from page 2 and all Form XObjects referenced by page 2's Resources.
                    let mut all_text = String::from_utf8_lossy(&content).into_owned();
                    if let Ok(res_obj) = doc.get_dictionary(page).unwrap().get(b"Resources") {
                        let res_dict = match res_obj {
                            lopdf::Object::Reference(id) => doc.get_dictionary(*id).ok(),
                            lopdf::Object::Dictionary(d) => Some(d),
                            _ => None,
                        };
                        if let Some(xobjs) = res_dict
                            .and_then(|r| r.get(b"XObject").ok())
                            .and_then(|o| match o {
                                lopdf::Object::Reference(id) => doc.get_dictionary(*id).ok(),
                                lopdf::Object::Dictionary(d) => Some(d),
                                _ => None,
                            })
                        {
                            for (_, xobj_ref) in xobjs.iter() {
                                if let Ok(id) = xobj_ref.as_reference() {
                                    if let Ok(lopdf::Object::Stream(stream)) = doc.get_object(id) {
                                        let bytes = stream
                                            .decompressed_content()
                                            .unwrap_or_else(|_| stream.content.clone());
                                        all_text.push_str(&String::from_utf8_lossy(&bytes));
                                    }
                                }
                            }
                        }
                    }
                    assert!(
                        all_text.contains("TEST HEADER") && all_text.contains("(2)"),
                        "header and page number missing from separator streams: {all_text}"
                    );
                }
            }
        }
    }

    #[test]
    fn file_name_of_takes_last_path_segment() {
        assert_eq!(file_name_of("/tmp/dir/a.pdf"), "a.pdf");
        assert_eq!(file_name_of("C:\\dir\\b.pdf"), "b.pdf");
        assert_eq!(file_name_of("c.pdf"), "c.pdf");
    }

    #[test]
    fn annotation_rule_from_json() {
        let rule: AnnotationRule = serde_json::from_value(json!({
            "removeAnnotations": true,
            "kinds": ["Highlight", "Underline"]
        }))
        .unwrap();
        assert!(rule.remove);
        assert_eq!(rule.kinds, vec!["Highlight", "Underline"]);
    }

    #[test]
    fn merge_result_serializes_correctly() {
        let r = MergeResult::skipped("测试");
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["enabled"], true);
        assert_eq!(v["status"], "skipped");
        assert_eq!(v["message"], "测试");
    }

    #[test]
    fn skips_merge_when_item_failed() {
        let merge = MergeSpec {
            enabled: true,
            output_path: "/tmp/final.pdf".to_string(),
            output_mode: "files_and_merge".to_string(),
            duplex_separate: false,
            blank_page_jobs: vec![],
        };
        let failed = vec![header_footer::HeaderFooterFailure {
            path: "/tmp/a.pdf".to_string(),
            message: "test".to_string(),
        }];
        let result = apply_merge_if_requested(&merge, &[], &[], &failed, None).unwrap();
        assert!(result.enabled);
        assert_eq!(result.status.as_deref(), Some("skipped"));
    }

    #[test]
    fn extract_annotation_rule_from_session_field() {
        let args = crate::commands::pdf::ApplyEvidencePdfRulesArgs {
            items: None,
            jobs: None,
            merge: None,
            session: Some(json!({
                "annotationRule": {
                    "remove": true,
                    "kinds": ["Stamp"]
                }
            })),
            annotation_rule: None,
            optimize_output: false,
            extra: std::collections::HashMap::new(),
        };
        let rule = extract_annotation_rule_from_args(&args).unwrap();
        assert!(rule.remove);
        assert_eq!(rule.kinds, vec!["Stamp"]);

        // Malformed annotationRule must return Err instead of silently falling back to no-op.
        let bad_args = crate::commands::pdf::ApplyEvidencePdfRulesArgs {
            items: None,
            jobs: None,
            merge: None,
            session: Some(json!({ "annotationRule": "invalid-type" })),
            annotation_rule: None,
            optimize_output: false,
            extra: std::collections::HashMap::new(),
        };
        assert!(extract_annotation_rule_from_args(&bad_args).is_err());
    }

    #[test]
    fn restore_original_failures_maps_temp_paths_back() {
        let map = BTreeMap::from([("/tmp/annot-temp.pdf".to_string(), "/orig/a.pdf".to_string())]);
        let restored = restore_original_failures(
            vec![header_footer::HeaderFooterFailure {
                path: "/tmp/annot-temp.pdf".to_string(),
                message: "overlay failed".to_string(),
            }],
            &map,
        );
        assert_eq!(restored[0].path, "/orig/a.pdf");
    }

    #[test]
    fn extract_merge_from_args_basic() {
        let args = crate::commands::pdf::ApplyEvidencePdfRulesArgs {
            items: None,
            jobs: None,
            merge: Some(json!({
                "enabled": true,
                "outputPath": "/tmp/out.pdf",
                "outputMode": "merge_only",
                "duplexSeparate": true
            })),
            session: None,
            annotation_rule: None,
            optimize_output: false,
            extra: std::collections::HashMap::new(),
        };
        let merge = extract_merge_from_args(&args);
        assert!(merge.enabled);
        assert_eq!(merge.output_path, "/tmp/out.pdf");
        assert_eq!(merge.output_mode, "merge_only");
        assert!(merge.duplex_separate);
    }

    #[test]
    fn collect_merge_bookmarks_accounts_for_duplex_blank_pages() {
        let make_job = |label: &str| -> header_footer::HeaderFooterJob {
            serde_json::from_value(json!({
                "inputPath": "",
                "outputPath": "",
                "bookmarks": [{
                    "label": label,
                    "pageIndex": 0,
                    "enabled": true
                }]
            }))
            .unwrap()
        };
        let make_res = |pages: u32| header_footer::HeaderFooterResult {
            input_path: String::new(),
            output_path: String::new(),
            pages,
            normalized: false,
            cleaned: false,
            semantic_removed: 0,
            annotations_removed: None,
            annotation_pages_touched: None,
            warnings: Vec::new(),
        };

        let items = vec![make_job("证据一"), make_job("证据二"), make_job("证据三")];
        let results = vec![make_res(3), make_res(2), make_res(1)];

        let simplex = collect_merge_bookmarks(&items, &results, false);
        assert_eq!(
            simplex.iter().map(|b| b.page_index).collect::<Vec<_>>(),
            vec![0, 3, 5]
        );

        let duplex = collect_merge_bookmarks(&items, &results, true);
        assert_eq!(
            duplex.iter().map(|b| b.page_index).collect::<Vec<_>>(),
            vec![0, 4, 6]
        );
    }
}
