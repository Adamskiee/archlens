import type { ClusteredGraphView, GitDiffOverlay } from '../api/tauri';
import { matchesEdgeFilter, type EdgeFilterState } from './filters';
import { buildNeighborHighlight } from './neighbors';

export type DiffIsolationMode = 'all' | 'changed_only' | 'changed_and_impacted';

export interface HiddenNeighborEntry {
  id: string;
  label: string;
  layer: string;
  kinds: string[];
  isCluster: boolean;
}

export interface NodeHiddenNeighbors {
  incoming: HiddenNeighborEntry[];
  outgoing: HiddenNeighborEntry[];
}

export interface ViewportState {
  x: number;
  y: number;
  zoom: number;
}

export interface FocusCanvasState {
  active: boolean;
  anchorNodeId: string | null;
  pinnedNodeIds: Set<string>;
  prunedNodeIds: Set<string>;
}

/** Creates an inactive Focus Canvas state representing Full Map mode. */
export function createEmptyFocusState(): FocusCanvasState {
  return {
    active: false,
    anchorNodeId: null,
    pinnedNodeIds: new Set<string>(),
    prunedNodeIds: new Set<string>(),
  };
}

/** Enters Focus Canvas mode anchored on the given node, keeping existing pins and ensuring the anchor is visible. */
export function enterFocusCanvas(state: FocusCanvasState, nodeId: string): FocusCanvasState {
  const prunedNodeIds = new Set(state.prunedNodeIds);
  prunedNodeIds.delete(nodeId);
  return {
    active: true,
    anchorNodeId: nodeId,
    pinnedNodeIds: new Set(state.pinnedNodeIds),
    prunedNodeIds,
  };
}

/**
 * Enters Focus Canvas anchored on `anchorNodeId` and pins `nodeIds` as the active
 * working-set chain (clearing previous pins and pruned overrides).
 */
export function enterFocusWithNodes(
  anchorNodeId: string,
  nodeIds: ReadonlyArray<string>,
): FocusCanvasState {
  const pinnedNodeIds = new Set<string>();
  for (const id of nodeIds) {
    if (id && id !== anchorNodeId) {
      pinnedNodeIds.add(id);
    }
  }
  return {
    active: true,
    anchorNodeId,
    pinnedNodeIds,
    prunedNodeIds: new Set<string>(),
  };
}

/** Exits Focus Canvas mode and clears pins and pruned overrides to return to Full Map mode. */
export function exitFocusCanvas(_state?: FocusCanvasState): FocusCanvasState {
  return createEmptyFocusState();
}

/**
 * Toggles Focus Canvas mode for the currently selected node.
 * - Inactive with a selection: enters Focus Canvas anchored on the selected node.
 * - Active with the same anchor or no selection: returns to Full Map mode.
 * - Active with a different selected node: re-anchors Focus Canvas on the new node.
 */
export function toggleFocusCanvas(
  state: FocusCanvasState,
  selectedNodeId: string | null | undefined,
): FocusCanvasState {
  if (!state.active) {
    return selectedNodeId ? enterFocusCanvas(state, selectedNodeId) : state;
  }
  if (!selectedNodeId || selectedNodeId === state.anchorNodeId) {
    return exitFocusCanvas(state);
  }
  return enterFocusCanvas(state, selectedNodeId);
}

/** Toggles whether a node is pinned in Focus Canvas; pinning a pruned node automatically restores it. */
export function togglePinNode(state: FocusCanvasState, nodeId: string): FocusCanvasState {
  const pinnedNodeIds = new Set(state.pinnedNodeIds);
  const prunedNodeIds = new Set(state.prunedNodeIds);
  if (pinnedNodeIds.has(nodeId)) {
    pinnedNodeIds.delete(nodeId);
  } else {
    pinnedNodeIds.add(nodeId);
    prunedNodeIds.delete(nodeId);
  }
  return {
    ...state,
    pinnedNodeIds,
    prunedNodeIds,
  };
}

/** Returns true if a node can be pruned from the active Focus Canvas working set. */
export function canPruneNode(state: FocusCanvasState, nodeId: string | null | undefined): boolean {
  if (!state.active || !nodeId) {
    return false;
  }
  if (nodeId === state.anchorNodeId) {
    return false;
  }
  return !state.pinnedNodeIds.has(nodeId);
}

