use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use archseam_core::{
    validate_git_ref, ArchGraph, DiffOptions, GitDiffError, GraphDiff, ScanDiagnostic,
    StructuralAlert,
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

fn verify_commit_exists(repo_root: &Path, git_ref: &str) -> Result<(), GitDiffError> {
    let target = format!("{git_ref}^{{commit}}");
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["rev-parse", "--verify", "--end-of-options", &target])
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

    Ok(())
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
}
