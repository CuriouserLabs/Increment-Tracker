//! Increment Tracker — Tauri application shell.
//!
//! Architecture (hexagonal-lite):
//! - `domain`   — pure core: models, math, insights. No I/O.
//! - `jira`     — adapter: REST client, auth, wire DTOs, field discovery.
//! - `store`    — adapter: SQLite cache + OS-keychain secrets.
//! - `commands` — thin Tauri command handlers wiring the above together.

pub mod commands;
pub mod domain;
pub mod error;
pub mod jira;
pub mod store;

use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use tauri::Manager;

pub struct AppState {
    pub db: Mutex<rusqlite::Connection>,
    /// Set to stop the running sync at its next step.
    pub sync_cancel: AtomicBool,
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let conn = store::db::open_at(&dir.join("increment-tracker.db"))
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            if let Ok(Some(t)) = commands::load_json_setting::<domain::thresholds::Thresholds>(
                &conn,
                commands::KEY_THRESHOLDS,
            ) {
                domain::thresholds::apply(&t.sanitized());
            }
            app.manage(AppState {
                db: Mutex::new(conn),
                sync_cancel: AtomicBool::new(false),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::connection::test_connection,
            commands::connection::save_connection,
            commands::connection::list_projects,
            commands::connection::discover_fields,
            commands::connection::save_field_mapping,
            commands::connection::save_projects,
            commands::settings::get_settings,
            commands::settings::save_blocked_statuses,
            commands::settings::save_sprint_naming,
            commands::settings::save_epic_children_clause,
            commands::settings::save_done_definition,
            commands::settings::list_jira_resolutions,
            commands::settings::list_done_statuses,
            commands::settings::list_boards,
            commands::settings::save_boards,
            commands::settings::reset_baseline,
            commands::settings::list_increments,
            commands::settings::save_increment,
            commands::settings::delete_increment,
            commands::settings::set_active_increment,
            commands::settings::validate_jql,
            commands::settings::clear_local_data,
            commands::settings::save_thresholds,
            commands::settings::save_sync_prefs,
            commands::settings::list_jira_fields,
            commands::settings::field_usage,
            commands::settings::suggest_increment,
            commands::settings::export_settings,
            commands::settings::import_settings,
            commands::sync::sync_increment,
            commands::sync::cancel_sync,
            commands::sync::get_sync_log,
            commands::sync::preview_increment,
            commands::plan::get_epic_plan,
            commands::plan::save_epic_plan,
            commands::plan::jira_plan_access,
            commands::plan::push_epic_plan,
            commands::queries::get_dashboard,
            commands::queries::get_epics,
            commands::queries::get_epic_detail,
            commands::queries::get_sprints,
            commands::queries::get_sprint_detail,
            commands::queries::get_spillover,
            commands::queries::get_scope_change,
            commands::queries::get_flow,
            commands::queries::get_changes,
            commands::queries::get_health,
            commands::queries::get_epic_colors,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Increment Tracker");
}
