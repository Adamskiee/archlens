use std::fmt;
use std::fs;
use std::path::Path;

pub mod config;
pub mod diff;
pub mod kotlin;
pub mod laravel;
pub mod linkers;
pub mod typescript;
pub mod walk;
pub mod workspace;

pub use archseam_core::{ArchGraph, DiagnosticSeverity, FileFacts, LinkRef, ScanDiagnostic};
pub use config::{
    evaluate_boundaries, load_config, ArchSeamConfig, BoundaryRule, DomainRule, ScanConfig,
};
pub use diff::{
    diff_ref_against_ref, diff_workspace_against_ref, RefToRefDiffResult, WorkspaceDiffError,
    WorkspaceDiffResult,
};
pub use kotlin::KotlinAdapter;
pub use laravel::LaravelAdapter;
pub use linkers::InertiaPageLinker;
pub use typescript::TypeScriptAdapter;
pub use workspace::{
    default_adapters, default_linkers, scan_workspace, watch_paths, WorkspaceScanOptions,
    WorkspaceScanResult,
};

/// Cache version for Stage 1 extractor and adapter output stored in SQLite metadata.
///
/// Bump this whenever adapter extraction or cross-adapter linking semantics change
/// so cached `file_facts` are invalidated and re-extracted on the next workspace scan.
pub const EXTRACTOR_CACHE_VERSION: &str = "3";

/// Fatal errors returned when an adapter scan cannot proceed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanError {
    Io {
        path: Option<String>,
        message: String,
    },
    Parse {
        adapter: String,
        path: String,
        message: String,
    },
    UnsupportedProject {
        root: String,
        reason: String,
    },
    Store(String),
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScanError::Io {
                path: Some(path),
                message,
            } => write!(f, "I/O error at {path}: {message}"),
            ScanError::Io {
                path: None,
                message,
            } => write!(f, "I/O error: {message}"),
            ScanError::Parse {
                adapter,
                path,
                message,
            } => write!(f, "parse error in {adapter} for {path}: {message}"),
            ScanError::UnsupportedProject { root, reason } => {
                write!(f, "unsupported project at {root}: {reason}")
            }
            ScanError::Store(message) => write!(f, "store error: {message}"),
        }
    }
}

impl std::error::Error for ScanError {}

impl From<archseam_core::StoreError> for ScanError {
    fn from(err: archseam_core::StoreError) -> Self {
        ScanError::Store(err.to_string())
    }
}

/// Source file passed into Stage 1 per-file extraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInput {
    pub path: String,
    pub content: String,
    pub content_hash: String,
}

/// Output produced by running the two-stage adapter and linker pipeline.
#[derive(Debug, Clone)]
pub struct ScanOutput {
    pub graph: ArchGraph,
    pub file_facts: Vec<FileFacts>,
    pub diagnostics: Vec<ScanDiagnostic>,
}

/// Contract implemented by every language or framework adapter
/// (e.g., Laravel, TypeScript/React, Django, Rails, Go).
pub trait Adapter {
    /// Short identifier for this adapter (e.g., "laravel").
    fn name(&self) -> &'static str;

    /// Returns true when the repository root matches this adapter.
    fn supports(&self, project_root: &Path) -> bool;

    /// Relative directories that file watchers should monitor for incremental rescans.
    fn watch_paths(&self) -> &'static [&'static str];

    /// Discovers candidate files as relative POSIX paths under `project_root`.
    fn discover_files(&self, project_root: &Path) -> Result<Vec<String>, ScanError>;

    /// Stage 1: extracts normalized, file-scoped facts without mutating the shared graph.
    fn extract_file(&self, project_root: &Path, file: &FileInput) -> Result<FileFacts, ScanError>;

    /// Stage 2: assembles this adapter's file facts into the shared graph.
    fn resolve(&self, facts: &[FileFacts], graph: &mut ArchGraph) -> Vec<ScanDiagnostic> {
        let adapter_name = self.name();
        for fact in facts {
            if fact.adapter != adapter_name {
                continue;
            }
            for node in &fact.nodes {
                graph.add_node(node.clone());
            }
            for edge in &fact.edges {
                graph.add_edge(edge.clone());
            }
        }
        Vec::new()
    }
}

/// Contract for Stage 2 linkers that connect nodes across different adapters
/// (for example, backend page render nodes to frontend TSX/JSX/Vue files).
pub trait CrossAdapterLinker {
    /// Short identifier for this linker (e.g., "inertia-page-linker").
    fn name(&self) -> &'static str;

