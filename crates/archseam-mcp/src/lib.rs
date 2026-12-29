//! ArchSeam read-only stdio Model Context Protocol server.
//!
//! Exposes `impact`, `feature`, `context`, `diff`, `clusters`, `search`, and
//! `diagnostics` queries backed by the shared incremental workspace scanner in
//! `archseam-adapters`.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use archseam_adapters::{
    diff_workspace_against_ref, scan_workspace, WorkspaceScanOptions, WorkspaceScanResult,
};
use archseam_core::{
    validate_git_ref, ArchGraph, ContextOptions, DiagnosticSeverity, DiffOptions, Edge, ImpactHit,
    Node, ScanDiagnostic,
};
pub use archseam_core::{DEFAULT_MAX_DEPTH, DEFAULT_MAX_NODES};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, Implementation, ServerCapabilities,
    ServerConfig as McpServerConfig,
};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

/// Configuration for running the stdio MCP server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    pub project_root: PathBuf,
    pub no_scan: bool,
}

/// Error returned when starting or running the ArchSeam MCP server fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpError(pub String);

impl fmt::Display for McpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for McpError {}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ImpactLevelJson {
    depth: usize,
    hits: Vec<ImpactHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ImpactResponse {
    query: String,
    targets: Vec<String>,
    max_depth: usize,
    max_nodes: usize,
    total_hits: usize,
    returned_hits: usize,
    truncated: bool,
    truncation_summary: Option<String>,
    levels: Vec<ImpactLevelJson>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FeatureResponse {
    feature: String,
    max_depth: usize,
    max_nodes: usize,
    total_nodes: usize,
    returned_nodes: usize,
    total_edges: usize,
    returned_edges: usize,
    truncated: bool,
    truncation_summary: Option<String>,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
}

/// Parameters accepted by the `impact` MCP tool.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ImpactParams {
    /// Substring query matched against node IDs, labels, domains, and files.
    pub query: String,
    /// Maximum reverse-dependency traversal depth (defaults to 2).
    #[serde(default)]
    pub max_depth: Option<usize>,
    /// Maximum number of impact hits returned across all depths (defaults to 100).
    #[serde(default)]
    pub max_nodes: Option<usize>,
}

/// Parameters accepted by the `feature` MCP tool.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FeatureParams {
    /// Domain name or fallback node query to expand into a subgraph.
    pub name: String,
    /// Maximum hop distance around seed nodes (defaults to 2).
    #[serde(default)]
    pub max_depth: Option<usize>,
    /// Maximum number of nodes returned in the subgraph (defaults to 100).
    #[serde(default)]
    pub max_nodes: Option<usize>,
}

/// Parameters accepted by the `context` MCP tool.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ContextParams {
    /// Substring query matched against node IDs, labels, domains, and files.
    pub query: String,
    /// Maximum reverse-dependency traversal depth (defaults to 2).
    #[serde(default)]
    pub max_depth: Option<usize>,
    /// Maximum number of reverse-dependent hits rendered (defaults to 100).
    #[serde(default)]
    pub max_nodes: Option<usize>,
}

/// Parameters accepted by the `diff` MCP tool.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct DiffParams {
    /// Git ref (branch, tag, or commit) to use as the baseline.
    pub base: String,
    /// Include method-aware reverse-dependent impact for removed/modified nodes.
    #[serde(default)]
    pub impact: bool,
    /// Maximum reverse-dependency traversal depth when `impact` is enabled (defaults to 2).
    #[serde(default)]
    pub max_depth: Option<usize>,
}

/// Parameters accepted by the `clusters` MCP tool.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ClustersParams {
    /// Optional cluster IDs to expand; defaults to collapsed domain/layer summaries.
    #[serde(default)]
    pub expanded: Vec<String>,
}

