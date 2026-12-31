use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::{ArchGraph, Symbol, SymbolKind};

/// Classification of a repository file change reported by Git.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChangeStatus {
    Added,
    Modified,
    Removed,
}

/// Comparison mode used when computing a Git diff overlay.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffMode {
    #[default]
    MergeBase,
    Uncommitted,
}

/// Synthetic node descriptor emitted for a removed source file in a Git diff overlay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedNodeInfo {
    pub id: String,
    pub file: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
}

/// Method-aligned diff summary for a modified graph node.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeDiffSpans {
    #[serde(default)]
    pub changed_methods: Vec<String>,
    #[serde(default)]
    pub outside_method_lines: Vec<u32>,
    #[serde(default)]
    pub has_outside_method_changes: bool,
}

/// Summary counters for a `GitDiffOverlay`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffOverlaySummary {
    pub added_nodes: usize,
    pub modified_nodes: usize,
    pub impacted_nodes: usize,
    pub changed_files: usize,
    pub removed_files: usize,
    #[serde(default)]
    pub deleted_nodes: usize,
}

/// Architecture overlay mapping Git file changes against a base ref to graph nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffOverlay {
    pub base_ref: String,
    #[serde(default)]
    pub diff_mode: DiffMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_base: Option<String>,
    pub changed_files: BTreeMap<String, FileChangeStatus>,
    pub added_node_ids: Vec<String>,
    pub modified_node_ids: Vec<String>,
    pub impacted_node_ids: Vec<String>,
    pub removed_files: Vec<String>,
    #[serde(default)]
    pub deleted_node_ids: Vec<String>,
    #[serde(default)]
    pub deleted_nodes: Vec<DeletedNodeInfo>,
    #[serde(default)]
    pub node_diff_spans: BTreeMap<String, NodeDiffSpans>,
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

/// Parses changed line numbers on the new side from unified diff `@@ -a,b +c,d @@` headers.
pub fn parse_diff_hunk_lines(diff_text: &str) -> Vec<u32> {
    let mut lines = BTreeSet::new();
    for raw_line in diff_text.lines() {
        let Some(rest) = raw_line.strip_prefix("@@ ") else {
            continue;
        };
        let Some((header, _)) = rest.split_once(" @@") else {
            continue;
        };
        let Some(new_token) = header
            .split_whitespace()
            .find_map(|tok| tok.strip_prefix('+'))
        else {
            continue;
        };
        let (start_str, count_str) = match new_token.split_once(',') {
            Some((s, c)) => (s, Some(c)),
            None => (new_token, None),
        };
        let Ok(start) = start_str.parse::<u32>() else {
            continue;
        };
        let count = match count_str {
            Some(c) => match c.parse::<u32>() {
                Ok(val) => val,
                Err(_) => continue,
            },
            None => 1,
        };
        if count == 0 {
            lines.insert(start.max(1));
        } else {
            for offset in 0..count {
                lines.insert(start.saturating_add(offset));
            }
        }
    }
    lines.into_iter().collect()
}

/// Parses `git diff -U0` output into a map from normalized POSIX file path to changed line numbers.
pub fn parse_git_diff_u0_changed_lines(bytes: &[u8]) -> BTreeMap<String, Vec<u32>> {
    let text = String::from_utf8_lossy(bytes);
    let mut per_file: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    let mut current_file: Option<String> = None;

    for raw_line in text.lines() {
        if let Some(path_part) = raw_line.strip_prefix("+++ ") {
            let trimmed = path_part.trim();
            if trimmed == "/dev/null" {
                current_file = None;
            } else {
                let unquoted = trimmed
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(trimmed);
                let rel = unquoted.strip_prefix("b/").unwrap_or(unquoted);
                let norm = normalize_posix_rel_path(rel);
                current_file = if norm.is_empty() { None } else { Some(norm) };
            }
            continue;
        }
        if raw_line.starts_with("@@ ") {
            if let Some(file) = &current_file {
                let hunk_lines = parse_diff_hunk_lines(raw_line);
                if !hunk_lines.is_empty() {
                    per_file.entry(file.clone()).or_default().extend(hunk_lines);
                }
            }
        }
    }

    per_file
        .into_iter()
        .map(|(file, lines)| (file, lines.into_iter().collect()))
        .collect()
}

