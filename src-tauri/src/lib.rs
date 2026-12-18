pub mod artifacts;
pub mod changes;
pub mod commands;
pub mod core;
pub mod dbt;
pub mod diff;
pub mod health;
pub mod index;
pub mod insights;
pub mod mcp;
pub mod locations;
pub mod project;
pub mod run_state;
pub mod state;
pub mod store;
pub mod types;
pub mod util;
pub mod watch;

use commands::*;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // First, so a second launch is caught before anything else starts: it focuses this
        // window instead of opening another loupe on the same database.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = store::Store::open(&dir.join("loupe.sqlite"))?;
            app.manage(state::AppState::new(app.handle().clone(), store));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_projects,
            add_folder,
            remove_project,
            get_project,
            project_home,
            set_target,
            set_defer,
            resource_tree,
            build_status,
            build_diff,
            search,
            get_node,
            get_lineage,
            select_lineage,
            column_lineage,
            refresh_lineage,
            run_command,
            cancel_run,
            active_run,
            list_runs,
            get_run,
            investigation,
            handoff_run,
            agent_clients,
            query_context,
            draft_query,
            summarize_run,
            cancel_summary,
            live_results,
            compare_default,
            get_insights,
            get_freshness_history,
            get_diagnostics,
            node_history,
            preview,
            run_sql,
            compile_sql,
            cancel_show,
            save_query,
            query_history,
            list_refs,
            open_in_editor,
            open_url,
            project_files,
            open_project_in_editor,
            run_dbt_score,
            completions,
            get_changes,
            set_change_base,
            build_changes,
            get_file_diff,
            diff_results,
            compare_model,
            cancel_diff,
            diff_drill_sql,
            set_diff_ignored,
            get_macro,
            get_env,
            set_env_override,
            reveal_env_var,
            run_health_check,
            get_health,
            list_locations,
            add_location,
            remove_location,
            sync_locations,
        ])
        .build(tauri::generate_context!())
        .expect("error while building loupe")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(s) = app.try_state::<state::AppState>() {
                    s.core.kill_all();
                }
            }
        });
}
