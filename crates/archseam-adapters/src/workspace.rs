use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use archseam_core::{
    default_cache_path, ArchGraph, DiagnosticSeverity, FileFacts, GraphStore, IncrementalUpdate,
    ScanDiagnostic,
};

use crate::config::{apply_domain_rules, evaluate_boundaries, is_excluded, load_config};
use crate::walk::walk_files;
use crate::{
    compute_content_hash, normalize_posix_path, Adapter, CrossAdapterLinker, FileInput,
    InertiaPageLinker, KotlinAdapter, LaravelAdapter, ScanError, TypeScriptAdapter,
    EXTRACTOR_CACHE_VERSION,
};

/// Options controlling how [`scan_workspace`] resolves and updates the cached graph.
#[derive(Debug, Default, Clone)]
pub struct WorkspaceScanOptions {
    pub no_scan: bool,
    pub force_full: bool,
    pub cache_path: Option<PathBuf>,
}

/// Result returned by [`scan_workspace`], including incremental cache statistics.
#[derive(Debug, Clone)]
pub struct WorkspaceScanResult {
    pub graph: ArchGraph,
    pub diagnostics: Vec<ScanDiagnostic>,
    pub cache_path: PathBuf,
    pub from_cache: bool,
    pub updated_files: usize,
    pub removed_files: usize,
    pub reused_files: usize,
}

/// Returns the default set of language and framework adapters.
pub fn default_adapters() -> Vec<Box<dyn Adapter>> {
    vec![
        Box::new(LaravelAdapter),
        Box::new(TypeScriptAdapter),
        Box::new(KotlinAdapter),
    ]
}

/// Returns the default set of cross-adapter linkers.
pub fn default_linkers() -> Vec<Box<dyn CrossAdapterLinker>> {
    vec![Box::new(InertiaPageLinker)]
}

/// Returns existing adapter watch directories under `project_root`, falling back to `project_root`.
pub fn watch_paths(project_root: &Path) -> Vec<PathBuf> {
    let adapters = default_adapters();
    let mut seen = BTreeSet::new();
    for adapter in &adapters {
        if !adapter.supports(project_root) {
            continue;
        }
        for rel in adapter.watch_paths() {
            let candidate = project_root.join(rel);
            if candidate.exists() {
                seen.insert(candidate);
            }
        }
    }
    if let Ok(config) = load_config(project_root) {
        for rel in config.scan.include {
            let candidate = project_root.join(rel);
            if candidate.exists() {
                seen.insert(candidate);
            }
        }
    }
    if seen.is_empty() {
        seen.insert(project_root.to_path_buf());
    }
    seen.into_iter().collect()
}

fn discover_extra_include_files(
    adapter_name: &str,
    project_root: &Path,
    includes: &[String],
) -> Result<Vec<String>, ScanError> {
    if includes.is_empty() {
        return Ok(Vec::new());
    }
    let (extensions, excluded_suffixes): (&[&str], &[&str]) = match adapter_name {
        "laravel" => (&["php"], &[]),
        "typescript" => (&["ts", "tsx", "js", "jsx", "vue"], &[".d.ts"]),
        "kotlin" => (&["kt", "kts"], &[]),
        _ => return Ok(Vec::new()),
    };
    let subdirs: Vec<&str> = includes.iter().map(String::as_str).collect();
    walk_files(project_root, &subdirs, extensions, excluded_suffixes)
}

