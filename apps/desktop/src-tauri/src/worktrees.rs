use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

/// Metadata for a discovered sibling Git worktree returned to the desktop UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeInfo {
    pub path: String,
    pub branch: Option<String>,
    pub is_current: bool,
    pub is_main: bool,
    pub dirty_count: usize,
    pub is_bare: bool,
    pub is_detached: bool,
}

/// Raw parsed entry from `git worktree list --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedWorktree {
    pub path: PathBuf,
    pub branch: Option<String>,
    pub is_bare: bool,
    pub is_detached: bool,
}

/// Parses the output of `git worktree list --porcelain` into deterministic entries.
pub fn parse_worktree_porcelain(output: &str) -> Vec<ParsedWorktree> {
    let mut entries = Vec::new();
    let mut current: Option<ParsedWorktree> = None;

    for raw_line in output.lines() {
        let line = raw_line.trim_end();
        if line.is_empty() {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            continue;
        }

        if let Some(path_str) = line.strip_prefix("worktree ") {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            let trimmed = path_str.trim();
            if !trimmed.is_empty() {
                current = Some(ParsedWorktree {
                    path: PathBuf::from(trimmed),
                    branch: None,
                    is_bare: false,
                    is_detached: false,
                });
            }
            continue;
        }

        let Some(entry) = current.as_mut() else {
            continue;
        };

        if let Some(branch_ref) = line.strip_prefix("branch ") {
            let trimmed = branch_ref.trim();
            if !trimmed.is_empty() {
                let short = trimmed.strip_prefix("refs/heads/").unwrap_or(trimmed);
                entry.branch = Some(short.to_string());
            }
        } else if line == "detached" {
            entry.is_detached = true;
        } else if line == "bare" {
            entry.is_bare = true;
        }
    }

    if let Some(entry) = current.take() {
        entries.push(entry);
    }

    entries
}

fn run_git_porcelain(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("failed to run git: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("git exited with status {}", output.status)
        } else {
            stderr
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn is_not_git_repo_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("not a git repository")
}

/// Resolves the canonical `git rev-parse --git-common-dir` path for `dir`.
///
/// Relative paths emitted by Git are resolved against `dir` before canonicalizing.
pub fn resolve_git_common_dir(dir: &Path) -> Result<PathBuf, String> {
    let canonical_dir = fs::canonicalize(dir).map_err(|err| {
        format!(
            "failed to canonicalize directory {}: {err}",
            dir.display()
        )
    })?;
    if !canonical_dir.is_dir() {
        return Err(format!(
            "path is not a directory: {}",
            canonical_dir.display()
        ));
    }

    let raw = run_git_porcelain(&canonical_dir, &["rev-parse", "--git-common-dir"])?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("git rev-parse --git-common-dir returned empty output".to_string());
    }

    let raw_path = Path::new(trimmed);
    let resolved = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        canonical_dir.join(raw_path)
    };

    fs::canonicalize(&resolved).map_err(|err| {
        format!(
            "failed to canonicalize git common dir {}: {err}",
            resolved.display()
        )
    })
}

/// Counts modified, staged, or untracked entries reported by `git status --porcelain`.
pub fn count_dirty_files(dir: &Path) -> usize {
    let Ok(stdout) = run_git_porcelain(dir, &["status", "--porcelain"]) else {
        return 0;
    };
    stdout.lines().filter(|line| !line.trim().is_empty()).count()
}

