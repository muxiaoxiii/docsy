use anyhow::Result;
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use crate::docx_template::{TemplateField, TemplateManifest};

const TEMPLATE_COMMON_ID: &str = "__template_common__";

static DB_INITIALIZED: AtomicBool = AtomicBool::new(false);
static DB_INIT_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TemplateHistoryContext {
    pub last_values: HashMap<String, Value>,
    pub field_suggestions: HashMap<String, Vec<ValueSuggestion>>,
    pub semantic_suggestions: HashMap<String, Vec<ValueSuggestion>>,
    pub association_suggestions: HashMap<String, Vec<AssociationSuggestion>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ValueSuggestion {
    pub value: Value,
    pub display: String,
    pub count: u32,
    pub last_used: String,
    pub source: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AssociationSuggestion {
    pub value: Value,
    pub display: String,
    pub count: u32,
    pub trigger_field: String,
    pub trigger_value: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TemplateHistoryRun {
    pub id: i64,
    pub template_id: String,
    pub template_name: String,
    pub template_path: String,
    pub output_path: String,
    pub generated_at: String,
    pub field_values: HashMap<String, Value>,
    pub field_summaries: Vec<TemplateHistoryFieldSummary>,
    /// "single" | "batch" | "seed" — where the run came from
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TemplateHistoryFieldSummary {
    pub name: String,
    pub label: String,
    pub display: String,
}

pub fn record_template_seed(
    template_path: &str,
    manifest: &TemplateManifest,
    values: &HashMap<String, Value>,
) -> Result<()> {
    if values.is_empty() {
        return Ok(());
    }
    record_history_run(template_path, manifest, "[template-seed]", values, "seed")
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TemplateHistorySettings {
    pub enabled: bool,
    pub max_runs: usize,
    pub retention_days: usize,
}

impl Default for TemplateHistorySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_runs: 500,
            retention_days: 0,
        }
    }
}

pub fn get_history_settings() -> Result<TemplateHistorySettings> {
    let conn = open_db()?;
    query_history_settings(&conn)
}

pub fn save_history_settings(settings: TemplateHistorySettings) -> Result<TemplateHistorySettings> {
    let mut conn = open_db()?;
    let normalized = TemplateHistorySettings {
        enabled: settings.enabled,
        max_runs: settings.max_runs.clamp(20, 5000),
        retention_days: settings.retention_days.min(3650),
    };
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO history_settings (key, value) VALUES ('enabled', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![if normalized.enabled { "1" } else { "0" }],
    )?;
    tx.execute(
        "INSERT INTO history_settings (key, value) VALUES ('max_runs', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![normalized.max_runs.to_string()],
    )?;
    tx.execute(
        "INSERT INTO history_settings (key, value) VALUES ('retention_days', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![normalized.retention_days.to_string()],
    )?;
    prune_history_in_tx(&tx, &normalized)?;
    tx.commit()?;
    Ok(normalized)
}

fn query_history_settings(conn: &Connection) -> Result<TemplateHistorySettings> {
    let mut settings = TemplateHistorySettings::default();
    let mut stmt = conn.prepare("SELECT key, value FROM history_settings")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for pair in rows.flatten() {
        match pair.0.as_str() {
            "enabled" => settings.enabled = pair.1 != "0" && !pair.1.eq_ignore_ascii_case("false"),
            "max_runs" => {
                if let Ok(n) = pair.1.parse::<usize>() {
                    settings.max_runs = n.clamp(20, 5000);
                }
            }
            "retention_days" => {
                if let Ok(n) = pair.1.parse::<usize>() {
                    settings.retention_days = n.min(3650);
                }
            }
            _ => {}
        }
    }
    Ok(settings)
}

fn prune_history_in_tx(
    tx: &rusqlite::Transaction<'_>,
    settings: &TemplateHistorySettings,
) -> Result<()> {
    if settings.retention_days > 0 {
        let cutoff = (chrono::Utc::now() - chrono::Duration::days(settings.retention_days as i64))
            .to_rfc3339();
        tx.execute(
            "DELETE FROM field_history WHERE run_id IN (
                SELECT id FROM generation_runs
                WHERE output_path != '[template-seed]' AND generated_at < ?1
            )",
            params![cutoff],
        )?;
        tx.execute(
            "DELETE FROM generation_runs
             WHERE output_path != '[template-seed]' AND generated_at < ?1",
            params![cutoff],
        )?;
    }
    if settings.max_runs > 0 {
        let keep = settings.max_runs as i64;
        tx.execute(
            "DELETE FROM field_history WHERE run_id IN (
                SELECT id FROM generation_runs
                WHERE output_path != '[template-seed]'
                ORDER BY generated_at DESC, id DESC
                LIMIT -1 OFFSET ?1
            )",
            params![keep],
        )?;
        tx.execute(
            "DELETE FROM generation_runs WHERE id IN (
                SELECT id FROM generation_runs
                WHERE output_path != '[template-seed]'
                ORDER BY generated_at DESC, id DESC
                LIMIT -1 OFFSET ?1
            )",
            params![keep],
        )?;
    }
    Ok(())
}