/// Scans `project_root` incrementally using the SQLite [`GraphStore`] cache,
/// or loads the cached graph directly when `options.no_scan` is set.
pub fn scan_workspace(
    project_root: &Path,
    options: &WorkspaceScanOptions,
) -> Result<WorkspaceScanResult, ScanError> {
    let cache_path = match &options.cache_path {
        Some(path) => path.clone(),
        None => default_cache_path(project_root)?,
    };

    if options.no_scan {
        if !cache_path.exists() {
            return Err(ScanError::Store(format!(
                "no cached graph found at {}; run `archseam scan` without --no-scan first",
                cache_path.display()
            )));
        }
        let store = GraphStore::open(&cache_path)?;
        let graph = store.load_graph()?;
        let diagnostics = store.load_diagnostics()?;
        return Ok(WorkspaceScanResult {
            graph,
            diagnostics,
            cache_path,
            from_cache: true,
            updated_files: 0,
            removed_files: 0,
            reused_files: 0,
        });
    }

    let adapters = default_adapters();
    let active: Vec<&dyn Adapter> = adapters
        .iter()
        .map(Box::as_ref)
        .filter(|adapter| adapter.supports(project_root))
        .collect();

    if active.is_empty() {
        return Err(ScanError::UnsupportedProject {
            root: project_root.display().to_string(),
            reason: "no registered adapter supports this project".to_string(),
        });
    }

    let config = load_config(project_root)?;

    let mut store = GraphStore::open(&cache_path)?;
    let cache_invalidated = store.ensure_extractor_version(EXTRACTOR_CACHE_VERSION)?;
    let mut all_facts: BTreeMap<(String, String), FileFacts> = BTreeMap::new();
    let mut upserted_facts: Vec<FileFacts> = Vec::new();
    let mut removed_owned: Vec<(String, String)> = Vec::new();
    let mut io_or_extract_diags: Vec<ScanDiagnostic> = Vec::new();
    let mut updated_files = 0usize;
    let mut reused_files = 0usize;

    for adapter in &active {
        let adapter_name = adapter.name().to_string();
        let cached_hashes = store.list_cached_hashes(&adapter_name)?;
        let mut discovered: BTreeSet<String> = adapter
            .discover_files(project_root)?
            .into_iter()
            .map(|p| normalize_posix_path(&p))
            .collect();
        for extra in
            discover_extra_include_files(&adapter_name, project_root, &config.scan.include)?
        {
            discovered.insert(normalize_posix_path(&extra));
        }
        let mut seen_paths: BTreeSet<String> = BTreeSet::new();

        for rel_path in discovered {
            if is_excluded(&rel_path, &config.scan.exclude) {
                continue;
            }
            seen_paths.insert(rel_path.clone());
            let full_path = project_root.join(&rel_path);

            let content = match fs::read_to_string(&full_path) {
                Ok(content) => content,
                Err(err) => {
                    io_or_extract_diags.push(ScanDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        adapter: adapter_name.clone(),
                        path: Some(rel_path),
                        message: format!("failed to read file: {err}"),
                    });
                    continue;
                }
            };

            let content_hash = compute_content_hash(&content);
            if !options.force_full && cached_hashes.get(&rel_path) == Some(&content_hash) {
                if let Some(cached) =
                    store.get_file_facts(&adapter_name, &rel_path, &content_hash)?
                {
                    all_facts.insert((adapter_name.clone(), rel_path), cached);
                    reused_files += 1;
                    continue;
                }
            }

            let input = FileInput {
                path: rel_path.clone(),
                content,
                content_hash,
            };

            match adapter.extract_file(project_root, &input) {
                Ok(facts) => {
                    all_facts.insert((adapter_name.clone(), rel_path), facts.clone());
                    upserted_facts.push(facts);
                    updated_files += 1;
                }
                Err(err) => {
                    io_or_extract_diags.push(ScanDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        adapter: adapter_name.clone(),
                        path: Some(rel_path),
                        message: err.to_string(),
                    });
                }
            }
        }

        for cached_path in cached_hashes.keys() {
            if !seen_paths.contains(cached_path) {
                removed_owned.push((adapter_name.clone(), cached_path.clone()));
            }
        }
    }

    // Evict cached facts from adapters that no longer match this project root
    // (for example, after deleting the last frontend file when no package.json exists).
    let active_names: BTreeSet<&str> = active.iter().map(|a| a.name()).collect();
    for adapter in &adapters {
        let adapter_name = adapter.name();
        if active_names.contains(adapter_name) {
            continue;
        }
        let stale_hashes = store.list_cached_hashes(adapter_name)?;
        for cached_path in stale_hashes.keys() {
            removed_owned.push((adapter_name.to_string(), cached_path.clone()));
        }
    }

    let has_post_rules = !config.domains.is_empty() || !config.boundaries.is_empty();
    if !cache_invalidated && updated_files == 0 && removed_owned.is_empty() && !has_post_rules {
        let graph = store.load_graph()?;
        let mut diagnostics = io_or_extract_diags;
        diagnostics.extend(store.load_diagnostics()?);
        return Ok(WorkspaceScanResult {
            graph,
            diagnostics,
            cache_path,
            from_cache: false,
            updated_files: 0,
            removed_files: 0,
            reused_files,
        });
    }

    let mut ordered_facts: Vec<FileFacts> = all_facts.into_values().collect();
    if !config.domains.is_empty() {
        for fact in &mut ordered_facts {
            apply_domain_rules(&mut fact.nodes, &config.domains);
        }
    }

    let mut diagnostics: Vec<ScanDiagnostic> = io_or_extract_diags;
    for fact in &ordered_facts {
        diagnostics.extend(fact.diagnostics.clone());
    }

    let mut graph = ArchGraph::new();
    for adapter in &active {
        diagnostics.extend(adapter.resolve(&ordered_facts, &mut graph));
    }
    let linkers = default_linkers();
    for linker in &linkers {
        diagnostics.extend(linker.link(&ordered_facts, &mut graph));
    }
    diagnostics.extend(evaluate_boundaries(&graph, &config.boundaries));

    let removed_refs: Vec<(&str, &str)> = removed_owned
        .iter()
        .map(|(a, p)| (a.as_str(), p.as_str()))
        .collect();

    store.apply_incremental(&IncrementalUpdate {
        upserted_facts: &upserted_facts,
        removed_files: &removed_refs,
        resolved_graph: &graph,
        diagnostics: &diagnostics,
    })?;

    Ok(WorkspaceScanResult {
        graph,
        diagnostics,
        cache_path,
        from_cache: false,
        updated_files,
        removed_files: removed_owned.len(),
        reused_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock drift")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "archseam-workspace-{prefix}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn write(&self, rel: &str, content: &str) {
            let target = self.0.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).expect("create parent");
            }
            fs::write(target, content).expect("write file");
        }

        fn remove(&self, rel: &str) {
            fs::remove_file(self.0.join(rel)).expect("remove file");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn no_scan_fails_when_cache_missing() {
        let dir = TempDir::new("missing-cache");
        let cache = dir.0.join("missing.db");
        let err = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: true,
                force_full: false,
                cache_path: Some(cache),
            },
        )
        .expect_err("expected cache missing error");
        assert!(matches!(err, ScanError::Store(_)));
    }

    #[test]
    fn scan_workspace_reuses_unchanged_files_and_supports_no_scan() {
        let dir = TempDir::new("reuse");
        dir.write("artisan", "<?php\n");
        dir.write(
            "app/Models/Order.php",
            "<?php\nnamespace App\\Models;\nclass Order {}\n",
        );
        let cache = dir.0.join("graph.db");

        let first = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: false,
                force_full: false,
                cache_path: Some(cache.clone()),
            },
        )
        .expect("initial scan");
        assert!(!first.from_cache);
        assert!(first.updated_files >= 1);
        assert_eq!(first.reused_files, 0);

        let second = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: false,
                force_full: false,
                cache_path: Some(cache.clone()),
            },
        )
        .expect("incremental no-change scan");
        assert_eq!(second.updated_files, 0);
        assert_eq!(second.removed_files, 0);
        assert_eq!(second.reused_files, first.updated_files);

        let cached = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: true,
                force_full: false,
                cache_path: Some(cache),
            },
        )
        .expect("no-scan load");
        assert!(cached.from_cache);
        assert_eq!(cached.graph.node_count(), first.graph.node_count());
        assert_eq!(cached.graph.edge_count(), first.graph.edge_count());
    }

    #[test]
    fn scan_workspace_returns_unsupported_for_empty_dir() {
        let dir = TempDir::new("unsupported");
        let cache = dir.0.join("graph.db");
        let err = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: false,
                force_full: false,
                cache_path: Some(cache.clone()),
            },
        )
        .expect_err("expected unsupported project error");
        assert!(matches!(err, ScanError::UnsupportedProject { .. }));
        assert!(!cache.exists());
    }

    #[test]
    fn watch_paths_returns_existing_adapter_dirs() {
        let empty = TempDir::new("watch-empty");
        assert_eq!(watch_paths(&empty.0), vec![empty.0.clone()]);

        let project = TempDir::new("watch-project");
        project.write("artisan", "<?php\n");
        project.write("package.json", "{}\n");
        project.write("app/Models/Order.php", "<?php\n");
        project.write("routes/web.php", "<?php\n");
        project.write("src/index.ts", "export {};\n");

        let paths = watch_paths(&project.0);
        assert_eq!(
            paths,
            vec![
                project.0.join("app"),
                project.0.join("routes"),
                project.0.join("src"),
            ]
        );
    }

    #[test]
    fn scan_workspace_skips_sqlite_rewrites_on_noop_scan_and_invalidates_on_version_change() {
        let dir = TempDir::new("noop-rewrite");
        dir.write("artisan", "<?php\n");
        dir.write(
            "app/Models/Order.php",
            "<?php\nnamespace App\\Models;\nclass Order {}\n",
        );
        let cache = dir.0.join("graph.db");

        let first = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: false,
                force_full: false,
                cache_path: Some(cache.clone()),
            },
        )
        .expect("initial scan");
        assert_eq!(first.updated_files, 1);

        // Install a SQLite trigger counter table to detect any writes to nodes/edges/diagnostics.
        let conn = rusqlite::Connection::open(&cache).expect("open sqlite cache");
        conn.execute_batch(
            "CREATE TABLE _write_log (tbl TEXT NOT NULL);
             CREATE TRIGGER _trg_nodes_del AFTER DELETE ON nodes BEGIN
                 INSERT INTO _write_log (tbl) VALUES ('nodes');
             END;
             CREATE TRIGGER _trg_nodes_ins AFTER INSERT ON nodes BEGIN
                 INSERT INTO _write_log (tbl) VALUES ('nodes');
             END;
             CREATE TRIGGER _trg_edges_del AFTER DELETE ON edges BEGIN
                 INSERT INTO _write_log (tbl) VALUES ('edges');
             END;
             CREATE TRIGGER _trg_edges_ins AFTER INSERT ON edges BEGIN
                 INSERT INTO _write_log (tbl) VALUES ('edges');
             END;
             CREATE TRIGGER _trg_diags_del AFTER DELETE ON diagnostics BEGIN
                 INSERT INTO _write_log (tbl) VALUES ('diagnostics');
             END;
             CREATE TRIGGER _trg_diags_ins AFTER INSERT ON diagnostics BEGIN
                 INSERT INTO _write_log (tbl) VALUES ('diagnostics');
             END;",
        )
        .expect("install triggers");

        let second = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: false,
                force_full: false,
                cache_path: Some(cache.clone()),
            },
        )
        .expect("no-op incremental scan");
        assert_eq!(second.updated_files, 0);
        assert_eq!(second.removed_files, 0);
        assert_eq!(second.reused_files, 1);
        assert_eq!(second.graph.node_count(), first.graph.node_count());

        let write_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM _write_log", [], |row| row.get(0))
            .expect("query write log");
        assert_eq!(
            write_count, 0,
            "no-op scan must not rewrite nodes, edges, or diagnostics"
        );

        // Simulate an extractor cache version bump in SQLite metadata.
        conn.execute(
            "UPDATE meta SET value = '0-old' WHERE key = 'extractor_version'",
            [],
        )
        .expect("set old extractor_version");

        let third = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: false,
                force_full: false,
                cache_path: Some(cache.clone()),
            },
        )
        .expect("rescan after extractor version bump");
        assert_eq!(third.updated_files, 1);
        assert_eq!(third.reused_files, 0);
        assert!(third.graph.node("class:App\\Models\\Order").is_some());

        let stored_version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'extractor_version'",
                [],
                |row| row.get(0),
            )
            .expect("query updated extractor_version");
        assert_eq!(stored_version, EXTRACTOR_CACHE_VERSION);

        let write_count_after_bump: i64 = conn
            .query_row("SELECT COUNT(*) FROM _write_log", [], |row| row.get(0))
            .expect("query write log after bump");
        assert!(
            write_count_after_bump > 0,
            "version bump should trigger cache invalidation and rewrite"
        );
    }

    #[test]
    fn scan_workspace_handles_force_full_and_removed_files() {
        let dir = TempDir::new("incremental-remove");
        dir.write("artisan", "<?php\n");
        dir.write(
            "app/Models/Order.php",
            "<?php\nnamespace App\\Models;\nclass Order {}\n",
        );
        dir.write(
            "app/Models/Invoice.php",
            "<?php\nnamespace App\\Models;\nclass Invoice {}\n",
        );
        let cache = dir.0.join("graph.db");

        let initial = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: false,
                force_full: false,
                cache_path: Some(cache.clone()),
            },
        )
        .expect("initial scan");
        assert_eq!(initial.updated_files, 2);

        let forced = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: false,
                force_full: true,
                cache_path: Some(cache.clone()),
            },
        )
        .expect("force full scan");
        assert_eq!(forced.updated_files, 2);
        assert_eq!(forced.reused_files, 0);

        dir.remove("app/Models/Invoice.php");
        let after_delete = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: false,
                force_full: false,
                cache_path: Some(cache),
            },
        )
        .expect("scan after delete");
        assert_eq!(after_delete.updated_files, 0);
        assert_eq!(after_delete.reused_files, 1);
        assert_eq!(after_delete.removed_files, 1);
        assert!(after_delete
            .graph
            .node("class:App\\Models\\Order")
            .is_some());
        assert!(after_delete
            .graph
            .node("class:App\\Models\\Invoice")
            .is_none());
    }

    #[test]
    fn scan_workspace_applies_archseam_toml_include_exclude_domains_and_boundaries() {
        let dir = TempDir::new("archseam-toml");
        dir.write("artisan", "<?php\n");
        dir.write(
            "archseam.toml",
            r#"
[scan]
include = ["modules"]
exclude = ["app/Legacy/**"]

[[domains]]
prefix = "modules/Billing/"
name = "Billing"

[[domains]]
prefix = "app/Models/"
name = "Core"

[[boundaries]]
name = "billing-no-core"
from = "domain:billing"
to = "domain:core"
"#,
        );
        dir.write(
            "app/Models/User.php",
            "<?php\nnamespace App\\Models;\nclass User {}\n",
        );
        dir.write(
            "app/Legacy/OldModel.php",
            "<?php\nnamespace App\\Legacy;\nclass OldModel {}\n",
        );
        dir.write(
            "modules/Billing/InvoiceController.php",
            r#"<?php
namespace Modules\Billing;
use App\Models\User;
class InvoiceController {
    public function show(User $user): void {}
}
"#,
        );

        let cache = dir.0.join("graph.db");
        let result = scan_workspace(
            &dir.0,
            &WorkspaceScanOptions {
                no_scan: false,
                force_full: false,
                cache_path: Some(cache),
            },
        )
        .expect("scan with archseam.toml");

        // Legacy file excluded.
        assert!(result.graph.node("class:App\\Legacy\\OldModel").is_none());

        // Extra included file discovered and domain overridden.
        let invoice = result
            .graph
            .node("class:Modules\\Billing\\InvoiceController")
            .expect("included billing controller");
        assert_eq!(invoice.domain.as_deref(), Some("Billing"));

        let user = result
            .graph
            .node("class:App\\Models\\User")
            .expect("user model");
        assert_eq!(user.domain.as_deref(), Some("Core"));

        // Boundary diagnostic emitted.
        assert!(
            result.diagnostics.iter().any(|d| {
                d.adapter == "config"
                    && d.severity == DiagnosticSeverity::Warning
                    && d.message.contains("billing-no-core")
            }),
            "expected boundary warning, got: {:?}",
            result.diagnostics
        );
    }
}
