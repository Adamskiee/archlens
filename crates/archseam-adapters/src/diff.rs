use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use archseam_core::{
    parse_git_name_status_z, validate_git_ref, ArchGraph, DeletedNodeInfo, DiffMode, DiffOptions,
    FileChangeStatus, GitDiffError, GitDiffOverlay, GitDiffOverlaySummary, GraphDiff,
    ScanDiagnostic, StructuralAlert, DEFAULT_MAX_DEPTH,
};

use crate::{scan_workspace, ScanError, WorkspaceScanOptions};

static NEXT_WORKTREE_ID: AtomicU64 = AtomicU64::new(0);

/// Result of semantically comparing the current workspace graph against a Git base ref.
#[derive(Debug, Clone)]
pub struct WorkspaceDiffResult {
    pub base_ref: String,
    pub diff: GraphDiff,
    pub alerts: Vec<StructuralAlert>,
    pub base_diagnostics: Vec<ScanDiagnostic>,
}

/// Result of semantically comparing two Git refs without modifying the active workspace.
#[derive(Debug, Clone)]
pub struct RefToRefDiffResult {
    pub base_ref: String,
    pub head_ref: String,
    pub merge_base: String,
    pub head_graph: ArchGraph,
    pub diff: GraphDiff,
    pub alerts: Vec<StructuralAlert>,
    pub overlay: GitDiffOverlay,
    pub base_diagnostics: Vec<ScanDiagnostic>,
    pub head_diagnostics: Vec<ScanDiagnostic>,
}

/// Errors produced when computing a semantic diff against a Git base ref.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceDiffError {
    Git(GitDiffError),
    Scan(ScanError),
    Io(String),
}

impl fmt::Display for WorkspaceDiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorkspaceDiffError::Git(err) => write!(f, "{err}"),
            WorkspaceDiffError::Scan(err) => write!(f, "base scan failed: {err}"),
            WorkspaceDiffError::Io(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl std::error::Error for WorkspaceDiffError {}

impl From<GitDiffError> for WorkspaceDiffError {
    fn from(err: GitDiffError) -> Self {
        WorkspaceDiffError::Git(err)
    }
}

impl From<ScanError> for WorkspaceDiffError {
    fn from(err: ScanError) -> Self {
        WorkspaceDiffError::Scan(err)
    }
}

/// RAII guard managing a detached temporary Git worktree and its isolated cache directory.
///
/// Guarantees cleanup on both normal return and error unwinding via `git worktree remove --force`,
/// falling back to `std::fs::remove_dir_all` and `git worktree prune` if removal fails.
struct WorktreeGuard {
    repo_root: PathBuf,
    temp_root: PathBuf,
    worktree_path: PathBuf,
    worktree_created: bool,
}

impl WorktreeGuard {
    fn create(repo_root: &Path, git_ref: &str) -> Result<Self, WorkspaceDiffError> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = NEXT_WORKTREE_ID.fetch_add(1, Ordering::Relaxed);
        let temp_root = std::env::temp_dir().join(format!(
            "archseam-diff-wt-{}-{nanos}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&temp_root)
            .map_err(|err| WorkspaceDiffError::Io(format!("create temp dir: {err}")))?;

        let worktree_path = temp_root.join("worktree");
        let mut guard = Self {
            repo_root: repo_root.to_path_buf(),
            temp_root,
            worktree_path,
            worktree_created: false,
        };

        let output = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .args(["worktree", "add", "--detach"])
            .arg(&guard.worktree_path)
            .arg(git_ref)
            .output()
            .map_err(|err| {
                if err.kind() == std::io::ErrorKind::NotFound {
                    WorkspaceDiffError::Git(GitDiffError::GitUnavailable(
                        "`git` executable not found on PATH".to_string(),
                    ))
                } else {
                    WorkspaceDiffError::Git(GitDiffError::CommandFailed(err.to_string()))
                }
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if stderr.to_lowercase().contains("not a git repository") {
                return Err(WorkspaceDiffError::Git(GitDiffError::NotARepository(
                    stderr,
                )));
            }
            return Err(WorkspaceDiffError::Git(GitDiffError::CommandFailed(
                if stderr.is_empty() {
                    format!("exit status {}", output.status)
                } else {
                    stderr
                },
            )));
        }

        guard.worktree_created = true;
        Ok(guard)
    }

    fn worktree_path(&self) -> &Path {
        &self.worktree_path
    }

    fn cache_path(&self) -> PathBuf {
        self.temp_root.join("base-graph.db")
    }
}

impl Drop for WorktreeGuard {
    fn drop(&mut self) {
        let mut needs_prune = false;
        if self.worktree_created {
            let status = Command::new("git")
                .arg("-C")
                .arg(&self.repo_root)
                .args(["worktree", "remove", "--force"])
                .arg(&self.worktree_path)
                .output();
            match status {
                Ok(out) if out.status.success() => {}
                _ => needs_prune = true,
            }
        }

        if self.temp_root.exists() {
            let _ = fs::remove_dir_all(&self.temp_root);
        }

        if needs_prune {
            let _ = Command::new("git")
                .arg("-C")
                .arg(&self.repo_root)
                .args(["worktree", "prune"])
                .output();
        }
    }
}

fn run_git(repo_root: &Path, args: &[&str]) -> Result<Vec<u8>, GitDiffError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(args)
        .output()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                GitDiffError::GitUnavailable("`git` executable not found on PATH".to_string())
            } else {
                GitDiffError::CommandFailed(err.to_string())
            }
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.to_lowercase().contains("not a git repository") {
            return Err(GitDiffError::NotARepository(stderr));
        }
        return Err(GitDiffError::CommandFailed(if stderr.is_empty() {
            format!("exit status {}", output.status)
        } else {
            stderr
        }));
    }

    Ok(output.stdout)
}