/** Hides a non-pinned, non-anchor node from the active Focus Canvas working set. */
export function pruneNode(state: FocusCanvasState, nodeId: string): FocusCanvasState {
  if (!canPruneNode(state, nodeId) || state.prunedNodeIds.has(nodeId)) {
    return state;
  }
  const prunedNodeIds = new Set(state.prunedNodeIds);
  prunedNodeIds.add(nodeId);
  return {
    ...state,
    prunedNodeIds,
  };
}

/** Restores a single previously pruned node in Focus Canvas mode. */
export function restorePrunedNode(state: FocusCanvasState, nodeId: string): FocusCanvasState {
  if (!state.prunedNodeIds.has(nodeId)) {
    return state;
  }
  const prunedNodeIds = new Set(state.prunedNodeIds);
  prunedNodeIds.delete(nodeId);
  return {
    ...state,
    prunedNodeIds,
  };
}

/** Clears all pruned nodes so connected neighbors reappear in Focus Canvas mode. */
export function restoreAllPrunedNodes(state: FocusCanvasState): FocusCanvasState {
  if (state.prunedNodeIds.size === 0) {
    return state;
  }
  return {
    ...state,
    prunedNodeIds: new Set<string>(),
  };
}

/**
 * Filters a ClusteredGraphView down to the active Focus Canvas working set:
 * the anchor node, its direct 1-hop neighbors (via buildNeighborHighlight), and any pinned nodes,
 * minus any pruned non-pinned non-anchor nodes. Expanded clusters with no surviving children are hidden.
 * Returns the original view unchanged when Focus Canvas is inactive or the anchor is not currently visible.
 */
export function computeFocusWorkingSet(
  view: ClusteredGraphView,
  state: FocusCanvasState,
): ClusteredGraphView {
  if (!state.active || !state.anchorNodeId) {
    return view;
  }

  const visibleItems: Array<{ id: string }> = [
    ...view.clusters.map((cluster) => ({ id: cluster.id })),
    ...view.nodes.map((node) => ({ id: node.id })),
  ];

  const neighborEdges = view.edges.map((edge) => ({
    id: edge.id,
    source: edge.from,
    target: edge.to,
  }));

  const highlight = buildNeighborHighlight(state.anchorNodeId, visibleItems, neighborEdges);
  if (!highlight) {
    return view;
  }

  const visibleIdSet = new Set(visibleItems.map((item) => item.id));
  const activeIds = new Set<string>([highlight.selectedId]);

  for (const id of highlight.incomingNodeIds) {
    activeIds.add(id);
  }
  for (const id of highlight.outgoingNodeIds) {
    activeIds.add(id);
  }
  for (const pinnedId of state.pinnedNodeIds) {
    if (visibleIdSet.has(pinnedId)) {
      activeIds.add(pinnedId);
    }
  }
  for (const prunedId of state.prunedNodeIds) {
    if (prunedId !== state.anchorNodeId && !state.pinnedNodeIds.has(prunedId)) {
      activeIds.delete(prunedId);
    }
  }

  const keptNodes = view.nodes.filter((node) => activeIds.has(node.id));
  const keptParentClusterIds = new Set(keptNodes.map((node) => node.parent_cluster_id));

  const keptClusters = view.clusters.filter((cluster) =>
    cluster.expanded ? keptParentClusterIds.has(cluster.id) : activeIds.has(cluster.id),
  );

  const finalVisibleIds = new Set<string>([
    ...keptClusters.map((cluster) => cluster.id),
    ...keptNodes.map((node) => node.id),
  ]);

  const keptEdges = view.edges.filter(
    (edge) => finalVisibleIds.has(edge.from) && finalVisibleIds.has(edge.to),
  );

  const collapsedNodeCount = keptClusters
    .filter((cluster) => !cluster.expanded)
    .reduce((sum, cluster) => sum + cluster.node_count, 0);

  return {
    clusters: keptClusters,
    nodes: keptNodes,
    edges: keptEdges,
    total_node_count: keptNodes.length + collapsedNodeCount,
    total_edge_count: keptEdges.length,
  };
}

