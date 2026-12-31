import { invoke } from '@tauri-apps/api/core';

export type ClusterKind = 'domain' | 'layer';

export type Confidence = 'detected' | 'inferred';

export type SymbolKind =
  | 'class'
  | 'interface'
  | 'trait'
  | 'enum'
  | 'method'
  | 'function'
  | 'export';

export type SymbolVisibility = 'public' | 'protected' | 'private';

export interface NodeSymbol {
  name: string;
  kind: SymbolKind;
  visibility?: SymbolVisibility;
  signature?: string | null;
  line: number;
}

export interface SignalCounts {
  lifecycle_hook: number;
  transaction: number;
  row_lock: number;
  after_commit: number;
}

export interface RuntimeSignals {
  has_lifecycle_hook: boolean;
  uses_transaction: boolean;
  uses_row_lock: boolean;
  uses_after_commit: boolean;
  extensions: Record<string, Record<string, unknown>>;
}

export interface ClusterSummary {
  id: string;
  label: string;
  kind: ClusterKind;
  expanded: boolean;
  node_count: number;
  layer_counts: Record<string, number>;
  signal_counts: SignalCounts;
}

export interface ClusteredNode {
  id: string;
  label: string;
  layer: string;
  parent_cluster_id: string;
  domain: string | null;
  file: string | null;
  line: number | null;
  signals: RuntimeSignals;
  symbols?: NodeSymbol[];
}

export interface ClusteredEdge {
  id: string;
  from: string;
  to: string;
  weight: number;
  kinds: string[];
  confidence: Confidence;
  from_methods?: string[];
}

export interface ClusteredGraphView {
  clusters: ClusterSummary[];
  nodes: ClusteredNode[];
  edges: ClusteredEdge[];
  total_node_count: number;
  total_edge_count: number;
}

export interface ProjectSummary {
  project_root: string;
  node_count: number;
  edge_count: number;
  cluster_count: number;
  cache_path: string;
  from_cache: boolean;
  updated_files: number;
  removed_files: number;
  reused_files: number;
  diagnostic_count: number;
  error_count: number;
  warning_count: number;
}

export type WatchNodeChangeKind = 'added' | 'modified' | 'removed';

export interface WatchNodeChange {
  id: string;
  label: string;
  change: WatchNodeChangeKind;
}

export interface WatchActivity {
  timestamp_ms: number;
  changes: WatchNodeChange[];
  impacted_count: number;
  impacted_node_ids: string[];
}

export interface WatchUpdatePayload extends ProjectSummary {
  activity?: WatchActivity | null;
}

export interface GraphEdge {
  from: string;
  to: string;
  kind: string;
  confidence: Confidence;
  label: string | null;
  from_method: string | null;
  file: string | null;
  line: number | null;
}

export interface ImpactHit {
  node_id: string;
  target_id: string;
  edge: GraphEdge;
}

export interface ImpactResponse {
  depths: Record<string, ImpactHit[]>;
}

export interface FlowHit {
  node_id: string;
  from_id: string;
  edge: GraphEdge;
}

export interface FlowTraceResponse {
  start_id: string;
  max_depth: number;
  max_nodes: number;
  truncated: boolean;
  node_ids: string[];
  edges: GraphEdge[];
  levels: Record<string, FlowHit[]>;
  cluster_ids: string[];
}

export interface GraphPath {
  node_ids: string[];
  edges: GraphEdge[];
}

export interface PathSearchResponse {
  from_id: string;
  to_id: string;
  max_depth: number;
  max_paths: number;
  truncated: boolean;
  shortest_path: GraphPath | null;
  paths: GraphPath[];
  node_ids: string[];
  cluster_ids: string[];
}

export type FileChangeStatus = 'added' | 'modified' | 'removed';

export type DiffMode = 'merge_base' | 'uncommitted';

export interface DiffBadgeCounts {
  added: number;
  modified: number;
  impacted: number;
}

export interface DeletedNodeInfo {
  id: string;
  file: string;
  label: string;
  domain?: string | null;
}

export interface NodeDiffSpans {
  changed_methods: string[];
  outside_method_lines: number[];
  has_outside_method_changes: boolean;
}

export interface GitDiffOverlaySummary {
  added_nodes: number;
  modified_nodes: number;
  impacted_nodes: number;
  changed_files: number;
  removed_files: number;
  deleted_nodes?: number;
}