fn is_callable_symbol(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Method | SymbolKind::Function | SymbolKind::Export
    )
}

/// Maps sorted or unsorted changed line numbers onto `[symbol.line, next_symbol.line)` spans.
///
/// Lines before the first symbol (or any line in a file with zero symbols) are recorded in
/// `outside_method_lines` and set `has_outside_method_changes = true`.
pub fn map_lines_to_node_diff_spans(symbols: &[Symbol], changed_lines: &[u32]) -> NodeDiffSpans {
    if changed_lines.is_empty() {
        return NodeDiffSpans::default();
    }

    if symbols.is_empty() {
        let outside: BTreeSet<u32> = changed_lines.iter().copied().collect();
        let outside_method_lines: Vec<u32> = outside.into_iter().collect();
        return NodeDiffSpans {
            changed_methods: Vec::new(),
            has_outside_method_changes: !outside_method_lines.is_empty(),
            outside_method_lines,
        };
    }

    let mut ordered: Vec<&Symbol> = symbols.iter().collect();
    ordered.sort_by_key(|sym| (sym.line, is_callable_symbol(sym.kind), sym.name.as_str()));

    let mut changed_methods: BTreeSet<String> = BTreeSet::new();
    let mut outside_lines: BTreeSet<u32> = BTreeSet::new();

    for &line in changed_lines {
        let idx = ordered.partition_point(|sym| sym.line <= line);
        if idx == 0 {
            outside_lines.insert(line);
        } else {
            changed_methods.insert(ordered[idx - 1].name.clone());
        }
    }

    let outside_method_lines: Vec<u32> = outside_lines.into_iter().collect();
    NodeDiffSpans {
        changed_methods: changed_methods.into_iter().collect(),
        has_outside_method_changes: !outside_method_lines.is_empty(),
        outside_method_lines,
    }
}

fn build_deleted_node_info(removed_file: &str) -> DeletedNodeInfo {
    let norm = normalize_posix_rel_path(removed_file);
    let label = norm
        .rsplit('/')
        .next()
        .filter(|segment| !segment.is_empty())
        .unwrap_or(&norm)
        .to_string();
    DeletedNodeInfo {
        id: format!("deleted:{norm}"),
        file: norm,
        label,
        domain: None,
    }
}

fn collect_git_diff_lines(
    repo_root: &Path,
    target_ref: &str,
) -> Result<BTreeMap<String, Vec<u32>>, GitDiffError> {
    let diff_bytes = run_git(repo_root, &["diff", "-U0", target_ref, "--"])?;
    Ok(parse_git_diff_u0_changed_lines(&diff_bytes))
}

fn populate_node_diff_spans(
    graph: &ArchGraph,
    overlay: &mut GitDiffOverlay,
    changed_lines_by_file: &BTreeMap<String, Vec<u32>>,
) {
    if changed_lines_by_file.is_empty() {
        return;
    }
    let modified_set: BTreeSet<&str> = overlay
        .modified_node_ids
        .iter()
        .map(String::as_str)
        .collect();
    for node in graph.nodes() {
        if !modified_set.contains(node.id.as_str()) {
            continue;
        }
        let Some(file) = node.file.as_deref() else {
            continue;
        };
        let norm = normalize_posix_rel_path(file);
        let Some(lines) = changed_lines_by_file.get(&norm) else {
            continue;
        };
        if lines.is_empty() {
            continue;
        }
        let spans = map_lines_to_node_diff_spans(&node.symbols, lines);
        if !spans.changed_methods.is_empty() || spans.has_outside_method_changes {
            overlay.node_diff_spans.insert(node.id.clone(), spans);
        }
    }
}

/// Resolves the merge-base commit hash between `base_ref` and `HEAD`.
pub fn resolve_merge_base(repo_root: &Path, base_ref: &str) -> Result<String, GitDiffError> {
    let valid_ref = validate_git_ref(base_ref)?;
    verify_commit_exists(repo_root, &valid_ref)?;
    verify_commit_exists(repo_root, "HEAD")?;

    let stdout = run_git(repo_root, &["merge-base", &valid_ref, "HEAD"])?;
    let hash = String::from_utf8_lossy(&stdout).trim().to_string();
    if hash.is_empty() {
        return Err(GitDiffError::CommandFailed(format!(
            "git merge-base returned empty output for '{valid_ref}' and HEAD"
        )));
    }
    Ok(hash)
}

