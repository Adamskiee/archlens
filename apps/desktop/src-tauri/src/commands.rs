use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use archseam_adapters::{
    diff_ref_against_ref, diff_workspace_against_ref, scan_workspace, WorkspaceScanOptions,
};
use archseam_core::{
    build_pr_alert_counts, cluster_assignment, collect_git_changed_files,
    collect_git_changed_files_with_mode, normalize_posix_rel_path, render_pr_review_markdown,
    resolve_default_base_ref, resolve_merge_base, AlertSeverity, ArchGraph, ClusteredGraphView,
    Confidence, ContextOptions, DiffMode, DiffOptions, FlowOptions, FlowTrace, GitDiffOverlay,
    GraphDiff, ImpactHit, Node, PathOptions, PathSearchResult, PrReviewResult, PullRequestSummary,
    ScanDiagnostic, StructuralAlert, StructuralAlertKind, DEFAULT_MAX_PATHS,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;

use crate::github_pr::{
    fetch_pr_refs_with_runner, get_pr_view_with_runner, list_prs_with_runner,
    post_pr_comment_with_runner, SystemCommandRunner, DEFAULT_PR_LIST_LIMIT,
};
use crate::state::{
    clamp_depth, clamp_max_nodes, ensure_project_approved, project_summary, validate_project_path,
    AppState, ApprovedProjectsStore, LoadedWorkspace, ProjectSummary,
};
use crate::watcher::{start_watcher, WATCH_UPDATED_EVENT};
use crate::worktrees::{list_sibling_worktrees, verify_sibling_worktree, WorktreeInfo};

/// Reverse-dependency impact hits grouped by traversal depth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpactResponse {
    pub depths: BTreeMap<usize, Vec<ImpactHit>>,
}

/// Bounded downstream flow trace enriched with parent cluster IDs for Focus Canvas expansion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowTraceResponse {
    #[serde(flatten)]
    pub trace: FlowTrace,
    pub cluster_ids: Vec<String>,
}

/// Path search result enriched with unique node and cluster IDs across all returned paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathSearchResponse {
    #[serde(flatten)]
    pub result: PathSearchResult,
    pub node_ids: Vec<String>,
    pub cluster_ids: Vec<String>,
}

const MAX_ALLOWED_PATHS: usize = 50;

fn clamp_max_paths(max_paths: Option<usize>) -> usize {
    max_paths
        .unwrap_or(DEFAULT_MAX_PATHS)
        .clamp(1, MAX_ALLOWED_PATHS)
}

fn collect_cluster_ids(graph: &ArchGraph, node_ids: &[String]) -> Vec<String> {
    let mut clusters: BTreeSet<String> = BTreeSet::new();
    for id in node_ids {
        if let Some(node) = graph.node(id) {
            let (cluster_id, _, _) = cluster_assignment(node);
            clusters.insert(cluster_id);
        }
    }
    clusters.into_iter().collect()
}

fn build_downstream_flow(
    graph: &ArchGraph,
    start_id: String,
    max_depth: Option<usize>,
    max_nodes: Option<usize>,
) -> Result<FlowTraceResponse, String> {
    let trimmed = start_id.trim();
    if trimmed.is_empty() {
        return Err("start_id must not be empty".to_string());
    }
    if graph.node(trimmed).is_none() {
        return Err(format!("node not found: {trimmed}"));
    }

    let options = FlowOptions {
        max_depth: clamp_depth(max_depth),
        max_nodes: clamp_max_nodes(max_nodes),
    };
    let trace = graph.trace_downstream_flow(trimmed, options);
    let cluster_ids = collect_cluster_ids(graph, &trace.node_ids);
    Ok(FlowTraceResponse { trace, cluster_ids })
}

fn build_paths(
    graph: &ArchGraph,
    from_id: String,
    to_id: String,
    max_depth: Option<usize>,
    max_paths: Option<usize>,
) -> Result<PathSearchResponse, String> {
    let from = from_id.trim();
    let to = to_id.trim();
    if from.is_empty() {
        return Err("from_id must not be empty".to_string());
    }
    if to.is_empty() {
        return Err("to_id must not be empty".to_string());
    }
    if graph.node(from).is_none() {
        return Err(format!("node not found: {from}"));
    }
    if graph.node(to).is_none() {
        return Err(format!("node not found: {to}"));
    }

    let options = PathOptions {
        max_depth: clamp_depth(max_depth),
        max_paths: clamp_max_paths(max_paths),
    };
    let result = graph.find_paths(from, to, options);
    let mut node_id_set: BTreeSet<String> = BTreeSet::new();
    for path in &result.paths {
        for id in &path.node_ids {
            node_id_set.insert(id.clone());
        }
    }
    let node_ids: Vec<String> = node_id_set.into_iter().collect();
    let cluster_ids = collect_cluster_ids(graph, &node_ids);

    Ok(PathSearchResponse {
        result,
        node_ids,
        cluster_ids,
    })
}

/// Per-cluster diff status counts so collapsed clusters display accurate overlay badges.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffBadgeCounts {
    pub added: usize,
    pub modified: usize,
    pub impacted: usize,
}

/// Git diff overlay enriched with per-cluster badge counts for collapsed clusters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffOverlayResponse {
    #[serde(flatten)]
    pub overlay: GitDiffOverlay,
    pub cluster_counts: BTreeMap<String, DiffBadgeCounts>,
}

/// Summary counts of structural review alerts by severity and category.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuralAlertCounts {
    pub total: usize,
    pub critical: usize,
    pub warning: usize,
    pub lost_signals: usize,
    pub new_cycles: usize,
    pub cross_domain_edges: usize,
}

/// Semantic graph diff and structural review alerts comparing the active workspace to a base ref.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructuralDiffResponse {
    pub base_ref: String,
    pub diff_mode: DiffMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_base: Option<String>,
    pub diff: GraphDiff,
    pub alerts: Vec<StructuralAlert>,
    pub alert_counts: StructuralAlertCounts,
    pub base_diagnostics: Vec<ScanDiagnostic>,
}

fn build_structural_alert_counts(alerts: &[StructuralAlert]) -> StructuralAlertCounts {
    let mut counts = StructuralAlertCounts {
        total: alerts.len(),
        ..StructuralAlertCounts::default()
    };
    for alert in alerts {
        match alert.severity {
            AlertSeverity::Critical => counts.critical += 1,
            AlertSeverity::Warning => counts.warning += 1,
        }
        match alert.kind {
            StructuralAlertKind::LostSignal => counts.lost_signals += 1,
            StructuralAlertKind::NewCycle => counts.new_cycles += 1,
            StructuralAlertKind::CrossDomainEdge => counts.cross_domain_edges += 1,
        }
    }
    counts
}

/// Detailed edge record rendered in the node inspector sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeDetail {
    pub from: String,
    pub to: String,
    pub other_id: String,
    pub other_label: String,
    pub other_layer: String,
    pub other_cluster_id: String,
    pub kind: String,
    pub confidence: Confidence,
    pub label: Option<String>,
    pub from_method: Option<String>,
    pub file: Option<String>,
    pub line: Option<u32>,
}

/// Detailed node payload rendered in the node inspector sidebar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDetails {
    pub node: Node,
    pub parent_cluster_id: String,
    pub abs_file: Option<String>,
    pub incoming: Vec<EdgeDetail>,
    pub outgoing: Vec<EdgeDetail>,
}

/// Lightweight node match returned by global search across all clusters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchNodeResult {
    pub id: String,
    pub label: String,
    pub layer: String,
    pub parent_cluster_id: String,
    pub file: Option<String>,
    pub line: Option<u32>,
}

/// A single numbered source line returned by the peek drawer command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSnippetLine {
    pub line_number: usize,
    pub content: String,
}

/// Bounded source file snippet scoped strictly to an approved project root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSnippet {
    pub rel_path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub total_lines: usize,
    pub focus_line: Option<usize>,
    pub truncated: bool,
    pub lines: Vec<SourceSnippetLine>,
}

/// Bounded unified Git diff hunk for a single file within an approved project root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffHunk {
    pub rel_path: String,
    pub base_ref: String,
    pub diff: String,
    pub line_count: usize,
    pub truncated: bool,
}

const DEFAULT_SEARCH_LIMIT: usize = 50;
const MAX_SEARCH_LIMIT: usize = 200;
const DEFAULT_SNIPPET_CONTEXT_LINES: usize = 12;
const MAX_SNIPPET_LINES: usize = 200;
const MAX_SNIPPET_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_SNIPPET_RESPONSE_BYTES: usize = 256 * 1024;
const MAX_DIFF_HUNK_LINES: usize = 200;
const MAX_DIFF_HUNK_BYTES: usize = 256 * 1024;

