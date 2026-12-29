pub mod commands;
pub mod state;
pub mod watcher;

use state::{AppState, APPROVED_PROJECTS_FILENAME};
use tauri::Manager;

/// Configures and runs the ArchSeam desktop Tauri v2 application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let allowlist_path = app
                .path()
                .app_data_dir()?
                .join(APPROVED_PROJECTS_FILENAME);
            app.manage(AppState::with_allowlist_path(allowlist_path));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::pick_project_directory,
            commands::open_project,
            commands::get_clustered_graph,
            commands::get_impact,
            commands::get_feature_subgraph,
            commands::get_context_markdown,
            commands::get_git_diff_overlay,
            commands::get_node_details,
            commands::search_nodes,
            commands::get_diagnostics,
            commands::start_watch,
            commands::stop_watch,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
