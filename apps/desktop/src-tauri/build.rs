const COMMANDS: &[&str] = &[
    "pick_project_directory",
    "open_project",
    "get_clustered_graph",
    "get_impact",
    "trace_downstream_flow",
    "find_paths",
    "get_feature_subgraph",
    "get_context_markdown",
    "get_git_diff_overlay",
    "get_structural_diff",
    "get_git_diff_hunk",
    "get_source_snippet",
    "open_in_ide",
    "get_node_details",
    "search_nodes",
    "get_diagnostics",
    "start_watch",
    "stop_watch",
    "set_recent_projects",
    "list_worktrees",
    "switch_worktree",
    "list_github_prs",
    "load_github_pr_review",
    "get_pr_review_markdown",
    "post_github_pr_comment",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