/// Rejects traversal, absolute paths, drive prefixes, and NUL bytes, returning a clean POSIX relative path.
fn sanitize_relative_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("file path must not be empty".to_string());
    }
    if trimmed.contains('\0') {
        return Err("file path must not contain NUL bytes".to_string());
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(format!("absolute file paths are not allowed: {trimmed}"));
    }

    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!(
            "drive-prefixed file paths are not allowed: {trimmed}"
        ));
    }

    let unified = trimmed.replace('\\', "/");
    let mut segments = Vec::new();
    for component in Path::new(&unified).components() {
        match component {
            Component::Normal(part) => {
                let text = part
                    .to_str()
                    .ok_or_else(|| "file path must be valid UTF-8".to_string())?;
                if !text.is_empty() {
                    segments.push(text.to_string());
                }
            }
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(format!(
                    "path traversal is not allowed outside project root: {trimmed}"
                ));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("absolute file paths are not allowed: {trimmed}"));
            }
        }
    }

    if segments.is_empty() {
        return Err("file path must not be empty".to_string());
    }
    Ok(segments.join("/"))
}

/// Resolves an existing regular file strictly inside the canonicalized `project_root`.
fn resolve_safe_project_file(
    project_root: &Path,
    rel_path: &str,
) -> Result<(PathBuf, String), String> {
    let safe_rel = sanitize_relative_path(rel_path)?;
    let canonical_root = fs::canonicalize(project_root).map_err(|err| {
        format!(
            "failed to canonicalize project root {}: {err}",
            project_root.display()
        )
    })?;
    if !canonical_root.is_dir() {
        return Err(format!(
            "project root is not a directory: {}",
            canonical_root.display()
        ));
    }

    let mut candidate = canonical_root.clone();
    for segment in safe_rel.split('/') {
        candidate.push(segment);
    }

    let canonical_file = fs::canonicalize(&candidate)
        .map_err(|err| format!("failed to resolve file '{safe_rel}': {err}"))?;
    if !canonical_file.starts_with(&canonical_root) || canonical_file == canonical_root {
        return Err(format!(
            "file path escapes project root boundary: {safe_rel}"
        ));
    }
    if !canonical_file.is_file() {
        return Err(format!("target path is not a regular file: {safe_rel}"));
    }

    Ok((canonical_file, safe_rel))
}

/// Validates that a relative path (which may not exist on disk, e.g. deleted in git)
/// cannot traverse or symlink outside the canonicalized `project_root`.
fn validate_diff_path_within_root(project_root: &Path, rel_path: &str) -> Result<String, String> {
    let safe_rel = sanitize_relative_path(rel_path)?;
    let canonical_root = fs::canonicalize(project_root).map_err(|err| {
        format!(
            "failed to canonicalize project root {}: {err}",
            project_root.display()
        )
    })?;

    let mut candidate = canonical_root.clone();
    for segment in safe_rel.split('/') {
        candidate.push(segment);
    }

    if candidate.exists() || fs::symlink_metadata(&candidate).is_ok() {
        let canonical_target = fs::canonicalize(&candidate).map_err(|err| {
            format!("failed to resolve diff path '{safe_rel}': {err}")
        })?;
        if !canonical_target.starts_with(&canonical_root) || canonical_target == canonical_root {
            return Err(format!(
                "diff path escapes project root boundary: {safe_rel}"
            ));
        }
    } else {
        let mut ancestor = candidate.parent();
        while let Some(dir) = ancestor {
            if dir.exists() {
                let canonical_dir = fs::canonicalize(dir).map_err(|err| {
                    format!("failed to resolve parent directory for '{safe_rel}': {err}")
                })?;
                if !canonical_dir.starts_with(&canonical_root) {
                    return Err(format!(
                        "diff path parent escapes project root boundary: {safe_rel}"
                    ));
                }
                break;
            }
            ancestor = dir.parent();
        }
    }

    Ok(safe_rel)
}

/// Validates a Git base ref to prevent flag injection and malformed inputs.
fn validate_git_ref(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("git base ref must not be empty".to_string());
    }
    if trimmed.starts_with('-') {
        return Err(format!("invalid git base ref (must not start with '-'): {trimmed}"));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\0')
    {
        return Err(format!("invalid git base ref: {trimmed}"));
    }
    Ok(trimmed.to_string())
}

/// Reads bounded UTF-8 source lines from an approved project file.
fn read_source_snippet_impl(
    project_root: &Path,
    approved: &ApprovedProjectsStore,
    rel_path: &str,
    line: Option<usize>,
    context_lines: Option<usize>,
    max_lines: Option<usize>,
) -> Result<SourceSnippet, String> {
    ensure_project_approved(approved, project_root)?;
    let (canonical_file, safe_rel) = resolve_safe_project_file(project_root, rel_path)?;

    let metadata = fs::metadata(&canonical_file)
        .map_err(|err| format!("failed to inspect file '{safe_rel}': {err}"))?;
    if metadata.len() > MAX_SNIPPET_FILE_BYTES {
        return Err(format!(
            "file '{safe_rel}' is too large to preview ({} bytes; max {} bytes)",
            metadata.len(),
            MAX_SNIPPET_FILE_BYTES
        ));
    }

    let bytes = fs::read(&canonical_file)
        .map_err(|err| format!("failed to read file '{safe_rel}': {err}"))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| format!("file '{safe_rel}' is not valid UTF-8 text"))?;

    let all_lines: Vec<&str> = text.lines().collect();
    let total_lines = all_lines.len();
    let focus_line = line.filter(|&l| l > 0);
    let capped_max = max_lines
        .unwrap_or(MAX_SNIPPET_LINES)
        .clamp(1, MAX_SNIPPET_LINES);

    if total_lines == 0 {
        return Ok(SourceSnippet {
            rel_path: safe_rel,
            start_line: 0,
            end_line: 0,
            total_lines: 0,
            focus_line,
            truncated: false,
            lines: Vec::new(),
        });
    }

    let (start_line, mut end_line) = if let Some(target) = focus_line {
        let clamped_target = target.clamp(1, total_lines);
        let ctx = context_lines
            .unwrap_or(DEFAULT_SNIPPET_CONTEXT_LINES)
            .min(MAX_SNIPPET_LINES / 2);
        let s = clamped_target.saturating_sub(ctx).max(1);
        let e = clamped_target.saturating_add(ctx).min(total_lines);
        (s, e.min(s.saturating_add(capped_max - 1)))
    } else {
        (1, total_lines.min(capped_max))
    };

    let mut lines = Vec::new();
    let mut byte_count = 0usize;
    let mut byte_truncated = false;
    for (idx, content) in all_lines[(start_line - 1)..end_line].iter().enumerate() {
        let next_bytes = content.len();
        if byte_count + next_bytes > MAX_SNIPPET_RESPONSE_BYTES {
            byte_truncated = true;
            end_line = start_line + idx.saturating_sub(1);
            if idx == 0 {
                end_line = start_line;
                let clipped: String = content
                    .chars()
                    .take(MAX_SNIPPET_RESPONSE_BYTES / 4)
                    .collect();
                lines.push(SourceSnippetLine {
                    line_number: start_line,
                    content: clipped,
                });
            }
            break;
        }
        byte_count += next_bytes;
        lines.push(SourceSnippetLine {
            line_number: start_line + idx,
            content: (*content).to_string(),
        });
    }

    let truncated = byte_truncated || start_line > 1 || end_line < total_lines;
    Ok(SourceSnippet {
        rel_path: safe_rel,
        start_line,
        end_line,
        total_lines,
        focus_line,
        truncated,
        lines,
    })
}

/// Bounds a unified diff string by maximum line and byte counts.
fn bound_diff_output(raw: &str, max_lines: usize, max_bytes: usize) -> (String, usize, bool) {
    let mut kept = Vec::new();
    let mut byte_count = 0usize;
    let mut truncated = false;

    for (idx, line) in raw.lines().enumerate() {
        if idx >= max_lines {
            truncated = true;
            break;
        }
        let added_bytes = line.len() + usize::from(!kept.is_empty());
        if byte_count + added_bytes > max_bytes {
            truncated = true;
            break;
        }
        byte_count += added_bytes;
        kept.push(line);
    }

    let line_count = kept.len();
    (kept.join("\n"), line_count, truncated)
}

