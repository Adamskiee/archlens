use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::ArchGraph;

/// Classification of a repository file change reported by Git.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChangeStatus {
    Added,
    Modified,
    Removed,
}

/// Summary counters for a `GitDiffOverlay`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffOverlaySummary {
    pub added_nodes: usize,
    pub modified_nodes: usize,
    pub impacted_nodes: usize,
    pub changed_files: usize,
    pub removed_files: usize,
}

/// Architecture overlay mapping Git file changes against a base ref to graph nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffOverlay {
    pub base_ref: String,
    pub changed_files: BTreeMap<String, FileChangeStatus>,
    pub added_node_ids: Vec<String>,
    pub modified_node_ids: Vec<String>,
    pub impacted_node_ids: Vec<String>,
    pub removed_files: Vec<String>,
    pub summary: GitDiffOverlaySummary,
}

/// Errors produced when validating refs or invoking Git for diff overlay computation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitDiffError {
    InvalidRef(String),
    GitUnavailable(String),
    NotARepository(String),
    CommandFailed(String),
}

impl fmt::Display for GitDiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitDiffError::InvalidRef(msg) => write!(f, "invalid git ref: {msg}"),
            GitDiffError::GitUnavailable(msg) => write!(f, "git is unavailable: {msg}"),
            GitDiffError::NotARepository(msg) => write!(f, "not a git repository: {msg}"),
            GitDiffError::CommandFailed(msg) => write!(f, "git command failed: {msg}"),
        }
    }
}

impl std::error::Error for GitDiffError {}

/// Normalizes a relative file path to canonical POSIX format for cross-platform matching.
pub fn normalize_posix_rel_path(path: &str) -> String {
    let mut normalized = path.replace('\\', "/");
    while let Some(stripped) = normalized.strip_prefix("./") {
        normalized = stripped.to_string();
    }

    let mut collapsed = String::with_capacity(normalized.len());
    let mut prev_slash = false;
    for ch in normalized.chars() {
        if ch == '/' {
            if !prev_slash {
                collapsed.push('/');
            }
            prev_slash = true;
        } else {
            collapsed.push(ch);
            prev_slash = false;
        }
    }

    collapsed.trim_end_matches('/').to_string()
}

