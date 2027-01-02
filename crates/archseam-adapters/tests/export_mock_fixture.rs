use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use archseam_adapters::{scan_workspace, DiagnosticSeverity, WorkspaceScanOptions};
use archseam_core::{
    cluster_assignment, ArchGraph, ClusteredGraphView, Confidence, Node, ScanDiagnostic, SymbolKind,
};
use serde::Serialize;

const SAMPLE_PROJECT_ROOT: &str = "/workspace/acme-commerce";

/// Matches `apps/desktop/src-tauri/src/state.rs::ProjectSummary`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct ProjectSummary {
    project_root: String,
    node_count: usize,
    edge_count: usize,
    cluster_count: usize,
    cache_path: String,
    from_cache: bool,
    updated_files: usize,
    removed_files: usize,
    reused_files: usize,
    diagnostic_count: usize,
    error_count: usize,
    warning_count: usize,
}

/// Matches `apps/desktop/src-tauri/src/commands.rs::EdgeDetail`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct EdgeDetail {
    from: String,
    to: String,
    other_id: String,
    other_label: String,
    other_layer: String,
    other_cluster_id: String,
    kind: String,
    confidence: Confidence,
    label: Option<String>,
    from_method: Option<String>,
    file: Option<String>,
    line: Option<u32>,
}

/// Matches `apps/desktop/src-tauri/src/commands.rs::NodeDetails`.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct NodeDetails {
    node: Node,
    parent_cluster_id: String,
    abs_file: Option<String>,
    incoming: Vec<EdgeDetail>,
    outgoing: Vec<EdgeDetail>,
}

#[derive(Debug, Clone, Serialize)]
struct ExportedSampleFixture {
    project_summary: ProjectSummary,
    graph: ArchGraph,
    collapsed_view: ClusteredGraphView,
    node_details: BTreeMap<String, NodeDetails>,
    diagnostics: Vec<ScanDiagnostic>,
    source_snippets: BTreeMap<String, Vec<String>>,
}

struct TempCacheDir {
    path: PathBuf,
}

impl TempCacheDir {
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock drift")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "archseam-export-mock-fixture-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp cache dir");
        Self { path }
    }
}

impl Drop for TempCacheDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn sort_edge_details(edges: &mut [EdgeDetail]) {
    edges.sort_by(|a, b| {
        (
            a.other_label.as_str(),
            a.kind.as_str(),
            a.other_id.as_str(),
            a.from_method.as_deref().unwrap_or(""),
            a.label.as_deref().unwrap_or(""),
        )
            .cmp(&(
                b.other_label.as_str(),
                b.kind.as_str(),
                b.other_id.as_str(),
                b.from_method.as_deref().unwrap_or(""),
                b.label.as_deref().unwrap_or(""),
            ))
    });
}

fn build_node_details_map(graph: &ArchGraph) -> BTreeMap<String, NodeDetails> {
    let mut map = BTreeMap::new();
    for node in graph.nodes() {
        let (parent_cluster_id, _, _) = cluster_assignment(node);
        let abs_file = node
            .file
            .as_deref()
            .map(|rel| format!("{SAMPLE_PROJECT_ROOT}/{rel}"));

        let mut incoming: Vec<EdgeDetail> = graph
            .incoming_edges(&node.id)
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
            .outgoing_edges(&node.id)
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

        map.insert(
            node.id.clone(),
            NodeDetails {
                node: node.clone(),
                parent_cluster_id,
                abs_file,
                incoming,
                outgoing,
            },
        );
    }
    map
}

fn read_source_snippets(fixture_root: &Path, graph: &ArchGraph) -> BTreeMap<String, Vec<String>> {
    let mut snippets = BTreeMap::new();
    for node in graph.nodes() {
        let Some(rel_path) = node.file.as_deref() else {
            continue;
        };
        if snippets.contains_key(rel_path) {
            continue;
        }
        let abs = fixture_root.join(rel_path);
        if let Ok(content) = fs::read_to_string(&abs) {
            let lines: Vec<String> = content.lines().map(str::to_string).collect();
            snippets.insert(rel_path.to_string(), lines);
        }
    }
    snippets
}