/// Computes the bounded unified Git diff hunk for a single file using direct argv invocation.
fn get_git_diff_hunk_impl(
    project_root: &Path,
    approved: &ApprovedProjectsStore,
    rel_path: &str,
    base_ref: Option<&str>,
    diff_mode: Option<DiffMode>,
) -> Result<GitDiffHunk, String> {
    ensure_project_approved(approved, project_root)?;
    let safe_rel = validate_diff_path_within_root(project_root, rel_path)?;
    let canonical_root = fs::canonicalize(project_root).map_err(|err| {
        format!(
            "failed to canonicalize project root {}: {err}",
            project_root.display()
        )
    })?;

    let target_ref = match base_ref.map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) => validate_git_ref(r)?,
        None => {
            let resolved =
                resolve_default_base_ref(&canonical_root).map_err(|err| err.to_string())?;
            validate_git_ref(&resolved)?
        }
    };

    let diff_target = match diff_mode {
        Some(DiffMode::MergeBase) => {
            resolve_merge_base(&canonical_root, &target_ref).map_err(|err| err.to_string())?
        }
        Some(DiffMode::Uncommitted) => "HEAD".to_string(),
        None => target_ref.clone(),
    };

    let output = Command::new("git")
        .args([
            "-C",
            &canonical_root.to_string_lossy(),
            "diff",
            "--no-color",
            "--no-ext-diff",
            "-U3",
            &diff_target,
            "--",
            &safe_rel,
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("failed to run git diff: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("git diff exited with status {}", output.status)
        } else {
            format!("git diff failed: {stderr}")
        });
    }

    let raw_diff = String::from_utf8_lossy(&output.stdout);
    let (diff, line_count, truncated) =
        bound_diff_output(&raw_diff, MAX_DIFF_HUNK_LINES, MAX_DIFF_HUNK_BYTES);

    Ok(GitDiffHunk {
        rel_path: safe_rel,
        base_ref: target_ref,
        diff,
        line_count,
        truncated,
    })
}

/// Builds a shell-free `(program, args)` invocation for launching the configured editor.
fn build_editor_invocation(
    abs_file: &Path,
    line: Option<usize>,
    editor: Option<&str>,
) -> Result<(String, Vec<String>), String> {
    let file_str = abs_file.to_string_lossy().into_owned();
    let has_line = line.filter(|&l| l > 0);
    let target = match has_line {
        Some(l) => format!("{file_str}:{l}"),
        None => file_str.clone(),
    };

    let trimmed = editor.unwrap_or("code").trim();
    let normalized = if trimmed.is_empty() { "code" } else { trimmed };

    match normalized {
        "code" | "cursor" => Ok((normalized.to_string(), vec!["-g".to_string(), target])),
        "phpstorm" => {
            if let Some(l) = has_line {
                Ok((
                    "phpstorm".to_string(),
                    vec!["--line".to_string(), l.to_string(), file_str],
                ))
            } else {
                Ok(("phpstorm".to_string(), vec![file_str]))
            }
        }
        "zed" => Ok(("zed".to_string(), vec![target])),
        custom => {
            const UNSAFE_CHARS: &[char] = &[
                ';', '&', '|', '`', '$', '<', '>', '(', ')', '\n', '\r', '\0', '\'', '"',
            ];
            if custom.chars().any(|c| UNSAFE_CHARS.contains(&c)) {
                return Err(format!(
                    "editor command contains unsupported shell characters: {custom}"
                ));
            }
            let parts: Vec<&str> = custom.split_ascii_whitespace().collect();
            let Some((&program, rest)) = parts.split_first() else {
                return Err("editor command must not be empty".to_string());
            };
            let has_placeholder = rest
                .iter()
                .any(|p| p.contains("{target}") || p.contains("{file}") || p.contains("{line}"));
            let line_str = has_line.unwrap_or(1).to_string();
            let mut args: Vec<String> = rest
                .iter()
                .map(|part| {
                    part.replace("{target}", &target)
                        .replace("{file}", &file_str)
                        .replace("{line}", &line_str)
                })
                .collect();
            if !has_placeholder {
                args.push(target);
            }
            Ok((program.to_string(), args))
        }
    }
}

fn search_graph_nodes(
    graph: &ArchGraph,
    query: &str,
    limit: Option<usize>,
) -> Vec<SearchNodeResult> {
    let needle = query.trim().to_lowercase();
    let max_results = limit.unwrap_or(DEFAULT_SEARCH_LIMIT).clamp(1, MAX_SEARCH_LIMIT);

    let mut ranked: Vec<(u8, &Node)> = graph
        .nodes()
        .filter_map(|node| {
            if needle.is_empty() {
                return Some((3, node));
            }
            let label_lower = node.label.to_lowercase();
            if label_lower == needle {
                return Some((0, node));
            }
            if label_lower.starts_with(&needle) {
                return Some((1, node));
            }
            if label_lower.contains(&needle) {
                return Some((2, node));
            }
            let id_match = node.id.to_lowercase().contains(&needle);
            let layer_match = node.layer.as_str().to_lowercase().contains(&needle);
            let file_match = node
                .file
                .as_deref()
                .map(|f| f.to_lowercase().contains(&needle))
                .unwrap_or(false);
            if id_match || layer_match || file_match {
                Some((3, node))
            } else {
                None
            }
        })
        .collect();

    ranked.sort_by(|(rank_a, a), (rank_b, b)| {
        rank_a
            .cmp(rank_b)
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    ranked.truncate(max_results);

    ranked
        .into_iter()
        .map(|(_, node)| {
            let (parent_cluster_id, _, _) = cluster_assignment(node);
            SearchNodeResult {
                id: node.id.clone(),
                label: node.label.clone(),
                layer: node.layer.as_str().to_string(),
                parent_cluster_id,
                file: node.file.clone(),
                line: node.line,
            }
        })
        .collect()
}

fn build_cluster_diff_counts(
    graph: &ArchGraph,
    overlay: &GitDiffOverlay,
) -> BTreeMap<String, DiffBadgeCounts> {
    let mut counts: BTreeMap<String, DiffBadgeCounts> = BTreeMap::new();

    for id in &overlay.added_node_ids {
        if let Some(node) = graph.node(id) {
            let (cluster_id, _, _) = cluster_assignment(node);
            counts.entry(cluster_id).or_default().added += 1;
        }
    }
    for id in &overlay.modified_node_ids {
        if let Some(node) = graph.node(id) {
            let (cluster_id, _, _) = cluster_assignment(node);
            counts.entry(cluster_id).or_default().modified += 1;
        }
    }
    for id in &overlay.impacted_node_ids {
        if let Some(node) = graph.node(id) {
            let (cluster_id, _, _) = cluster_assignment(node);
            counts.entry(cluster_id).or_default().impacted += 1;
        }
    }

    counts
}

fn resolve_abs_file(project_root: &Path, rel_file: Option<&str>) -> Option<String> {
    let norm = normalize_posix_rel_path(rel_file?);
    if norm.is_empty() {
        return None;
    }
    let mut abs = project_root.to_path_buf();
    for segment in norm.split('/') {
        if !segment.is_empty() {
            abs.push(segment);
        }
    }
    Some(abs.to_string_lossy().into_owned())
}

fn sort_edge_details(edges: &mut [EdgeDetail]) {
    edges.sort_by(|a, b| {
        (
            a.other_label.as_str(),
            a.kind.as_str(),
            a.from_method.as_deref().unwrap_or(""),
            a.label.as_deref().unwrap_or(""),
        )
            .cmp(&(
                b.other_label.as_str(),
                b.kind.as_str(),
                b.from_method.as_deref().unwrap_or(""),
                b.label.as_deref().unwrap_or(""),
            ))
    });
}

fn build_node_details(
    graph: &ArchGraph,
    project_root: &Path,
    node_id: &str,
) -> Result<NodeDetails, String> {
    let trimmed = node_id.trim();
    if trimmed.is_empty() {
        return Err("node_id must not be empty".to_string());
    }

    let node = graph
        .node(trimmed)
        .ok_or_else(|| format!("node not found: {trimmed}"))?;
    let (parent_cluster_id, _, _) = cluster_assignment(node);
    let abs_file = resolve_abs_file(project_root, node.file.as_deref());

    let mut incoming: Vec<EdgeDetail> = graph
        .incoming_edges(trimmed)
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
        .outgoing_edges(trimmed)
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

    Ok(NodeDetails {
        node: node.clone(),
        parent_cluster_id,
        abs_file,
        incoming,
        outgoing,
    })
}

fn normalize_target_ids(target_ids: Vec<String>) -> Result<Vec<String>, String> {
    let cleaned: Vec<String> = target_ids
        .into_iter()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .collect();
    if cleaned.is_empty() {
        return Err("target_ids must not be empty".to_string());
    }
    Ok(cleaned)
}

fn build_clustered_graph(graph: &ArchGraph, expanded_clusters: Vec<String>) -> ClusteredGraphView {
    let expanded: BTreeSet<String> = expanded_clusters.into_iter().collect();
    graph.clustered_view(&expanded)
}

fn build_impact(
    graph: &ArchGraph,
    target_ids: Vec<String>,
    max_depth: Option<usize>,
) -> Result<ImpactResponse, String> {
    let cleaned = normalize_target_ids(target_ids)?;
    let depth = clamp_depth(max_depth);
    let target_refs: Vec<&str> = cleaned.iter().map(String::as_str).collect();
    Ok(ImpactResponse {
        depths: graph.impact(&target_refs, depth),
    })
}

fn build_feature_subgraph(
    graph: &ArchGraph,
    name: String,
    max_depth: Option<usize>,
    expanded_clusters: Option<Vec<String>>,
) -> Result<ClusteredGraphView, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("feature name must not be empty".to_string());
    }
    let depth = clamp_depth(max_depth);
    let expanded: BTreeSet<String> = expanded_clusters.unwrap_or_default().into_iter().collect();
    let subgraph = graph.feature_subgraph(trimmed, depth);
    Ok(subgraph.clustered_view(&expanded))
}