/// Delete every recorded fill run, field history, and meta entry, then physically
/// scrub freed pages & WAL so client PII does not remain recoverable on disk.
pub fn clear_history() -> Result<usize> {
    let mut conn = open_db()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let deleted = tx.execute("DELETE FROM generation_runs", [])?;
    tx.execute("DELETE FROM field_history", [])?;
    tx.execute("DELETE FROM template_meta", [])?;
    tx.commit()?;
    scrub_deleted_pages(&conn);
    Ok(deleted)
}

fn scrub_deleted_pages(conn: &Connection) {
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;");
}

/// Copy field-history rows of `source_template_id` whose field name exists in the
/// target template (resolved via target manifest first, falling back to target history)
/// using target `field_id` and synthetic `run_id = 0` so source run summaries and
/// deletions never collide with merged rows.
pub fn merge_template_field_history(
    source_template_id: &str,
    target_template_id: &str,
) -> Result<usize> {
    let mut conn = open_db()?;

    // Resolve target field_name -> field_id mapping from target template's live manifest if available.
    let target_path: Option<String> = conn
        .query_row(
            "SELECT template_path FROM template_meta WHERE template_id = ?1",
            params![target_template_id],
            |row| row.get(0),
        )
        .ok();
    let mut target_field_ids: HashMap<String, String> = HashMap::new();
    if let Some(ref p) = target_path {
        if !p.is_empty() {
            if let Ok(manifest) = crate::docx_template::inspect_template_package(p) {
                for field in manifest.fields {
                    if !field.name.trim().is_empty() {
                        target_field_ids.entry(field.name).or_insert(field.id);
                    }
                }
            }
        }
    }
    if target_field_ids.is_empty() {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT field_name, field_id FROM field_history WHERE template_id = ?1",
        )?;
        let rows = stmt.query_map(params![target_template_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for pair in rows.flatten() {
            target_field_ids.entry(pair.0).or_insert(pair.1);
        }
    }
    if target_field_ids.is_empty() {
        return Ok(0);
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut src_stmt = tx.prepare(
        "SELECT field_name, field_label, semantic_key, value_json, display_value, generated_at
         FROM field_history
         WHERE template_id = ?1",
    )?;
    let src_rows = src_stmt
        .query_map(params![source_template_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(src_stmt);

    let mut copied = 0usize;
    {
        let mut exists_stmt = tx.prepare(
            "SELECT 1 FROM field_history
             WHERE template_id = ?1 AND field_name = ?2 AND value_json = ?3 AND display_value = ?4
             LIMIT 1",
        )?;
        let mut insert_stmt = tx.prepare(
            "INSERT INTO field_history
                (run_id, template_id, field_id, field_name, field_label, semantic_key, value_json, display_value, generated_at)
             VALUES (0, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for (field_name, field_label, semantic_key, value_json, display_value, generated_at) in
            src_rows
        {
            let Some(target_field_id) = target_field_ids.get(&field_name) else {
                continue;
            };
            let already = exists_stmt
                .query_row(
                    params![target_template_id, &field_name, &value_json, &display_value],
                    |_| Ok(()),
                )
                .is_ok();
            if already {
                continue;
            }
            insert_stmt.execute(params![
                target_template_id,
                target_field_id,
                field_name,
                field_label,
                semantic_key,
                value_json,
                display_value,
                generated_at
            ])?;
            copied += 1;
        }
    }
    tx.commit()?;
    Ok(copied)
}

pub fn list_database_entries() -> Result<Vec<Value>> {
    let conn = open_db()?;
    let mut stmt = conn.prepare(
        "SELECT m.template_id, m.template_name, m.updated_at,
                (SELECT COUNT(*) FROM field_history fh WHERE fh.template_id = m.template_id) as field_count
         FROM template_meta m WHERE m.trashed = 0 ORDER BY m.updated_at DESC",
    )?;
    let mut rows = stmt
        .query_map([], |row| {
            Ok(json!({
                "templateId": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "updatedAt": row.get::<_, String>(2)?,
                "fieldCount": row.get::<_, i64>(3)?,
            }))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    // Surface the migrated shared common bucket if it holds entries so users can inspect/clear it.
    let common_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM field_history WHERE template_id = ?1",
        params![TEMPLATE_COMMON_ID],
        |row| row.get(0),
    )?;
    if common_count > 0 {
        let last_updated: String = conn
            .query_row(
                "SELECT COALESCE(MAX(generated_at), '') FROM field_history WHERE template_id = ?1",
                params![TEMPLATE_COMMON_ID],
                |row| row.get(0),
            )
            .unwrap_or_default();
        rows.push(json!({
            "templateId": TEMPLATE_COMMON_ID,
            "name": "通用词库（已迁移历史）",
            "updatedAt": last_updated,
            "fieldCount": common_count,
        }));
    }
    Ok(rows)
}

pub fn delete_database_entry(template_id: &str) -> Result<()> {
    delete_template_data(template_id)
}

pub fn record_history_run(
    template_path: &str,
    manifest: &TemplateManifest,
    output_path: &str,
    values: &HashMap<String, Value>,
    source: &str,
) -> Result<()> {
    let mut conn = open_db()?;
    let settings = query_history_settings(&conn)?;
    if !settings.enabled && source != "seed" {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    insert_history_run_in_tx(&tx, template_path, manifest, output_path, values, source)?;
    prune_history_in_tx(&tx, &settings)?;
    tx.commit()?;
    Ok(())
}

/// Insert an entire batch of generated history rows atomically in a single SQLite transaction.
pub fn record_batch_history_runs(
    entries: &[(String, TemplateManifest, String, HashMap<String, Value>)],
) -> Result<usize> {
    if entries.is_empty() {
        return Ok(0);
    }
    let mut conn = open_db()?;
    let settings = query_history_settings(&conn)?;
    if !settings.enabled {
        return Ok(0);
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for (template_path, manifest, output_path, values) in entries {
        insert_history_run_in_tx(&tx, template_path, manifest, output_path, values, "batch")?;
    }
    prune_history_in_tx(&tx, &settings)?;
    tx.commit()?;
    Ok(entries.len())
}

fn insert_history_run_in_tx(
    tx: &rusqlite::Transaction<'_>,
    template_path: &str,
    manifest: &TemplateManifest,
    output_path: &str,
    values: &HashMap<String, Value>,
    source: &str,
) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    let stored_values = canonical_history_values(manifest, values);
    let values_json = serde_json::to_string(&stored_values)?;
    ensure_template_meta(tx, manifest, template_path)?;
    tx.execute(
        "INSERT INTO generation_runs (template_id, template_name, template_path, output_path, generated_at, field_values, source)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            manifest.template.id,
            manifest.template.name,
            template_path,
            output_path,
            now,
            values_json,
            source
        ],
    )?;
    let run_id = tx.last_insert_rowid();
    for field in &manifest.fields {
        let Some(value) = stored_values
            .get(&field.id)
            .or_else(|| stored_values.get(&field.name))
        else {
            continue;
        };
        for atom in flatten_field_values(field, value) {
            if atom.display.trim().is_empty() {
                continue;
            }
            tx.execute(
                "INSERT INTO field_history (run_id, template_id, field_id, field_name, field_label, semantic_key, value_json, display_value, generated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    run_id,
                    manifest.template.id,
                    field.id,
                    field.name,
                    field.label,
                    field.semantic_key,
                    serde_json::to_string(&atom.value)?,
                    atom.display,
                    now
                ],
            )?;
        }
    }
    Ok(())
}

fn canonical_history_values(
    manifest: &TemplateManifest,
    values: &HashMap<String, Value>,
) -> HashMap<String, Value> {
    let mut stored = HashMap::new();
    let mut name_counts = HashMap::<&str, usize>::new();
    for field in &manifest.fields {
        *name_counts.entry(field.name.as_str()).or_default() += 1;
    }
    for field in &manifest.fields {
        let Some(value) = values.get(&field.id).or_else(|| values.get(&field.name)) else {
            continue;
        };
        stored.insert(field.id.clone(), value.clone());
        if !field.name.trim().is_empty() && name_counts.get(field.name.as_str()) == Some(&1) {
            stored.insert(field.name.clone(), value.clone());
        }
    }
    stored
}

pub fn history_context(
    manifest: &TemplateManifest,
    current_values: Option<&HashMap<String, Value>>,
    full_refresh: bool,
) -> Result<TemplateHistoryContext> {
    let conn = open_db()?;
    let mut field_suggestions = HashMap::new();
    let mut semantic_suggestions = HashMap::new();
    let mut association_suggestions = HashMap::new();

    if full_refresh || current_values.is_none() {
        for field in &manifest.fields {
            field_suggestions.insert(
                field.id.clone(),
                query_field_suggestions(&conn, &manifest.template.id, field)?,
            );
            if !field.semantic_key.trim().is_empty() {
                semantic_suggestions.insert(
                    field.id.clone(),
                    query_semantic_suggestions(&conn, &manifest.template.id, field)?,
                );
            }
        }
    }

    if let Some(values) = current_values {
        for target in &manifest.fields {
            let suggestions = query_association_suggestions(
                &conn,
                &manifest.template.id,
                &manifest.fields,
                target,
                values,
            )?;
            if !suggestions.is_empty() {
                association_suggestions.insert(target.id.clone(), suggestions);
            }
        }
    }

    Ok(TemplateHistoryContext {
        last_values: query_last_values(&conn, &manifest.template.id)?,
        field_suggestions,
        semantic_suggestions,
        association_suggestions,
    })
}

pub fn list_generation_runs(limit: usize) -> Result<Vec<TemplateHistoryRun>> {
    let conn = open_db()?;
    let target_limit = limit.clamp(1, 500);
    // Fetch an over-read window so filtering out missing template paths does not
    // prematurely starve older valid runs.
    let fetch_limit = (target_limit * 3).min(1500) as i64;
    let mut stmt = conn.prepare(
        "SELECT runs.id,
                runs.template_id,
                runs.template_name,
                runs.template_path,
                runs.output_path,
                runs.generated_at,
                runs.field_values,
                runs.source
         FROM generation_runs AS runs
         JOIN template_meta AS meta ON meta.template_id = runs.template_id
         WHERE runs.output_path != '[template-seed]'
           AND meta.trashed = 0
         ORDER BY runs.generated_at DESC, runs.id DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![fetch_limit], |row| {
        let values_json: String = row.get(6)?;
        Ok(TemplateHistoryRun {
            id: row.get(0)?,
            template_id: row.get(1)?,
            template_name: row.get(2)?,
            template_path: row.get(3)?,
            output_path: row.get(4)?,
            generated_at: row.get(5)?,
            field_values: serde_json::from_str(&values_json).unwrap_or_default(),
            field_summaries: Vec::new(),
            source: row.get(7).unwrap_or_else(|_| "single".to_string()),
        })
    })?;

    let all_runs: Vec<TemplateHistoryRun> = collect_rows(rows)?;

    // Filter out runs whose template file no longer exists on disk (keyed by path, not template_id).
    let mut path_exists_cache: HashMap<String, bool> = HashMap::new();
    let mut valid_runs = Vec::new();

    for run in all_runs {
        if valid_runs.len() >= target_limit {
            break;
        }
        if run.template_path.is_empty() {
            valid_runs.push(run);
            continue;
        }
        let exists = *path_exists_cache
            .entry(run.template_path.clone())
            .or_insert_with(|| std::path::Path::new(&run.template_path).exists());
        if exists {
            valid_runs.push(run);
        }
    }

    let mut runs = valid_runs;
    let run_ids: Vec<i64> = runs.iter().map(|run| run.id).collect();
    let summaries_by_run = query_run_field_summaries_for_runs(&conn, &run_ids)?;
    for run in &mut runs {
        run.field_summaries = summaries_by_run.get(&run.id).cloned().unwrap_or_default();
    }
    Ok(runs)
}

fn query_run_field_summaries_for_runs(
    conn: &Connection,
    run_ids: &[i64],
) -> Result<std::collections::HashMap<i64, Vec<TemplateHistoryFieldSummary>>> {
    let mut result = std::collections::HashMap::new();
    if run_ids.is_empty() {
        return Ok(result);
    }
    let placeholders = run_ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT run_id, field_name, field_label, display_value
         FROM field_history
         WHERE run_id IN ({placeholders})
         ORDER BY run_id ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let params = rusqlite::params_from_iter(run_ids.iter());
    let rows = stmt.query_map(params, |row| {
        Ok((
            row.get::<_, i64>(0)?,
            TemplateHistoryFieldSummary {
                name: row.get(1)?,
                label: row.get(2)?,
                display: row.get(3)?,
            },
        ))
    })?;
    for item in rows {
        let (run_id, summary) = item?;
        result.entry(run_id).or_insert_with(Vec::new).push(summary);
    }
    Ok(result)
}

/// Point all history records of a template at its current library path
/// (used after restoring a template from trash, where the path may change).
pub fn update_template_path(template_id: &str, new_path: &str) -> Result<()> {
    let mut conn = open_db()?;
    let now = chrono::Utc::now().to_rfc3339();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE generation_runs SET template_path = ?2 WHERE template_id = ?1",
        params![template_id, new_path],
    )?;
    tx.execute(
        "UPDATE template_meta SET template_path = ?2, updated_at = ?3 WHERE template_id = ?1",
        params![template_id, new_path, now],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn mark_template_trashed(template_id: &str, trashed: bool) -> Result<()> {
    let conn = open_db()?;
    let now = chrono::Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO template_meta (template_id, template_name, template_path, trashed, updated_at)
         VALUES (?1, '', '', ?2, ?3)
         ON CONFLICT(template_id) DO UPDATE SET trashed = excluded.trashed, updated_at = excluded.updated_at",
        params![template_id, if trashed { 1 } else { 0 }, now],
    )?;
    Ok(())
}

pub fn delete_generation_run_in_conn(conn: &mut Connection, run_id: i64) -> Result<bool> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute("DELETE FROM field_history WHERE run_id = ?1", params![run_id])?;
    let deleted = tx.execute("DELETE FROM generation_runs WHERE id = ?1", params![run_id])?;
    tx.commit()?;
    Ok(deleted > 0)
}

pub fn delete_generation_run(run_id: i64) -> Result<bool> {
    let mut conn = open_db()?;
    delete_generation_run_in_conn(&mut conn, run_id)
}

pub fn delete_template_data(template_id: &str) -> Result<()> {
    let mut conn = open_db()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "DELETE FROM field_history WHERE template_id = ?1",
        params![template_id],
    )?;
    tx.execute(
        "DELETE FROM generation_runs WHERE template_id = ?1",
        params![template_id],
    )?;
    tx.execute(
        "DELETE FROM template_meta WHERE template_id = ?1",
        params![template_id],
    )?;
    tx.commit()?;
    scrub_deleted_pages(&conn);
    Ok(())
}

pub fn migrate_template_data_to_common(template_id: &str) -> Result<()> {
    let mut conn = open_db()?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE field_history
         SET template_id = ?2,
             field_label = CASE WHEN field_label = '' THEN field_name ELSE field_label END
         WHERE template_id = ?1",
        params![template_id, TEMPLATE_COMMON_ID],
    )?;
    tx.execute(
        "DELETE FROM generation_runs WHERE template_id = ?1",
        params![template_id],
    )?;
    tx.execute(
        "DELETE FROM template_meta WHERE template_id = ?1",
        params![template_id],
    )?;
    tx.commit()?;
    Ok(())
}

fn tighten_db_permissions(path: &std::path::Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }
    let _ = crate::util::fs::set_private_permissions(path);
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", path.display()));
        if side.exists() {
            let _ = crate::util::fs::set_private_permissions(&side);
        }
    }
}

fn ensure_db_initialized() -> Result<()> {
    let path = db_path()?;
    if DB_INITIALIZED.load(Ordering::Acquire) && path.exists() {
        return Ok(());
    }
    let _guard = DB_INIT_LOCK
        .lock()
        .map_err(|e| anyhow::anyhow!("DB init lock poisoned: {e}"))?;
    if DB_INITIALIZED.load(Ordering::Relaxed) && path.exists() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(&path)?;
    conn.busy_timeout(Duration::from_secs(10))?;
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA secure_delete=ON;")?;
    init_db(&conn)?;
    tighten_db_permissions(&path);
    DB_INITIALIZED.store(true, Ordering::Release);
    Ok(())
}

fn open_db() -> Result<Connection> {
    ensure_db_initialized()?;
    let path = db_path()?;
    let conn = Connection::open(&path)?;
    conn.busy_timeout(Duration::from_secs(10))?;
    conn.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA secure_delete=ON;")?;
    Ok(conn)
}

fn db_path() -> Result<PathBuf> {
    let base = dirs::data_dir()
        .or_else(|| dirs::home_dir().map(|dir| dir.join(".local").join("share")))
        .ok_or_else(|| anyhow::anyhow!("无法定位应用数据目录，已拒绝在临时目录保存客户填写历史"))?;
    Ok(base.join("Docsy").join("template_history.sqlite3"))
}

fn init_db(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS generation_runs (
            id INTEGER PRIMARY KEY,
            template_id TEXT NOT NULL,
            template_name TEXT NOT NULL,
            template_path TEXT NOT NULL,
            output_path TEXT NOT NULL,
            generated_at TEXT NOT NULL,
            field_values TEXT NOT NULL,
            source TEXT NOT NULL DEFAULT 'single'
        );
        CREATE TABLE IF NOT EXISTS field_history (
            id INTEGER PRIMARY KEY,
            run_id INTEGER NOT NULL,
            template_id TEXT NOT NULL,
            field_id TEXT NOT NULL DEFAULT '',
            field_name TEXT NOT NULL,
            field_label TEXT NOT NULL,
            semantic_key TEXT,
            value_json TEXT NOT NULL,
            display_value TEXT NOT NULL,
            generated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS template_meta (
            template_id TEXT PRIMARY KEY,
            template_name TEXT NOT NULL,
            template_path TEXT NOT NULL,
            trashed INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS history_settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        ",
    )?;
    // Always run schema migrations BEFORE creating indexes on migrated columns (field_id / source).
    ensure_field_history_id_column(conn)?;
    ensure_generation_source_column(conn)?;
    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_template_runs ON generation_runs(template_id, generated_at);
        CREATE INDEX IF NOT EXISTS idx_field_history_template_field ON field_history(template_id, field_id);
        CREATE INDEX IF NOT EXISTS idx_field_history_field_name ON field_history(field_name);
        CREATE INDEX IF NOT EXISTS idx_field_history_semantic ON field_history(semantic_key);
        CREATE INDEX IF NOT EXISTS idx_field_history_run ON field_history(run_id);
        CREATE INDEX IF NOT EXISTS idx_field_history_assoc ON field_history(template_id, field_id, display_value);
        DROP INDEX IF EXISTS idx_field_history_template_field_id;
        ",
    )?;
    Ok(())
}

fn ensure_field_history_id_column(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(field_history)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if !columns.iter().any(|column| column == "field_id") {
        conn.execute(
            "ALTER TABLE field_history ADD COLUMN field_id TEXT NOT NULL DEFAULT ''",
            [],
        )?;
        conn.execute(
            "UPDATE field_history SET field_id = field_name WHERE field_id = ''",
            [],
        )?;
    }
    Ok(())
}

fn ensure_generation_source_column(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(generation_runs)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if !columns.iter().any(|column| column == "source") {
        conn.execute(
            "ALTER TABLE generation_runs ADD COLUMN source TEXT NOT NULL DEFAULT 'single'",
            [],
        )?;
    }
    Ok(())
}

/// Ensure template_meta exists without changing the trashed flag.
/// Used by history recording so that trashed templates stay trashed.
fn ensure_template_meta(
    conn: &Connection,
    manifest: &TemplateManifest,
    template_path: &str,
) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    // Single atomic upsert — the former UPDATE-then-INSERT raced under
    // concurrent writers and could hit the PRIMARY KEY conflict.
    conn.execute(
        "INSERT INTO template_meta (template_id, template_name, template_path, trashed, updated_at)
         VALUES (?1, ?2, ?3, 0, ?4)
         ON CONFLICT(template_id) DO UPDATE SET
            template_name = excluded.template_name,
            template_path = excluded.template_path,
            updated_at = excluded.updated_at",
        params![
            manifest.template.id,
            manifest.template.name,
            template_path,
            now
        ],
    )?;
    Ok(())
}