fn build_fixture() -> (ExportedSampleFixture, PathBuf) {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture_root = manifest_dir.join("tests/fixtures/sample_workspace");
    let output_path =
        manifest_dir.join("../../apps/desktop/scripts/fixtures/sample-workspace.json");

    let temp_cache = TempCacheDir::new();
    let cache_path = temp_cache.path.join("cache.json");

    let result = scan_workspace(
        &fixture_root,
        &WorkspaceScanOptions {
            no_scan: false,
            force_full: true,
            cache_path: Some(cache_path),
        },
    )
    .expect("scan sample_workspace fixture");

    let collapsed_view = result.graph.clustered_view(&BTreeSet::new());

    let error_count = result
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .count();
    let warning_count = result
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Warning)
        .count();

    let project_summary = ProjectSummary {
        project_root: SAMPLE_PROJECT_ROOT.to_string(),
        node_count: result.graph.node_count(),
        edge_count: result.graph.edge_count(),
        cluster_count: collapsed_view.clusters.len(),
        cache_path: format!("{SAMPLE_PROJECT_ROOT}/.archseam/cache.json"),
        from_cache: false,
        updated_files: result.updated_files,
        removed_files: 0,
        reused_files: 0,
        diagnostic_count: result.diagnostics.len(),
        error_count,
        warning_count,
    };

    let node_details = build_node_details_map(&result.graph);
    let source_snippets = read_source_snippets(&fixture_root, &result.graph);

    let exported = ExportedSampleFixture {
        project_summary,
        graph: result.graph,
        collapsed_view,
        node_details,
        diagnostics: result.diagnostics,
        source_snippets,
    };

    (exported, output_path)
}

#[test]
fn sample_workspace_mock_fixture_is_rich_and_fresh() {
    let (exported, output_path) = build_fixture();

    // Ensure fixture covers multiple domain clusters, real symbols, method edges, and diagnostics.
    assert!(
        exported.collapsed_view.clusters.len() >= 5,
        "expected >= 5 clusters, got {}",
        exported.collapsed_view.clusters.len()
    );
    let has_orders = exported
        .collapsed_view
        .clusters
        .iter()
        .any(|c| c.label == "Orders");
    assert!(has_orders, "expected an Orders domain cluster");

    let has_checkout_service = exported
        .graph
        .nodes()
        .any(|n| n.label == "OrderCheckoutService");
    assert!(
        has_checkout_service,
        "expected OrderCheckoutService node in graph"
    );

    let has_method_symbol = exported
        .graph
        .nodes()
        .any(|n| n.symbols.iter().any(|s| s.kind == SymbolKind::Method));
    assert!(has_method_symbol, "expected real Method symbol");

    let has_property_symbol = exported
        .graph
        .nodes()
        .any(|n| n.symbols.iter().any(|s| s.kind == SymbolKind::Property));
    assert!(
        has_property_symbol,
        "expected real Property symbol (SymbolKind::Property)"
    );

    let has_from_method_edge = exported
        .graph
        .edges()
        .iter()
        .any(|e| e.from_method.is_some());
    assert!(
        has_from_method_edge,
        "expected at least one edge with from_method"
    );

    assert!(
        !exported.diagnostics.is_empty(),
        "expected at least one real diagnostic"
    );
    assert_eq!(
        exported.project_summary.diagnostic_count,
        exported.diagnostics.len(),
        "diagnostic_count must match diagnostics.len()"
    );

    let mut json = serde_json::to_string_pretty(&exported).expect("serialize fixture json");
    json.push('\n');

    if std::env::var("UPDATE_MOCK_FIXTURE").as_deref() == Ok("1") {
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent).expect("create fixture output dir");
        }
        fs::write(&output_path, &json).expect("write fixture json");
        return;
    }

    let existing = fs::read_to_string(&output_path).unwrap_or_else(|err| {
        panic!(
            "Failed to read {} ({err}). Generate it with:\n  UPDATE_MOCK_FIXTURE=1 cargo test -p archseam-adapters --test export_mock_fixture",
            output_path.display()
        )
    });

    assert_eq!(
        existing.replace("\r\n", "\n"),
        json,
        "Mock fixture {} is out of date with real Rust output! Regenerate it with:\n  UPDATE_MOCK_FIXTURE=1 cargo test -p archseam-adapters --test export_mock_fixture",
        output_path.display()
    );
}
