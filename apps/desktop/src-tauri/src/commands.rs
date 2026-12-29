use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use archseam_adapters::{scan_workspace, WorkspaceScanOptions};
use archseam_core::{
    cluster_assignment, collect_git_changed_files, normalize_posix_rel_path,
    resolve_default_base_ref, ArchGraph, ClusteredGraphView, Confidence, ContextOptions,
    GitDiffOverlay, ImpactHit, Node, ScanDiagnostic,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;

use crate::state::{
    clamp_depth, clamp_max_nodes, ensure_project_approved, project_summary, validate_project_path,
    AppState, LoadedWorkspace, ProjectSummary,
};
use crate::watcher::{start_watcher, WATCH_UPDATED_EVENT};

/// Reverse-dependency impact hits grouped by traversal depth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpactResponse {
    pub depths: BTreeMap<usize, Vec<ImpactHit>>,
}

/// Per-cluster diff status counts so collapsed clusters display accurate overlay badges.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffBadgeCounts {
    pub added: usize,
    pub modified: usize,
    pub impacted: usize,
}

/// Git diff overlay enriched with per-cluster badge counts for collapsed clusters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffOverlayResponse {
    #[serde(flatten)]
    pub overlay: GitDiffOverlay,
    pub cluster_counts: BTreeMap<String, DiffBadgeCounts>,
}

/// Detailed edge record rendered in the node inspector sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeDetail {
    pub from: String,
    pub to: String,
    pub other_id: String,
    pub other_label: String,
    pub other_layer: String,
    pub other_cluster_id: String,
    pub kind: String,
    pub confidence: Confidence,
    pub label: Option<String>,
    pub from_method: Option<String>,
    pub file: Option<String>,
    pub line: Option<u32>,
}

/// Detailed node payload rendered in the node inspector sidebar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDetails {
    pub node: Node,
    pub parent_cluster_id: String,
    pub abs_file: Option<String>,
    pub incoming: Vec<EdgeDetail>,
    pub outgoing: Vec<EdgeDetail>,
}

/// Lightweight node match returned by global search across all clusters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchNodeResult {
    pub id: String,
    pub label: String,
    pub layer: String,
    pub parent_cluster_id: String,
    pub file: Option<String>,
    pub line: Option<u32>,
}

const DEFAULT_SEARCH_LIMIT: usize = 50;
const MAX_SEARCH_LIMIT: usize = 200;