pub fn query_last_values(conn: &Connection, template_id: &str) -> Result<HashMap<String, Value>> {
    let mut stmt = conn.prepare(
        "SELECT field_values FROM generation_runs
         WHERE template_id = ?1
         ORDER BY generated_at DESC, id DESC
         LIMIT 1",
    )?;
    let result: Result<String, _> = stmt.query_row(params![template_id], |row| row.get(0));
    match result {
        Ok(json) => Ok(serde_json::from_str(&json).unwrap_or_default()),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(HashMap::new()),
        Err(err) => Err(err.into()),
    }
}

fn query_field_suggestions(
    conn: &Connection,
    template_id: &str,
    field: &TemplateField,
) -> Result<Vec<ValueSuggestion>> {
    // Field-name-keyed suggestions span templates: the current template first,
    // then the shared common bucket, then any non-trashed template with the
    // same field name. This lets two templates with similar terms share fill
    // history without any manual merge step.
    let mut stmt = conn.prepare(
        "SELECT value_json, display_value, COUNT(*) AS freq, MAX(generated_at) AS last_used,
                MIN(CASE WHEN template_id = ?1 THEN 0 WHEN template_id = ?3 THEN 1 ELSE 2 END) AS tier
         FROM field_history
         WHERE field_name = ?2
           AND (
             template_id = ?1
             OR template_id = ?3
             OR NOT EXISTS (
               SELECT 1 FROM template_meta
               WHERE template_meta.template_id = field_history.template_id
                 AND template_meta.trashed = 1
             )
           )
         GROUP BY value_json, display_value
         ORDER BY tier ASC, freq DESC, last_used DESC
         LIMIT 8",
    )?;
    let rows = stmt.query_map(
        params![template_id, field.name, TEMPLATE_COMMON_ID],
        |row| suggestion_from_row(row, "field"),
    )?;
    collect_rows(rows)
}