fn verify_commit_exists(repo_root: &Path, git_ref: &str) -> Result<(), GitDiffError> {
    let target = format!("{git_ref}^{{commit}}");
    run_git(
        repo_root,
        &["rev-parse", "--verify", "--end-of-options", &target],
    )?;
    Ok(())
}

fn resolve_merge_base_between(
    repo_root: &Path,
    base_ref: &str,
    head_ref: &str,
) -> Result<String, GitDiffError> {
    let stdout = run_git(
        repo_root,
        &["merge-base", "--end-of-options", base_ref, head_ref],
    )?;
    let hash = String::from_utf8_lossy(&stdout).trim().to_string();
    if hash.is_empty() {
        return Err(GitDiffError::CommandFailed(format!(
            "git merge-base returned empty output for '{base_ref}' and '{head_ref}'"
        )));
    }
    Ok(hash)
}

fn build_ref_to_ref_overlay(
    base_ref: String,
    merge_base: String,
    changed_files: BTreeMap<String, FileChangeStatus>,
    diff: &GraphDiff,
    head_graph: &ArchGraph,
) -> GitDiffOverlay {
    let added_set: BTreeSet<String> = diff.nodes.added.iter().map(|n| n.id.clone()).collect();
    let modified_set: BTreeSet<String> = diff.nodes.modified.iter().map(|n| n.id.clone()).collect();
    let added_node_ids: Vec<String> = added_set.iter().cloned().collect();
    let modified_node_ids: Vec<String> = modified_set.iter().cloned().collect();

    let changed_node_ids: BTreeSet<&str> = added_node_ids
        .iter()
        .chain(modified_node_ids.iter())
        .map(String::as_str)
        .collect();
    let target_refs: Vec<&str> = changed_node_ids.iter().copied().collect();
    let impacted_node_ids: Vec<String> = if target_refs.is_empty() {
        Vec::new()
    } else {
        head_graph
            .impact(&target_refs, DEFAULT_MAX_DEPTH)
            .into_values()
            .flatten()
            .map(|hit| hit.node_id)
            .filter(|id| !changed_node_ids.contains(id.as_str()))
            .collect::<BTreeSet<String>>()
            .into_iter()
            .collect()
    };

    let removed_files: Vec<String> = changed_files
        .iter()
        .filter_map(|(path, status)| {
            if *status == FileChangeStatus::Removed {
                Some(path.clone())
            } else {
                None
            }
        })
        .collect();

    let mut removed_nodes: Vec<_> = diff.nodes.removed.iter().collect();
    removed_nodes.sort_by(|a, b| a.id.cmp(&b.id));
    let deleted_node_ids: Vec<String> = removed_nodes.iter().map(|n| n.id.clone()).collect();
    let deleted_nodes: Vec<DeletedNodeInfo> = removed_nodes
        .iter()
        .map(|n| DeletedNodeInfo {
            id: n.id.clone(),
            file: n.file.clone().unwrap_or_default(),
            label: n.label.clone(),
            domain: n.domain.clone(),
        })
        .collect();

    let summary = GitDiffOverlaySummary {
        added_nodes: added_node_ids.len(),
        modified_nodes: modified_node_ids.len(),
        impacted_nodes: impacted_node_ids.len(),
        changed_files: changed_files.len(),
        removed_files: removed_files.len(),
        deleted_nodes: deleted_nodes.len(),
    };

    GitDiffOverlay {
        base_ref,
        diff_mode: DiffMode::MergeBase,
        merge_base: Some(merge_base),
        changed_files,
        added_node_ids,
        modified_node_ids,
        impacted_node_ids,
        removed_files,
        deleted_node_ids,
        deleted_nodes,
        node_diff_spans: BTreeMap::new(),
        summary,
    }
}