/**
 * Adds one or more hidden neighbors into the active Focus Canvas working set.
 * Pins each added non-anchor node and clears any pruned override so it remains visible.
 */
export function addNodesToFocusWorkingSet(
  state: FocusCanvasState,
  nodeIds: ReadonlyArray<string>,
): FocusCanvasState {
  if (!state.active || nodeIds.length === 0) {
    return state;
  }

  const pinnedNodeIds = new Set(state.pinnedNodeIds);
  const prunedNodeIds = new Set(state.prunedNodeIds);
  let changed = false;

  for (const nodeId of nodeIds) {
    if (!nodeId) {
      continue;
    }
    if (prunedNodeIds.delete(nodeId)) {
      changed = true;
    }
    if (nodeId !== state.anchorNodeId && !pinnedNodeIds.has(nodeId)) {
      pinnedNodeIds.add(nodeId);
      changed = true;
    }
  }

  if (!changed) {
    return state;
  }

  return {
    ...state,
    pinnedNodeIds,
    prunedNodeIds,
  };
}

/**
 * Computes hidden incoming and outgoing 1-hop neighbors for every visible node in
 * the active Focus Canvas working set relative to the full available graph view.
 */
export function computeHiddenNeighborsByNode(
  fullView: ClusteredGraphView,
  workingView: ClusteredGraphView,
  edgeFilter?: EdgeFilterState | null,
): Map<string, NodeHiddenNeighbors> {
  const result = new Map<string, NodeHiddenNeighbors>();
  const nodeById = new Map(fullView.nodes.map((node) => [node.id, node]));
  const clusterById = new Map(fullView.clusters.map((cluster) => [cluster.id, cluster]));

  const fullVisibleIds = new Set<string>([
    ...fullView.clusters.filter((cluster) => !cluster.expanded).map((cluster) => cluster.id),
    ...fullView.nodes.map((node) => node.id),
  ]);
  const workingVisibleIds = new Set<string>([
    ...workingView.clusters.filter((cluster) => !cluster.expanded).map((cluster) => cluster.id),
    ...workingView.nodes.map((node) => node.id),
  ]);

  type Bucket = {
    incoming: Map<string, Set<string>>;
    outgoing: Map<string, Set<string>>;
  };
  const buckets = new Map<string, Bucket>();

  const record = (
    visibleId: string,
    direction: 'incoming' | 'outgoing',
    hiddenId: string,
    kinds: string[],
  ) => {
    let bucket = buckets.get(visibleId);
    if (!bucket) {
      bucket = { incoming: new Map(), outgoing: new Map() };
      buckets.set(visibleId, bucket);
    }
    const dirMap = bucket[direction];
    let kindSet = dirMap.get(hiddenId);
    if (!kindSet) {
      kindSet = new Set<string>();
      dirMap.set(hiddenId, kindSet);
    }
    for (const kind of kinds) {
      if (kind) {
        kindSet.add(kind);
      }
    }
  };

  for (const edge of fullView.edges) {
    if (edgeFilter && !matchesEdgeFilter(edge, edgeFilter)) {
      continue;
    }
    if (edge.from === edge.to) {
      continue;
    }
    if (!fullVisibleIds.has(edge.from) || !fullVisibleIds.has(edge.to)) {
      continue;
    }

    const fromVisible = workingVisibleIds.has(edge.from);
    const toVisible = workingVisibleIds.has(edge.to);
    if (toVisible && !fromVisible) {
      record(edge.to, 'incoming', edge.from, edge.kinds);
    } else if (fromVisible && !toVisible) {
      record(edge.from, 'outgoing', edge.to, edge.kinds);
    }
  }

  const toEntries = (dirMap: Map<string, Set<string>>): HiddenNeighborEntry[] => {
    const entries: HiddenNeighborEntry[] = [];
    for (const [hiddenId, kindSet] of dirMap.entries()) {
      const node = nodeById.get(hiddenId);
      const kinds = Array.from(kindSet).sort((a, b) => a.localeCompare(b));
      if (node) {
        entries.push({
          id: node.id,
          label: node.label,
          layer: node.layer,
          kinds,
          isCluster: false,
        });
        continue;
      }
      const cluster = clusterById.get(hiddenId);
      if (cluster) {
        entries.push({
          id: cluster.id,
          label: cluster.label,
          layer: cluster.kind,
          kinds,
          isCluster: true,
        });
      }
    }
    return entries.sort((a, b) => a.label.localeCompare(b.label) || a.id.localeCompare(b.id));
  };

  for (const [visibleId, bucket] of buckets.entries()) {
    const incoming = toEntries(bucket.incoming);
    const outgoing = toEntries(bucket.outgoing);
    if (incoming.length > 0 || outgoing.length > 0) {
      result.set(visibleId, { incoming, outgoing });
    }
  }

  return result;
}