fn collect_untracked_files(
    repo_root: &Path,
    changes: &mut BTreeMap<String, FileChangeStatus>,
) -> Result<(), GitDiffError> {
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
    Ok(())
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
    collect_untracked_files(repo_root, &mut changes)?;

    Ok(changes)
}

/// Collects changed files using the requested [`DiffMode`].
///
/// - [`DiffMode::MergeBase`] diffs the working tree and committed branch changes against
///   `git merge-base <base_ref> HEAD` plus untracked files, excluding unrelated commits on `base_ref`.
/// - [`DiffMode::Uncommitted`] diffs the working tree and index against `HEAD` plus untracked files.
pub fn collect_git_changed_files_with_mode(
    repo_root: &Path,
    base_ref: &str,
    diff_mode: DiffMode,
) -> Result<(Option<String>, BTreeMap<String, FileChangeStatus>), GitDiffError> {
    let (merge_base, target_ref) = match diff_mode {
        DiffMode::MergeBase => {
            let resolved = resolve_merge_base(repo_root, base_ref)?;
            (Some(resolved.clone()), resolved)
        }
        DiffMode::Uncommitted => {
            verify_commit_exists(repo_root, "HEAD")?;
            (None, "HEAD".to_string())
        }
    };

    let diff_bytes = run_git(
        repo_root,
        &["diff", "--name-status", "-z", &target_ref, "--"],
    )?;
    let mut changes = parse_git_name_status_z(&diff_bytes);
    collect_untracked_files(repo_root, &mut changes)?;

    Ok((merge_base, changes))
}

impl ArchGraph {
    /// Maps normalized changed file paths to added, modified, and reverse-impacted node IDs.
    pub fn compute_git_diff_overlay(
        &self,
        base_ref: impl Into<String>,
        changed_files: &BTreeMap<String, FileChangeStatus>,
        max_depth: usize,
    ) -> GitDiffOverlay {
        self.compute_git_diff_overlay_with_mode(
            base_ref,
            DiffMode::MergeBase,
            None,
            changed_files,
            max_depth,
        )
    }

    /// Maps normalized changed file paths to added, modified, and reverse-impacted node IDs
    /// with explicit diff mode and optional resolved merge-base commit hash.
    pub fn compute_git_diff_overlay_with_mode(
        &self,
        base_ref: impl Into<String>,
        diff_mode: DiffMode,
        merge_base: Option<String>,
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

        let deleted_nodes: Vec<DeletedNodeInfo> = removed_files
            .iter()
            .map(|path| build_deleted_node_info(path))
            .collect();
        let deleted_node_ids: Vec<String> = deleted_nodes.iter().map(|n| n.id.clone()).collect();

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
            deleted_nodes: deleted_nodes.len(),
        };