export interface GitDiffOverlay {
  base_ref: string;
  diff_mode?: DiffMode;
  merge_base?: string | null;
  changed_files: Record<string, FileChangeStatus>;
  added_node_ids: string[];
  modified_node_ids: string[];
  impacted_node_ids: string[];
  removed_files: string[];
  deleted_node_ids?: string[];
  deleted_nodes?: DeletedNodeInfo[];
  node_diff_spans?: Record<string, NodeDiffSpans>;
  summary: GitDiffOverlaySummary;
  cluster_counts: Record<string, DiffBadgeCounts>;
}

export type AlertSeverity = 'warning' | 'critical';

export type StructuralAlertKind = 'lost_signal' | 'new_cycle' | 'cross_domain_edge';

export interface StructuralAlert {
  id: string;
  kind: StructuralAlertKind;
  severity: AlertSeverity;
  title: string;
  message: string;
  node_ids?: string[];
  edge_refs?: string[];
  signal_field?: string | null;
}

export interface SignalChange {
  field: string;
  before: unknown;
  after: unknown;
}

export interface DiffNodeRecord {
  id: string;
  label: string;
  layer: string;
  domain: string | null;
  file: string | null;
  line: number | null;
  signals: RuntimeSignals;
}

export interface NodeChange {
  id: string;
  before: DiffNodeRecord;
  after: DiffNodeRecord;
  changed_fields: string[];
  signal_changes: SignalChange[];
}

export interface EdgeChange {
  before: GraphEdge;
  after: GraphEdge;
  changed_fields: string[];
}

export interface GraphNodeDiff {
  added: DiffNodeRecord[];
  removed: DiffNodeRecord[];
  modified: NodeChange[];
}

export interface GraphEdgeDiff {
  added: GraphEdge[];
  removed: GraphEdge[];
  modified: EdgeChange[];
}

export interface DiffCounts {
  added: number;
  removed: number;
  modified: number;
}

export interface DiffSummary {
  added_nodes: number;
  removed_nodes: number;
  modified_nodes: number;
  added_edges: number;
  removed_edges: number;
  modified_edges: number;
  by_layer: Record<string, DiffCounts>;
  by_domain: Record<string, DiffCounts>;
  by_edge_kind: Record<string, DiffCounts>;
}

export interface GraphDiff {
  nodes: GraphNodeDiff;
  edges: GraphEdgeDiff;
  summary: DiffSummary;
}

export interface StructuralAlertCounts {
  total: number;
  critical: number;
  warning: number;
  lost_signals: number;
  new_cycles: number;
  cross_domain_edges: number;
}

export interface StructuralDiffResponse {
  base_ref: string;
  diff_mode: DiffMode;
  merge_base?: string | null;
  diff: GraphDiff;
  alerts: StructuralAlert[];
  alert_counts: StructuralAlertCounts;
  base_diagnostics: ScanDiagnostic[];
}

export interface EdgeDetail {
  from: string;
  to: string;
  other_id: string;
  other_label: string;
  other_layer: string;
  other_cluster_id: string;
  kind: string;
  confidence: Confidence;
  label: string | null;
  from_method: string | null;
  file: string | null;
  line: number | null;
}

export type DiagnosticSeverity = 'warning' | 'error';

export interface ScanDiagnostic {
  severity: DiagnosticSeverity;
  adapter: string;
  path: string | null;
  message: string;
}

export interface SearchNodeResult {
  id: string;
  label: string;
  layer: string;
  parent_cluster_id: string;
  file: string | null;
  line: number | null;
}

export interface SourceSnippetLine {
  line_number: number;
  content: string;
}

export interface SourceSnippet {
  rel_path: string;
  start_line: number;
  end_line: number;
  total_lines: number;
  focus_line: number | null;
  truncated: boolean;
  lines: SourceSnippetLine[];
}

export interface GitDiffHunk {
  rel_path: string;
  base_ref: string;
  diff: string;
  line_count: number;
  truncated: boolean;
}

export interface WorktreeInfo {
  path: string;
  branch: string | null;
  is_current: boolean;
  is_main: boolean;
  dirty_count: number;
  is_bare: boolean;
  is_detached: boolean;
}