fn search_graph_nodes(
    graph: &ArchGraph,
    query: &str,
    limit: Option<usize>,
) -> Vec<SearchNodeResult> {
    let needle = query.trim().to_lowercase();
    let max_results = limit.unwrap_or(DEFAULT_SEARCH_LIMIT).clamp(1, MAX_SEARCH_LIMIT);

    let mut ranked: Vec<(u8, &Node)> = graph
        .nodes()
        .filter_map(|node| {
            if needle.is_empty() {
                return Some((3, node));
            }
            let label_lower = node.label.to_lowercase();
            if label_lower == needle {
                return Some((0, node));
            }
            if label_lower.starts_with(&needle) {
                return Some((1, node));
            }
            if label_lower.contains(&needle) {
                return Some((2, node));
            }
            let id_match = node.id.to_lowercase().contains(&needle);
            let layer_match = node.layer.as_str().to_lowercase().contains(&needle);
            let file_match = node
                .file
                .as_deref()
                .map(|f| f.to_lowercase().contains(&needle))
                .unwrap_or(false);
            if id_match || layer_match || file_match {
                Some((3, node))
            } else {
                None
            }
        })
        .collect();

    ranked.sort_by(|(rank_a, a), (rank_b, b)| {
        rank_a
            .cmp(rank_b)
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    ranked.truncate(max_results);

    ranked
        .into_iter()
        .map(|(_, node)| {
            let (parent_cluster_id, _, _) = cluster_assignment(node);
            SearchNodeResult {
                id: node.id.clone(),
                label: node.label.clone(),
                layer: node.layer.as_str().to_string(),
                parent_cluster_id,
                file: node.file.clone(),
                line: node.line,
            }
        })
        .collect()
}

fn build_cluster_diff_counts(
    graph: &ArchGraph,
    overlay: &GitDiffOverlay,
) -> BTreeMap<String, DiffBadgeCounts> {
    let mut counts: BTreeMap<String, DiffBadgeCounts> = BTreeMap::new();

    for id in &overlay.added_node_ids {
        if let Some(node) = graph.node(id) {
            let (cluster_id, _, _) = cluster_assignment(node);
            counts.entry(cluster_id).or_default().added += 1;
        }
    }
    for id in &overlay.modified_node_ids {
        if let Some(node) = graph.node(id) {
            let (cluster_id, _, _) = cluster_assignment(node);
            counts.entry(cluster_id).or_default().modified += 1;
        }
    }
    for id in &overlay.impacted_node_ids {
        if let Some(node) = graph.node(id) {
            let (cluster_id, _, _) = cluster_assignment(node);
            counts.entry(cluster_id).or_default().impacted += 1;
        }
    }

    counts
}

fn resolve_abs_file(project_root: &Path, rel_file: Option<&str>) -> Option<String> {
    let norm = normalize_posix_rel_path(rel_file?);
    if norm.is_empty() {
        return None;
    }
    let mut abs = project_root.to_path_buf();
    for segment in norm.split('/') {
        if !segment.is_empty() {
            abs.push(segment);
        }
    }
    Some(abs.to_string_lossy().into_owned())
}

fn sort_edge_details(edges: &mut [EdgeDetail]) {
    edges.sort_by(|a, b| {
        (
            a.other_label.as_str(),
            a.kind.as_str(),
            a.from_method.as_deref().unwrap_or(""),
            a.label.as_deref().unwrap_or(""),
        )
            .cmp(&(
                b.other_label.as_str(),
                b.kind.as_str(),
                b.from_method.as_deref().unwrap_or(""),
                b.label.as_deref().unwrap_or(""),
            ))
    });
}

fn build_node_details(
    graph: &ArchGraph,
    project_root: &Path,
    node_id: &str,
) -> Result<NodeDetails, String> {
    let trimmed = node_id.trim();
    if trimmed.is_empty() {
        return Err("node_id must not be empty".to_string());
    }

    let node = graph
        .node(trimmed)
        .ok_or_else(|| format!("node not found: {trimmed}"))?;
    let (parent_cluster_id, _, _) = cluster_assignment(node);
    let abs_file = resolve_abs_file(project_root, node.file.as_deref());

    let mut incoming: Vec<EdgeDetail> = graph
        .incoming_edges(trimmed)
        .into_iter()
        .filter_map(|edge| {
            let other = graph.node(&edge.from)?;
            let (other_cluster_id, _, _) = cluster_assignment(other);
            Some(EdgeDetail {
                from: edge.from.clone(),
                to: edge.to.clone(),
                other_id: other.id.clone(),
                other_label: other.label.clone(),
                other_layer: other.layer.as_str().to_string(),
                other_cluster_id,
                kind: edge.kind.as_str().to_string(),
                confidence: edge.confidence,
                label: edge.label.clone(),
                from_method: edge.from_method.clone(),
                file: edge.file.clone(),
                line: edge.line,
            })
        })
        .collect();
    sort_edge_details(&mut incoming);

    let mut outgoing: Vec<EdgeDetail> = graph
        .outgoing_edges(trimmed)
        .into_iter()
        .filter_map(|edge| {
            let other = graph.node(&edge.to)?;
            let (other_cluster_id, _, _) = cluster_assignment(other);
            Some(EdgeDetail {
                from: edge.from.clone(),
                to: edge.to.clone(),
                other_id: other.id.clone(),
                other_label: other.label.clone(),
                other_layer: other.layer.as_str().to_string(),
                other_cluster_id,
                kind: edge.kind.as_str().to_string(),
                confidence: edge.confidence,
                label: edge.label.clone(),
                from_method: edge.from_method.clone(),
                file: edge.file.clone(),
                line: edge.line,
            })
        })
        .collect();
    sort_edge_details(&mut outgoing);

    Ok(NodeDetails {
        node: node.clone(),
        parent_cluster_id,
        abs_file,
        incoming,
        outgoing,
    })
}

fn normalize_target_ids(target_ids: Vec<String>) -> Result<Vec<String>, String> {
    let cleaned: Vec<String> = target_ids
        .into_iter()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .collect();
    if cleaned.is_empty() {
        return Err("target_ids must not be empty".to_string());
    }
    Ok(cleaned)
}

fn build_clustered_graph(graph: &ArchGraph, expanded_clusters: Vec<String>) -> ClusteredGraphView {
    let expanded: BTreeSet<String> = expanded_clusters.into_iter().collect();
    graph.clustered_view(&expanded)
}

fn build_impact(
    graph: &ArchGraph,
    target_ids: Vec<String>,
    max_depth: Option<usize>,
) -> Result<ImpactResponse, String> {
    let cleaned = normalize_target_ids(target_ids)?;
    let depth = clamp_depth(max_depth);
    let target_refs: Vec<&str> = cleaned.iter().map(String::as_str).collect();
    Ok(ImpactResponse {
        depths: graph.impact(&target_refs, depth),
    })
}

fn build_feature_subgraph(
    graph: &ArchGraph,
    name: String,
    max_depth: Option<usize>,
    expanded_clusters: Option<Vec<String>>,
) -> Result<ClusteredGraphView, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("feature name must not be empty".to_string());
    }
    let depth = clamp_depth(max_depth);
    let expanded: BTreeSet<String> = expanded_clusters.unwrap_or_default().into_iter().collect();
    let subgraph = graph.feature_subgraph(trimmed, depth);
    Ok(subgraph.clustered_view(&expanded))
}

