use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use archseam_core::{ArchGraph, DiagnosticSeverity, PrReviewResult, ScanDiagnostic};
pub use archseam_core::{DEFAULT_MAX_DEPTH, DEFAULT_MAX_NODES};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, RwLock};

use crate::watcher::WatchHandle;

pub const MAX_ALLOWED_DEPTH: usize = 10;
pub const MAX_ALLOWED_NODES: usize = 500;
pub const APPROVED_PROJECTS_FILENAME: &str = "approved_projects.json";

/// Persistent allowlist of user-approved canonical project root directories.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovedProjectsStore {
    approved_roots: BTreeSet<PathBuf>,
}

impl ApprovedProjectsStore {
    /// Records `path` as an approved project root after canonicalizing it.
    pub fn approve(&mut self, path: &Path) -> Result<PathBuf, String> {
        let canonical = fs::canonicalize(path)
            .map_err(|err| format!("failed to canonicalize project path {}: {err}", path.display()))?;
        if !canonical.is_dir() {
            return Err(format!(
                "project path is not a directory: {}",
                canonical.display()
            ));
        }
        self.approved_roots.insert(canonical.clone());
        Ok(canonical)
    }

    /// Returns `true` only if `path` resolves to an explicitly approved directory.
    pub fn is_approved(&self, path: &Path) -> bool {
        let Ok(canonical) = fs::canonicalize(path) else {
            return false;
        };
        if !canonical.is_dir() {
            return false;
        }
        self.approved_roots.contains(&canonical)
    }

    /// Loads the allowlist from JSON at `path`, failing closed to an empty store if missing or corrupt.
    pub fn load_from_file(path: &Path) -> Self {
        let raw = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(err) => {
                eprintln!(
                    "[allowlist] failed to read {}: {err}; defaulting to empty allowlist",
                    path.display()
                );
                return Self::default();
            }
        };

        match serde_json::from_str::<Self>(&raw) {
            Ok(store) => store,
            Err(err) => {
                eprintln!(
                    "[allowlist] failed to parse {}: {err}; defaulting to empty allowlist",
                    path.display()
                );
                Self::default()
            }
        }
    }

    /// Atomically persists the allowlist to `path` via a sibling temp file and rename.
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create allowlist directory {}: {err}",
                parent.display()
            )
        })?;

        let payload = serde_json::to_vec_pretty(self)
            .map_err(|err| format!("failed to serialize approved projects allowlist: {err}"))?;

        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(APPROVED_PROJECTS_FILENAME);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_path = parent.join(format!(".{file_name}.{}.{nanos}.tmp", std::process::id()));

        let write_result = (|| -> Result<(), String> {
            let mut file = fs::File::create(&tmp_path).map_err(|err| {
                format!(
                    "failed to create temporary allowlist file {}: {err}",
                    tmp_path.display()
                )
            })?;
            file.write_all(&payload).map_err(|err| {
                format!(
                    "failed to write temporary allowlist file {}: {err}",
                    tmp_path.display()
                )
            })?;
            file.sync_all().map_err(|err| {
                format!(
                    "failed to sync temporary allowlist file {}: {err}",
                    tmp_path.display()
                )
            })?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "failed to persist allowlist file {}: {err}",
                path.display()
            ));
        }

        Ok(())
    }
}

/// Ensures `path` is present in `approved_projects` before any workspace scan or state mutation.
pub fn ensure_project_approved(
    approved: &ApprovedProjectsStore,
    project_root: &Path,
) -> Result<(), String> {
    if !approved.is_approved(project_root) {
        return Err(format!(
            "project path is not approved: {}. Please select the folder using Open Folder first.",
            project_root.display()
        ));
    }
    Ok(())
}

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

/// Kind of node delta detected during a live Watch incremental rescan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchNodeChangeKind {
    Added,
    Modified,
    Removed,
}

/// Individual node change entry recorded for a live Watch rescan batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchNodeChange {
    pub id: String,
    pub label: String,
    pub change: WatchNodeChangeKind,
}

/// Graph delta summary emitted alongside a live Watch workspace update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchActivity {
    pub timestamp_ms: u64,
    pub changes: Vec<WatchNodeChange>,
    pub impacted_count: usize,
    pub impacted_node_ids: Vec<String>,
}

/// Payload emitted on `archseam://workspace-updated`, flattening `ProjectSummary` for compatibility.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchUpdatePayload {
    #[serde(flatten)]
    pub summary: ProjectSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<WatchActivity>,
}