/// Parameters accepted by the `search` MCP tool.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchParams {
    /// Substring query matched against node IDs, labels, domains, and files.
    pub query: String,
    /// Maximum number of matching nodes returned (defaults to 50).
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SearchResponse {
    query: String,
    limit: usize,
    total_matches: usize,
    returned_matches: usize,
    truncated: bool,
    nodes: Vec<Node>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DiagnosticsResponse {
    total: usize,
    diagnostics: Vec<ScanDiagnostic>,
}

fn edge_sort_key(edge: &Edge) -> (&str, &str, &str, Option<&str>, Option<&str>) {
    (
        edge.from.as_str(),
        edge.to.as_str(),
        edge.kind.as_str(),
        edge.label.as_deref(),
        edge.from_method.as_deref(),
    )
}

fn hit_sort_key(hit: &ImpactHit) -> (&str, &str, &str, Option<&str>, Option<&str>) {
    (
        hit.node_id.as_str(),
        hit.target_id.as_str(),
        hit.edge.kind.as_str(),
        hit.edge.label.as_deref(),
        hit.edge.from_method.as_deref(),
    )
}

/// Formats deterministic reverse-dependency impact results as pretty JSON.
///
/// Hits within each depth are sorted by `(node_id, target_id, edge.kind)` with
/// edge label and method as deterministic tie-breakers. Total emitted hits are
/// capped at `max_nodes` with `truncated` and `truncation_summary` populated
/// whenever hits are omitted.
pub fn format_impact_json(
    graph: &ArchGraph,
    query: &str,
    max_depth: usize,
    max_nodes: usize,
) -> String {
    let targets = graph.find_node_ids(query);
    let target_refs: Vec<&str> = targets.iter().map(String::as_str).collect();
    let raw_levels = graph.impact(&target_refs, max_depth);

    let mut total_hits = 0usize;
    let mut returned_hits = 0usize;
    let mut levels = Vec::new();

    for (depth, mut hits) in raw_levels {
        hits.sort_by(|a, b| hit_sort_key(a).cmp(&hit_sort_key(b)));
        total_hits += hits.len();

        let remaining = max_nodes.saturating_sub(returned_hits);
        if remaining == 0 {
            continue;
        }

        hits.truncate(remaining);
        returned_hits += hits.len();
        levels.push(ImpactLevelJson { depth, hits });
    }

    let omitted = total_hits.saturating_sub(returned_hits);
    let truncated = omitted > 0;
    let truncation_summary = truncated.then(|| {
        format!(
            "truncated {omitted} of {total_hits} hits (max_nodes={max_nodes}, max_depth={max_depth})"
        )
    });

    let response = ImpactResponse {
        query: query.to_string(),
        targets,
        max_depth,
        max_nodes,
        total_hits,
        returned_hits,
        truncated,
        truncation_summary,
        levels,
    };

    serde_json::to_string_pretty(&response).expect("serialize impact response")
}

/// Formats a bounded, deterministically sorted feature subgraph as pretty JSON.
///
/// Nodes are sorted by `id` and capped at `max_nodes`. Only edges whose `from`
/// and `to` endpoints are both retained are emitted, sorted deterministically.
pub fn format_feature_json(
    graph: &ArchGraph,
    name: &str,
    max_depth: usize,
    max_nodes: usize,
) -> String {
    let subgraph = graph.feature_subgraph(name, max_depth);
    let mut nodes: Vec<Node> = subgraph.nodes().cloned().collect();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));

    let total_nodes = nodes.len();
    nodes.truncate(max_nodes);
    let returned_nodes = nodes.len();
    let retained_ids: BTreeSet<&str> = nodes.iter().map(|node| node.id.as_str()).collect();

    let total_edges = subgraph.edge_count();
    let mut edges: Vec<Edge> = subgraph
        .edges()
        .iter()
        .filter(|edge| {
            retained_ids.contains(edge.from.as_str()) && retained_ids.contains(edge.to.as_str())
        })
        .cloned()
        .collect();
    edges.sort_by(|a, b| edge_sort_key(a).cmp(&edge_sort_key(b)));
    let returned_edges = edges.len();

    let omitted_nodes = total_nodes.saturating_sub(returned_nodes);
    let omitted_edges = total_edges.saturating_sub(returned_edges);
    let truncated = omitted_nodes > 0;
    let truncation_summary = truncated.then(|| {
        format!(
            "truncated {omitted_nodes} of {total_nodes} nodes and {omitted_edges} of {total_edges} edges (max_nodes={max_nodes}, max_depth={max_depth})"
        )
    });

    let response = FeatureResponse {
        feature: name.to_string(),
        max_depth,
        max_nodes,
        total_nodes,
        returned_nodes,
        total_edges,
        returned_edges,
        truncated,
        truncation_summary,
        nodes,
        edges,
    };

    serde_json::to_string_pretty(&response).expect("serialize feature response")
}