fn query_semantic_suggestions(
    conn: &Connection,
    current_template_id: &str,
    field: &TemplateField,
) -> Result<Vec<ValueSuggestion>> {
    let mut stmt = conn.prepare(
        "SELECT value_json, display_value, COUNT(*) AS freq, MAX(generated_at) AS last_used
         FROM field_history
         WHERE semantic_key = ?1 AND semantic_key != ''
           AND template_id != ?2
           AND (
             template_id = ?3
             OR NOT EXISTS (
               SELECT 1 FROM template_meta
               WHERE template_meta.template_id = field_history.template_id
                 AND template_meta.trashed = 1
             )
           )
         GROUP BY value_json, display_value
         ORDER BY freq DESC, last_used DESC
         LIMIT 8",
    )?;
    let rows = stmt.query_map(
        params![field.semantic_key, current_template_id, TEMPLATE_COMMON_ID],
        |row| suggestion_from_row(row, "semantic"),
    )?;
    collect_rows(rows)
}

fn query_association_suggestions(
    conn: &Connection,
    template_id: &str,
    fields: &[TemplateField],
    target: &TemplateField,
    values: &HashMap<String, Value>,
) -> Result<Vec<AssociationSuggestion>> {
    let mut suggestions = Vec::new();
    let mut seen_outputs: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    let mut stmt = conn.prepare(
        "SELECT target.value_json, target.display_value, COUNT(*) AS freq
         FROM field_history AS trigger
         JOIN field_history AS target ON trigger.run_id = target.run_id AND trigger.run_id > 0
         WHERE trigger.template_id = ?1
           AND trigger.field_id = ?2
           AND trigger.display_value = ?3
           AND target.template_id = ?1
           AND target.field_id = ?4
         GROUP BY target.value_json, target.display_value
         ORDER BY freq DESC, MAX(target.generated_at) DESC
         LIMIT 3",
    )?;

    // Iterate canonical manifest fields (deterministic, always using field.id) instead of
    // raw HashMap keys which have randomized iteration order and mixed name/semantic aliases.
    for source_field in fields {
        if source_field.id == target.id {
            continue;
        }
        let Some(trigger_value) = values
            .get(&source_field.id)
            .or_else(|| values.get(&source_field.name))
        else {
            continue;
        };
        let atoms = flatten_field_values(source_field, trigger_value);
        for atom in atoms {
            let trigger_display = atom.display.trim().to_string();
            if trigger_display.is_empty() {
                continue;
            }
            let rows = stmt.query_map(
                params![template_id, &source_field.id, &trigger_display, &target.id],
                |row| {
                    let value_json: String = row.get(0)?;
                    let display: String = row.get(1)?;
                    let count: u32 = row.get::<_, i64>(2)? as u32;
                    Ok((
                        value_json.clone(),
                        AssociationSuggestion {
                            value: serde_json::from_str(&value_json)
                                .unwrap_or(Value::String(display.clone())),
                            display,
                            count,
                            trigger_field: source_field.id.clone(),
                            trigger_value: trigger_display.clone(),
                        },
                    ))
                },
            )?;
            for item in collect_rows(rows)? {
                let (value_json, suggestion) = item;
                if seen_outputs.insert((value_json, suggestion.display.clone())) {
                    suggestions.push(suggestion);
                }
            }
        }
    }
    suggestions.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.display.cmp(&b.display))
    });
    suggestions.truncate(5);
    Ok(suggestions)
}