/// Checks out `merge-base(base_ref, head_ref)` and `head_ref` into detached temporary Git
/// worktrees, scans both into isolated SQLite caches, and computes their semantic [`GraphDiff`],
/// structural alerts, and [`GitDiffOverlay`].
///
/// The active working tree, current branch, index, and uncommitted files are never modified.
/// Both temporary worktrees and cache directories are always removed on return or error.
pub fn diff_ref_against_ref(
    repo_root: &Path,
    base_ref: &str,
    head_ref: &str,
    options: DiffOptions,
) -> Result<RefToRefDiffResult, WorkspaceDiffError> {
    let valid_base_ref = validate_git_ref(base_ref)?;
    let valid_head_ref = validate_git_ref(head_ref)?;
    verify_commit_exists(repo_root, &valid_base_ref)?;
    verify_commit_exists(repo_root, &valid_head_ref)?;

    let merge_base = resolve_merge_base_between(repo_root, &valid_base_ref, &valid_head_ref)?;
    let base_guard = WorktreeGuard::create(repo_root, &merge_base)?;
    let head_guard = WorktreeGuard::create(repo_root, &valid_head_ref)?;

    let base_result = scan_workspace(
        base_guard.worktree_path(),
        &WorkspaceScanOptions {
            no_scan: false,
            force_full: true,
            cache_path: Some(base_guard.cache_path()),
        },
    )?;
    let head_result = scan_workspace(
        head_guard.worktree_path(),
        &WorkspaceScanOptions {
            no_scan: false,
            force_full: true,
            cache_path: Some(head_guard.cache_path()),
        },
    )?;

    let diff = base_result.graph.diff(&head_result.graph, options);
    let alerts = base_result
        .graph
        .structural_alerts(&head_result.graph, &diff);

    let diff_bytes = run_git(
        repo_root,
        &[
            "diff",
            "--name-status",
            "-z",
            "--end-of-options",
            &merge_base,
            &valid_head_ref,
        ],
    )?;
    let changed_files = parse_git_name_status_z(&diff_bytes);
    let overlay = build_ref_to_ref_overlay(
        valid_base_ref.clone(),
        merge_base.clone(),
        changed_files,
        &diff,
        &head_result.graph,
    );

    Ok(RefToRefDiffResult {
        base_ref: valid_base_ref,
        head_ref: valid_head_ref,
        merge_base,
        head_graph: head_result.graph,
        diff,
        alerts,
        overlay,
        base_diagnostics: base_result.diagnostics,
        head_diagnostics: head_result.diagnostics,
    })
}

