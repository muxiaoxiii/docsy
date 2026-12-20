use super::run_blocking;
use serde_json::Value;
use std::collections::HashMap;

#[tauri::command]
pub async fn inspect_docx_template(
    path: String,
) -> Result<crate::docx_template::TemplateInspection, String> {
    run_blocking(move || crate::docx_template::engine::inspect_docx(&path)).await
}

#[tauri::command]
pub async fn save_docx_template(
    args: crate::docx_template::SaveTemplateArgs,
) -> Result<crate::docx_template::SaveTemplateResult, String> {
    run_blocking(move || crate::docx_template::engine::save_docx(args)).await
}

#[tauri::command]
pub async fn save_docx_template_to_library(
    mut args: crate::docx_template::SaveTemplateArgs,
) -> Result<crate::docx_template::SaveTemplateResult, String> {
    run_blocking(move || {
        // 覆盖保存: when the caller passes an output_path that is an existing
        // .docsytpl inside the template library, write to it in place instead
        // of deriving a fresh unique name (which silently created copies).
        let library_dir = crate::docx_template::template_library_dir();
        let requested = std::path::Path::new(args.output_path.trim());
        let overwrite_existing = !args.output_path.trim().is_empty()
            && requested
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("docsytpl"))
            && requested.parent().is_some_and(|dir| dir == library_dir)
            && requested.exists();
        if overwrite_existing {
            args.output_path = requested.display().to_string();
            args.overwrite = true;
        } else {
            let file_name = crate::docx_template::safe_template_file_name(&args.template_name);
            args.output_path = library_dir
                .join(format!("{file_name}.docsytpl"))
                .display()
                .to_string();
        }
        crate::docx_template::engine::save_docx(args)
    })
    .await
}

#[tauri::command]
pub async fn list_template_library(
) -> Result<Vec<crate::docx_template::TemplateLibraryItem>, String> {
    run_blocking(crate::docx_template::list_template_library).await
}

#[tauri::command]
pub async fn list_template_trash() -> Result<Vec<crate::docx_template::TemplateLibraryItem>, String>
{
    run_blocking(crate::docx_template::list_template_trash).await
}

#[tauri::command]
pub async fn move_template_to_trash(
    args: crate::docx_template::TemplateDeleteArgs,
) -> Result<String, String> {
    run_blocking(move || crate::docx_template::move_template_to_trash(args)).await
}

#[tauri::command]
pub async fn restore_template_from_trash(
    args: crate::docx_template::TemplateRestoreArgs,
) -> Result<String, String> {
    run_blocking(move || crate::docx_template::restore_template_from_trash(args)).await
}

#[tauri::command]
pub async fn permanently_delete_template(
    args: crate::docx_template::TemplatePermanentDeleteArgs,
) -> Result<(), String> {
    run_blocking(move || crate::docx_template::permanently_delete_template(args)).await
}

#[tauri::command]
pub async fn inspect_docsytpl(
    path: String,
) -> Result<crate::docx_template::TemplateManifest, String> {
    run_blocking(move || crate::docx_template::inspect_template_package(&path)).await
}

/// Extract documentRuns + documentText from the docx embedded in a `.docsytpl`
/// package. Used by the frontend to reconstruct fieldRows when editing a
/// library template.
#[tauri::command]
pub async fn inspect_docsytpl_content(
    path: String,
) -> Result<crate::docx_template::DocsytplContent, String> {
    run_blocking(move || {
        let (_manifest, pkg) =
            crate::docx_template::package::read_docsytpl_package(std::path::Path::new(&path))?;
        let (document_runs, _marks, document_text) =
            crate::docx_template::engine::scan_package_to_runs_and_marks(&pkg)?;
        Ok(crate::docx_template::DocsytplContent {
            document_text,
            document_runs,
        })
    })
    .await
}

#[tauri::command]
pub async fn render_docx_template(
    args: crate::docx_template::RenderTemplateArgs,
) -> Result<String, String> {
    run_blocking(move || crate::docx_template::engine::render_docx(args, "single")).await
}

#[tauri::command]
pub async fn preview_docx_template(
    args: crate::docx_template::PreviewTemplateArgs,
) -> Result<crate::docx_template::DocsytplContent, String> {
    run_blocking(move || crate::docx_template::engine::preview_docx(args)).await
}