fn build_context_markdown(
    graph: &ArchGraph,
    target_ids: Vec<String>,
    max_depth: Option<usize>,
    max_nodes: Option<usize>,
) -> Result<String, String> {
    let cleaned = normalize_target_ids(target_ids)?;
    let depth = clamp_depth(max_depth);
    let max_nodes = clamp_max_nodes(max_nodes);
    let target_refs: Vec<&str> = cleaned.iter().map(String::as_str).collect();
    Ok(graph.render_context_markdown_with_options(
        &target_refs,
        ContextOptions {
            max_depth: depth,
            max_nodes,
        },
    ))
}

/// Opens the native folder picker from Rust, persists the selected directory to the allowlist,
/// and returns its canonicalized path (or `None` if cancelled).
#[tauri::command]
pub async fn pick_project_directory(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Open Project Folder — ArchSeam")
        .pick_folder(move |folder| {
            let _ = tx.send(folder);
        });

    let Some(file_path) = rx
        .await
        .map_err(|_| "folder picker was cancelled unexpectedly".to_string())?
    else {
        return Ok(None);
    };

    let raw_path = file_path
        .into_path()
        .map_err(|err| format!("selected path is not a valid local directory: {err}"))?;
    let canonical = validate_project_path(&raw_path.to_string_lossy())?;

    let mut approved = state.approved_projects.lock().await;
    let mut updated = approved.clone();
    updated.approve(&canonical)?;
    if let Some(allowlist_path) = &state.allowlist_path {
        updated.save_to_file(allowlist_path)?;
    }
    *approved = updated;

    Ok(Some(canonical.to_string_lossy().into_owned()))
}

/// Synchronizes the native `File -> Open Recent` submenu with the frontend's recent projects list.
#[tauri::command]
pub fn set_recent_projects(app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    crate::menu::update_recent_projects(&app, paths)
}

/// Scans or loads a cached project directory and sets it as the active workspace.
#[tauri::command]
pub async fn open_project(
    path: String,
    force_full: Option<bool>,
    no_scan: Option<bool>,
    state: State<'_, AppState>,
) -> Result<ProjectSummary, String> {
    let project_root = validate_project_path(&path)?;
    {
        let approved = state.approved_projects.lock().await;
        ensure_project_approved(&approved, &project_root)?;
    }
    let options = WorkspaceScanOptions {
        no_scan: no_scan.unwrap_or(false),
        force_full: force_full.unwrap_or(false),
        cache_path: None,
    };

    // Serialize disk/SQLite scans while keeping the workspace RwLock free during blocking I/O.
    let guard = state.scan_lock.clone().lock_owned().await;
    let scan_root = project_root.clone();
    let (guard, scan_result) = tauri::async_runtime::spawn_blocking(move || {
        // Hold scan_lock inside the blocking closure so cancelling the IPC future cannot release it mid-scan,
        // and return it so the workspace swap below remains serialized with the scan.
        let result = scan_workspace(&scan_root, &options);
        (guard, result)
    })
    .await
    .map_err(|err| format!("scan task failed: {err}"))?;
    let scan_result = scan_result.map_err(|err| err.to_string())?;

    let loaded = LoadedWorkspace {
        project_root,
        graph: scan_result.graph,
        diagnostics: scan_result.diagnostics,
        cache_path: scan_result.cache_path,
        from_cache: scan_result.from_cache,
        updated_files: scan_result.updated_files,
        removed_files: scan_result.removed_files,
        reused_files: scan_result.reused_files,
    };
    let summary = project_summary(&loaded);

    let next_root = loaded.project_root.clone();
    {
        let mut watch = state.watch_handle.lock().await;
        if watch
            .as_ref()
            .is_some_and(|handle| handle.project_root() != next_root.as_path())
        {
            if let Some(previous) = watch.take() {
                previous.stop();
            }
        }
    }

    {
        let mut workspace = state.workspace.write().await;
        *workspace = Some(loaded);
    }
    drop(guard);

    Ok(summary)
}