/// Lists non-bare, existing sibling worktrees for the Git repository containing `active_root`.
///
/// Returns an empty list if `active_root` is not inside a Git repository.
pub fn list_sibling_worktrees(active_root: &Path) -> Result<Vec<WorktreeInfo>, String> {
    let canonical_active = fs::canonicalize(active_root).map_err(|err| {
        format!(
            "failed to canonicalize active workspace {}: {err}",
            active_root.display()
        )
    })?;
    if !canonical_active.is_dir() {
        return Err(format!(
            "active workspace is not a directory: {}",
            canonical_active.display()
        ));
    }

    let active_common_dir = match resolve_git_common_dir(&canonical_active) {
        Ok(path) => path,
        Err(err) if is_not_git_repo_error(&err) => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };

    let porcelain = run_git_porcelain(&canonical_active, &["worktree", "list", "--porcelain"])?;
    let parsed = parse_worktree_porcelain(&porcelain);

    let mut worktrees = Vec::new();
    for (idx, entry) in parsed.into_iter().enumerate() {
        if entry.is_bare || !entry.path.is_dir() {
            continue;
        }
        let Ok(canonical_entry) = fs::canonicalize(&entry.path) else {
            continue;
        };
        if !canonical_entry.is_dir() {
            continue;
        }
        // Defense in depth: confirm every listed worktree shares the active repo's common dir.
        let Ok(entry_common_dir) = resolve_git_common_dir(&canonical_entry) else {
            continue;
        };
        if entry_common_dir != active_common_dir {
            continue;
        }

        let is_current = canonical_entry == canonical_active;
        let is_main = idx == 0;
        let dirty_count = count_dirty_files(&canonical_entry);

        worktrees.push(WorktreeInfo {
            path: canonical_entry.to_string_lossy().into_owned(),
            branch: entry.branch,
            is_current,
            is_main,
            dirty_count,
            is_bare: false,
            is_detached: entry.is_detached,
        });
    }

    Ok(worktrees)
}