export interface PullRequestSummary {
  number: number;
  title: string;
  author: string;
  state: string;
  base_ref: string;
  head_ref: string;
  base_sha: string;
  head_sha: string;
  url: string;
  is_draft: boolean;
}

export interface PrReviewResult {
  pr: PullRequestSummary;
  merge_base: string;
  overlay: GitDiffOverlay;
  cluster_counts: Record<string, DiffBadgeCounts>;
  diff: GraphDiff;
  alerts: StructuralAlert[];
  alert_counts: StructuralAlertCounts;
  base_diagnostics: ScanDiagnostic[];
  head_diagnostics: ScanDiagnostic[];
}

export interface NodeDetails {
  node: {
    id: string;
    label: string;
    layer: string;
    domain: string | null;
    file: string | null;
    line: number | null;
    signals: RuntimeSignals;
    symbols?: NodeSymbol[];
  };
  parent_cluster_id: string;
  abs_file: string | null;
  incoming: EdgeDetail[];
  outgoing: EdgeDetail[];
}

/** Opens the native folder picker in Rust, records user consent, and returns the selected path. */
export function pickProjectDirectory(): Promise<string | null> {
  return invoke<string | null>('pick_project_directory');
}

/** Opens and scans (or loads cached graph for) a local project directory. */
export function openProject(
  path: string,
  forceFull?: boolean,
  noScan?: boolean,
): Promise<ProjectSummary> {
  return invoke<ProjectSummary>('open_project', {
    path,
    forceFull,
    noScan,
  });
}

/** Fetches the progressive-disclosure clustered graph view for the active project. */
export function getClusteredGraph(expandedClusters: string[]): Promise<ClusteredGraphView> {
  return invoke<ClusteredGraphView>('get_clustered_graph', {
    expandedClusters,
  });
}

/** Computes reverse-dependency impact grouped by depth for the given target node IDs. */
export function getImpact(targetIds: string[], maxDepth?: number): Promise<ImpactResponse> {
  return invoke<ImpactResponse>('get_impact', {
    targetIds,
    maxDepth,
  });
}

/** Traces bounded downstream execution flow starting from `startId`. */
export function traceDownstreamFlow(
  startId: string,
  maxDepth?: number,
  maxNodes?: number,
): Promise<FlowTraceResponse> {
  return invoke<FlowTraceResponse>('trace_downstream_flow', {
    startId,
    maxDepth,
    maxNodes,
  });
}

/** Finds the shortest directed path and bounded simple paths between two node IDs. */
export function findPaths(
  fromId: string,
  toId: string,
  maxDepth?: number,
  maxPaths?: number,
): Promise<PathSearchResponse> {
  return invoke<PathSearchResponse>('find_paths', {
    fromId,
    toId,
    maxDepth,
    maxPaths,
  });
}

/** Extracts a bounded feature/domain subgraph as a clustered graph view. */
export function getFeatureSubgraph(
  name: string,
  maxDepth?: number,
  expandedClusters?: string[],
): Promise<ClusteredGraphView> {
  return invoke<ClusteredGraphView>('get_feature_subgraph', {
    name,
    maxDepth,
    expandedClusters,
  });
}

/** Renders a Markdown architecture context packet for the given target node IDs. */
export function getContextMarkdown(
  targetIds: string[],
  maxDepth?: number,
  maxNodes?: number,
): Promise<string> {
  return invoke<string>('get_context_markdown', {
    targetIds,
    maxDepth,
    maxNodes,
  });
}

/** Computes a Git diff architecture overlay against a base ref (or repository default). */
export function getGitDiffOverlay(
  baseRef?: string,
  maxDepth?: number,
  diffMode?: DiffMode,
): Promise<GitDiffOverlay> {
  return invoke<GitDiffOverlay>('get_git_diff_overlay', {
    baseRef,
    maxDepth,
    diffMode,
  });
}

/** Computes a semantic graph diff and structural review alerts against a base ref. */
export function getStructuralDiff(
  baseRef?: string,
  diffMode?: DiffMode,
): Promise<StructuralDiffResponse> {
  return invoke<StructuralDiffResponse>('get_structural_diff', {
    baseRef,
    diffMode,
  });
}

/** Fetches detailed metadata, resolved absolute file path, and sorted edges for a node. */
export function getNodeDetails(nodeId: string): Promise<NodeDetails> {
  return invoke<NodeDetails>('get_node_details', {
    nodeId,
  });
}