        GitDiffOverlay {
            base_ref: base_ref.into(),
            diff_mode,
            merge_base,
            changed_files: normalized_changes,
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
    let mut overlay = graph.compute_git_diff_overlay(valid_ref.clone(), &changed_files, max_depth);
    let changed_lines = collect_git_diff_lines(repo_root, &valid_ref)?;
    populate_node_diff_spans(graph, &mut overlay, &changed_lines);
    Ok(overlay)
}

/// Collects Git file changes for `repo_root` using `diff_mode` and maps them onto `graph`.
pub fn compute_git_diff_overlay_for_repo_with_mode(
    graph: &ArchGraph,
    repo_root: &Path,
    base_ref: &str,
    diff_mode: DiffMode,
    max_depth: usize,
) -> Result<GitDiffOverlay, GitDiffError> {
    let valid_ref = validate_git_ref(base_ref)?;
    let (merge_base, changed_files) =
        collect_git_changed_files_with_mode(repo_root, &valid_ref, diff_mode)?;
    let mut overlay = graph.compute_git_diff_overlay_with_mode(
        valid_ref,
        diff_mode,
        merge_base.clone(),
        &changed_files,
        max_depth,
    );
    let target_ref = match diff_mode {
        DiffMode::MergeBase => merge_base.as_deref().unwrap_or("HEAD"),
        DiffMode::Uncommitted => "HEAD",
    };
    let changed_lines = collect_git_diff_lines(repo_root, target_ref)?;
    populate_node_diff_spans(graph, &mut overlay, &changed_lines);
    Ok(overlay)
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

    #[test]
    fn merge_base_mode_excludes_unrelated_commits_on_base_branch() {
        let dir = TempDir::new("diverged-branch");
        let repo = &dir.0;

        fs::create_dir_all(repo.join("src")).unwrap();
        fs::write(repo.join("src/shared.rs"), "pub fn shared() {}\n").unwrap();
        fs::write(repo.join("src/base_only.rs"), "pub fn v1() {}\n").unwrap();
        fs::write(repo.join("src/feature.rs"), "pub fn v1() {}\n").unwrap();

        git_exec(repo, &["init", "-b", "main"]);
        git_exec(repo, &["config", "user.email", "test@example.com"]);
        git_exec(repo, &["config", "user.name", "Test User"]);
        git_exec(repo, &["add", "."]);
        git_exec(repo, &["commit", "-m", "common base"]);

        // Branch off from common base and commit a feature change.
        git_exec(repo, &["checkout", "-b", "feature/orders"]);
        fs::write(repo.join("src/feature.rs"), "pub fn v2() {}\n").unwrap();
        git_exec(repo, &["add", "src/feature.rs"]);
        git_exec(repo, &["commit", "-m", "feature commit"]);

        // Advance `main` with an unrelated commit.
        git_exec(repo, &["checkout", "main"]);
        fs::write(repo.join("src/base_only.rs"), "pub fn v2_unrelated() {}\n").unwrap();
        git_exec(repo, &["add", "src/base_only.rs"]);
        git_exec(repo, &["commit", "-m", "unrelated main commit"]);

        // Return to feature branch and add an uncommitted edit + untracked file.
        git_exec(repo, &["checkout", "feature/orders"]);
        fs::write(repo.join("src/shared.rs"), "pub fn shared_wip() {}\n").unwrap();
        fs::write(repo.join("src/untracked.rs"), "pub fn new_file() {}\n").unwrap();

        let mut graph = ArchGraph::new();
        graph.add_node(make_node(
            "mod:base_only",
            Layer::Service,
            "src/base_only.rs",
        ));
        graph.add_node(make_node("mod:feature", Layer::Action, "src/feature.rs"));
        graph.add_node(make_node("mod:shared", Layer::Model, "src/shared.rs"));
        graph.add_node(make_node(
            "mod:untracked",
            Layer::Service,
            "src/untracked.rs",
        ));

        // Direct diff includes the unrelated commit on `main`.
        let direct = collect_git_changed_files(repo, "main").expect("direct diff");
        assert!(direct.contains_key("src/base_only.rs"));

        // Merge-base diff excludes `src/base_only.rs` while keeping committed + WIP + untracked.
        let mb_overlay = compute_git_diff_overlay_for_repo_with_mode(
            &graph,
            repo,
            "main",
            DiffMode::MergeBase,
            2,
        )
        .expect("merge-base overlay");
        assert_eq!(mb_overlay.diff_mode, DiffMode::MergeBase);
        assert!(mb_overlay.merge_base.is_some());
        assert_eq!(mb_overlay.base_ref, "main");
        assert!(!mb_overlay.changed_files.contains_key("src/base_only.rs"));
        assert!(mb_overlay.changed_files.contains_key("src/feature.rs"));
        assert!(mb_overlay.changed_files.contains_key("src/shared.rs"));
        assert!(mb_overlay.changed_files.contains_key("src/untracked.rs"));

        // Uncommitted mode excludes committed branch changes (`src/feature.rs`) and base changes.
        let wip_overlay = compute_git_diff_overlay_for_repo_with_mode(
            &graph,
            repo,
            "main",
            DiffMode::Uncommitted,
            2,
        )
        .expect("uncommitted overlay");
        assert_eq!(wip_overlay.diff_mode, DiffMode::Uncommitted);
        assert!(wip_overlay.merge_base.is_none());
        assert!(!wip_overlay.changed_files.contains_key("src/base_only.rs"));
        assert!(!wip_overlay.changed_files.contains_key("src/feature.rs"));
        assert!(wip_overlay.changed_files.contains_key("src/shared.rs"));
        assert!(wip_overlay.changed_files.contains_key("src/untracked.rs"));
    }

    #[test]
    fn resolve_merge_base_rejects_invalid_ref() {
        let dir = TempDir::new("invalid-ref");
        let err = resolve_merge_base(&dir.0, "--exec=id").expect_err("should reject flag ref");
        assert!(matches!(err, GitDiffError::InvalidRef(_)));
    }

    #[test]
    fn removed_files_produce_deterministic_deleted_nodes_and_summary() {
        let mut graph = ArchGraph::new();
        graph.add_node(make_node(
            "action:Keep",
            Layer::Action,
            "app/Actions/Keep.php",
        ));

        let mut changes = BTreeMap::new();
        changes.insert(
            "app/Models/OldOrder.php".to_string(),
            FileChangeStatus::Removed,
        );
        changes.insert(
            "src\\legacy\\Helper.ts".to_string(),
            FileChangeStatus::Removed,
        );

        let overlay = graph.compute_git_diff_overlay("main", &changes, 2);

        assert_eq!(
            overlay.removed_files,
            vec!["app/Models/OldOrder.php", "src/legacy/Helper.ts"]
        );
        assert_eq!(
            overlay.deleted_node_ids,
            vec![
                "deleted:app/Models/OldOrder.php",
                "deleted:src/legacy/Helper.ts"
            ]
        );
        assert_eq!(
            overlay.deleted_nodes,
            vec![
                DeletedNodeInfo {
                    id: "deleted:app/Models/OldOrder.php".to_string(),
                    file: "app/Models/OldOrder.php".to_string(),
                    label: "OldOrder.php".to_string(),
                    domain: None,
                },
                DeletedNodeInfo {
                    id: "deleted:src/legacy/Helper.ts".to_string(),
                    file: "src/legacy/Helper.ts".to_string(),
                    label: "Helper.ts".to_string(),
                    domain: None,
                },
            ]
        );
        assert_eq!(overlay.summary.removed_files, 2);
        assert_eq!(overlay.summary.deleted_nodes, 2);
    }

    #[test]
    fn parse_diff_hunk_lines_handles_zero_context_headers() {
        let diff = "\
diff --git a/src/service.rs b/src/service.rs
--- a/src/service.rs
+++ b/src/service.rs
@@ -10,2 +10,3 @@ pub fn charge() {
@@ -25 +26 @@ pub fn refund() {
@@ -40,2 +41,0 @@ pub fn removed() {
";
        let lines = parse_diff_hunk_lines(diff);
        assert_eq!(lines, vec![10, 11, 12, 26, 41]);

        let per_file = parse_git_diff_u0_changed_lines(diff.as_bytes());
        assert_eq!(
            per_file.get("src/service.rs"),
            Some(&vec![10, 11, 12, 26, 41])
        );
    }

    #[test]
    fn map_lines_to_node_diff_spans_classifies_methods_and_outside_lines() {
        use crate::{Symbol, SymbolKind, SymbolVisibility};

        let symbols = vec![
            Symbol {
                name: "refund".to_string(),
                kind: SymbolKind::Method,
                visibility: SymbolVisibility::Public,
                signature: None,
                line: 25,
            },
            Symbol {
                name: "charge".to_string(),
                kind: SymbolKind::Method,
                visibility: SymbolVisibility::Public,
                signature: None,
                line: 10,
            },
        ];

        let spans = map_lines_to_node_diff_spans(&symbols, &[2, 4, 10, 18, 30]);
        assert_eq!(spans.changed_methods, vec!["charge", "refund"]);
        assert_eq!(spans.outside_method_lines, vec![2, 4]);
        assert!(spans.has_outside_method_changes);

        let no_symbol_spans = map_lines_to_node_diff_spans(&[], &[1, 5]);
        assert!(no_symbol_spans.changed_methods.is_empty());
        assert_eq!(no_symbol_spans.outside_method_lines, vec![1, 5]);
        assert!(no_symbol_spans.has_outside_method_changes);

        let method_only_spans = map_lines_to_node_diff_spans(&symbols, &[12]);
        assert_eq!(method_only_spans.changed_methods, vec!["charge"]);
        assert!(method_only_spans.outside_method_lines.is_empty());
        assert!(!method_only_spans.has_outside_method_changes);
    }
}
