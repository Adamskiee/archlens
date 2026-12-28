import { invoke } from '@tauri-apps/api/core';

export type ClusterKind = 'domain' | 'layer';

export type Confidence = 'detected' | 'inferred';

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
}

export interface ClusteredEdge {
  id: string;
  from: string;
  to: string;
  weight: number;
  kinds: string[];
  confidence: Confidence;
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
