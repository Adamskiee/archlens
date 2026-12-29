use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use archseam_core::{ArchGraph, DiagnosticSeverity, ScanDiagnostic};
pub use archseam_core::{DEFAULT_MAX_DEPTH, DEFAULT_MAX_NODES};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, RwLock};

use crate::watcher::WatchHandle;

pub const MAX_ALLOWED_DEPTH: usize = 10;
pub const MAX_ALLOWED_NODES: usize = 500;

/// In-memory state for the currently opened repository and its latest scan graph.
pub struct LoadedWorkspace {
    pub project_root: PathBuf,
    pub graph: ArchGraph,
    pub diagnostics: Vec<ScanDiagnostic>,
    pub cache_path: PathBuf,
    pub from_cache: bool,
    pub updated_files: usize,
    pub removed_files: usize,
    pub reused_files: usize,
}

/// Summary metadata returned to the frontend when a project is opened or rescanned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub project_root: String,
    pub node_count: usize,
    pub edge_count: usize,
    pub cluster_count: usize,
    pub cache_path: String,
    pub from_cache: bool,
    pub updated_files: usize,
    pub removed_files: usize,
    pub reused_files: usize,
    pub diagnostic_count: usize,
    pub error_count: usize,
    pub warning_count: usize,
}

/// Shared Tauri application state guarding the active workspace and serializing disk scans.
#[derive(Default)]
pub struct AppState {
    pub workspace: Arc<RwLock<Option<LoadedWorkspace>>>,
    pub scan_lock: Arc<Mutex<()>>,
    pub watch_handle: Mutex<Option<WatchHandle>>,
}

/// Validates that `raw` points to an existing directory and returns its canonicalized path.
pub fn validate_project_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("project path must not be empty".to_string());
    }

    let path = Path::new(trimmed);
    if !path.exists() {
        return Err(format!("project path does not exist: {}", path.display()));
    }
    if !path.is_dir() {
        return Err(format!(
            "project path is not a directory: {}",
            path.display()
        ));
    }

    let canonical = fs::canonicalize(path)
        .map_err(|err| format!("failed to resolve project path {}: {err}", path.display()))?;
    if !canonical.is_dir() {
        return Err(format!(
            "project path is not a directory: {}",
            canonical.display()
        ));
    }

    Ok(canonical)
}

/// Clamps optional traversal depth to `[1, MAX_ALLOWED_DEPTH]`, defaulting to `DEFAULT_MAX_DEPTH`.
pub fn clamp_depth(max_depth: Option<usize>) -> usize {
    max_depth
        .unwrap_or(DEFAULT_MAX_DEPTH)
        .clamp(1, MAX_ALLOWED_DEPTH)
}

/// Clamps optional node limit to `[1, MAX_ALLOWED_NODES]`, defaulting to `DEFAULT_MAX_NODES`.
pub fn clamp_max_nodes(max_nodes: Option<usize>) -> usize {
    max_nodes
        .unwrap_or(DEFAULT_MAX_NODES)
        .clamp(1, MAX_ALLOWED_NODES)
}