/// Verifies that `target_path` is a canonicalized, non-bare sibling worktree of `active_root`
/// listed by `git worktree list --porcelain` and sharing the exact canonical `git-common-dir`.
pub fn verify_sibling_worktree(active_root: &Path, target_path: &Path) -> Result<PathBuf, String> {
    let canonical_active = fs::canonicalize(active_root).map_err(|err| {
        format!(
            "failed to canonicalize active workspace {}: {err}",
            active_root.display()
        )
    })?;
    if !canonical_active.is_dir() {
        return Err(format!(
            "active workspace is not a directory: {}",
            canonical_active.display()
        ));
    }

    let canonical_target = fs::canonicalize(target_path).map_err(|err| {
        format!(
            "failed to canonicalize target worktree {}: {err}",
            target_path.display()
        )
    })?;
    if !canonical_target.is_dir() {
        return Err(format!(
            "target worktree is not a directory: {}",
            canonical_target.display()
        ));
    }

    let porcelain = run_git_porcelain(&canonical_active, &["worktree", "list", "--porcelain"])?;
    let parsed = parse_worktree_porcelain(&porcelain);

    let in_allowlist = parsed.iter().any(|entry| {
        if entry.is_bare {
            return false;
        }
        fs::canonicalize(&entry.path)
            .map(|p| p == canonical_target)
            .unwrap_or(false)
    });

    if !in_allowlist {
        return Err(format!(
            "target path is not a registered sibling worktree of the active repository: {}",
            canonical_target.display()
        ));
    }

    let active_common_dir = resolve_git_common_dir(&canonical_active)?;
    let target_common_dir = resolve_git_common_dir(&canonical_target)?;
    if active_common_dir != target_common_dir {
        return Err(format!(
            "target worktree does not share the active repository's git common dir: {}",
            canonical_target.display()
        ));
    }

    Ok(canonical_target)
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
                "archseam-worktrees-{prefix}-{}-{nanos}",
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

    fn run_git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(dir)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed in {}: {}",
            dir.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn init_repo(dir: &Path) {
        run_git(dir, &["init", "-b", "main"]);
        run_git(dir, &["config", "user.email", "test@example.com"]);
        run_git(dir, &["config", "user.name", "Test User"]);
        fs::write(dir.join("README.md"), "# demo\n").expect("write README");
        run_git(dir, &["add", "."]);
        run_git(dir, &["commit", "-m", "init"]);
    }

    #[test]
    fn parse_worktree_porcelain_handles_normal_detached_bare_and_eof() {
        let sample = "\
worktree /repo/main
HEAD 1111111111111111111111111111111111111111
branch refs/heads/main

worktree /repo/bare.git
HEAD 0000000000000000000000000000000000000000
bare

worktree /repo/wt-feature
HEAD 2222222222222222222222222222222222222222
branch refs/heads/feat/worktree-switcher

worktree /repo/wt-detached
HEAD 3333333333333333333333333333333333333333
detached";

        let parsed = parse_worktree_porcelain(sample);
        assert_eq!(parsed.len(), 4);

        assert_eq!(parsed[0].path, PathBuf::from("/repo/main"));
        assert_eq!(parsed[0].branch.as_deref(), Some("main"));
        assert!(!parsed[0].is_bare);
        assert!(!parsed[0].is_detached);

        assert_eq!(parsed[1].path, PathBuf::from("/repo/bare.git"));
        assert_eq!(parsed[1].branch, None);
        assert!(parsed[1].is_bare);
        assert!(!parsed[1].is_detached);

        assert_eq!(parsed[2].path, PathBuf::from("/repo/wt-feature"));
        assert_eq!(parsed[2].branch.as_deref(), Some("feat/worktree-switcher"));
        assert!(!parsed[2].is_bare);
        assert!(!parsed[2].is_detached);

        assert_eq!(parsed[3].path, PathBuf::from("/repo/wt-detached"));
        assert_eq!(parsed[3].branch, None);
        assert!(!parsed[3].is_bare);
        assert!(parsed[3].is_detached);
    }

    #[test]
    fn parse_worktree_porcelain_handles_empty_and_crlf_input() {
        assert!(parse_worktree_porcelain("").is_empty());
        assert!(parse_worktree_porcelain("\n  \n").is_empty());

        let crlf = "worktree /repo/a\r\nbranch refs/heads/main\r\n\r\nworktree /repo/b\r\ndetached\r\n";
        let parsed = parse_worktree_porcelain(crlf);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].branch.as_deref(), Some("main"));
        assert!(parsed[1].is_detached);
    }

    #[test]
    fn list_and_verify_sibling_worktrees_in_real_git_repo() {
        let root = TempDir::new("real-repo");
        let main_repo = root.0.join("main-repo");
        let linked_wt = root.0.join("wt-feat");
        let unrelated_repo = root.0.join("other-repo");
        let plain_dir = root.0.join("plain-dir");

        fs::create_dir_all(&main_repo).expect("create main repo dir");
        fs::create_dir_all(&unrelated_repo).expect("create other repo dir");
        fs::create_dir_all(&plain_dir).expect("create plain dir");

        init_repo(&main_repo);
        init_repo(&unrelated_repo);

        run_git(
            &main_repo,
            &[
                "worktree",
                "add",
                "-b",
                "feat/alpha",
                &linked_wt.to_string_lossy(),
            ],
        );

        // Make linked worktree dirty with one untracked file and one modified file.
        fs::write(linked_wt.join("dirty.txt"), "changes\n").expect("write dirty file");
        fs::write(linked_wt.join("README.md"), "# changed\n").expect("modify README");

        let canonical_main = fs::canonicalize(&main_repo).expect("canonical main");
        let canonical_wt = fs::canonicalize(&linked_wt).expect("canonical wt");

        let list = list_sibling_worktrees(&main_repo).expect("list worktrees");
        assert_eq!(list.len(), 2);

        let main_entry = list.iter().find(|w| w.is_main).expect("main entry");
        assert_eq!(PathBuf::from(&main_entry.path), canonical_main);
        assert_eq!(main_entry.branch.as_deref(), Some("main"));
        assert!(main_entry.is_current);
        assert_eq!(main_entry.dirty_count, 0);

        let wt_entry = list.iter().find(|w| !w.is_main).expect("wt entry");
        assert_eq!(PathBuf::from(&wt_entry.path), canonical_wt);
        assert_eq!(wt_entry.branch.as_deref(), Some("feat/alpha"));
        assert!(!wt_entry.is_current);
        assert_eq!(wt_entry.dirty_count, 2);

        // Common git dir resolves identically from both main and linked worktree.
        let main_common = resolve_git_common_dir(&main_repo).expect("main common dir");
        let wt_common = resolve_git_common_dir(&linked_wt).expect("wt common dir");
        assert_eq!(main_common, wt_common);

        // Verification allows sibling worktree and rejects unrelated repo / plain dir.
        let verified = verify_sibling_worktree(&main_repo, &linked_wt).expect("verify sibling");
        assert_eq!(verified, canonical_wt);

        // Switching from linked worktree back to main also verifies cleanly.
        let back_to_main =
            verify_sibling_worktree(&linked_wt, &main_repo).expect("verify back to main");
        assert_eq!(back_to_main, canonical_main);

        assert!(verify_sibling_worktree(&main_repo, &unrelated_repo).is_err());
        assert!(verify_sibling_worktree(&main_repo, &plain_dir).is_err());

        // Listing on a non-git directory returns empty cleanly.
        assert!(list_sibling_worktrees(&plain_dir)
            .expect("plain dir list")
            .is_empty());
    }
}