/// Returns the clustered progressive-disclosure view of the currently loaded workspace graph.
#[tauri::command]
pub async fn get_clustered_graph(
    expanded_clusters: Vec<String>,
    state: State<'_, AppState>,
) -> Result<ClusteredGraphView, String> {
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    Ok(build_clustered_graph(&ws.graph, expanded_clusters))
}

/// Computes reverse-dependency impact for the specified target node IDs.
#[tauri::command]
pub async fn get_impact(
    target_ids: Vec<String>,
    max_depth: Option<usize>,
    state: State<'_, AppState>,
) -> Result<ImpactResponse, String> {
    let cleaned = normalize_target_ids(target_ids)?;
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    build_impact(&ws.graph, cleaned, max_depth)
}

/// Extracts a bounded feature/domain subgraph and returns it as a clustered graph view.
#[tauri::command]
pub async fn get_feature_subgraph(
    name: String,
    max_depth: Option<usize>,
    expanded_clusters: Option<Vec<String>>,
    state: State<'_, AppState>,
) -> Result<ClusteredGraphView, String> {
    if name.trim().is_empty() {
        return Err("feature name must not be empty".to_string());
    }
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    build_feature_subgraph(&ws.graph, name, max_depth, expanded_clusters)
}

/// Renders a Markdown architecture context packet for the specified target node IDs.
#[tauri::command]
pub async fn get_context_markdown(
    target_ids: Vec<String>,
    max_depth: Option<usize>,
    max_nodes: Option<usize>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let cleaned = normalize_target_ids(target_ids)?;
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    build_context_markdown(&ws.graph, cleaned, max_depth, max_nodes)
}

/// Computes a Git diff architecture overlay against `base_ref` (or the repository default ref).
#[tauri::command]
pub async fn get_git_diff_overlay(
    base_ref: Option<String>,
    max_depth: Option<usize>,
    state: State<'_, AppState>,
) -> Result<GitDiffOverlayResponse, String> {
    let project_root = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        ws.project_root.clone()
    };

    let requested_ref = base_ref
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (resolved_ref, changed_files) = tauri::async_runtime::spawn_blocking(move || {
        let target_ref = match requested_ref {
            Some(r) => r,
            None => resolve_default_base_ref(&project_root).map_err(|err| err.to_string())?,
        };
        let files =
            collect_git_changed_files(&project_root, &target_ref).map_err(|err| err.to_string())?;
        Ok::<_, String>((target_ref, files))
    })
    .await
    .map_err(|err| format!("git diff task failed: {err}"))??;

    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    let overlay =
        ws.graph
            .compute_git_diff_overlay(resolved_ref, &changed_files, clamp_depth(max_depth));
    let cluster_counts = build_cluster_diff_counts(&ws.graph, &overlay);

    Ok(GitDiffOverlayResponse {
        overlay,
        cluster_counts,
    })
}

/// Returns node metadata, resolved absolute file path, and sorted incoming/outgoing edge details.
#[tauri::command]
pub async fn get_node_details(
    node_id: String,
    state: State<'_, AppState>,
) -> Result<NodeDetails, String> {
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    build_node_details(&ws.graph, &ws.project_root, &node_id)
}