/**
 * Resolves a React Flow node's absolute coordinates by summing ancestor cluster offsets.
 */
export function getNodeAbsolutePosition(
  nodes: ReadonlyArray<{ id: string; parentId?: string; position: { x: number; y: number } }>,
  nodeId: string,
): { x: number; y: number } | null {
  const byId = new Map(nodes.map((item) => [item.id, item]));
  const target = byId.get(nodeId);
  if (!target) {
    return null;
  }
  let x = target.position.x;
  let y = target.position.y;
  let parentId = target.parentId;
  const visited = new Set<string>([target.id]);
  while (parentId && !visited.has(parentId)) {
    visited.add(parentId);
    const parent = byId.get(parentId);
    if (!parent) {
      break;
    }
    x += parent.position.x;
    y += parent.position.y;
    parentId = parent.parentId;
  }
  return { x, y };
}

/**
 * Computes the next viewport translation so an anchored node keeps the same
 * screen-space position after layout moves it.
 */
export function computeAnchoredViewport(
  previousAbs: { x: number; y: number },
  nextAbs: { x: number; y: number },
  viewport: ViewportState,
): ViewportState {
  const dx = nextAbs.x - previousAbs.x;
  const dy = nextAbs.y - previousAbs.y;
  return {
    x: viewport.x - dx * viewport.zoom,
    y: viewport.y - dy * viewport.zoom,
    zoom: viewport.zoom,
  };
}

/**
 * Filters a ClusteredGraphView to nodes affected by the active Git diff overlay.
 * - `all` or no overlay: returns the view unchanged.
 * - `changed_only`: keeps only added and modified nodes (and clusters containing them).
 * - `changed_and_impacted`: also keeps reverse-impacted nodes (`impacted_node_ids`).
 * Expanded clusters with no surviving child nodes are pruned.
 */
export function filterViewByDiffIsolation(
  view: ClusteredGraphView,
  overlay: GitDiffOverlay | null,
  mode: DiffIsolationMode,
): ClusteredGraphView {
  if (!overlay || mode === 'all') {
    return view;
  }

  const allowedNodeIds = new Set<string>([
    ...overlay.added_node_ids,
    ...overlay.modified_node_ids,
  ]);
  if (mode === 'changed_and_impacted') {
    for (const id of overlay.impacted_node_ids) {
      allowedNodeIds.add(id);
    }
  }

  const keptNodes = view.nodes.filter((node) => allowedNodeIds.has(node.id));
  const keptParentClusterIds = new Set(keptNodes.map((node) => node.parent_cluster_id));

  const keptClusters = view.clusters.filter((cluster) => {
    if (cluster.expanded) {
      return keptParentClusterIds.has(cluster.id);
    }
    const counts = overlay.cluster_counts[cluster.id];
    if (!counts) {
      return false;
    }
    const hasChanged = counts.added > 0 || counts.modified > 0;
    return mode === 'changed_and_impacted' ? hasChanged || counts.impacted > 0 : hasChanged;
  });

  const finalVisibleIds = new Set<string>([
    ...keptClusters.map((cluster) => cluster.id),
    ...keptNodes.map((node) => node.id),
  ]);

  const keptEdges = view.edges.filter(
    (edge) => finalVisibleIds.has(edge.from) && finalVisibleIds.has(edge.to),
  );

  const collapsedNodeCount = keptClusters
    .filter((cluster) => !cluster.expanded)
    .reduce((sum, cluster) => sum + cluster.node_count, 0);

  return {
    clusters: keptClusters,
    nodes: keptNodes,
    edges: keptEdges,
    total_node_count: keptNodes.length + collapsedNodeCount,
    total_edge_count: keptEdges.length,
  };
}