/// Shared Tauri application state guarding the active workspace, allowlist, and disk scans.
#[derive(Default)]
pub struct AppState {
    pub workspace: Arc<RwLock<Option<LoadedWorkspace>>>,
    pub scan_lock: Arc<Mutex<()>>,
    pub watch_handle: Mutex<Option<WatchHandle>>,
    pub approved_projects: Mutex<ApprovedProjectsStore>,
    pub allowlist_path: Option<PathBuf>,
    pub pr_review_cache: Mutex<HashMap<(PathBuf, u64), PrReviewResult>>,
}

impl AppState {
    /// Creates application state initialized from the allowlist file at `allowlist_path`.
    pub fn with_allowlist_path(allowlist_path: PathBuf) -> Self {
        let store = ApprovedProjectsStore::load_from_file(&allowlist_path);
        Self {
            approved_projects: Mutex::new(store),
            allowlist_path: Some(allowlist_path),
            ..Self::default()
        }
    }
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
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "model:Payment".into(),
            label: "Payment".into(),
            layer: Layer::Model,
            domain: Some("Payments".into()),
            file: Some("app/Models/Payment.php".into()),
            line: Some(5),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "route:POST /pay".into(),
            label: "POST /pay".into(),
            layer: Layer::Route,
            domain: None,
            file: Some("routes/web.php".into()),
            line: Some(12),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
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

    #[test]
    fn allowlist_approves_canonical_path_and_rejects_unapproved() {
        let allowed_dir = TempDir::new("allowlist-ok");
        let other_dir = TempDir::new("allowlist-denied");

        let mut store = ApprovedProjectsStore::default();
        assert!(!store.is_approved(&allowed_dir.0));
        assert!(ensure_project_approved(&store, &allowed_dir.0).is_err());

        let canonical = store.approve(&allowed_dir.0).expect("approve valid dir");
        assert_eq!(
            canonical,
            fs::canonicalize(&allowed_dir.0).expect("canonicalize allowed dir")
        );
        assert!(store.is_approved(&allowed_dir.0));
        assert!(store.is_approved(&canonical));
        assert!(ensure_project_approved(&store, &canonical).is_ok());

        let err = ensure_project_approved(&store, &other_dir.0)
            .expect_err("unapproved dir must be rejected");
        assert!(err.contains("not approved"));
    }

    #[test]
    fn allowlist_rejects_nonexistent_and_file_paths() {
        let dir = TempDir::new("allowlist-invalid");
        let file_path = dir.0.join("notes.txt");
        fs::write(&file_path, "not a dir").expect("write file");
        let missing = dir.0.join("missing");

        let mut store = ApprovedProjectsStore::default();
        assert!(store.approve(&file_path).is_err());
        assert!(store.approve(&missing).is_err());
        assert!(!store.is_approved(&file_path));
        assert!(!store.is_approved(&missing));
    }

    #[cfg(unix)]
    #[test]
    fn allowlist_matches_symlink_and_real_directory_equivalently() {
        let root = TempDir::new("allowlist-symlink");
        let real_dir = root.0.join("real");
        let link_dir = root.0.join("link");
        fs::create_dir_all(&real_dir).expect("create real dir");
        std::os::unix::fs::symlink(&real_dir, &link_dir).expect("create symlink");

        let mut store = ApprovedProjectsStore::default();
        store.approve(&link_dir).expect("approve symlink");
        assert!(store.is_approved(&real_dir));
        assert!(store.is_approved(&link_dir));
    }

    #[test]
    fn allowlist_persists_round_trip_without_leaving_temp_files() {
        let data_dir = TempDir::new("allowlist-persist");
        let project_dir = TempDir::new("allowlist-project");
        let allowlist_file = data_dir.0.join("nested").join(APPROVED_PROJECTS_FILENAME);

        let mut store = ApprovedProjectsStore::default();
        store.approve(&project_dir.0).expect("approve project dir");
        store
            .save_to_file(&allowlist_file)
            .expect("save allowlist file");

        let loaded = ApprovedProjectsStore::load_from_file(&allowlist_file);
        assert!(loaded.is_approved(&project_dir.0));

        let entries: Vec<_> = fs::read_dir(allowlist_file.parent().unwrap())
            .expect("read allowlist dir")
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0], APPROVED_PROJECTS_FILENAME);
    }

    #[test]
    fn allowlist_load_fails_closed_for_missing_and_corrupt_files() {
        let data_dir = TempDir::new("allowlist-corrupt");
        let project_dir = TempDir::new("allowlist-check");

        let missing = data_dir.0.join("does-not-exist.json");
        let from_missing = ApprovedProjectsStore::load_from_file(&missing);
        assert!(!from_missing.is_approved(&project_dir.0));

        let corrupt = data_dir.0.join("corrupt.json");
        fs::write(&corrupt, "{ not valid json !!!").expect("write corrupt json");
        let from_corrupt = ApprovedProjectsStore::load_from_file(&corrupt);
        assert!(!from_corrupt.is_approved(&project_dir.0));
    }
}