/// Computes a lightweight summary of the loaded workspace without cloning the full graph.
pub fn project_summary(ws: &LoadedWorkspace) -> ProjectSummary {
    let cluster_count = ws.graph.clustered_view(&BTreeSet::new()).clusters.len();
    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    for diag in &ws.diagnostics {
        match diag.severity {
            DiagnosticSeverity::Error => error_count += 1,
            DiagnosticSeverity::Warning => warning_count += 1,
        }
    }

    ProjectSummary {
        project_root: ws.project_root.to_string_lossy().into_owned(),
        node_count: ws.graph.node_count(),
        edge_count: ws.graph.edge_count(),
        cluster_count,
        cache_path: ws.cache_path.to_string_lossy().into_owned(),
        from_cache: ws.from_cache,
        updated_files: ws.updated_files,
        removed_files: ws.removed_files,
        reused_files: ws.reused_files,
        diagnostic_count: ws.diagnostics.len(),
        error_count,
        warning_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use archseam_core::{Confidence, Edge, EdgeKind, Layer, Node, RuntimeSignals};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock drift")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "archseam-desktop-state-{prefix}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn validate_project_path_rejects_empty_and_whitespace() {
        assert!(validate_project_path("").is_err());
        assert!(validate_project_path("   \t\n ").is_err());
    }

    #[test]
    fn validate_project_path_rejects_nonexistent_path() {
        let missing = std::env::temp_dir().join("archseam-definitely-does-not-exist-12345");
        let err = validate_project_path(&missing.to_string_lossy())
            .expect_err("nonexistent path should fail");
        assert!(err.contains("does not exist"));
    }

    #[test]
    fn validate_project_path_rejects_regular_file() {
        let dir = TempDir::new("file-check");
        let file_path = dir.0.join("sample.txt");
        fs::write(&file_path, "hello").expect("write temp file");

        let err =
            validate_project_path(&file_path.to_string_lossy()).expect_err("file path should fail");
        assert!(err.contains("not a directory"));
    }

    #[test]
    fn validate_project_path_canonicalizes_valid_directory() {
        let dir = TempDir::new("valid-dir");
        let nested = dir.0.join("sub");
        fs::create_dir_all(&nested).expect("create nested dir");

        let unnormalized = nested.join("..");
        let resolved = validate_project_path(&format!("  {}  ", unnormalized.display()))
            .expect("valid dir should succeed");
        let expected = fs::canonicalize(&dir.0).expect("canonicalize temp dir");
        assert_eq!(resolved, expected);
    }

    #[test]
    fn clamp_depth_bounds_values() {
        assert_eq!(clamp_depth(None), DEFAULT_MAX_DEPTH);
        assert_eq!(clamp_depth(Some(0)), 1);
        assert_eq!(clamp_depth(Some(5)), 5);
        assert_eq!(clamp_depth(Some(999)), MAX_ALLOWED_DEPTH);
    }

    #[test]
    fn clamp_max_nodes_bounds_values() {
        assert_eq!(clamp_max_nodes(None), DEFAULT_MAX_NODES);
        assert_eq!(clamp_max_nodes(Some(0)), 1);
        assert_eq!(clamp_max_nodes(Some(42)), 42);
        assert_eq!(clamp_max_nodes(Some(10_000)), MAX_ALLOWED_NODES);
    }

    #[test]
    fn project_summary_counts_graph_clusters_and_diagnostics() {
        let mut graph = ArchGraph::new();
        graph.add_node(Node {
            id: "action:Pay".into(),
            label: "Pay".into(),
            layer: Layer::Action,
            domain: Some("Payments".into()),
            file: Some("app/Actions/Pay.php".into()),
            line: Some(10),
            signals: RuntimeSignals::default(),
        });
        graph.add_node(Node {
            id: "model:Payment".into(),
            label: "Payment".into(),
            layer: Layer::Model,
            domain: Some("Payments".into()),
            file: Some("app/Models/Payment.php".into()),
            line: Some(5),
            signals: RuntimeSignals::default(),
        });
        graph.add_node(Node {
            id: "route:POST /pay".into(),
            label: "POST /pay".into(),
            layer: Layer::Route,
            domain: None,
            file: Some("routes/web.php".into()),
            line: Some(12),
            signals: RuntimeSignals::default(),
        });
        graph.add_edge(Edge {
            from: "route:POST /pay".into(),
            to: "action:Pay".into(),
            kind: EdgeKind::RouteAction,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "action:Pay".into(),
            to: "model:Payment".into(),
            kind: EdgeKind::Writes,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        let ws = LoadedWorkspace {
            project_root: PathBuf::from("/tmp/example-repo"),
            graph,
            diagnostics: vec![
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
                ScanDiagnostic {
                    severity: DiagnosticSeverity::Warning,
                    adapter: "laravel".into(),
                    path: None,
                    message: "partial resolution".into(),
                },
            ],
            cache_path: PathBuf::from("/tmp/example-repo/.archseam/graph.db"),
            from_cache: false,
            updated_files: 3,
            removed_files: 1,
            reused_files: 7,
        };

        let summary = project_summary(&ws);
        assert_eq!(summary.project_root, "/tmp/example-repo");
        assert_eq!(summary.node_count, 3);
        assert_eq!(summary.edge_count, 2);
        assert_eq!(summary.cluster_count, 2);
        assert_eq!(summary.cache_path, "/tmp/example-repo/.archseam/graph.db");
        assert!(!summary.from_cache);
        assert_eq!(summary.updated_files, 3);
        assert_eq!(summary.removed_files, 1);
        assert_eq!(summary.reused_files, 7);
        assert_eq!(summary.diagnostic_count, 3);
        assert_eq!(summary.error_count, 1);
        assert_eq!(summary.warning_count, 2);
    }
}