/// Renders a Markdown context packet for nodes matching `query`.
///
/// Returns a clear plain-text message when no architecture nodes match.
pub fn format_context_markdown(
    graph: &ArchGraph,
    query: &str,
    max_depth: usize,
    max_nodes: usize,
) -> String {
    let targets = graph.find_node_ids(query);
    if targets.is_empty() {
        return format!("No matching architecture nodes found for query: {query}");
    }

    let target_refs: Vec<&str> = targets.iter().map(String::as_str).collect();
    graph.render_context_markdown_with_options(
        &target_refs,
        ContextOptions {
            max_depth,
            max_nodes,
        },
    )
}

/// Formats a deterministic clustered domain/layer summary view as pretty JSON.
pub fn format_clusters_json(graph: &ArchGraph, expanded: &[String]) -> String {
    let expanded_set: BTreeSet<String> = expanded.iter().cloned().collect();
    let view = graph.clustered_view(&expanded_set);
    serde_json::to_string_pretty(&view).expect("serialize clusters response")
}

/// Formats deterministic direct node lookup results via `find_node_ids` as pretty JSON.
pub fn format_search_json(graph: &ArchGraph, query: &str, limit: usize) -> String {
    let mut ids = graph.find_node_ids(query);
    ids.sort();
    let total_matches = ids.len();
    ids.truncate(limit);

    let nodes: Vec<Node> = ids
        .iter()
        .filter_map(|id| graph.node(id).cloned())
        .collect();
    let returned_matches = nodes.len();
    let truncated = total_matches > returned_matches;

    let response = SearchResponse {
        query: query.to_string(),
        limit,
        total_matches,
        returned_matches,
        truncated,
        nodes,
    };

    serde_json::to_string_pretty(&response).expect("serialize search response")
}

fn severity_rank(severity: DiagnosticSeverity) -> u8 {
    match severity {
        DiagnosticSeverity::Error => 0,
        DiagnosticSeverity::Warning => 1,
    }
}

/// Formats persisted scan diagnostics with deterministic ordering as pretty JSON.
pub fn format_diagnostics_json(diagnostics: &[ScanDiagnostic]) -> String {
    let mut sorted = diagnostics.to_vec();
    sorted.sort_by(|a, b| {
        (
            severity_rank(a.severity),
            a.adapter.as_str(),
            a.path.as_deref().unwrap_or(""),
            a.message.as_str(),
        )
            .cmp(&(
                severity_rank(b.severity),
                b.adapter.as_str(),
                b.path.as_deref().unwrap_or(""),
                b.message.as_str(),
            ))
    });

    let response = DiagnosticsResponse {
        total: sorted.len(),
        diagnostics: sorted,
    };

    serde_json::to_string_pretty(&response).expect("serialize diagnostics response")
}

fn require_non_empty<'a>(value: &'a str, field: &str) -> Result<&'a str, ErrorData> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(ErrorData::invalid_params(
            format!("{field} must be non-empty"),
            None,
        ));
    }
    Ok(trimmed)
}

fn emit_diagnostics_to_stderr(diagnostics: &[ScanDiagnostic]) {
    for diag in diagnostics {
        let severity = match diag.severity {
            DiagnosticSeverity::Warning => "warning",
            DiagnosticSeverity::Error => "error",
        };
        match &diag.path {
            Some(path) => eprintln!(
                "[archseam-mcp] {severity} ({} @ {path}): {}",
                diag.adapter, diag.message
            ),
            None => eprintln!(
                "[archseam-mcp] {severity} ({}): {}",
                diag.adapter, diag.message
            ),
        }
    }
}

/// Read-only MCP server handler exposing ArchSeam graph queries.
#[derive(Debug, Clone)]
pub struct ArchSeamMcp {
    config: ServerConfig,
    /// Serializes concurrent tool calls against the shared SQLite cache file.
    scan_lock: Arc<Mutex<()>>,
    tool_router: ToolRouter<Self>,
}

impl ArchSeamMcp {
    /// Creates a new handler bound to `config`.
    pub fn new(config: ServerConfig) -> Self {
        Self {
            config,
            scan_lock: Arc::new(Mutex::new(())),
            tool_router: Self::tool_router(),
        }
    }