/// Searches all nodes in the loaded architecture graph, including collapsed clusters.
#[tauri::command]
pub async fn search_nodes(
    query: String,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<SearchNodeResult>, String> {
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    Ok(search_graph_nodes(&ws.graph, &query, limit))
}

/// Returns all non-fatal scan diagnostics recorded for the currently loaded workspace.
#[tauri::command]
pub async fn get_diagnostics(state: State<'_, AppState>) -> Result<Vec<ScanDiagnostic>, String> {
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    Ok(ws.diagnostics.clone())
}

/// Starts debounced live file watching for the currently loaded workspace.
#[tauri::command]
pub async fn start_watch(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let project_root = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        ws.project_root.clone()
    };

    let mut watch = state.watch_handle.lock().await;
    if watch
        .as_ref()
        .is_some_and(|handle| handle.project_root() == project_root.as_path())
    {
        return Ok(true);
    }
    if let Some(previous) = watch.take() {
        previous.stop();
    }

    let workspace = std::sync::Arc::clone(&state.workspace);
    let scan_lock = std::sync::Arc::clone(&state.scan_lock);
    let app_handle = app.clone();
    let handle = start_watcher(project_root, workspace, scan_lock, move |summary| {
        if let Err(err) = app_handle.emit(WATCH_UPDATED_EVENT, summary) {
            eprintln!("[watch] failed to emit workspace update: {err}");
        }
    })?;
    *watch = Some(handle);
    Ok(true)
}

