pub mod image_paddler;
pub mod markdown;
pub mod pdf;
pub mod settings;
pub mod system;
pub mod template;
pub mod video;
pub mod workspace;

fn anyhow_to_json_string(err: anyhow::Error) -> String {
    let docsy_err: crate::error::DocsyError = err.into();
    serde_json::to_string(&docsy_err).unwrap_or_else(|_| docsy_err.to_string())
}

pub async fn run_blocking<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> anyhow::Result<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|e| e.to_string())?
        .map_err(anyhow_to_json_string)
}

/// 通用操作管理封装。替代 run_blocking，自动注册/注销操作。
///
/// 与 run_blocking 并存：
/// - 快速命令（inspect、get_page_count 等）继续用 run_blocking
/// - 长时间命令（批量渲染、PDF 处理等）用 run_managed 获得取消能力
///
/// # 用法（示意）
/// ```ignore
/// run_managed(&manager, "my_long_operation", Some("op-1".into()), |token| {
///     for item in items {
///         if token.is_cancelled() {
///             return Err(anyhow::anyhow!("操作已取消"));
///         }
///         process(item)?;
///     }
///     Ok(result)
/// }).await
/// ```
pub async fn run_managed<T, F>(
    manager: &crate::operations::OperationManager,
    command: &str,
    operation_id: Option<String>,
    task: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(tokio_util::sync::CancellationToken) -> anyhow::Result<T> + Send + 'static,
{
    let op_id = operation_id.unwrap_or_else(|| format!("{}:auto:{}", command, uuid_v4_lite()));
    let token = manager.begin(&op_id, command);

    // 不在 spawn_blocking 上使用 ?，确保 finish() 一定被调用
    let join_result = tauri::async_runtime::spawn_blocking(move || crate::operations::with_current_cancel(token.clone(), || task(token))).await;
    let result = match join_result {
        Ok(inner) => inner.map_err(anyhow_to_json_string),
        Err(join_err) => Err(join_err.to_string()),
    };

    // 无论成功失败都必须 finish，否则操作永远留在 map 里
    manager.finish(&op_id, result.is_err());
    result
}

fn uuid_v4_lite() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static OP_SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let seq = OP_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{pid:x}-{nanos:x}-{seq:x}")
}

pub fn build_handler() -> impl Fn(tauri::ipc::Invoke) -> bool {
    tauri::generate_handler![
        // pdf
        pdf::export_evidence_catalog,
        pdf::export_merged_evidence_catalog,
        pdf::inspect_pdf,
        pdf::unlock_pdf,
        pdf::merge_pdfs,
        pdf::convert_word_to_pdf,
        pdf::convert_image_to_pdf,
        pdf::plan_image_pdf,
        pdf::export_image_pdf,
        pdf::preview_long_slice,
        pdf::process_long_slice,
        pdf::inspect_long_slice_metadata,
        pdf::crop_pdf_pages,
        pdf::detect_pdf_watermarks,
        pdf::preview_pdf_watermark_removal,
        pdf::remove_pdf_watermarks,
        pdf::extract_pdf_pages,
        pdf::compress_pdf,
        pdf::optimize_pdf_lossless,
        pdf::split_merged_evidence_pdf,
        pdf::scan_evidence_folder,
        pdf::build_evidence_group_pdfs,
        pdf::apply_evidence_pdf_rules,
        pdf::preview_pdf_header_footer,
        pdf::detect_pdf_header_footer,
        pdf::inspect_merged_evidence_pdf,
        pdf::render_pdf_preview,
        pdf::read_pdf_preview_bytes,
        pdf::get_pdf_page_count,
        pdf::detect_anti_copy,
        pdf::apply_anti_copy,
        pdf::remove_anti_copy,
        pdf::has_pdf_bookmarks,
        pdf::remove_pdf_bookmarks,
        pdf::detect_pdf_signatures,
        // image_paddler
        image_paddler::analyze_image_paddler_folder,
        image_paddler::run_image_paddler,
        // video
        video::check_ffmpeg,
        video::probe_video,
        video::extract_frames,
        video::list_output_frames,
        video::analyze_frame_selection,
        // unified workspace persistence
        workspace::get_workspace_preference,
        workspace::set_workspace_preference,
        workspace::save_media_workspace_session,
        workspace::find_media_workspace_session,
        // markdown
        markdown::prepare_markdown_media,
        markdown::convert_markdown,
        markdown::convert_markdown_text,
        markdown::convert_pdf_text_layer,
        markdown::read_markdown_for_copy,
        // settings
        settings::get_app_settings,
        settings::set_app_settings,
        settings::check_external_tool,
        settings::install_external_tool,
        settings::install_external_tool_from_package,
        settings::get_managed_tools_dir,
        settings::open_managed_tools_dir,
        settings::remove_managed_tool,
        settings::open_terminal_to_install,
        settings::test_github_proxies,
        settings::get_extensions_status,
        settings::install_docsy_extension,
        settings::install_docsy_extension_from_package,
        settings::remove_docsy_extension,
        settings::open_extensions_dir,
        // system
        system::open_path,
        system::open_external_url,
        system::open_document_link,
        system::write_frontend_log,
        system::read_image_data_url,
        system::inspect_image_import_requirements,
        system::stat_local_file,
        system::open_log_file,
        system::open_log_dir,
        system::compose_log_email,
        system::export_diagnostic_report,
        system::get_diagnostic_info,
        system::respond_conversion_timeout,
        system::cancel_operation,
        system::cancel_all_operations,
        system::list_active_operations,
        system::register_close_handler,
        system::confirm_app_close,
        system::get_update_config,
        system::save_update_config,
        system::check_app_update,
        system::install_app_update,
        // template
        template::inspect_docx_template,
        template::save_docx_template_to_library,
        template::list_template_library,
        template::list_template_trash,
        template::move_template_to_trash,
        template::restore_template_from_trash,
        template::permanently_delete_template,
        template::inspect_docsytpl,
        template::inspect_docsytpl_content,
        template::preview_docx_template,
        template::render_docx_template,
        template::get_template_history_context,
        template::get_template_history_settings,
        template::save_template_history_settings,
        template::list_template_generation_runs,
        template::delete_template_generation_run,
        template::seed_template_history,
        template::clear_template_history,
        template::merge_template_field_history,
        template::save_template_field_settings,
        template::save_batch_history_rows,
        template::list_template_database,
        template::delete_template_database_entry,
        template::export_template_fields_xlsx,
        template::validate_batch_import,
        template::batch_render_from_xlsx,
        template::import_template_to_library,
        template::export_templates,
    ]
}