#[tauri::command]
pub async fn get_template_history_context(
    template_path: String,
    values: Option<HashMap<String, Value>>,
    full_refresh: Option<bool>,
) -> Result<crate::template_history::TemplateHistoryContext, String> {
    run_blocking(move || {
        let manifest = crate::docx_template::cached_manifest(&template_path)?;
        crate::template_history::history_context(
            &manifest,
            values.as_ref(),
            full_refresh.unwrap_or(false),
        )
    })
    .await
}

#[tauri::command]
pub async fn list_template_generation_runs(
    limit: Option<usize>,
) -> Result<Vec<crate::template_history::TemplateHistoryRun>, String> {
    run_blocking(move || crate::template_history::list_generation_runs(limit.unwrap_or(200))).await
}

#[tauri::command]
pub async fn delete_template_generation_run(run_id: i64) -> Result<bool, String> {
    run_blocking(move || crate::template_history::delete_generation_run(run_id)).await
}

/// Clear the template history database (all recorded fill runs).
#[tauri::command]
pub async fn clear_template_history() -> Result<usize, String> {
    run_blocking(crate::template_history::clear_history).await
}

/// Merge same-name field history from one template into another.
#[tauri::command]
pub async fn merge_template_field_history(
    source_template_id: String,
    target_template_id: String,
) -> Result<usize, String> {
    run_blocking(move || {
        crate::template_history::merge_template_field_history(
            &source_template_id,
            &target_template_id,
        )
    })
    .await
}

/// Persist a field's reference (data source) / date format into the template
/// manifest (word content untouched). Used by the fill page's "…" menu.
#[tauri::command]
pub async fn save_template_field_settings(
    template_path: String,
    field_id: String,
    reference: Option<crate::docx_template::TemplateFieldReference>,
    date_format: Option<String>,
) -> Result<(), String> {
    run_blocking(move || {
        crate::docx_template::update_template_field_settings(
            &template_path,
            &field_id,
            reference,
            date_format,
        )
    })
    .await
}

#[tauri::command]
pub async fn seed_template_history(
    template_path: String,
    values: HashMap<String, Value>,
) -> Result<(), String> {
    run_blocking(move || {
        let manifest = crate::docx_template::inspect_template_package(&template_path)?;
        crate::template_history::record_template_seed(&template_path, &manifest, &values)
    })
    .await
}

#[tauri::command]
pub async fn export_template_fields_xlsx(
    template_path: String,
    output_path: String,
    default_values: Option<HashMap<String, Value>>,
) -> Result<String, String> {
    run_blocking(move || {
        let manifest = crate::docx_template::inspect_template_package(&template_path)?;
        crate::docx_template::batch::export_fields_xlsx(
            &manifest,
            &default_values.unwrap_or_default(),
            &output_path,
        )
    })
    .await
}

#[tauri::command]
pub async fn validate_batch_import(
    template_path: String,
    xlsx_path: String,
) -> Result<crate::docx_template::batch::BatchValidationResult, String> {
    run_blocking(move || {
        let manifest = crate::docx_template::inspect_template_package(&template_path)?;
        crate::docx_template::batch::validate_imported_xlsx(&manifest, &xlsx_path)
    })
    .await
}