/** Reads a bounded source snippet strictly within the approved active project root. */
export function getSourceSnippet(
  relPath: string,
  line?: number | null,
  contextLines?: number,
  maxLines?: number,
): Promise<SourceSnippet> {
  return invoke<SourceSnippet>('get_source_snippet', {
    relPath,
    line: line ?? undefined,
    contextLines,
    maxLines,
  });
}

/** Fetches the bounded unified Git diff hunk for a file within the approved active project root. */
export function getGitDiffHunk(
  relPath: string,
  baseRef?: string | null,
  diffMode?: DiffMode,
): Promise<GitDiffHunk> {
  return invoke<GitDiffHunk>('get_git_diff_hunk', {
    relPath,
    baseRef: baseRef ?? undefined,
    diffMode,
  });
}

/** Launches the configured editor directly without shell interpolation. */
export function openInIde(
  relPath: string,
  line?: number | null,
  editor?: string,
): Promise<void> {
  return invoke<void>('open_in_ide', {
    relPath,
    line: line ?? undefined,
    editor,
  });
}

/** Searches all nodes across the active graph, including collapsed clusters. */
export function searchNodes(query: string, limit?: number): Promise<SearchNodeResult[]> {
  return invoke<SearchNodeResult[]>('search_nodes', {
    query,
    limit,
  });
}

/** Fetches non-fatal scan diagnostics recorded for the active workspace. */
export function getDiagnostics(): Promise<ScanDiagnostic[]> {
  return invoke<ScanDiagnostic[]>('get_diagnostics');
}

/** Tauri event emitted when the background file watcher finishes an incremental rescan. */
export const WATCH_UPDATED_EVENT = 'archseam://workspace-updated';

/** Tauri event emitted when the user activates an item in the native application menu. */
export const MENU_ACTION_EVENT = 'archseam://menu-action';

/** Tauri event emitted when the user selects a project from `File -> Open Recent`. */
export const MENU_OPEN_RECENT_EVENT = 'archseam://menu-open-recent';

export type MenuAction =
  | 'open-folder'
  | 'search-nodes'
  | 'refresh'
  | 'expand-all'
  | 'collapse-all'
  | 'toggle-diff'
  | 'zoom-in'
  | 'zoom-out'
  | 'fit-to-screen';

/** Starts debounced live file watching for the active workspace. */
export function startWatch(): Promise<boolean> {
  return invoke<boolean>('start_watch');
}

/** Stops any active live file watcher. */
export function stopWatch(): Promise<boolean> {
  return invoke<boolean>('stop_watch');
}

/** Synchronizes the native `File -> Open Recent` menu with the ordered recent project paths. */
export function setRecentProjects(paths: string[]): Promise<void> {
  return invoke<void>('set_recent_projects', { paths });
}

/** Lists discovered non-bare sibling Git worktrees for the approved active workspace. */
export function listWorktrees(): Promise<WorktreeInfo[]> {
  return invoke<WorktreeInfo[]>('list_worktrees');
}

/** Verifies and switches the active workspace to a sibling Git worktree, reloading its cache. */
export function switchWorktree(path: string, noScan?: boolean): Promise<ProjectSummary> {
  return invoke<ProjectSummary>('switch_worktree', {
    path,
    noScan,
  });
}

/** Lists open GitHub pull requests for the approved active workspace via the `gh` CLI. */
export function listGitHubPrs(limit?: number): Promise<PullRequestSummary[]> {
  return invoke<PullRequestSummary[]>('list_github_prs', {
    limit,
  });
}

/** Fetches, scans, and caches the architecture diff review for a GitHub pull request. */
export function loadGitHubPrReview(prNumber: number): Promise<PrReviewResult> {
  return invoke<PrReviewResult>('load_github_pr_review', {
    prNumber,
  });
}

/** Renders the cached pull request architecture review as Markdown. */
export function getPrReviewMarkdown(prNumber: number): Promise<string> {
  return invoke<string>('get_pr_review_markdown', {
    prNumber,
  });
}

/** Posts a Markdown comment body to a GitHub pull request via the `gh` CLI. */
export function postGitHubPrComment(prNumber: number, body: string): Promise<string> {
  return invoke<string>('post_github_pr_comment', {
    prNumber,
    body,
  });
}
