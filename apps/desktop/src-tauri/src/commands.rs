use std::collections::{BTreeMap, BTreeSet};

use archlens_adapters::{scan_workspace, WorkspaceScanOptions};
use archlens_core::{ArchGraph, ClusteredGraphView, ContextOptions, ImpactHit};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::state::{
    clamp_depth, clamp_max_nodes, project_summary, validate_project_path, AppState,
    LoadedWorkspace, ProjectSummary,
};

/// Reverse-dependency impact hits grouped by traversal depth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpactResponse {
    pub depths: BTreeMap<usize, Vec<ImpactHit>>,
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

/// Scans or loads a cached project directory and sets it as the active workspace.
#[tauri::command]
pub async fn open_project(
    path: String,
    force_full: Option<bool>,
    no_scan: Option<bool>,
    state: State<'_, AppState>,
) -> Result<ProjectSummary, String> {
    let project_root = validate_project_path(&path)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use archlens_core::{Confidence, Edge, EdgeKind, Layer, Node, RuntimeSignals};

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
        });
        graph.add_node(Node {
            id: "model:Order".into(),
            label: "Order".into(),
            layer: Layer::Model,
            domain: Some("Orders".into()),
            file: Some("app/Models/Order.php".into()),
            line: Some(5),
            signals: RuntimeSignals::default(),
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
}