    /// Runs cross-adapter linking over all extracted file facts into `graph`.
    fn link(&self, facts: &[FileFacts], graph: &mut ArchGraph) -> Vec<ScanDiagnostic>;
}

/// Computes a deterministic 64-bit FNV-1a content hash encoded as lowercase hex.
pub fn compute_content_hash(content: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in content.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x00000100000001b3);
    }
    format!("{hash:016x}")
}

pub(crate) fn normalize_posix_path(path: &str) -> String {
    path.replace('\\', "/")
}

/// Executes the two-stage scan pipeline across matching adapters and cross-adapter linkers.
///
/// Stage 1 discovers files, reads UTF-8 contents, computes content hashes, and extracts
/// `FileFacts`. Unreadable or unparseable files are recorded as non-fatal `ScanDiagnostic`
/// entries so valid files still contribute to the final graph.
///
/// Stage 2 invokes each active adapter's `resolve` method followed by every linker.
pub fn run_pipeline(
    project_root: &Path,
    adapters: &[&dyn Adapter],
    linkers: &[&dyn CrossAdapterLinker],
) -> Result<ScanOutput, ScanError> {
    let active: Vec<&dyn Adapter> = adapters
        .iter()
        .copied()
        .filter(|adapter| adapter.supports(project_root))
        .collect();

    if active.is_empty() {
        return Err(ScanError::UnsupportedProject {
            root: project_root.display().to_string(),
            reason: "no registered adapter supports this project".to_string(),
        });
    }

    let mut file_facts = Vec::new();
    let mut diagnostics = Vec::new();

    for adapter in &active {
        let discovered = adapter.discover_files(project_root)?;
        for raw_path in discovered {
            let rel_path = normalize_posix_path(&raw_path);
            let full_path = project_root.join(&rel_path);

            let content = match fs::read_to_string(&full_path) {
                Ok(content) => content,
                Err(err) => {
                    diagnostics.push(ScanDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        adapter: adapter.name().to_string(),
                        path: Some(rel_path),
                        message: format!("failed to read file: {err}"),
                    });
                    continue;
                }
            };

            let input = FileInput {
                content_hash: compute_content_hash(&content),
                path: rel_path.clone(),
                content,
            };

            match adapter.extract_file(project_root, &input) {
                Ok(facts) => {
                    diagnostics.extend(facts.diagnostics.clone());
                    file_facts.push(facts);
                }
                Err(err) => {
                    diagnostics.push(ScanDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        adapter: adapter.name().to_string(),
                        path: Some(rel_path),
                        message: err.to_string(),
                    });
                }
            }
        }
    }

    let mut graph = ArchGraph::new();
    for adapter in &active {
        diagnostics.extend(adapter.resolve(&file_facts, &mut graph));
    }
    for linker in linkers {
        diagnostics.extend(linker.link(&file_facts, &mut graph));
    }

    Ok(ScanOutput {
        graph,
        file_facts,
        diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use archseam_core::{Confidence, Edge, EdgeKind, Layer, Node, RuntimeSignals};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock drift")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "archseam-adapters-{prefix}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn write(&self, rel: &str, content: &str) {
            let target = self.path.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            fs::write(target, content).expect("write temp file");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct StubBackendAdapter {
        files: Vec<String>,
        supported: bool,
    }

    impl Adapter for StubBackendAdapter {
        fn name(&self) -> &'static str {
            "backend"
        }

        fn supports(&self, _project_root: &Path) -> bool {
            self.supported
        }

        fn watch_paths(&self) -> &'static [&'static str] {
            &["app"]
        }

        fn discover_files(&self, _project_root: &Path) -> Result<Vec<String>, ScanError> {
            Ok(self.files.clone())
        }

        fn extract_file(
            &self,
            _project_root: &Path,
            file: &FileInput,
        ) -> Result<FileFacts, ScanError> {
            if file.content.contains("PARSE_ERROR") {
                return Err(ScanError::Parse {
                    adapter: self.name().to_string(),
                    path: file.path.clone(),
                    message: "unexpected token".to_string(),
                });
            }

            let mut facts = FileFacts {
                adapter: self.name().to_string(),
                path: file.path.clone(),
                content_hash: file.content_hash.clone(),
                nodes: vec![Node {
                    id: format!("controller:{}", file.path),
                    label: file.path.clone(),
                    layer: Layer::Controller,
                    domain: Some("Users".to_string()),
                    file: Some(file.path.clone()),
                    line: Some(1),
                    signals: RuntimeSignals::default(),
                    symbols: Vec::new(),
                }],
                edges: Vec::new(),
                link_refs: Vec::new(),
                diagnostics: Vec::new(),
                symbols: Vec::new(),
            };

            if let Some(page) = file.content.strip_prefix("render:") {
                facts.link_refs.push(LinkRef {
                    from_node_id: format!("controller:{}", file.path),
                    kind: "page_render".to_string(),
                    target: page.trim().to_string(),
                    metadata: BTreeMap::new(),
                });
            }

            if file.content.contains("WARN") {
                facts.diagnostics.push(ScanDiagnostic {
                    severity: DiagnosticSeverity::Warning,
                    adapter: self.name().to_string(),
                    path: Some(file.path.clone()),
                    message: "partial extraction".to_string(),
                });
            }

            Ok(facts)
        }
    }

    struct StubFrontendAdapter {
        files: Vec<String>,
    }

    impl Adapter for StubFrontendAdapter {
        fn name(&self) -> &'static str {
            "frontend"
        }

        fn supports(&self, _project_root: &Path) -> bool {
            true
        }

        fn watch_paths(&self) -> &'static [&'static str] {
            &["resources/js"]
        }

        fn discover_files(&self, _project_root: &Path) -> Result<Vec<String>, ScanError> {
            Ok(self.files.clone())
        }

        fn extract_file(
            &self,
            _project_root: &Path,
            file: &FileInput,
        ) -> Result<FileFacts, ScanError> {
            Ok(FileFacts {
                adapter: self.name().to_string(),
                path: file.path.clone(),
                content_hash: file.content_hash.clone(),
                nodes: vec![Node {
                    id: format!("page:{}", file.path),
                    label: file.path.clone(),
                    layer: Layer::Page,
                    domain: Some("Users".to_string()),
                    file: Some(file.path.clone()),
                    line: Some(1),
                    signals: RuntimeSignals::default(),
                    symbols: Vec::new(),
                }],
                edges: Vec::new(),
                link_refs: Vec::new(),
                diagnostics: Vec::new(),
                symbols: Vec::new(),
            })
        }
    }

    struct PageRenderLinker;

    impl CrossAdapterLinker for PageRenderLinker {
        fn name(&self) -> &'static str {
            "page-render"
        }

        fn link(&self, facts: &[FileFacts], graph: &mut ArchGraph) -> Vec<ScanDiagnostic> {
            let mut diags = Vec::new();
            for fact in facts {
                for link_ref in &fact.link_refs {
                    if link_ref.kind != "page_render" {
                        continue;
                    }
                    let target_id = format!("page:{}", link_ref.target);
                    if graph.node(&target_id).is_some() {
                        graph.add_edge(Edge {
                            from: link_ref.from_node_id.clone(),
                            to: target_id,
                            kind: EdgeKind::Custom("renders_page".to_string()),
                            confidence: Confidence::Detected,
                            label: None,
                            from_method: None,
                            file: Some(fact.path.clone()),
                            line: None,
                        });
                    } else {
                        diags.push(ScanDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            adapter: self.name().to_string(),
                            path: Some(fact.path.clone()),
                            message: format!("unresolved page target: {}", link_ref.target),
                        });
                    }
                }
            }
            diags
        }
    }

    #[test]
    fn pipeline_extracts_resolves_and_links_across_adapters() {
        let temp = TempDir::new("link");
        temp.write("app/UserController.php", "render:resources/js/Users.tsx");
        temp.write(
            "resources/js/Users.tsx",
            "export default function Users() {}",
        );

        let backend = StubBackendAdapter {
            files: vec!["app\\UserController.php".to_string()],
            supported: true,
        };
        let frontend = StubFrontendAdapter {
            files: vec!["resources/js/Users.tsx".to_string()],
        };
        let linker = PageRenderLinker;

        let output = run_pipeline(&temp.path, &[&backend, &frontend], &[&linker])
            .expect("pipeline succeeds");

        assert!(output.diagnostics.is_empty());
        assert_eq!(output.file_facts.len(), 2);
        assert_eq!(output.file_facts[0].path, "app/UserController.php");
        assert_eq!(
            output.file_facts[0].content_hash,
            compute_content_hash("render:resources/js/Users.tsx")
        );
        assert_eq!(output.graph.node_count(), 2);
        assert_eq!(output.graph.edge_count(), 1);
        assert_eq!(
            output.graph.edges()[0].kind,
            EdgeKind::Custom("renders_page".to_string())
        );
    }

    #[test]
    fn pipeline_reports_unsupported_project_error() {
        let temp = TempDir::new("unsupported");
        let backend = StubBackendAdapter {
            files: Vec::new(),
            supported: false,
        };

        let err = run_pipeline(&temp.path, &[&backend], &[]).expect_err("must fail");
        assert!(matches!(err, ScanError::UnsupportedProject { .. }));
        assert!(err.to_string().contains("unsupported project"));
    }

    #[test]
    fn pipeline_collects_non_fatal_diagnostics_for_bad_files() {
        let temp = TempDir::new("diagnostics");
        temp.write("app/Good.php", "WARN ok");
        temp.write("app/Bad.php", "PARSE_ERROR");

        let backend = StubBackendAdapter {
            files: vec![
                "app/Missing.php".to_string(),
                "app/Bad.php".to_string(),
                "app/Good.php".to_string(),
            ],
            supported: true,
        };

        let output = run_pipeline(&temp.path, &[&backend], &[]).expect("pipeline succeeds");

        assert_eq!(output.graph.node_count(), 1);
        assert!(output.graph.node("controller:app/Good.php").is_some());
        assert_eq!(output.diagnostics.len(), 3);
        assert_eq!(output.diagnostics[0].severity, DiagnosticSeverity::Error);
        assert_eq!(
            output.diagnostics[0].path.as_deref(),
            Some("app/Missing.php")
        );
        assert_eq!(output.diagnostics[1].severity, DiagnosticSeverity::Error);
        assert_eq!(output.diagnostics[1].path.as_deref(), Some("app/Bad.php"));
        assert!(output.diagnostics[1].message.contains("unexpected token"));
        assert_eq!(output.diagnostics[2].severity, DiagnosticSeverity::Warning);
        assert_eq!(output.diagnostics[2].path.as_deref(), Some("app/Good.php"));
    }

    #[test]
    fn scan_error_display_covers_all_variants() {
        let io_with_path = ScanError::Io {
            path: Some("app/Foo.php".to_string()),
            message: "permission denied".to_string(),
        };
        assert_eq!(
            io_with_path.to_string(),
            "I/O error at app/Foo.php: permission denied"
        );

        let io_no_path = ScanError::Io {
            path: None,
            message: "disk full".to_string(),
        };
        assert_eq!(io_no_path.to_string(), "I/O error: disk full");

        let parse = ScanError::Parse {
            adapter: "laravel".to_string(),
            path: "routes/web.php".to_string(),
            message: "syntax error".to_string(),
        };
        assert_eq!(
            parse.to_string(),
            "parse error in laravel for routes/web.php: syntax error"
        );

        let store = ScanError::Store("missing cache".to_string());
        assert_eq!(store.to_string(), "store error: missing cache");
    }

    #[test]
    fn file_facts_round_trips_through_json() {
        let facts = FileFacts {
            adapter: "laravel".to_string(),
            path: "app/Http/Controllers/UserController.php".to_string(),
            content_hash: compute_content_hash("<?php"),
            nodes: vec![Node {
                id: "controller:UserController".to_string(),
                label: "UserController".to_string(),
                layer: Layer::Controller,
                domain: Some("Users".to_string()),
                file: Some("app/Http/Controllers/UserController.php".to_string()),
                line: Some(12),
                signals: RuntimeSignals::default(),
                symbols: Vec::new(),
            }],
            edges: Vec::new(),
            link_refs: vec![LinkRef {
                from_node_id: "controller:UserController".to_string(),
                kind: "page_render".to_string(),
                target: "Users/Index".to_string(),
                metadata: BTreeMap::new(),
            }],
            diagnostics: vec![ScanDiagnostic {
                severity: DiagnosticSeverity::Warning,
                adapter: "laravel".to_string(),
                path: Some("app/Http/Controllers/UserController.php".to_string()),
                message: "dynamic view name".to_string(),
            }],
            symbols: Vec::new(),
        };

        let json = serde_json::to_string(&facts).expect("serialize");
        let parsed: FileFacts = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, facts);
    }
}
