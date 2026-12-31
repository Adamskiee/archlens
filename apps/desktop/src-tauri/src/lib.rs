pub mod commands;
pub mod github_pr;
pub mod menu;
pub mod state;
pub mod watcher;
pub mod worktrees;

use state::{AppState, APPROVED_PROJECTS_FILENAME};
use tauri::Manager;

/// Configures and runs the ArchSeam desktop Tauri v2 application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let allowlist_path = app
                .path()
                .app_data_dir()?
                .join(APPROVED_PROJECTS_FILENAME);
            app.manage(AppState::with_allowlist_path(allowlist_path));

            let app_menu = menu::build_app_menu(app.handle())?;
            app.set_menu(app_menu)?;
            app.on_menu_event(|handle, event| {
                menu::handle_menu_event(handle, event);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::pick_project_directory,
            commands::open_project,
            commands::get_clustered_graph,
            commands::get_impact,
            commands::trace_downstream_flow,
            commands::find_paths,
            commands::get_feature_subgraph,
            commands::get_context_markdown,
            commands::get_git_diff_overlay,
            commands::get_structural_diff,
            commands::get_git_diff_hunk,
            commands::get_source_snippet,
            commands::open_in_ide,
            commands::get_node_details,
            commands::search_nodes,
            commands::get_diagnostics,
            commands::start_watch,
            commands::stop_watch,
            commands::set_recent_projects,
            commands::list_worktrees,
            commands::switch_worktree,
            commands::list_github_prs,
            commands::load_github_pr_review,
            commands::get_pr_review_markdown,
            commands::post_github_pr_comment,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
