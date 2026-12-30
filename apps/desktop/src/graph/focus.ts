import type { ClusteredGraphView } from '../api/tauri';
import { buildNeighborHighlight } from './neighbors';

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