/// Checks out `base_ref` in a detached temporary Git worktree, scans it into an isolated
/// SQLite cache inside the temp directory, and computes the semantic [`GraphDiff`] against
/// `head_graph`.
///
/// The temporary worktree and cache directory are always removed on both success and error.
pub fn diff_workspace_against_ref(
    repo_root: &Path,
    head_graph: &ArchGraph,
    base_ref: &str,
    options: DiffOptions,
) -> Result<WorkspaceDiffResult, WorkspaceDiffError> {
    let valid_ref = validate_git_ref(base_ref)?;
    verify_commit_exists(repo_root, &valid_ref)?;

    let guard = WorktreeGuard::create(repo_root, &valid_ref)?;
    let base_result = scan_workspace(
        guard.worktree_path(),
        &WorkspaceScanOptions {
            no_scan: false,
            force_full: true,
            cache_path: Some(guard.cache_path()),
        },
    )?;

    let diff = base_result.graph.diff(head_graph, options);
    let alerts = base_result.graph.structural_alerts(head_graph, &diff);
    Ok(WorkspaceDiffResult {
        base_ref: valid_ref,
        diff,
        alerts,
        base_diagnostics: base_result.diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempRepo(PathBuf);

    impl TempRepo {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock drift")
                .as_nanos();
            let seq = NEXT_WORKTREE_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "archseam-adapters-diff-test-{prefix}-{}-{nanos}-{seq}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create repo dir");
            Self(path)
        }

        fn write(&self, rel: &str, content: &str) {
            let target = self.0.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).expect("create parent");
            }
            fs::write(target, content).expect("write file");
        }

        fn git(&self, args: &[&str]) -> String {
            let out = Command::new("git")
                .arg("-C")
                .arg(&self.0)
                .args(args)
                .output()
                .expect("run git");
            assert!(
                out.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).to_string()
        }

        fn init_commit(&self) {
            self.git(&["init", "-b", "main"]);
            self.git(&["config", "user.email", "test@example.com"]);
            self.git(&["config", "user.name", "Test User"]);
            self.git(&["add", "."]);
            self.git(&["commit", "-m", "initial"]);
        }
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn rejects_invalid_or_option_like_base_ref() {
        let repo = TempRepo::new("invalid-ref");
        let head = ArchGraph::new();
        for bad in ["", "   ", "--output=/tmp/x", "-n", "main HEAD"] {
            let err = diff_workspace_against_ref(&repo.0, &head, bad, DiffOptions::default())
                .expect_err("expected invalid ref error");
            assert!(matches!(
                err,
                WorkspaceDiffError::Git(GitDiffError::InvalidRef(_))
            ));
        }
    }

    #[test]
    fn worktree_guard_cleans_up_on_drop_and_error() {
        let repo = TempRepo::new("guard-cleanup");
        repo.write("README.md", "empty non-supported repo\n");
        repo.init_commit();

        let guard = WorktreeGuard::create(&repo.0, "HEAD").expect("create worktree");
        let temp_root = guard.temp_root.clone();
        let wt_path = guard.worktree_path().to_path_buf();
        assert!(temp_root.exists());
        assert!(wt_path.exists());
        assert_eq!(
            repo.git(&["worktree", "list", "--porcelain"])
                .matches("worktree ")
                .count(),
            2
        );

        drop(guard);

        assert!(!wt_path.exists(), "worktree dir must be removed on drop");
        assert!(!temp_root.exists(), "temp root must be removed on drop");
        assert_eq!(
            repo.git(&["worktree", "list", "--porcelain"])
                .matches("worktree ")
                .count(),
            1
        );
    }

    #[test]
    fn diff_cleans_up_worktree_when_base_scan_fails() {
        let repo = TempRepo::new("scan-fail-cleanup");
        repo.write("README.md", "unsupported commit\n");
        repo.init_commit();

        let head = ArchGraph::new();
        let err = diff_workspace_against_ref(&repo.0, &head, "HEAD", DiffOptions::default())
            .expect_err("expected unsupported project error on base scan");
        assert!(matches!(
            err,
            WorkspaceDiffError::Scan(ScanError::UnsupportedProject { .. })
        ));
        assert_eq!(
            repo.git(&["worktree", "list", "--porcelain"])
                .matches("worktree ")
                .count(),
            1
        );
    }

    #[test]
    fn diff_ref_against_ref_preserves_working_tree_and_detects_changes() {
        let repo = TempRepo::new("ref-to-ref");
        repo.write("artisan", "#!/usr/bin/env php\n");
        repo.write("README.md", "# Demo\n");
        repo.write(
            "app/Services/OrderService.php",
            r#"<?php
namespace App\Services;

use Illuminate\Support\Facades\DB;

class OrderService
{
    public function place(): void
    {
        DB::transaction(function () {
            return true;
        });
    }
}
"#,
        );
        repo.write(
            "app/Services/LegacyHelper.php",
            r#"<?php
namespace App\Services;

class LegacyHelper
{
    public function run(): void {}
}
"#,
        );
        repo.init_commit();

        repo.git(&["checkout", "-b", "pr-branch"]);
        repo.write(
            "app/Services/OrderService.php",
            r#"<?php
namespace App\Services;

class OrderService
{
    public function place(): void
    {
        return;
    }
}
"#,
        );
        fs::remove_file(repo.0.join("app/Services/LegacyHelper.php"))
            .expect("remove legacy helper");
        repo.write(
            "app/Services/NewService.php",
            r#"<?php
namespace App\Services;

class NewService
{
    public function execute(): void {}
}
"#,
        );
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-m", "pr changes"]);

        repo.git(&["checkout", "main"]);
        repo.write("README.md", "# Demo uncommitted edit\n");

        let result = diff_ref_against_ref(&repo.0, "main", "pr-branch", DiffOptions::default())
            .expect("diff_ref_against_ref succeeds");

        assert_eq!(result.base_ref, "main");
        assert_eq!(result.head_ref, "pr-branch");
        assert!(!result.merge_base.is_empty());
        assert!(result.diff.summary.added_nodes > 0);
        assert!(result.diff.summary.removed_nodes > 0);
        assert!(result.diff.summary.modified_nodes > 0);
        assert!(
            result
                .alerts
                .iter()
                .any(|a| a.kind == archseam_core::StructuralAlertKind::LostSignal),
            "expected a lost_signal alert, got: {:?}",
            result.alerts
        );
        assert!(!result.overlay.deleted_nodes.is_empty());
        assert!(!result.overlay.added_node_ids.is_empty());
        assert_eq!(result.overlay.diff_mode, DiffMode::MergeBase);
        assert_eq!(
            result.overlay.merge_base.as_deref(),
            Some(result.merge_base.as_str())
        );
        assert_eq!(
            repo.git(&["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
            "main"
        );
        assert!(
            repo.git(&["status", "--porcelain"]).contains("README.md"),
            "uncommitted README.md change must be preserved"
        );
        assert_eq!(
            repo.git(&["worktree", "list", "--porcelain"])
                .matches("worktree ")
                .count(),
            1
        );
    }
}