fn suggestion_from_row(row: &rusqlite::Row<'_>, source: &str) -> rusqlite::Result<ValueSuggestion> {
    let value_json: String = row.get(0)?;
    let display: String = row.get(1)?;
    let count: u32 = row.get::<_, i64>(2)? as u32;
    let last_used: String = row.get(3)?;
    Ok(ValueSuggestion {
        value: serde_json::from_str(&value_json).unwrap_or(Value::String(display.clone())),
        display,
        count,
        last_used,
        source: source.into(),
    })
}

fn collect_rows<T>(rows: impl Iterator<Item = rusqlite::Result<T>>) -> Result<Vec<T>> {
    let mut items = Vec::new();
    for row in rows {
        items.push(row?);
    }
    Ok(items)
}

struct FieldAtom {
    value: Value,
    display: String,
}

fn flatten_field_values(field: &TemplateField, value: &Value) -> Vec<FieldAtom> {
    match (
        field.multiple || field.field_type == "party_list",
        field.field_type.as_str(),
    ) {
        (true, _) | (_, "checkbox_group") => match value {
            Value::Array(items) => items
                .iter()
                .map(|item| FieldAtom {
                    value: item.clone(),
                    display: value_display(item),
                })
                .collect(),
            _ => vec![FieldAtom {
                value: value.clone(),
                display: value_display(value),
            }],
        },
        _ => vec![FieldAtom {
            value: value.clone(),
            display: value_display(value),
        }],
    }
}