    async fn load_workspace(&self) -> Result<WorkspaceScanResult, CallToolResult> {
        let guard = self.scan_lock.clone().lock_owned().await;
        let project_root = self.config.project_root.clone();
        let options = WorkspaceScanOptions {
            no_scan: self.config.no_scan,
            force_full: false,
            cache_path: None,
        };

        let result = tokio::task::spawn_blocking(move || {
            // Keep the lock inside the blocking task so request cancellation cannot release it mid-scan.
            let _guard = guard;
            scan_workspace(&project_root, &options)
        })
        .await
        .map_err(|err| {
            let message = format!("scan task failed: {err}");
            eprintln!("[archseam-mcp] error: {message}");
            CallToolResult::error(vec![ContentBlock::text(message)])
        })?
        .map_err(|err| {
            let message = format!("failed to scan workspace: {err}");
            eprintln!("[archseam-mcp] error: {message}");
            CallToolResult::error(vec![ContentBlock::text(message)])
        })?;

        // Stdout is strictly reserved for MCP JSON-RPC frames.
        emit_diagnostics_to_stderr(&result.diagnostics);
        Ok(result)
    }

    async fn load_graph(&self) -> Result<ArchGraph, CallToolResult> {
        Ok(self.load_workspace().await?.graph)
    }
}

#[tool_router]
impl ArchSeamMcp {
    #[tool(
        description = "Find reverse dependents of matching architecture nodes with deterministic ordering and truncation.",
        annotations(title = "Impact Analysis", read_only_hint = true)
    )]
    async fn impact(
        &self,
        Parameters(params): Parameters<ImpactParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let query = require_non_empty(&params.query, "query")?;
        let max_depth = params.max_depth.unwrap_or(DEFAULT_MAX_DEPTH);
        let max_nodes = params.max_nodes.unwrap_or(DEFAULT_MAX_NODES);

        let graph = match self.load_graph().await {
            Ok(graph) => graph,
            Err(tool_err) => return Ok(tool_err),
        };

        let output = format_impact_json(&graph, query, max_depth, max_nodes);
        Ok(CallToolResult::success(vec![ContentBlock::text(output)]))
    }

    #[tool(
        description = "Extract a bounded domain or feature subgraph with deterministic node and edge ordering.",
        annotations(title = "Feature Subgraph", read_only_hint = true)
    )]
    async fn feature(
        &self,
        Parameters(params): Parameters<FeatureParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let name = require_non_empty(&params.name, "name")?;
        let max_depth = params.max_depth.unwrap_or(DEFAULT_MAX_DEPTH);
        let max_nodes = params.max_nodes.unwrap_or(DEFAULT_MAX_NODES);

        let graph = match self.load_graph().await {
            Ok(graph) => graph,
            Err(tool_err) => return Ok(tool_err),
        };

        let output = format_feature_json(&graph, name, max_depth, max_nodes);
        Ok(CallToolResult::success(vec![ContentBlock::text(output)]))
    }

    #[tool(
        description = "Render a Markdown architecture context packet for matching nodes.",
        annotations(title = "Context Packet", read_only_hint = true)
    )]
    async fn context(
        &self,
        Parameters(params): Parameters<ContextParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let query = require_non_empty(&params.query, "query")?;
        let max_depth = params.max_depth.unwrap_or(DEFAULT_MAX_DEPTH);
        let max_nodes = params.max_nodes.unwrap_or(DEFAULT_MAX_NODES);

        let graph = match self.load_graph().await {
            Ok(graph) => graph,
            Err(tool_err) => return Ok(tool_err),
        };

        let output = format_context_markdown(&graph, query, max_depth, max_nodes);
        Ok(CallToolResult::success(vec![ContentBlock::text(output)]))
    }

    #[tool(
        description = "Semantically compare the current workspace architecture graph against a Git base ref.",
        annotations(title = "Architecture Diff", read_only_hint = true)
    )]
    async fn diff(
        &self,
        Parameters(params): Parameters<DiffParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let base_ref = validate_git_ref(&params.base)
            .map_err(|err| ErrorData::invalid_params(err.to_string(), None))?;
        let max_depth = params.max_depth.unwrap_or(DEFAULT_MAX_DEPTH);
        let include_impact = params.impact;

        let head_graph = match self.load_graph().await {
            Ok(graph) => graph,
            Err(tool_err) => return Ok(tool_err),
        };

        let project_root = self.config.project_root.clone();
        let diff_result = tokio::task::spawn_blocking(move || {
            diff_workspace_against_ref(
                &project_root,
                &head_graph,
                &base_ref,
                DiffOptions {
                    include_impact,
                    max_depth,
                },
            )
        })
        .await;

        let diff_result = match diff_result {
            Ok(Ok(res)) => res,
            Ok(Err(err)) => {
                let message = format!("failed to compute diff: {err}");
                eprintln!("[archseam-mcp] error: {message}");
                return Ok(CallToolResult::error(vec![ContentBlock::text(message)]));
            }
            Err(err) => {
                let message = format!("diff task failed: {err}");
                eprintln!("[archseam-mcp] error: {message}");
                return Ok(CallToolResult::error(vec![ContentBlock::text(message)]));
            }
        };

        emit_diagnostics_to_stderr(&diff_result.base_diagnostics);
        let output =
            serde_json::to_string_pretty(&diff_result.diff).expect("serialize diff response");
        Ok(CallToolResult::success(vec![ContentBlock::text(output)]))
    }

    #[tool(
        description = "Return a high-level domain and layer cluster summary with deterministic ordering.",
        annotations(title = "Architecture Clusters", read_only_hint = true)
    )]
    async fn clusters(
        &self,
        Parameters(params): Parameters<ClustersParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let graph = match self.load_graph().await {
            Ok(graph) => graph,
            Err(tool_err) => return Ok(tool_err),
        };

        let output = format_clusters_json(&graph, &params.expanded);
        Ok(CallToolResult::success(vec![ContentBlock::text(output)]))
    }

    #[tool(
        description = "Search architecture nodes directly by substring query with deterministic ordering and optional limit.",
        annotations(title = "Search Nodes", read_only_hint = true)
    )]
    async fn search(
        &self,
        Parameters(params): Parameters<SearchParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let query = require_non_empty(&params.query, "query")?;
        let limit = params.limit.unwrap_or(DEFAULT_MAX_NODES);

        let graph = match self.load_graph().await {
            Ok(graph) => graph,
            Err(tool_err) => return Ok(tool_err),
        };

        let output = format_search_json(&graph, query, limit);
        Ok(CallToolResult::success(vec![ContentBlock::text(output)]))
    }

    #[tool(
        description = "Return persisted scan diagnostics from the workspace graph store with deterministic ordering.",
        annotations(title = "Scan Diagnostics", read_only_hint = true)
    )]
    async fn diagnostics(&self) -> Result<CallToolResult, ErrorData> {
        let workspace = match self.load_workspace().await {
            Ok(ws) => ws,
            Err(tool_err) => return Ok(tool_err),
        };

        let output = format_diagnostics_json(&workspace.diagnostics);
        Ok(CallToolResult::success(vec![ContentBlock::text(output)]))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for ArchSeamMcp {
    fn get_info(&self) -> McpServerConfig {
        McpServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new("archseam-mcp", env!("CARGO_PKG_VERSION"))
                    .with_title("ArchSeam MCP Server"),
            )
            .with_instructions(
                "Read-only architecture explorer. Use impact, feature, context, diff, clusters, search, or diagnostics to inspect repository dependencies, changes, and runtime signals.",
            )
    }
}