/// Validates a user-supplied Git base ref to reject empty inputs and option/flag injection.
pub fn validate_git_ref(base_ref: &str) -> Result<String, GitDiffError> {
    if base_ref.chars().any(|ch| ch.is_control()) {
        return Err(GitDiffError::InvalidRef(
            "base ref must not contain control characters".to_string(),
        ));
    }
    let trimmed = base_ref.trim();
    if trimmed.is_empty() {
        return Err(GitDiffError::InvalidRef(
            "base ref must not be empty".to_string(),
        ));
    }
    if trimmed.starts_with('-') {
        return Err(GitDiffError::InvalidRef(
            "base ref must not start with '-'".to_string(),
        ));
    }
    if trimmed.chars().any(|ch| ch.is_ascii_whitespace()) {
        return Err(GitDiffError::InvalidRef(
            "base ref must not contain whitespace".to_string(),
        ));
    }
    Ok(trimmed.to_string())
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

/// Resolves the default comparison ref (`main`, then `origin/main`, then `HEAD`).
pub fn resolve_default_base_ref(repo_root: &Path) -> Result<String, GitDiffError> {
    for candidate in ["main", "origin/main", "HEAD"] {
        match verify_commit_exists(repo_root, candidate) {
            Ok(()) => return Ok(candidate.to_string()),
            Err(GitDiffError::GitUnavailable(msg)) => {
                return Err(GitDiffError::GitUnavailable(msg))
            }
            Err(GitDiffError::NotARepository(msg)) => {
                return Err(GitDiffError::NotARepository(msg))
            }
            Err(_) => continue,
        }
    }

    Err(GitDiffError::InvalidRef(
        "could not resolve any default commit ref (tried main, origin/main, HEAD)".to_string(),
    ))
}

/// Parses NUL-delimited output from `git diff --name-status -z`.
pub fn parse_git_name_status_z(bytes: &[u8]) -> BTreeMap<String, FileChangeStatus> {
    let mut result = BTreeMap::new();
    let mut parts = bytes
        .split(|&b| b == 0)
        .filter(|segment| !segment.is_empty());

    while let Some(status_bytes) = parts.next() {
        let status = String::from_utf8_lossy(status_bytes);
        let code = status.chars().next().unwrap_or_default();

        match code {
            'R' => {
                let Some(old_path) = parts.next() else { break };
                let Some(new_path) = parts.next() else { break };
                let old_norm = normalize_posix_rel_path(&String::from_utf8_lossy(old_path));
                let new_norm = normalize_posix_rel_path(&String::from_utf8_lossy(new_path));
                if !old_norm.is_empty() {
                    result.insert(old_norm, FileChangeStatus::Removed);
                }
                if !new_norm.is_empty() {
                    result.insert(new_norm, FileChangeStatus::Modified);
                }
            }
            'C' => {
                let Some(_old_path) = parts.next() else { break };
                let Some(new_path) = parts.next() else { break };
                let new_norm = normalize_posix_rel_path(&String::from_utf8_lossy(new_path));
                if !new_norm.is_empty() {
                    result.insert(new_norm, FileChangeStatus::Added);
                }
            }
            'A' => {
                let Some(path) = parts.next() else { break };
                let norm = normalize_posix_rel_path(&String::from_utf8_lossy(path));
                if !norm.is_empty() {
                    result.insert(norm, FileChangeStatus::Added);
                }
            }
            'D' => {
                let Some(path) = parts.next() else { break };
                let norm = normalize_posix_rel_path(&String::from_utf8_lossy(path));
                if !norm.is_empty() {
                    result.insert(norm, FileChangeStatus::Removed);
                }
            }
            'M' | 'T' => {
                let Some(path) = parts.next() else { break };
                let norm = normalize_posix_rel_path(&String::from_utf8_lossy(path));
                if !norm.is_empty() {
                    result.insert(norm, FileChangeStatus::Modified);
                }
            }
            _ => {
                // Skip unknown status records defensively without crashing.
                let _ = parts.next();
            }
        }
    }

    result
}

/// Collects committed, staged, unstaged, and untracked file changes relative to `base_ref`.
pub fn collect_git_changed_files(
    repo_root: &Path,
    base_ref: &str,
) -> Result<BTreeMap<String, FileChangeStatus>, GitDiffError> {
    let valid_ref = validate_git_ref(base_ref)?;
    verify_commit_exists(repo_root, &valid_ref)?;

    let diff_bytes = run_git(
        repo_root,
        &["diff", "--name-status", "-z", &valid_ref, "--"],
    )?;
    let mut changes = parse_git_name_status_z(&diff_bytes);

    let untracked_bytes = run_git(
        repo_root,
        &["ls-files", "--others", "--exclude-standard", "-z"],
    )?;
    for segment in untracked_bytes.split(|&b| b == 0) {
        if segment.is_empty() {
            continue;
        }
        let norm = normalize_posix_rel_path(&String::from_utf8_lossy(segment));
        if !norm.is_empty() {
            changes.entry(norm).or_insert(FileChangeStatus::Added);
        }
    }

    Ok(changes)
}

impl ArchGraph {
    /// Maps normalized changed file paths to added, modified, and reverse-impacted node IDs.
    pub fn compute_git_diff_overlay(
        &self,
        base_ref: impl Into<String>,
        changed_files: &BTreeMap<String, FileChangeStatus>,
        max_depth: usize,
    ) -> GitDiffOverlay {
        let mut added_node_ids = Vec::new();
        let mut modified_node_ids = Vec::new();
        let mut matched_paths = BTreeSet::new();

        let normalized_changes: BTreeMap<String, FileChangeStatus> = changed_files
            .iter()
            .filter_map(|(path, status)| {
                let norm = normalize_posix_rel_path(path);
                if norm.is_empty() {
                    None
                } else {
                    Some((norm, *status))
                }
            })
            .collect();

        for node in self.nodes() {
            let Some(file) = node.file.as_deref() else {
                continue;
            };
            let norm = normalize_posix_rel_path(file);
            if let Some(status) = normalized_changes.get(&norm) {
                matched_paths.insert(norm);
                match status {
                    FileChangeStatus::Added => added_node_ids.push(node.id.clone()),
                    FileChangeStatus::Modified => modified_node_ids.push(node.id.clone()),
                    FileChangeStatus::Removed => {
                        // Tracked removals are reported under `removed_files`.
                    }
                }
            }
        }

        let removed_files: Vec<String> = normalized_changes
            .iter()
            .filter_map(|(path, status)| {
                if *status == FileChangeStatus::Removed && !matched_paths.contains(path) {
                    Some(path.clone())
                } else {
                    None
                }
            })
            .collect();

        let changed_set: BTreeSet<&str> = added_node_ids
            .iter()
            .chain(modified_node_ids.iter())
            .map(String::as_str)
            .collect();
        let target_refs: Vec<&str> = changed_set.iter().copied().collect();

        let impacted_set: BTreeSet<String> = if target_refs.is_empty() {
            BTreeSet::new()
        } else {
            self.impact(&target_refs, max_depth)
                .into_values()
                .flatten()
                .map(|hit| hit.node_id)
                .filter(|id| !changed_set.contains(id.as_str()))
                .collect()
        };
        let impacted_node_ids: Vec<String> = impacted_set.into_iter().collect();

        let summary = GitDiffOverlaySummary {
            added_nodes: added_node_ids.len(),
            modified_nodes: modified_node_ids.len(),
            impacted_nodes: impacted_node_ids.len(),
            changed_files: normalized_changes.len(),
            removed_files: removed_files.len(),
        };

        GitDiffOverlay {
            base_ref: base_ref.into(),
            changed_files: normalized_changes,
            added_node_ids,
            modified_node_ids,
            impacted_node_ids,
            removed_files,
            summary,
        }
    }
}

/// Collects Git file changes for `repo_root` against `base_ref` and maps them onto `graph`.
pub fn compute_git_diff_overlay_for_repo(
    graph: &ArchGraph,
    repo_root: &Path,
    base_ref: &str,
    max_depth: usize,
) -> Result<GitDiffOverlay, GitDiffError> {
    let valid_ref = validate_git_ref(base_ref)?;
    let changed_files = collect_git_changed_files(repo_root, &valid_ref)?;
    Ok(graph.compute_git_diff_overlay(valid_ref, &changed_files, max_depth))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Confidence, Edge, EdgeKind, Layer, Node, RuntimeSignals};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock drift")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "archseam-git-diff-{prefix}-{}-{nanos}",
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

    fn git_exec(repo: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?} failed with {status}");
    }

    fn make_node(id: &str, layer: Layer, file: &str) -> Node {
        Node {
            id: id.to_string(),
            label: id.to_string(),
            layer,
            domain: None,
            file: Some(file.to_string()),
            line: Some(1),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        }
    }

    #[test]
    fn normalize_posix_rel_path_handles_slashes_and_prefixes() {
        assert_eq!(
            normalize_posix_rel_path(".\\app\\Actions\\Pay.php"),
            "app/Actions/Pay.php"
        );
        assert_eq!(
            normalize_posix_rel_path("././routes//web.php/"),
            "routes/web.php"
        );
        assert_eq!(normalize_posix_rel_path("src/App.tsx"), "src/App.tsx");
        assert_eq!(normalize_posix_rel_path(""), "");
    }

    #[test]
    fn validate_git_ref_rejects_empty_flags_and_whitespace() {
        assert!(validate_git_ref("").is_err());
        assert!(validate_git_ref("   ").is_err());
        assert!(validate_git_ref("--output=/tmp/x").is_err());
        assert!(validate_git_ref("-n").is_err());
        assert!(validate_git_ref("main HEAD").is_err());
        assert!(validate_git_ref("main\n").is_err());

        assert_eq!(validate_git_ref("  origin/main  ").unwrap(), "origin/main");
        assert_eq!(validate_git_ref("HEAD~1").unwrap(), "HEAD~1");
    }

    #[test]
    fn parse_git_name_status_z_handles_all_statuses_and_spaces() {
        let raw = b"A\0app/New File.php\0M\0routes\\web.php\0D\0app/Old.php\0R100\0app/Before.php\0app/After.php\0C085\0app/Src.php\0app/Copy.php\0";
        let parsed = parse_git_name_status_z(raw);

        assert_eq!(
            parsed.get("app/New File.php"),
            Some(&FileChangeStatus::Added)
        );
        assert_eq!(
            parsed.get("routes/web.php"),
            Some(&FileChangeStatus::Modified)
        );
        assert_eq!(parsed.get("app/Old.php"), Some(&FileChangeStatus::Removed));
        assert_eq!(
            parsed.get("app/Before.php"),
            Some(&FileChangeStatus::Removed)
        );
        assert_eq!(
            parsed.get("app/After.php"),
            Some(&FileChangeStatus::Modified)
        );
        assert_eq!(parsed.get("app/Copy.php"), Some(&FileChangeStatus::Added));
    }

    #[test]
    fn overlay_for_real_git_repo_classifies_added_modified_removed_routes_and_impacted() {
        let dir = TempDir::new("real-repo");
        let repo = &dir.0;

        fs::create_dir_all(repo.join("routes")).unwrap();
        fs::create_dir_all(repo.join("app/Actions")).unwrap();
        fs::create_dir_all(repo.join("app/Controllers")).unwrap();
        fs::create_dir_all(repo.join("app/Models")).unwrap();

        fs::write(repo.join("routes/web.php"), "<?php\n// base\n").unwrap();
        fs::write(repo.join("app/Actions/Pay.php"), "<?php\n// base\n").unwrap();
        fs::write(repo.join("app/Controllers/PayController.php"), "<?php\n").unwrap();
        fs::write(repo.join("app/Models/Deleted.php"), "<?php\n").unwrap();

        git_exec(repo, &["init", "-b", "main"]);
        git_exec(repo, &["config", "user.email", "test@example.com"]);
        git_exec(repo, &["config", "user.name", "Test User"]);
        git_exec(repo, &["add", "."]);
        git_exec(repo, &["commit", "-m", "initial"]);

        // Modify a tracked file and a route file, delete a file, add an untracked file.
        fs::write(repo.join("app/Actions/Pay.php"), "<?php\n// modified\n").unwrap();
        fs::write(repo.join("routes/web.php"), "<?php\n// updated route\n").unwrap();
        fs::remove_file(repo.join("app/Models/Deleted.php")).unwrap();
        fs::write(repo.join("app/Models/NewModel.php"), "<?php\n// new\n").unwrap();

        let mut graph = ArchGraph::new();
        // Use non-canonical backslash path on node to confirm normalization works.
        graph.add_node(make_node(
            "action:Pay",
            Layer::Action,
            ".\\app\\Actions\\Pay.php",
        ));
        graph.add_node(make_node("route:POST /pay", Layer::Route, "routes/web.php"));
        graph.add_node(make_node(
            "controller:PayController",
            Layer::Controller,
            "app/Controllers/PayController.php",
        ));
        graph.add_node(make_node(
            "model:NewModel",
            Layer::Model,
            "app/Models/NewModel.php",
        ));
        graph.add_edge(Edge {
            from: "controller:PayController".into(),
            to: "action:Pay".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "route:POST /pay".into(),
            to: "controller:PayController".into(),
            kind: EdgeKind::RouteAction,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        let overlay = compute_git_diff_overlay_for_repo(&graph, repo, "main", 3).expect("overlay");

        assert_eq!(overlay.base_ref, "main");
        assert_eq!(overlay.added_node_ids, vec!["model:NewModel"]);
        assert_eq!(
            overlay.modified_node_ids,
            vec!["action:Pay", "route:POST /pay"]
        );
        // route:POST /pay is already modified, so it must NOT appear in impacted_node_ids.
        assert_eq!(overlay.impacted_node_ids, vec!["controller:PayController"]);
        assert_eq!(overlay.removed_files, vec!["app/Models/Deleted.php"]);
        assert_eq!(overlay.summary.added_nodes, 1);
        assert_eq!(overlay.summary.modified_nodes, 2);
        assert_eq!(overlay.summary.impacted_nodes, 1);
        assert_eq!(overlay.summary.removed_files, 1);
    }

    #[test]
    fn non_git_directory_returns_not_a_repository_error() {
        let dir = TempDir::new("non-git");
        let err = collect_git_changed_files(&dir.0, "main").expect_err("should fail");
        assert!(matches!(err, GitDiffError::NotARepository(_)));
    }
}