fn value_display(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(value) => {
            if *value {
                "是".into()
            } else {
                "否".into()
            }
        }
        Value::Number(number) => number.to_string(),
        Value::Array(items) => items
            .iter()
            .map(value_display)
            .collect::<Vec<_>>()
            .join("、"),
        Value::Object(map) => map
            .get("name")
            .or_else(|| map.get("label"))
            .map(value_display)
            .unwrap_or_else(|| json!(map).to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docx_template::{
        TemplateField, TemplateFieldReference, TemplateManifest, TemplateMeta,
    };

    #[test]
    fn value_display_handles_party_like_objects() {
        let value = json!({ "name": "张三", "address": "北京" });
        assert_eq!(value_display(&value), "张三");
    }

    #[test]
    fn flattens_party_list_values() {
        let field = TemplateField {
            field_type: "party_list".into(),
            ..Default::default()
        };
        let atoms = flatten_field_values(&field, &json!(["张三", "李四"]));
        assert_eq!(atoms.len(), 2);
        assert_eq!(atoms[1].display, "李四");
    }

    #[test]
    fn canonical_history_keeps_reference_value_separate_from_same_name_field() {
        let manifest = TemplateManifest {
            format_version: 1,
            template: TemplateMeta {
                id: "tpl".into(),
                name: "模板".into(),
                created: String::new(),
                updated: String::new(),
            },
            fields: vec![
                TemplateField {
                    id: "party".into(),
                    name: "第三人".into(),
                    field_type: "party_list".into(),
                    ..Default::default()
                },
                TemplateField {
                    id: "principal_ref".into(),
                    name: "第三人".into(),
                    field_type: "reference".into(),
                    reference: Some(TemplateFieldReference {
                        source_mode: "semantic".into(),
                        source_semantic_key: "当事人".into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ],
            filename_template: None,
        };
        let values = [
            ("第三人".to_string(), json!(["真实第三人1", "真实第三人2"])),
            ("principal_ref".to_string(), json!("被上诉人A公司")),
            ("当事人".to_string(), json!(["不应保存的语义别名"])),
        ]
        .into_iter()
        .collect();

        let stored = canonical_history_values(&manifest, &values);

        assert_eq!(
            stored.get("party"),
            Some(&json!(["真实第三人1", "真实第三人2"]))
        );
        assert_eq!(stored.get("第三人"), None);
        assert_eq!(stored.get("principal_ref"), Some(&json!("被上诉人A公司")));
        assert_eq!(stored.get("当事人"), None);
    }

    #[test]
    fn context_shape_is_serializable() {
        let manifest = TemplateManifest {
            format_version: 1,
            template: TemplateMeta {
                id: "tpl".into(),
                name: "模板".into(),
                created: String::new(),
                updated: String::new(),
            },
            fields: vec![],
            filename_template: None,
        };
        let context = TemplateHistoryContext {
            last_values: HashMap::new(),
            field_suggestions: HashMap::new(),
            semantic_suggestions: HashMap::new(),
            association_suggestions: HashMap::new(),
        };
        assert!(serde_json::to_value(context).is_ok());
        assert_eq!(manifest.template.id, "tpl");
    }

    #[test]
    fn delete_generation_run_removes_only_target_run_and_its_fields() {
        let mut conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();
        conn.execute(
            "INSERT INTO generation_runs (id, template_id, template_name, template_path, output_path, generated_at, field_values, source)
             VALUES (1, 't1', '模板A', '/t1.docsytpl', '/out1.docx', '2026-12-05T10:00:00Z', '{\"a\":\"1\"}', 'single'),
                    (2, 't1', '模板A', '/t1.docsytpl', '/out2.docx', '2026-12-05T10:05:00Z', '{\"a\":\"2\"}', 'single')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO field_history (run_id, template_id, field_id, field_name, field_label, semantic_key, value_json, display_value, generated_at)
             VALUES (1, 't1', 'fld_a', '原告', '原告', '当事人', '\"甲\"', '甲', '2026-12-05T10:00:00Z'),
                    (2, 't1', 'fld_a', '原告', '原告', '当事人', '\"乙\"', '乙', '2026-12-05T10:05:00Z')",
            [],
        )
        .unwrap();

        assert!(delete_generation_run_in_conn(&mut conn, 1).unwrap());
        assert!(!delete_generation_run_in_conn(&mut conn, 1).unwrap());

        let remaining_runs: i64 = conn
            .query_row("SELECT COUNT(*) FROM generation_runs", [], |r| r.get(0))
            .unwrap();
        let remaining_fields: i64 = conn
            .query_row("SELECT COUNT(*) FROM field_history", [], |r| r.get(0))
            .unwrap();
        let last = query_last_values(&conn, "t1").unwrap();

        assert_eq!(remaining_runs, 1);
        assert_eq!(remaining_fields, 1);
        assert_eq!(last.get("a"), Some(&json!("2")));
    }

    #[test]
    fn concurrent_db_reads_do_not_lock() {
        let temp_dir = crate::util::fs::temp_named_path("docsy-hist-conc", "dir");
        std::fs::create_dir_all(&temp_dir).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(temp_dir.clone()).unwrap();
        let db_file = temp_dir.join("test_history.sqlite3");
        {
            let conn = Connection::open(&db_file).unwrap();
            conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")
                .unwrap();
            init_db(&conn).unwrap();
        }
        let handles: Vec<_> = (0..10)
            .map(|_| {
                let p = db_file.clone();
                std::thread::spawn(move || {
                    let conn = Connection::open(&p).unwrap();
                    conn.busy_timeout(Duration::from_secs(5)).unwrap();
                    let count: i64 = conn
                        .query_row("SELECT COUNT(*) FROM generation_runs", [], |r| r.get(0))
                        .unwrap();
                    assert_eq!(count, 0);
                })
            })
            .collect();

        for handle in handles {
            assert!(handle.join().is_ok());
        }
    }

    #[test]
    fn legacy_database_migrates_cleanly_before_index_creation() {
        // Simulate a v1 schema lacking field_id on field_history and source on generation_runs
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE generation_runs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                template_id TEXT NOT NULL,
                template_name TEXT NOT NULL,
                template_path TEXT NOT NULL,
                output_path TEXT NOT NULL,
                generated_at TEXT NOT NULL,
                field_values TEXT NOT NULL
            );
            CREATE TABLE field_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                run_id INTEGER NOT NULL,
                template_id TEXT NOT NULL,
                field_name TEXT NOT NULL,
                field_label TEXT NOT NULL,
                semantic_key TEXT NOT NULL DEFAULT '',
                value_json TEXT NOT NULL,
                display_value TEXT NOT NULL,
                generated_at TEXT NOT NULL
            );",
        )
        .unwrap();

        // Must NOT fail with 'no such column: field_id'
        init_db(&conn).unwrap();
        let has_field_id: bool = conn
            .prepare("PRAGMA table_info(field_history)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .flatten()
            .any(|name| name == "field_id");
        let has_source: bool = conn
            .prepare("PRAGMA table_info(generation_runs)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .flatten()
            .any(|name| name == "source");
        assert!(has_field_id);
        assert!(has_source);
    }

    #[test]
    fn history_settings_prunes_max_runs_and_respects_enabled_flag() {
        let mut conn = Connection::open_in_memory().unwrap();
        init_db(&conn).unwrap();

        let defaults = query_history_settings(&conn).unwrap();
        assert!(defaults.enabled);
        assert_eq!(defaults.max_runs, 500);

        // Insert 4 runs then enforce max_runs = 2
        for i in 1..=4 {
            conn.execute(
                "INSERT INTO generation_runs (id, template_id, template_name, template_path, output_path, generated_at, field_values, source)
                 VALUES (?1, 't1', '模板', '/t.docsytpl', '/o.docx', ?2, '{}', 'single')",
                params![i, format!("2026-12-0{i}T10:00:00Z")],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO field_history (run_id, template_id, field_id, field_name, field_label, semantic_key, value_json, display_value, generated_at)
                 VALUES (?1, 't1', 'f1', '姓名', '姓名', '', '\"甲\"', '甲', ?2)",
                params![i, format!("2026-12-0{i}T10:00:00Z")],
            )
            .unwrap();
        }

        let pruned_settings = TemplateHistorySettings {
            enabled: false,
            max_runs: 2,
            retention_days: 0,
        };
        let tx = conn.transaction().unwrap();
        prune_history_in_tx(&tx, &pruned_settings).unwrap();
        tx.commit().unwrap();

        let remaining_runs: i64 = conn
            .query_row("SELECT COUNT(*) FROM generation_runs", [], |r| r.get(0))
            .unwrap();
        let remaining_fields: i64 = conn
            .query_row("SELECT COUNT(*) FROM field_history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remaining_runs, 2);
        assert_eq!(remaining_fields, 2);
    }
}