fn build_context_markdown(
    graph: &ArchGraph,
    target_ids: Vec<String>,
    max_depth: Option<usize>,
    max_nodes: Option<usize>,
) -> Result<String, String> {
    let cleaned = normalize_target_ids(target_ids)?;
    let depth = clamp_depth(max_depth);
    let max_nodes = clamp_max_nodes(max_nodes);
    let target_refs: Vec<&str> = cleaned.iter().map(String::as_str).collect();
    Ok(graph.render_context_markdown_with_options(
        &target_refs,
        ContextOptions {
            max_depth: depth,
            max_nodes,
        },
    ))
}

/// Opens the native folder picker from Rust, persists the selected directory to the allowlist,
/// and returns its canonicalized path (or `None` if cancelled).
#[tauri::command]
pub async fn pick_project_directory(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title("Open Project Folder — ArchSeam")
        .pick_folder(move |folder| {
            let _ = tx.send(folder);
        });

    let Some(file_path) = rx
        .await
        .map_err(|_| "folder picker was cancelled unexpectedly".to_string())?
    else {
        return Ok(None);
    };

    let raw_path = file_path
        .into_path()
        .map_err(|err| format!("selected path is not a valid local directory: {err}"))?;
    let canonical = validate_project_path(&raw_path.to_string_lossy())?;

    let mut approved = state.approved_projects.lock().await;
    let mut updated = approved.clone();
    updated.approve(&canonical)?;
    if let Some(allowlist_path) = &state.allowlist_path {
        updated.save_to_file(allowlist_path)?;
    }
    *approved = updated;

    Ok(Some(canonical.to_string_lossy().into_owned()))
}

/// Synchronizes the native `File -> Open Recent` submenu with the frontend's recent projects list.
#[tauri::command]
pub fn set_recent_projects(app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    crate::menu::update_recent_projects(&app, paths)
}

async fn scan_and_swap_workspace(
    state: &AppState,
    project_root: PathBuf,
    force_full: bool,
    no_scan: bool,
    stop_active_watcher: bool,
) -> Result<ProjectSummary, String> {
    if stop_active_watcher {
        // Stop any active watcher BEFORE taking scan_lock so WatchHandle::stop()
        // cannot deadlock against a watcher thread waiting on scan_lock.
        let mut watch = state.watch_handle.lock().await;
        if let Some(previous) = watch.take() {
            previous.stop();
        }
    }

    let options = WorkspaceScanOptions {
        no_scan,
        force_full,
        cache_path: None,
    };

    // Serialize disk/SQLite scans while keeping the workspace RwLock free during blocking I/O.
    let guard = state.scan_lock.clone().lock_owned().await;
    let scan_root = project_root.clone();
    let (guard, scan_result) = tauri::async_runtime::spawn_blocking(move || {
        // Hold scan_lock inside the blocking closure so cancelling the IPC future cannot release it mid-scan,
        // and return it so the workspace swap below remains serialized with the scan.
        let result = scan_workspace(&scan_root, &options);
        (guard, result)
    })
    .await
    .map_err(|err| format!("scan task failed: {err}"))?;
    let scan_result = scan_result.map_err(|err| err.to_string())?;

    let loaded = LoadedWorkspace {
        project_root,
        graph: scan_result.graph,
        diagnostics: scan_result.diagnostics,
        cache_path: scan_result.cache_path,
        from_cache: scan_result.from_cache,
        updated_files: scan_result.updated_files,
        removed_files: scan_result.removed_files,
        reused_files: scan_result.reused_files,
    };
    let summary = project_summary(&loaded);

    {
        let mut workspace = state.workspace.write().await;
        *workspace = Some(loaded);
    }
    drop(guard);

    Ok(summary)
}

/// Scans or loads a cached project directory and sets it as the active workspace.
#[tauri::command]
pub async fn open_project(
    path: String,
    force_full: Option<bool>,
    no_scan: Option<bool>,
    state: State<'_, AppState>,
) -> Result<ProjectSummary, String> {
    let project_root = validate_project_path(&path)?;
    {
        let approved = state.approved_projects.lock().await;
        ensure_project_approved(&approved, &project_root)?;
    }

    let should_stop_watch = {
        let watch = state.watch_handle.lock().await;
        watch
            .as_ref()
            .is_some_and(|handle| handle.project_root() != project_root.as_path())
    };

    scan_and_swap_workspace(
        &state,
        project_root,
        force_full.unwrap_or(false),
        no_scan.unwrap_or(false),
        should_stop_watch,
    )
    .await
}

/// Lists non-bare sibling Git worktrees for the approved active workspace.
#[tauri::command]
pub async fn list_worktrees(state: State<'_, AppState>) -> Result<Vec<WorktreeInfo>, String> {
    let active_root = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        ws.project_root.clone()
    };
    {
        let approved = state.approved_projects.lock().await;
        ensure_project_approved(&approved, &active_root)?;
    }

    tauri::async_runtime::spawn_blocking(move || list_sibling_worktrees(&active_root))
        .await
        .map_err(|err| format!("worktree discovery task failed: {err}"))?
}

/// Verifies that `path` is a sibling worktree of the approved active repository and switches to it.
#[tauri::command]
pub async fn switch_worktree(
    path: String,
    no_scan: Option<bool>,
    state: State<'_, AppState>,
) -> Result<ProjectSummary, String> {
    let active_root = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        ws.project_root.clone()
    };
    {
        let approved = state.approved_projects.lock().await;
        ensure_project_approved(&approved, &active_root)?;
    }

    let target_input = validate_project_path(&path)?;
    let verify_active = active_root.clone();
    let canonical_target = tauri::async_runtime::spawn_blocking(move || {
        verify_sibling_worktree(&verify_active, &target_input)
    })
    .await
    .map_err(|err| format!("worktree verification task failed: {err}"))??;

    // Grant in-memory session approval to the verified sibling worktree without weakening
    // persisted allowlist enforcement for unrelated directories.
    {
        let mut approved = state.approved_projects.lock().await;
        approved.approve(&canonical_target)?;
    }

    scan_and_swap_workspace(
        &state,
        canonical_target,
        false,
        no_scan.unwrap_or(false),
        true,
    )
    .await
}

/// Returns the clustered progressive-disclosure view of the currently loaded workspace graph.
#[tauri::command]
pub async fn get_clustered_graph(
    expanded_clusters: Vec<String>,
    state: State<'_, AppState>,
) -> Result<ClusteredGraphView, String> {
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    Ok(build_clustered_graph(&ws.graph, expanded_clusters))
}

/// Computes reverse-dependency impact for the specified target node IDs.
#[tauri::command]
pub async fn get_impact(
    target_ids: Vec<String>,
    max_depth: Option<usize>,
    state: State<'_, AppState>,
) -> Result<ImpactResponse, String> {
    let cleaned = normalize_target_ids(target_ids)?;
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    build_impact(&ws.graph, cleaned, max_depth)
}

/// Traces bounded downstream execution flow starting from `start_id`.
#[tauri::command]
pub async fn trace_downstream_flow(
    start_id: String,
    max_depth: Option<usize>,
    max_nodes: Option<usize>,
    state: State<'_, AppState>,
) -> Result<FlowTraceResponse, String> {
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    build_downstream_flow(&ws.graph, start_id, max_depth, max_nodes)
}