/// Runs the ArchSeam MCP server over stdio until the client disconnects.
pub async fn run_stdio_server(config: ServerConfig) -> Result<(), McpError> {
    let service = rmcp::serve_server(ArchSeamMcp::new(config), rmcp::transport::stdio())
        .await
        .map_err(|err| McpError(format!("failed to start MCP stdio server: {err}")))?;

    service
        .waiting()
        .await
        .map_err(|err| McpError(format!("MCP server task failed: {err}")))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use archseam_core::{Confidence, EdgeKind, Layer, RuntimeSignals};

    fn make_node(id: &str, label: &str, layer: Layer, domain: Option<&str>) -> Node {
        Node {
            id: id.to_string(),
            label: label.to_string(),
            layer,
            domain: domain.map(str::to_string),
            file: Some(format!("app/{label}.php")),
            line: Some(1),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        }
    }

    fn make_edge(from: &str, to: &str, kind: EdgeKind, from_method: Option<&str>) -> Edge {
        Edge {
            from: from.to_string(),
            to: to.to_string(),
            kind,
            confidence: Confidence::Detected,
            label: None,
            from_method: from_method.map(str::to_string),
            file: None,
            line: None,
        }
    }

    fn build_impact_graph(reverse_edge_order: bool) -> ArchGraph {
        let mut graph = ArchGraph::new();
        graph.add_node(make_node(
            "model:Order",
            "Order",
            Layer::Model,
            Some("Orders"),
        ));

        let mut ids = vec![
            "service:Delta",
            "service:Alpha",
            "service:Echo",
            "service:Bravo",
            "service:Charlie",
        ];
        if reverse_edge_order {
            ids.reverse();
        }

        for id in ids {
            let label = id.split(':').nth(1).unwrap_or(id);
            graph.add_node(make_node(id, label, Layer::Service, Some("Fulfillment")));
            graph.add_edge(make_edge(id, "model:Order", EdgeKind::Reads, None));
        }

        // Depth-2 dependent ensures truncation omits empty subsequent levels.
        graph.add_node(make_node(
            "controller:Checkout",
            "Checkout",
            Layer::Controller,
            Some("Checkout"),
        ));
        graph.add_edge(make_edge(
            "controller:Checkout",
            "service:Alpha",
            EdgeKind::Calls,
            None,
        ));

        graph
    }

    #[test]
    fn impact_truncation_is_deterministic_and_reports_summary() {
        let graph_a = build_impact_graph(false);
        let graph_b = build_impact_graph(true);

        let json_a = format_impact_json(&graph_a, "Order", 2, 3);
        let json_b = format_impact_json(&graph_b, "Order", 2, 3);
        assert_eq!(json_a, json_b);

        let parsed: ImpactResponse = serde_json::from_str(&json_a).expect("parse impact JSON");
        assert_eq!(parsed.query, "Order");
        assert_eq!(parsed.targets, vec!["model:Order"]);
        assert_eq!(parsed.total_hits, 6);
        assert_eq!(parsed.returned_hits, 3);
        assert!(parsed.truncated);
        assert_eq!(parsed.levels.len(), 1);
        assert_eq!(
            parsed.truncation_summary.as_deref(),
            Some("truncated 3 of 6 hits (max_nodes=3, max_depth=2)")
        );

        let hit_ids: Vec<&str> = parsed.levels[0]
            .hits
            .iter()
            .map(|hit| hit.node_id.as_str())
            .collect();
        assert_eq!(
            hit_ids,
            vec!["service:Alpha", "service:Bravo", "service:Charlie"]
        );
    }

    #[test]
    fn impact_handles_missing_query_without_truncation() {
        let graph = build_impact_graph(false);
        let raw = format_impact_json(&graph, "DoesNotExist", 2, 50);
        let parsed: ImpactResponse = serde_json::from_str(&raw).expect("parse impact JSON");

        assert!(parsed.targets.is_empty());
        assert!(parsed.levels.is_empty());
        assert_eq!(parsed.total_hits, 0);
        assert_eq!(parsed.returned_hits, 0);
        assert!(!parsed.truncated);
        assert_eq!(parsed.truncation_summary, None);
    }

    #[test]
    fn feature_truncation_keeps_only_retained_edges() {
        let mut graph = ArchGraph::new();
        for (id, label) in [
            ("d:Zed", "Zed"),
            ("a:Alpha", "Alpha"),
            ("c:Charlie", "Charlie"),
            ("b:Bravo", "Bravo"),
        ] {
            graph.add_node(make_node(id, label, Layer::Service, Some("Billing")));
        }

        graph.add_edge(make_edge("b:Bravo", "a:Alpha", EdgeKind::Calls, None));
        graph.add_edge(make_edge("a:Alpha", "c:Charlie", EdgeKind::Calls, None));
        graph.add_edge(make_edge("c:Charlie", "d:Zed", EdgeKind::Calls, None));
        graph.add_edge(make_edge("a:Alpha", "d:Zed", EdgeKind::Reads, None));

        let raw = format_feature_json(&graph, "Billing", 2, 2);
        let parsed: FeatureResponse = serde_json::from_str(&raw).expect("parse feature JSON");

        assert_eq!(parsed.feature, "Billing");
        assert_eq!(parsed.total_nodes, 4);
        assert_eq!(parsed.returned_nodes, 2);
        assert_eq!(parsed.total_edges, 4);
        assert_eq!(parsed.returned_edges, 1);
        assert!(parsed.truncated);
        assert_eq!(
            parsed.truncation_summary.as_deref(),
            Some("truncated 2 of 4 nodes and 3 of 4 edges (max_nodes=2, max_depth=2)")
        );

        let node_ids: Vec<&str> = parsed.nodes.iter().map(|node| node.id.as_str()).collect();
        assert_eq!(node_ids, vec!["a:Alpha", "b:Bravo"]);
        assert_eq!(parsed.edges.len(), 1);
        assert_eq!(parsed.edges[0].from, "b:Bravo");
        assert_eq!(parsed.edges[0].to, "a:Alpha");
    }

    #[test]
    fn feature_handles_missing_name() {
        let graph = build_impact_graph(false);
        let raw = format_feature_json(&graph, "UnknownDomain", 2, 50);
        let parsed: FeatureResponse = serde_json::from_str(&raw).expect("parse feature JSON");

        assert_eq!(parsed.total_nodes, 0);
        assert_eq!(parsed.returned_nodes, 0);
        assert_eq!(parsed.total_edges, 0);
        assert_eq!(parsed.returned_edges, 0);
        assert!(!parsed.truncated);
        assert_eq!(parsed.truncation_summary, None);
        assert!(parsed.nodes.is_empty());
        assert!(parsed.edges.is_empty());
    }

    #[test]
    fn context_returns_markdown_and_handles_missing_query() {
        let graph = build_impact_graph(false);

        let missing = format_context_markdown(&graph, "NoSuchNode", 2, 50);
        assert_eq!(
            missing,
            "No matching architecture nodes found for query: NoSuchNode"
        );

        let markdown = format_context_markdown(&graph, "Order", 2, 2);
        assert!(markdown.contains("# Architecture Context Packet"));
        assert!(markdown.contains("## Target: `Order` (model)"));
        assert!(markdown.contains("## Reverse Dependents"));
        assert!(markdown.contains("truncated 4 additional hit(s) (max_nodes=2)"));
    }

    #[test]
    fn tool_router_exposes_read_only_tools() {
        let tools = ArchSeamMcp::tool_router().list_all();
        let mut names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            vec![
                "clusters",
                "context",
                "diagnostics",
                "diff",
                "feature",
                "impact",
                "search",
            ]
        );

        for tool in tools {
            assert_eq!(
                tool.annotations.as_ref().and_then(|a| a.read_only_hint),
                Some(true),
                "tool {} must be marked read-only",
                tool.name
            );
        }
    }

    #[test]
    fn clusters_search_and_diagnostics_are_deterministic() {
        let graph_a = build_impact_graph(false);
        let graph_b = build_impact_graph(true);

        let clusters_a = format_clusters_json(&graph_a, &[]);
        let clusters_b = format_clusters_json(&graph_b, &[]);
        assert_eq!(clusters_a, clusters_b);
        let parsed_clusters: archseam_core::ClusteredGraphView =
            serde_json::from_str(&clusters_a).expect("parse clusters JSON");
        assert!(!parsed_clusters.clusters.is_empty());
        assert!(parsed_clusters.nodes.is_empty());
        let cluster_ids: Vec<&str> = parsed_clusters
            .clusters
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        let mut sorted_ids = cluster_ids.clone();
        sorted_ids.sort_unstable();
        assert_eq!(cluster_ids, sorted_ids);

        let search_a = format_search_json(&graph_a, "service:", 2);
        let search_b = format_search_json(&graph_b, "service:", 2);
        assert_eq!(search_a, search_b);
        let parsed_search: SearchResponse =
            serde_json::from_str(&search_a).expect("parse search JSON");
        assert_eq!(parsed_search.total_matches, 5);
        assert_eq!(parsed_search.returned_matches, 2);
        assert!(parsed_search.truncated);
        assert_eq!(
            parsed_search
                .nodes
                .iter()
                .map(|n| n.id.as_str())
                .collect::<Vec<_>>(),
            vec!["service:Alpha", "service:Bravo"]
        );

        let diags_a = vec![
            ScanDiagnostic {
                severity: DiagnosticSeverity::Warning,
                adapter: "zeta".to_string(),
                path: Some("z.php".to_string()),
                message: "warn z".to_string(),
            },
            ScanDiagnostic {
                severity: DiagnosticSeverity::Error,
                adapter: "alpha".to_string(),
                path: Some("a.php".to_string()),
                message: "err a".to_string(),
            },
            ScanDiagnostic {
                severity: DiagnosticSeverity::Warning,
                adapter: "alpha".to_string(),
                path: Some("b.php".to_string()),
                message: "warn b".to_string(),
            },
        ];
        let mut diags_b = diags_a.clone();
        diags_b.reverse();

        let json_a = format_diagnostics_json(&diags_a);
        let json_b = format_diagnostics_json(&diags_b);
        assert_eq!(json_a, json_b);
        let parsed_diags: DiagnosticsResponse =
            serde_json::from_str(&json_a).expect("parse diagnostics JSON");
        assert_eq!(parsed_diags.total, 3);
        assert_eq!(
            parsed_diags.diagnostics[0].severity,
            DiagnosticSeverity::Error
        );
        assert_eq!(parsed_diags.diagnostics[1].adapter, "alpha");
        assert_eq!(parsed_diags.diagnostics[2].adapter, "zeta");
    }

    #[tokio::test]
    async fn mcp_tool_handlers_diff_clusters_search_and_diagnostics() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock drift")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "archseam-mcp-tools-test-{}-{nanos}",
            std::process::id()
        ));
        let repo = root.join("repo");
        let cache = root.join("cache");
        std::fs::create_dir_all(&repo).expect("create repo");
        std::fs::create_dir_all(&cache).expect("create cache");

        let write = |rel: &str, content: &str| {
            let path = repo.join(rel);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("create parent");
            }
            std::fs::write(path, content).expect("write file");
        };

        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .output()
                .expect("run git");
            assert!(
                out.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };

        write("artisan", "<?php\n");
        write(
            "app/Models/Order.php",
            "<?php\nnamespace App\\Models;\nuse Illuminate\\Database\\Eloquent\\Model;\nclass Order extends Model {}\n",
        );
        write(
            "app/Http/Controllers/MissingPageController.php",
            "<?php\nnamespace App\\Http\\Controllers;\nuse Inertia\\Inertia;\nclass MissingPageController { public function show() { return Inertia::render('Missing/Page'); } }\n",
        );

        git(&["init", "-b", "main"]);
        git(&["config", "user.email", "test@example.com"]);
        git(&["config", "user.name", "Test User"]);
        git(&["add", "."]);
        git(&["commit", "-m", "base"]);

        write(
            "app/Services/BillingService.php",
            "<?php\nnamespace App\\Services;\nuse App\\Models\\Order;\nclass BillingService { public function charge(Order $order): void {} }\n",
        );

        // Isolate cache inside temp dir when running tests sequentially/in parallel.
        let prev_cache = std::env::var_os("XDG_CACHE_HOME");
        std::env::set_var("XDG_CACHE_HOME", &cache);

        let server = ArchSeamMcp::new(ServerConfig {
            project_root: repo.clone(),
            no_scan: false,
        });

        let invalid_diff = server
            .diff(Parameters(DiffParams {
                base: "--invalid".to_string(),
                impact: false,
                max_depth: None,
            }))
            .await;
        assert!(
            invalid_diff.is_err(),
            "option-like base ref must be rejected"
        );

        let diff_res = server
            .diff(Parameters(DiffParams {
                base: "main".to_string(),
                impact: true,
                max_depth: Some(3),
            }))
            .await
            .expect("diff succeeds");
        let diff_text = diff_res.content[0]
            .as_text()
            .expect("text content")
            .text
            .as_str();
        let parsed_diff: archseam_core::GraphDiff =
            serde_json::from_str(diff_text).expect("parse diff JSON");
        assert!(parsed_diff
            .nodes
            .added
            .iter()
            .any(|n| n.id == "class:App\\Services\\BillingService"));

        let clusters_res = server
            .clusters(Parameters(ClustersParams::default()))
            .await
            .expect("clusters succeeds");
        let clusters_text = clusters_res.content[0]
            .as_text()
            .expect("text content")
            .text
            .as_str();
        let parsed_clusters: archseam_core::ClusteredGraphView =
            serde_json::from_str(clusters_text).expect("parse clusters JSON");
        assert!(!parsed_clusters.clusters.is_empty());

        let search_res = server
            .search(Parameters(SearchParams {
                query: "BillingService".to_string(),
                limit: Some(5),
            }))
            .await
            .expect("search succeeds");
        let search_text = search_res.content[0]
            .as_text()
            .expect("text content")
            .text
            .as_str();
        let parsed_search: SearchResponse =
            serde_json::from_str(search_text).expect("parse search JSON");
        assert_eq!(parsed_search.total_matches, 1);
        assert_eq!(
            parsed_search.nodes[0].id,
            "class:App\\Services\\BillingService"
        );

        let diags_res = server.diagnostics().await.expect("diagnostics succeeds");
        let diags_text = diags_res.content[0]
            .as_text()
            .expect("text content")
            .text
            .as_str();
        let parsed_diags: DiagnosticsResponse =
            serde_json::from_str(diags_text).expect("parse diagnostics JSON");
        assert!(parsed_diags.total >= 1);

        match prev_cache {
            Some(val) => std::env::set_var("XDG_CACHE_HOME", val),
            None => std::env::remove_var("XDG_CACHE_HOME"),
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