/// Stops any active live file watcher.
#[tauri::command]
pub async fn stop_watch(state: State<'_, AppState>) -> Result<bool, String> {
    let mut watch = state.watch_handle.lock().await;
    if let Some(handle) = watch.take() {
        handle.stop();
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use archseam_core::{Confidence, Edge, EdgeKind, Layer, Node, RuntimeSignals};

    fn sample_graph() -> ArchGraph {
        let mut graph = ArchGraph::new();
        graph.add_node(Node {
            id: "route:POST /orders".into(),
            label: "POST /orders".into(),
            layer: Layer::Route,
            domain: None,
            file: Some("routes/web.php".into()),
            line: Some(14),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "action:CreateOrder".into(),
            label: "CreateOrder".into(),
            layer: Layer::Action,
            domain: Some("Orders".into()),
            file: Some("app/Actions/CreateOrder.php".into()),
            line: Some(8),
            signals: RuntimeSignals {
                uses_transaction: true,
                ..RuntimeSignals::default()
            },
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "model:Order".into(),
            label: "Order".into(),
            layer: Layer::Model,
            domain: Some("Orders".into()),
            file: Some("app/Models/Order.php".into()),
            line: Some(5),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
        graph.add_edge(Edge {
            from: "route:POST /orders".into(),
            to: "action:CreateOrder".into(),
            kind: EdgeKind::RouteAction,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "action:CreateOrder".into(),
            to: "model:Order".into(),
            kind: EdgeKind::Writes,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        graph
    }

    #[test]
    fn get_impact_rejects_empty_target_ids() {
        let graph = sample_graph();
        assert!(build_impact(&graph, vec![], None).is_err());
        assert!(build_impact(&graph, vec!["   ".into()], None).is_err());
    }

    #[test]
    fn get_feature_subgraph_rejects_empty_name() {
        let graph = sample_graph();
        assert!(build_feature_subgraph(&graph, "  ".into(), None, None).is_err());
    }

    #[test]
    fn get_context_markdown_rejects_empty_target_ids() {
        let graph = sample_graph();
        assert!(build_context_markdown(&graph, vec![], None, None).is_err());
    }

    #[test]
    fn clustered_impact_feature_and_context_queries_return_expected_results() {
        let graph = sample_graph();

        let collapsed = build_clustered_graph(&graph, vec![]);
        assert_eq!(collapsed.clusters.len(), 2);
        assert!(collapsed.nodes.is_empty());

        let expanded = build_clustered_graph(&graph, vec!["domain:orders".into()]);
        assert_eq!(expanded.nodes.len(), 2);

        let impact = build_impact(&graph, vec!["model:Order".into()], Some(2)).expect("impact");
        assert_eq!(impact.depths.get(&1).map(Vec::len), Some(1));
        assert_eq!(impact.depths.get(&2).map(Vec::len), Some(1));

        let feature = build_feature_subgraph(
            &graph,
            "Orders".into(),
            Some(1),
            Some(vec!["domain:orders".into()]),
        )
        .expect("feature subgraph");
        assert_eq!(feature.total_node_count, 3);
        assert_eq!(feature.nodes.len(), 2);

        let markdown =
            build_context_markdown(&graph, vec!["model:Order".into()], Some(2), Some(10))
                .expect("context markdown");
        assert!(markdown.contains("# Architecture Context Packet"));
        assert!(markdown.contains("## Target: `Order` (model)"));
        assert!(markdown.contains("CreateOrder"));
    }

    #[test]
    fn build_node_details_returns_neighbors_and_abs_file() {
        let graph = sample_graph();
        let details = build_node_details(&graph, Path::new("/repo"), "action:CreateOrder")
            .expect("node details");

        assert_eq!(details.node.id, "action:CreateOrder");
        assert_eq!(details.parent_cluster_id, "domain:orders");
        assert_eq!(
            details.abs_file.as_deref(),
            Some("/repo/app/Actions/CreateOrder.php")
        );
        assert_eq!(details.incoming.len(), 1);
        assert_eq!(details.incoming[0].other_id, "route:POST /orders");
        assert_eq!(details.incoming[0].other_cluster_id, "layer:route");
        assert_eq!(details.outgoing.len(), 1);
        assert_eq!(details.outgoing[0].other_id, "model:Order");
        assert_eq!(details.outgoing[0].other_cluster_id, "domain:orders");
    }

    #[test]
    fn build_node_details_rejects_empty_and_missing_ids() {
        let graph = sample_graph();
        assert!(build_node_details(&graph, Path::new("/repo"), "  ").is_err());
        assert!(build_node_details(&graph, Path::new("/repo"), "missing:node").is_err());
    }

    #[test]
    fn build_cluster_diff_counts_aggregates_per_cluster() {
        let graph = sample_graph();
        let mut changed = BTreeMap::new();
        changed.insert(
            "app/Actions/CreateOrder.php".to_string(),
            archseam_core::FileChangeStatus::Modified,
        );
        changed.insert(
            "app/Models/Order.php".to_string(),
            archseam_core::FileChangeStatus::Added,
        );
        let overlay = graph.compute_git_diff_overlay("main", &changed, 2);
        let counts = build_cluster_diff_counts(&graph, &overlay);

        assert_eq!(
            counts.get("domain:orders"),
            Some(&DiffBadgeCounts {
                added: 1,
                modified: 1,
                impacted: 0,
            })
        );
        assert_eq!(
            counts.get("layer:route"),
            Some(&DiffBadgeCounts {
                added: 0,
                modified: 0,
                impacted: 1,
            })
        );
    }

    #[test]
    fn search_nodes_matches_collapsed_clusters_case_insensitively_and_limits() {
        let graph = sample_graph();
        // Verify all clusters are collapsed by default in clustered view.
        let collapsed = build_clustered_graph(&graph, vec![]);
        assert!(collapsed.nodes.is_empty());

        let matches = search_graph_nodes(&graph, "createorder", None);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, "action:CreateOrder");
        assert_eq!(matches[0].label, "CreateOrder");
        assert_eq!(matches[0].layer, "action");
        assert_eq!(matches[0].parent_cluster_id, "domain:orders");
        assert_eq!(
            matches[0].file.as_deref(),
            Some("app/Actions/CreateOrder.php")
        );
        assert_eq!(matches[0].line, Some(8));

        let by_file = search_graph_nodes(&graph, "routes/web", None);
        assert_eq!(by_file.len(), 1);
        assert_eq!(by_file[0].id, "route:POST /orders");

        let limited = search_graph_nodes(&graph, "order", Some(2));
        assert_eq!(limited.len(), 2);
        // Exact label match "Order" ranks ahead of "CreateOrder" and "POST /orders".
        assert_eq!(limited[0].id, "model:Order");
        assert_eq!(limited[1].id, "action:CreateOrder");

        assert!(search_graph_nodes(&graph, "does-not-exist", None).is_empty());
    }

    #[test]
    fn search_nodes_handles_empty_query() {
        let graph = sample_graph();
        let all = search_graph_nodes(&graph, "   ", Some(10));
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn loaded_workspace_preserves_diagnostics() {
        use archseam_core::DiagnosticSeverity;
        use std::path::PathBuf;

        let diagnostics = vec![
            ScanDiagnostic {
                severity: DiagnosticSeverity::Warning,
                adapter: "laravel".into(),
                path: Some("routes/web.php".into()),
                message: "dynamic route skipped".into(),
            },
            ScanDiagnostic {
                severity: DiagnosticSeverity::Error,
                adapter: "typescript".into(),
                path: Some("src/broken.ts".into()),
                message: "syntax error".into(),
            },
        ];
        let ws = LoadedWorkspace {
            project_root: PathBuf::from("/repo"),
            graph: sample_graph(),
            diagnostics: diagnostics.clone(),
            cache_path: PathBuf::from("/repo/.archseam/graph.db"),
            from_cache: false,
            updated_files: 0,
            removed_files: 0,
            reused_files: 0,
        };
        assert_eq!(ws.diagnostics, diagnostics);
    }
}