/// Finds the shortest path and bounded simple paths between `from_id` and `to_id`.
#[tauri::command]
pub async fn find_paths(
    from_id: String,
    to_id: String,
    max_depth: Option<usize>,
    max_paths: Option<usize>,
    state: State<'_, AppState>,
) -> Result<PathSearchResponse, String> {
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    build_paths(&ws.graph, from_id, to_id, max_depth, max_paths)
}

/// Extracts a bounded feature/domain subgraph and returns it as a clustered graph view.
#[tauri::command]
pub async fn get_feature_subgraph(
    name: String,
    max_depth: Option<usize>,
    expanded_clusters: Option<Vec<String>>,
    state: State<'_, AppState>,
) -> Result<ClusteredGraphView, String> {
    if name.trim().is_empty() {
        return Err("feature name must not be empty".to_string());
    }
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    build_feature_subgraph(&ws.graph, name, max_depth, expanded_clusters)
}

/// Renders a Markdown architecture context packet for the specified target node IDs.
#[tauri::command]
pub async fn get_context_markdown(
    target_ids: Vec<String>,
    max_depth: Option<usize>,
    max_nodes: Option<usize>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let cleaned = normalize_target_ids(target_ids)?;
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    build_context_markdown(&ws.graph, cleaned, max_depth, max_nodes)
}

/// Computes a Git diff architecture overlay against `base_ref` (or the repository default ref).
#[tauri::command]
pub async fn get_git_diff_overlay(
    base_ref: Option<String>,
    max_depth: Option<usize>,
    diff_mode: Option<DiffMode>,
    state: State<'_, AppState>,
) -> Result<GitDiffOverlayResponse, String> {
    let project_root = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        ws.project_root.clone()
    };

    let requested_ref = base_ref
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (resolved_ref, effective_mode, merge_base, changed_files) =
        tauri::async_runtime::spawn_blocking(move || {
            let target_ref = match requested_ref {
                Some(r) => r,
                None => resolve_default_base_ref(&project_root).map_err(|err| err.to_string())?,
            };
            match diff_mode {
                Some(mode) => {
                    let (mb, files) =
                        collect_git_changed_files_with_mode(&project_root, &target_ref, mode)
                            .map_err(|err| err.to_string())?;
                    Ok::<_, String>((target_ref, mode, mb, files))
                }
                None => {
                    let files = collect_git_changed_files(&project_root, &target_ref)
                        .map_err(|err| err.to_string())?;
                    Ok::<_, String>((target_ref, DiffMode::MergeBase, None, files))
                }
            }
        })
        .await
        .map_err(|err| format!("git diff task failed: {err}"))??;

    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    let overlay = ws.graph.compute_git_diff_overlay_with_mode(
        resolved_ref,
        effective_mode,
        merge_base,
        &changed_files,
        clamp_depth(max_depth),
    );
    let cluster_counts = build_cluster_diff_counts(&ws.graph, &overlay);

    Ok(GitDiffOverlayResponse {
        overlay,
        cluster_counts,
    })
}

/// Computes a semantic graph diff and structural review alerts against `base_ref` (or the default ref).
#[tauri::command]
pub async fn get_structural_diff(
    base_ref: Option<String>,
    diff_mode: Option<DiffMode>,
    state: State<'_, AppState>,
) -> Result<StructuralDiffResponse, String> {
    let (project_root, head_graph) = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        (ws.project_root.clone(), ws.graph.clone())
    };
    {
        let approved = state.approved_projects.lock().await;
        ensure_project_approved(&approved, &project_root)?;
    }

    let requested_ref = base_ref
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let effective_mode = diff_mode.unwrap_or(DiffMode::MergeBase);

    tauri::async_runtime::spawn_blocking(move || {
        let resolved_ref = match requested_ref {
            Some(r) => validate_git_ref(&r)?,
            None => resolve_default_base_ref(&project_root).map_err(|err| err.to_string())?,
        };
        let (merge_base, target_ref) = match effective_mode {
            DiffMode::MergeBase => {
                let mb = resolve_merge_base(&project_root, &resolved_ref)
                    .map_err(|err| err.to_string())?;
                (Some(mb.clone()), mb)
            }
            DiffMode::Uncommitted => (None, "HEAD".to_string()),
        };

        let result = diff_workspace_against_ref(
            &project_root,
            &head_graph,
            &target_ref,
            DiffOptions::default(),
        )
        .map_err(|err| err.to_string())?;
        let alert_counts = build_structural_alert_counts(&result.alerts);

        Ok(StructuralDiffResponse {
            base_ref: resolved_ref,
            diff_mode: effective_mode,
            merge_base,
            diff: result.diff,
            alerts: result.alerts,
            alert_counts,
            base_diagnostics: result.base_diagnostics,
        })
    })
    .await
    .map_err(|err| format!("structural diff task failed: {err}"))?
}

async fn active_approved_project_root(state: &AppState) -> Result<PathBuf, String> {
    let project_root = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        ws.project_root.clone()
    };
    let approved = state.approved_projects.lock().await;
    ensure_project_approved(&approved, &project_root)?;
    Ok(project_root)
}