#[tauri::command]
pub async fn batch_render_from_xlsx(
    template_path: String,
    xlsx_path: String,
    output_dir: String,
    name_pattern: Option<String>,
    skip_rows: Option<Vec<usize>>,
    structure_overrides: Option<HashMap<String, crate::docx_template::StructureOverride>>,
    item_separator: Option<String>,
) -> Result<crate::docx_template::batch::BatchRenderResult, String> {
    run_blocking(move || {
        let manifest = crate::docx_template::inspect_template_package(&template_path)?;
        crate::docx_template::batch::batch_render(
            &manifest,
            &xlsx_path,
            &output_dir,
            &template_path,
            name_pattern.as_deref().unwrap_or(""),
            &skip_rows.unwrap_or_default(),
            &structure_overrides.unwrap_or_default(),
            &item_separator.unwrap_or_else(|| "、".to_string()),
        )
    })
    .await
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchHistoryRow {
    template_path: String,
    output_path: String,
    values: HashMap<String, serde_json::Value>,
}

#[tauri::command]
pub async fn list_template_database() -> Result<Vec<serde_json::Value>, String> {
    run_blocking(crate::template_history::list_database_entries).await
}

#[tauri::command]
pub async fn delete_template_database_entry(template_path: String) -> Result<(), String> {
    run_blocking(move || crate::template_history::delete_database_entry(&template_path)).await
}

/// Save selected batch rows into the template history database (source "batch").
#[tauri::command]
pub async fn save_batch_history_rows(rows: Vec<BatchHistoryRow>) -> Result<usize, String> {
    run_blocking(move || {
        let mut saved = 0;
        for row in rows {
            let manifest = crate::docx_template::inspect_template_package(&row.template_path)?;
            crate::template_history::record_history_run(
                &row.template_path,
                &manifest,
                &row.output_path,
                &row.values,
                "batch",
            )?;
            saved += 1;
        }
        Ok(saved)
    })
    .await
}

fn import_template_file_to_dir(
    source: &std::path::Path,
    library_dir: &std::path::Path,
    overwrite: bool,
) -> anyhow::Result<std::path::PathBuf> {
    let file_name = source
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("无效文件名"))?;
    std::fs::create_dir_all(library_dir)?;
    let dest = library_dir.join(file_name);

    // Same file already in library: never delete or truncate it.
    if crate::util::fs::same_path(source, &dest) {
        if !source.exists() {
            anyhow::bail!("源模板文件不存在：{}", source.display());
        }
        return Ok(dest);
    }

    if dest.exists() && !overwrite {
        anyhow::bail!(
            "模板库中已存在同名文件：{}，请先删除已有模板或确认覆盖",
            dest.display()
        );
    }

    // Stage into a sibling temp file first so copy failure never destroys an existing template.
    let stage = crate::util::fs::sibling_temp_path(&dest, "docsy-tpl-import");
    let _stage_guard = crate::util::fs::TempPathGuard::new(stage.clone());
    std::fs::copy(source, &stage)?;
    let _ = crate::util::fs::set_private_permissions(&stage);
    crate::util::fs::replace_file(&stage, &dest)
        .map_err(|error| anyhow::anyhow!("无法写入模板库文件：{}：{error}", dest.display()))?;
    Ok(dest)
}

#[tauri::command]
pub async fn import_template_to_library(source_path: String, overwrite: Option<bool>) -> Result<String, String> {
    run_blocking(move || {
        let source = std::path::Path::new(&source_path);
        let library_dir = crate::docx_template::template_library_dir();
        let dest = import_template_file_to_dir(source, &library_dir, overwrite.unwrap_or(false))?;
        Ok(dest.display().to_string())
    })
    .await
}

#[cfg(test)]
mod import_safety_tests {
    use super::*;
    use crate::util::fs::{temp_named_path, TempDirGuard};

    #[test]
    fn import_same_path_with_overwrite_preserves_original_template() {
        let dir = temp_named_path("docsy-tpl-same", "dir");
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = TempDirGuard::new(dir.clone()).unwrap();
        let tpl = dir.join("sample.docsytpl");
        std::fs::write(&tpl, b"ORIGINAL-TEMPLATE-BYTES").unwrap();

        let imported = import_template_file_to_dir(&tpl, &dir, true).unwrap();
        assert_eq!(imported, tpl);
        assert_eq!(std::fs::read(&tpl).unwrap(), b"ORIGINAL-TEMPLATE-BYTES");
    }

    #[test]
    fn import_missing_source_with_overwrite_does_not_delete_existing_dest() {
        let dir = temp_named_path("docsy-tpl-missing", "dir");
        let other = temp_named_path("docsy-tpl-src", "dir");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let _g1 = TempDirGuard::new(dir.clone()).unwrap();
        let _g2 = TempDirGuard::new(other.clone()).unwrap();

        let dest = dir.join("keep.docsytpl");
        std::fs::write(&dest, b"KEEP-EXISTING").unwrap();
        let missing_src = other.join("keep.docsytpl");

        let err = import_template_file_to_dir(&missing_src, &dir, true).unwrap_err();
        assert!(!err.to_string().is_empty());
        assert_eq!(std::fs::read(&dest).unwrap(), b"KEEP-EXISTING");
    }
}

#[tauri::command]
pub async fn export_templates(
    template_paths: Vec<String>,
    output_dir: String,
) -> Result<String, String> {
    run_blocking(move || {
        let output = std::path::Path::new(&output_dir);
        let target_dir = if template_paths.len() > 1 {
            let dir = output.join("Docsy模板");
            std::fs::create_dir_all(&dir)?;
            dir
        } else {
            output.to_path_buf()
        };
        for (index, path) in template_paths.iter().enumerate() {
            let source = std::path::Path::new(path);
            crate::util::fs::copy_unique(source, &target_dir).map_err(|error|
                anyhow::anyhow!("导出 {} 失败：{}；已完成 {} 个模板，保存在 {}，已有文件未覆盖。", source.display(), error, index, target_dir.display()))?;
        }
        Ok(target_dir.display().to_string())
    })
    .await
}