/// Lists open GitHub pull requests for the approved active workspace via the `gh` CLI.
#[tauri::command]
pub async fn list_github_prs(
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<PullRequestSummary>, String> {
    let project_root = active_approved_project_root(&state).await?;
    let effective_limit = limit.unwrap_or(DEFAULT_PR_LIST_LIMIT);

    tauri::async_runtime::spawn_blocking(move || {
        list_prs_with_runner(&SystemCommandRunner, &project_root, effective_limit)
            .map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("github pr list task failed: {err}"))?
}

/// Fetches a GitHub PR's isolated refs, runs a ref-to-ref semantic diff, and caches the review.
#[tauri::command]
pub async fn load_github_pr_review(
    pr_number: u64,
    state: State<'_, AppState>,
) -> Result<PrReviewResult, String> {
    let project_root = active_approved_project_root(&state).await?;

    let meta_root = project_root.clone();
    let pr = tauri::async_runtime::spawn_blocking(move || {
        get_pr_view_with_runner(&SystemCommandRunner, &meta_root, pr_number)
            .map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("github pr view task failed: {err}"))??;

    {
        let cache = state.pr_review_cache.lock().await;
        if let Some(cached) = cache.get(&(project_root.clone(), pr_number)) {
            if cached.pr.head_sha == pr.head_sha {
                return Ok(cached.clone());
            }
        }
    }

    let scan_root = project_root.clone();
    let pr_for_task = pr.clone();
    let review = tauri::async_runtime::spawn_blocking(move || {
        let (base_local_ref, head_local_ref) = fetch_pr_refs_with_runner(
            &SystemCommandRunner,
            &scan_root,
            pr_number,
            &pr_for_task.base_ref,
        )
        .map_err(|err| err.to_string())?;

        let diff_result = diff_ref_against_ref(
            &scan_root,
            &base_local_ref,
            &head_local_ref,
            DiffOptions::default(),
        )
        .map_err(|err| err.to_string())?;

        let cluster_counts =
            build_cluster_diff_counts(&diff_result.head_graph, &diff_result.overlay)
                .into_iter()
                .map(|(cluster_id, counts)| {
                    (
                        cluster_id,
                        archseam_core::DiffBadgeCounts {
                            added: counts.added,
                            modified: counts.modified,
                            impacted: counts.impacted,
                        },
                    )
                })
                .collect();
        let alert_counts = build_pr_alert_counts(&diff_result.alerts);

        Ok::<PrReviewResult, String>(PrReviewResult {
            pr: pr_for_task,
            merge_base: diff_result.merge_base,
            overlay: diff_result.overlay,
            cluster_counts,
            diff: diff_result.diff,
            alerts: diff_result.alerts,
            alert_counts,
            base_diagnostics: diff_result.base_diagnostics,
            head_diagnostics: diff_result.head_diagnostics,
        })
    })
    .await
    .map_err(|err| format!("github pr review task failed: {err}"))??;

    {
        let mut cache = state.pr_review_cache.lock().await;
        cache.insert((project_root, pr_number), review.clone());
    }

    Ok(review)
}

/// Renders the cached GitHub PR architecture review as Markdown.
#[tauri::command]
pub async fn get_pr_review_markdown(
    pr_number: u64,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let project_root = active_approved_project_root(&state).await?;
    let cache = state.pr_review_cache.lock().await;
    let cached = cache
        .get(&(project_root, pr_number))
        .ok_or_else(|| format!("PR #{pr_number} review is not loaded yet"))?;
    Ok(render_pr_review_markdown(cached))
}

/// Posts a Markdown comment body to a GitHub pull request via `gh pr comment --body-file -`.
#[tauri::command]
pub async fn post_github_pr_comment(
    pr_number: u64,
    body: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let project_root = active_approved_project_root(&state).await?;

    tauri::async_runtime::spawn_blocking(move || {
        post_pr_comment_with_runner(&SystemCommandRunner, &project_root, pr_number, &body)
            .map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("github pr comment task failed: {err}"))?
}

/// Returns node metadata, resolved absolute file path, and sorted incoming/outgoing edge details.
#[tauri::command]
pub async fn get_node_details(
    node_id: String,
    state: State<'_, AppState>,
) -> Result<NodeDetails, String> {
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    build_node_details(&ws.graph, &ws.project_root, &node_id)
}

/// Searches all nodes in the loaded architecture graph, including collapsed clusters.
#[tauri::command]
pub async fn search_nodes(
    query: String,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<SearchNodeResult>, String> {
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    Ok(search_graph_nodes(&ws.graph, &query, limit))
}

/// Returns all non-fatal scan diagnostics recorded for the currently loaded workspace.
#[tauri::command]
pub async fn get_diagnostics(state: State<'_, AppState>) -> Result<Vec<ScanDiagnostic>, String> {
    let workspace = state.workspace.read().await;
    let ws = workspace
        .as_ref()
        .ok_or_else(|| "no project is currently loaded".to_string())?;
    Ok(ws.diagnostics.clone())
}

/// Starts debounced live file watching for the currently loaded workspace.
#[tauri::command]
pub async fn start_watch(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let project_root = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        ws.project_root.clone()
    };

    let mut watch = state.watch_handle.lock().await;
    if watch
        .as_ref()
        .is_some_and(|handle| handle.project_root() == project_root.as_path())
    {
        return Ok(true);
    }
    if let Some(previous) = watch.take() {
        previous.stop();
    }

    let workspace = std::sync::Arc::clone(&state.workspace);
    let scan_lock = std::sync::Arc::clone(&state.scan_lock);
    let app_handle = app.clone();
    let handle = start_watcher(project_root, workspace, scan_lock, move |payload| {
        if let Err(err) = app_handle.emit(WATCH_UPDATED_EVENT, payload) {
            eprintln!("[watch] failed to emit workspace update: {err}");
        }
    })?;
    *watch = Some(handle);
    Ok(true)
}

/// Reads a bounded source snippet for a file strictly within the approved active project root.
#[tauri::command]
pub async fn get_source_snippet(
    rel_path: String,
    line: Option<usize>,
    context_lines: Option<usize>,
    max_lines: Option<usize>,
    state: State<'_, AppState>,
) -> Result<SourceSnippet, String> {
    let project_root = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        ws.project_root.clone()
    };
    let approved = state.approved_projects.lock().await.clone();

    tauri::async_runtime::spawn_blocking(move || {
        read_source_snippet_impl(
            &project_root,
            &approved,
            &rel_path,
            line,
            context_lines,
            max_lines,
        )
    })
    .await
    .map_err(|err| format!("source snippet task failed: {err}"))?
}

/// Returns the bounded unified Git diff hunk for a file within the approved active project root.
#[tauri::command]
pub async fn get_git_diff_hunk(
    rel_path: String,
    base_ref: Option<String>,
    diff_mode: Option<DiffMode>,
    state: State<'_, AppState>,
) -> Result<GitDiffHunk, String> {
    let project_root = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        ws.project_root.clone()
    };
    let approved = state.approved_projects.lock().await.clone();

    tauri::async_runtime::spawn_blocking(move || {
        get_git_diff_hunk_impl(
            &project_root,
            &approved,
            &rel_path,
            base_ref.as_deref(),
            diff_mode,
        )
    })
    .await
    .map_err(|err| format!("git diff hunk task failed: {err}"))?
}

/// Launches the configured editor directly without shell interpolation for a file in the approved workspace.
#[tauri::command]
pub async fn open_in_ide(
    rel_path: String,
    line: Option<usize>,
    editor: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let project_root = {
        let workspace = state.workspace.read().await;
        let ws = workspace
            .as_ref()
            .ok_or_else(|| "no project is currently loaded".to_string())?;
        ws.project_root.clone()
    };
    let approved = state.approved_projects.lock().await.clone();
    ensure_project_approved(&approved, &project_root)?;
    let (canonical_file, _) = resolve_safe_project_file(&project_root, &rel_path)?;
    let (program, args) = build_editor_invocation(&canonical_file, line, editor.as_deref())?;

    Command::new(&program)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("failed to launch editor '{program}': {err}"))?;

    Ok(())
}

/// Stops any active live file watcher.
#[tauri::command]
pub async fn stop_watch(state: State<'_, AppState>) -> Result<bool, String> {
    let mut watch = state.watch_handle.lock().await;
    if let Some(handle) = watch.take() {
        handle.stop();
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use archseam_core::{Confidence, Edge, EdgeKind, Layer, Node, RuntimeSignals};

    fn sample_graph() -> ArchGraph {
        let mut graph = ArchGraph::new();
        graph.add_node(Node {
            id: "route:POST /orders".into(),
            label: "POST /orders".into(),
            layer: Layer::Route,
            domain: None,
            file: Some("routes/web.php".into()),
            line: Some(14),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "action:CreateOrder".into(),
            label: "CreateOrder".into(),
            layer: Layer::Action,
            domain: Some("Orders".into()),
            file: Some("app/Actions/CreateOrder.php".into()),
            line: Some(8),
            signals: RuntimeSignals {
                uses_transaction: true,
                ..RuntimeSignals::default()
            },
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "model:Order".into(),
            label: "Order".into(),
            layer: Layer::Model,
            domain: Some("Orders".into()),
            file: Some("app/Models/Order.php".into()),
            line: Some(5),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
        graph.add_edge(Edge {
            from: "route:POST /orders".into(),
            to: "action:CreateOrder".into(),
            kind: EdgeKind::RouteAction,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "action:CreateOrder".into(),
            to: "model:Order".into(),
            kind: EdgeKind::Writes,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        graph
    }

    #[test]
    fn get_impact_rejects_empty_target_ids() {
        let graph = sample_graph();
        assert!(build_impact(&graph, vec![], None).is_err());
        assert!(build_impact(&graph, vec!["   ".into()], None).is_err());
    }

    #[test]
    fn get_feature_subgraph_rejects_empty_name() {
        let graph = sample_graph();
        assert!(build_feature_subgraph(&graph, "  ".into(), None, None).is_err());
    }

    #[test]
    fn get_context_markdown_rejects_empty_target_ids() {
        let graph = sample_graph();
        assert!(build_context_markdown(&graph, vec![], None, None).is_err());
    }

    #[test]
    fn clustered_impact_feature_and_context_queries_return_expected_results() {
        let graph = sample_graph();

        let collapsed = build_clustered_graph(&graph, vec![]);
        assert_eq!(collapsed.clusters.len(), 2);
        assert!(collapsed.nodes.is_empty());

        let expanded = build_clustered_graph(&graph, vec!["domain:orders".into()]);
        assert_eq!(expanded.nodes.len(), 2);

        let impact = build_impact(&graph, vec!["model:Order".into()], Some(2)).expect("impact");
        assert_eq!(impact.depths.get(&1).map(Vec::len), Some(1));
        assert_eq!(impact.depths.get(&2).map(Vec::len), Some(1));

        let feature = build_feature_subgraph(
            &graph,
            "Orders".into(),
            Some(1),
            Some(vec!["domain:orders".into()]),
        )
        .expect("feature subgraph");
        assert_eq!(feature.total_node_count, 3);
        assert_eq!(feature.nodes.len(), 2);

        let markdown =
            build_context_markdown(&graph, vec!["model:Order".into()], Some(2), Some(10))
                .expect("context markdown");
        assert!(markdown.contains("# Architecture Context Packet"));
        assert!(markdown.contains("## Target: `Order` (model)"));
        assert!(markdown.contains("CreateOrder"));
    }

    #[test]
    fn build_node_details_returns_neighbors_and_abs_file() {
        let graph = sample_graph();
        let details = build_node_details(&graph, Path::new("/repo"), "action:CreateOrder")
            .expect("node details");

        assert_eq!(details.node.id, "action:CreateOrder");
        assert_eq!(details.parent_cluster_id, "domain:orders");
        assert_eq!(
            details.abs_file.as_deref(),
            Some("/repo/app/Actions/CreateOrder.php")
        );
        assert_eq!(details.incoming.len(), 1);
        assert_eq!(details.incoming[0].other_id, "route:POST /orders");
        assert_eq!(details.incoming[0].other_cluster_id, "layer:route");
        assert_eq!(details.outgoing.len(), 1);
        assert_eq!(details.outgoing[0].other_id, "model:Order");
        assert_eq!(details.outgoing[0].other_cluster_id, "domain:orders");
    }

    #[test]
    fn build_node_details_rejects_empty_and_missing_ids() {
        let graph = sample_graph();
        assert!(build_node_details(&graph, Path::new("/repo"), "  ").is_err());
        assert!(build_node_details(&graph, Path::new("/repo"), "missing:node").is_err());
    }

    #[test]
    fn build_cluster_diff_counts_aggregates_per_cluster() {
        let graph = sample_graph();
        let mut changed = BTreeMap::new();
        changed.insert(
            "app/Actions/CreateOrder.php".to_string(),
            archseam_core::FileChangeStatus::Modified,
        );
        changed.insert(
            "app/Models/Order.php".to_string(),
            archseam_core::FileChangeStatus::Added,
        );
        let overlay = graph.compute_git_diff_overlay("main", &changed, 2);
        let counts = build_cluster_diff_counts(&graph, &overlay);

        assert_eq!(
            counts.get("domain:orders"),
            Some(&DiffBadgeCounts {
                added: 1,
                modified: 1,
                impacted: 0,
            })
        );
        assert_eq!(
            counts.get("layer:route"),
            Some(&DiffBadgeCounts {
                added: 0,
                modified: 0,
                impacted: 1,
            })
        );
    }

    #[test]
    fn search_nodes_matches_collapsed_clusters_case_insensitively_and_limits() {
        let graph = sample_graph();
        // Verify all clusters are collapsed by default in clustered view.
        let collapsed = build_clustered_graph(&graph, vec![]);
        assert!(collapsed.nodes.is_empty());

        let matches = search_graph_nodes(&graph, "createorder", None);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, "action:CreateOrder");
        assert_eq!(matches[0].label, "CreateOrder");
        assert_eq!(matches[0].layer, "action");
        assert_eq!(matches[0].parent_cluster_id, "domain:orders");
        assert_eq!(
            matches[0].file.as_deref(),
            Some("app/Actions/CreateOrder.php")
        );
        assert_eq!(matches[0].line, Some(8));

        let by_file = search_graph_nodes(&graph, "routes/web", None);
        assert_eq!(by_file.len(), 1);
        assert_eq!(by_file[0].id, "route:POST /orders");

        let limited = search_graph_nodes(&graph, "order", Some(2));
        assert_eq!(limited.len(), 2);
        // Exact label match "Order" ranks ahead of "CreateOrder" and "POST /orders".
        assert_eq!(limited[0].id, "model:Order");
        assert_eq!(limited[1].id, "action:CreateOrder");

        assert!(search_graph_nodes(&graph, "does-not-exist", None).is_empty());
    }

    #[test]
    fn search_nodes_handles_empty_query() {
        let graph = sample_graph();
        let all = search_graph_nodes(&graph, "   ", Some(10));
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn loaded_workspace_preserves_diagnostics() {
        use archseam_core::DiagnosticSeverity;
        use std::path::PathBuf;

        let diagnostics = vec![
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
        ];
        let ws = LoadedWorkspace {
            project_root: PathBuf::from("/repo"),
            graph: sample_graph(),
            diagnostics: diagnostics.clone(),
            cache_path: PathBuf::from("/repo/.archseam/graph.db"),
            from_cache: false,
            updated_files: 0,
            removed_files: 0,
            reused_files: 0,
        };
        assert_eq!(ws.diagnostics, diagnostics);
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock drift")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "archseam-desktop-cmd-{prefix}-{}-{nanos}",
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

    fn approved_store(root: &Path) -> ApprovedProjectsStore {
        let mut store = ApprovedProjectsStore::default();
        store.approve(root).expect("approve temp root");
        store
    }

    #[test]
    fn sanitize_relative_path_rejects_traversal_and_absolute_paths() {
        assert!(sanitize_relative_path("").is_err());
        assert!(sanitize_relative_path("   ").is_err());
        assert!(sanitize_relative_path("/etc/passwd").is_err());
        assert!(sanitize_relative_path("\\windows\\system32").is_err());
        assert!(sanitize_relative_path("C:\\Windows\\win.ini").is_err());
        assert!(sanitize_relative_path("../secret.txt").is_err());
        assert!(sanitize_relative_path("src/../../secret.txt").is_err());
        assert!(sanitize_relative_path("src/ok.rs\0.png").is_err());
        assert_eq!(
            sanitize_relative_path("src/./orders\\order.rs").expect("valid path"),
            "src/orders/order.rs"
        );
    }

    #[test]
    fn read_source_snippet_enforces_approval_and_boundaries() {
        let project = TempDir::new("snippet-ok");
        let outside = TempDir::new("snippet-out");
        let inside_file = project.0.join("src/main.rs");
        fs::create_dir_all(inside_file.parent().unwrap()).expect("create src dir");
        fs::write(&inside_file, "fn main() {\n    println!(\"hi\");\n}\n").expect("write file");
        let outside_file = outside.0.join("secret.txt");
        fs::write(&outside_file, "top secret").expect("write outside file");

        let empty_store = ApprovedProjectsStore::default();
        let err = read_source_snippet_impl(
            &project.0,
            &empty_store,
            "src/main.rs",
            None,
            None,
            None,
        )
        .expect_err("unapproved project must fail");
        assert!(err.contains("not approved"));

        let store = approved_store(&project.0);
        assert!(read_source_snippet_impl(
            &project.0,
            &store,
            "../secret.txt",
            None,
            None,
            None,
        )
        .is_err());
        assert!(read_source_snippet_impl(
            &project.0,
            &store,
            &outside_file.to_string_lossy(),
            None,
            None,
            None,
        )
        .is_err());

        #[cfg(unix)]
        {
            let link_path = project.0.join("src/escape.rs");
            std::os::unix::fs::symlink(&outside_file, &link_path).expect("create symlink");
            let sym_err = read_source_snippet_impl(
                &project.0,
                &store,
                "src/escape.rs",
                None,
                None,
                None,
            )
            .expect_err("symlink escaping root must fail");
            assert!(sym_err.contains("escapes project root"));
        }
    }

    #[test]
    fn read_source_snippet_slices_lines_and_bounds_max_lines() {
        let project = TempDir::new("snippet-slice");
        let file = project.0.join("sample.txt");
        let content: String = (1..=300).map(|i| format!("line {i}\n")).collect();
        fs::write(&file, content).expect("write sample");
        let store = approved_store(&project.0);

        let centered =
            read_source_snippet_impl(&project.0, &store, "sample.txt", Some(50), Some(3), Some(20))
                .expect("centered snippet");
        assert_eq!(centered.start_line, 47);
        assert_eq!(centered.end_line, 53);
        assert_eq!(centered.total_lines, 300);
        assert_eq!(centered.focus_line, Some(50));
        assert!(centered.truncated);
        assert_eq!(centered.lines.len(), 7);
        assert_eq!(centered.lines[0].content, "line 47");
        assert_eq!(centered.lines[3].line_number, 50);

        let capped =
            read_source_snippet_impl(&project.0, &store, "sample.txt", None, None, Some(500))
                .expect("capped snippet");
        assert_eq!(capped.start_line, 1);
        assert_eq!(capped.end_line, MAX_SNIPPET_LINES);
        assert_eq!(capped.lines.len(), MAX_SNIPPET_LINES);
        assert!(capped.truncated);
    }

    #[test]
    fn validate_git_ref_rejects_flag_injection_and_whitespace() {
        assert!(validate_git_ref("").is_err());
        assert!(validate_git_ref("--exec=whoami").is_err());
        assert!(validate_git_ref("-U999").is_err());
        assert!(validate_git_ref("main --stat").is_err());
        assert_eq!(validate_git_ref("  origin/main ").expect("valid ref"), "origin/main");
    }

    #[test]
    fn bound_diff_output_clips_by_line_and_byte_limits() {
        let raw = "diff --git a/a.rs b/a.rs\n@@ -1 +1 @@\n-old\n+new\n";
        let (clipped, count, truncated) = bound_diff_output(raw, 2, 1024);
        assert_eq!(count, 2);
        assert!(truncated);
        assert_eq!(clipped, "diff --git a/a.rs b/a.rs\n@@ -1 +1 @@");

        let (full, full_count, full_truncated) = bound_diff_output(raw, 50, 1024);
        assert_eq!(full_count, 4);
        assert!(!full_truncated);
        assert!(full.contains("+new"));
    }

    #[test]
    fn build_editor_invocation_builds_safe_argv_and_rejects_shell_chars() {
        let file = Path::new("/repo/app/Actions/CreateOrder.php");

        let (prog, args) = build_editor_invocation(file, Some(14), Some("code")).expect("code");
        assert_eq!(prog, "code");
        assert_eq!(args, vec!["-g", "/repo/app/Actions/CreateOrder.php:14"]);

        let (prog, args) =
            build_editor_invocation(file, Some(14), Some("phpstorm")).expect("phpstorm");
        assert_eq!(prog, "phpstorm");
        assert_eq!(args, vec!["--line", "14", "/repo/app/Actions/CreateOrder.php"]);

        let (prog, args) = build_editor_invocation(file, Some(7), Some("nvim +{line} {file}"))
            .expect("custom template");
        assert_eq!(prog, "nvim");
        assert_eq!(args, vec!["+7", "/repo/app/Actions/CreateOrder.php"]);

        assert!(build_editor_invocation(file, Some(1), Some("code; rm -rf /")).is_err());
        assert!(build_editor_invocation(file, Some(1), Some("code $(id)")).is_err());
        assert!(build_editor_invocation(file, Some(1), Some("code && whoami")).is_err());
    }

    #[test]
    fn get_git_diff_hunk_returns_unified_diff_for_modified_file() {
        let project = TempDir::new("diff-hunk");
        let run_git = |args: &[&str]| {
            let status = Command::new("git")
                .current_dir(&project.0)
                .args(args)
                .status()
                .expect("run git");
            assert!(status.success(), "git {args:?} failed");
        };

        run_git(&["init"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);
        let file = project.0.join("hello.txt");
        fs::write(&file, "line1\nline2\n").expect("write initial");
        run_git(&["add", "hello.txt"]);
        run_git(&["commit", "-m", "initial"]);

        fs::write(&file, "line1\nline2-updated\n").expect("modify file");
        let store = approved_store(&project.0);

        let hunk = get_git_diff_hunk_impl(&project.0, &store, "hello.txt", Some("HEAD"), None)
            .expect("git diff hunk");
        assert_eq!(hunk.rel_path, "hello.txt");
        assert_eq!(hunk.base_ref, "HEAD");
        assert!(hunk.diff.contains("-line2"));
        assert!(hunk.diff.contains("+line2-updated"));
        assert!(!hunk.truncated);

        assert!(
            get_git_diff_hunk_impl(&project.0, &store, "hello.txt", Some("--exec=id"), None)
                .is_err()
        );
        assert!(
            get_git_diff_hunk_impl(&project.0, &store, "../escape.txt", Some("HEAD"), None)
                .is_err()
        );
    }

    #[test]
    fn build_structural_alert_counts_aggregates_severities_and_kinds() {
        let alerts = vec![
            StructuralAlert {
                id: "lost-signal:a:uses_row_lock".into(),
                kind: StructuralAlertKind::LostSignal,
                severity: AlertSeverity::Critical,
                title: "Lost row lock".into(),
                message: "dropped uses_row_lock".into(),
                node_ids: vec!["a".into()],
                edge_refs: Vec::new(),
                signal_field: Some("uses_row_lock".into()),
            },
            StructuralAlert {
                id: "new-cycle:a|b".into(),
                kind: StructuralAlertKind::NewCycle,
                severity: AlertSeverity::Critical,
                title: "New cycle".into(),
                message: "a <-> b".into(),
                node_ids: vec!["a".into(), "b".into()],
                edge_refs: vec!["a->b".into(), "b->a".into()],
                signal_field: None,
            },
            StructuralAlert {
                id: "cross-domain:a->c:calls".into(),
                kind: StructuralAlertKind::CrossDomainEdge,
                severity: AlertSeverity::Warning,
                title: "Cross-domain".into(),
                message: "Orders -> Billing".into(),
                node_ids: vec!["a".into(), "c".into()],
                edge_refs: vec!["a->c".into()],
                signal_field: None,
            },
        ];

        let counts = build_structural_alert_counts(&alerts);
        assert_eq!(counts.total, 3);
        assert_eq!(counts.critical, 2);
        assert_eq!(counts.warning, 1);
        assert_eq!(counts.lost_signals, 1);
        assert_eq!(counts.new_cycles, 1);
        assert_eq!(counts.cross_domain_edges, 1);
    }

    #[test]
    fn build_downstream_flow_validates_inputs_clamps_bounds_and_collects_clusters() {
        let mut graph = ArchGraph::new();
        for (id, layer, domain) in [
            ("route:POST /orders", Layer::Route, None),
            ("action:CreateOrder", Layer::Action, Some("Orders")),
            ("model:Order", Layer::Model, Some("Orders")),
            ("job:Notify", Layer::Job, Some("Notifications")),
        ] {
            graph.add_node(Node {
                id: id.into(),
                label: id.into(),
                layer,
                domain: domain.map(String::from),
                file: None,
                line: None,
                signals: RuntimeSignals::default(),
                symbols: Vec::new(),
            });
        }
        graph.add_edge(archseam_core::Edge {
            from: "route:POST /orders".into(),
            to: "action:CreateOrder".into(),
            kind: archseam_core::EdgeKind::RouteAction,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        graph.add_edge(archseam_core::Edge {
            from: "action:CreateOrder".into(),
            to: "model:Order".into(),
            kind: archseam_core::EdgeKind::Writes,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        graph.add_edge(archseam_core::Edge {
            from: "model:Order".into(),
            to: "job:Notify".into(),
            kind: archseam_core::EdgeKind::DispatchesJob,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        assert!(build_downstream_flow(&graph, "  ".into(), None, None).is_err());
        assert!(build_downstream_flow(&graph, "missing".into(), None, None).is_err());

        let resp = build_downstream_flow(
            &graph,
            "route:POST /orders".into(),
            Some(999),
            Some(2),
        )
        .expect("valid flow trace");
        assert_eq!(resp.trace.max_depth, 10);
        assert_eq!(resp.trace.max_nodes, 2);
        assert!(resp.trace.truncated);
        assert_eq!(
            resp.trace.node_ids,
            vec!["route:POST /orders", "action:CreateOrder"]
        );
        assert_eq!(resp.cluster_ids.len(), 2);
    }

    #[test]
    fn build_paths_validates_inputs_handles_empty_and_multi_hop() {
        let mut graph = ArchGraph::new();
        for (id, domain) in [
            ("a", Some("Orders")),
            ("b", Some("Billing")),
            ("c", Some("Billing")),
            ("isolated", Some("Other")),
        ] {
            graph.add_node(Node {
                id: id.into(),
                label: id.into(),
                layer: Layer::Service,
                domain: domain.map(String::from),
                file: None,
                line: None,
                signals: RuntimeSignals::default(),
                symbols: Vec::new(),
            });
        }
        graph.add_edge(archseam_core::Edge {
            from: "a".into(),
            to: "b".into(),
            kind: archseam_core::EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        graph.add_edge(archseam_core::Edge {
            from: "b".into(),
            to: "c".into(),
            kind: archseam_core::EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        assert!(build_paths(&graph, "".into(), "c".into(), None, None).is_err());
        assert!(build_paths(&graph, "a".into(), " ".into(), None, None).is_err());
        assert!(build_paths(&graph, "missing".into(), "c".into(), None, None).is_err());
        assert!(build_paths(&graph, "a".into(), "missing".into(), None, None).is_err());

        let found = build_paths(&graph, "a".into(), "c".into(), Some(99), Some(999))
            .expect("path search succeeds");
        assert_eq!(found.result.max_depth, 10);
        assert_eq!(found.result.max_paths, MAX_ALLOWED_PATHS);
        assert_eq!(found.result.paths.len(), 1);
        assert_eq!(found.node_ids, vec!["a", "b", "c"]);
        assert_eq!(found.cluster_ids.len(), 2);

        let empty = build_paths(&graph, "a".into(), "isolated".into(), None, None)
            .expect("unreachable path returns empty result");
        assert!(empty.result.shortest_path.is_none());
        assert!(empty.result.paths.is_empty());
        assert!(empty.node_ids.is_empty());
        assert!(empty.cluster_ids.is_empty());
    }
}
