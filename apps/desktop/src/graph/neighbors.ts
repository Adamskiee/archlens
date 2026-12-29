export type NeighborRole = 'selected' | 'incoming' | 'outgoing' | 'both' | 'unrelated';

export type NeighborEdgeDirection = 'incoming' | 'outgoing' | 'both';

export interface NeighborHighlightMap {
  selectedId: string;
  incomingNodeIds: Set<string>;
  outgoingNodeIds: Set<string>;
  incomingEdgeIds: Set<string>;
  outgoingEdgeIds: Set<string>;
}

/**
 * Computes direct 1-hop incoming (caller) and outgoing (dependency) neighbor node and edge IDs
 * from the currently visible graph nodes and edges without triggering re-layout.
 * Returns null if no node is selected or if the selected node is not currently visible.
 */
export function buildNeighborHighlight(
  selectedNodeId: string | null | undefined,
  nodes: ReadonlyArray<{ id: string }>,
  edges: ReadonlyArray<{ id: string; source: string; target: string }>,
): NeighborHighlightMap | null {
  if (!selectedNodeId) {
    return null;
  }

  const visibleNodeIds = new Set(nodes.map((node) => node.id));
  if (!visibleNodeIds.has(selectedNodeId)) {
    return null;
  }

  const incomingNodeIds = new Set<string>();
  const outgoingNodeIds = new Set<string>();
  const incomingEdgeIds = new Set<string>();
  const outgoingEdgeIds = new Set<string>();

  for (const edge of edges) {
    if (!visibleNodeIds.has(edge.source) || !visibleNodeIds.has(edge.target)) {
      continue;
    }

    if (edge.target === selectedNodeId) {
      incomingEdgeIds.add(edge.id);
      if (edge.source !== selectedNodeId) {
        incomingNodeIds.add(edge.source);
      }
    }

    if (edge.source === selectedNodeId) {
      outgoingEdgeIds.add(edge.id);
      if (edge.target !== selectedNodeId) {
        outgoingNodeIds.add(edge.target);
      }
    }
  }

  return {
    selectedId: selectedNodeId,
    incomingNodeIds,
    outgoingNodeIds,
    incomingEdgeIds,
    outgoingEdgeIds,
  };
}

/** Returns the 1-hop neighbor visual role for a node, or null when neighbor highlighting is inactive. */
export function getNeighborNodeRole(
  highlight: NeighborHighlightMap | null | undefined,
  nodeId: string,
): NeighborRole | null {
  if (!highlight) {
    return null;
  }
  if (nodeId === highlight.selectedId) {
    return 'selected';
  }
  const isIncoming = highlight.incomingNodeIds.has(nodeId);
  const isOutgoing = highlight.outgoingNodeIds.has(nodeId);
  if (isIncoming && isOutgoing) {
    return 'both';
  }
  if (isIncoming) {
    return 'incoming';
  }
  if (isOutgoing) {
    return 'outgoing';
  }
  return 'unrelated';
}

/** Returns the direction of an edge relative to the selected node, or null if unrelated or inactive. */
export function getNeighborEdgeDirection(
  highlight: NeighborHighlightMap | null | undefined,
  edgeId: string,
): NeighborEdgeDirection | null {
  if (!highlight) {
    return null;
  }
  const isIncoming = highlight.incomingEdgeIds.has(edgeId);
  const isOutgoing = highlight.outgoingEdgeIds.has(edgeId);
  if (isIncoming && isOutgoing) {
    return 'both';
  }
  if (isIncoming) {
    return 'incoming';
  }
  if (isOutgoing) {
    return 'outgoing';
  }
  return null;
}

/** Returns true if any of the given member node IDs is the selected node or a direct 1-hop neighbor. */
export function hasActiveNeighborInCluster(
  highlight: NeighborHighlightMap | null | undefined,
  memberNodeIds: ReadonlyArray<string>,
): boolean {
  if (!highlight) {
    return false;
  }
  for (const id of memberNodeIds) {
    const role = getNeighborNodeRole(highlight, id);
    if (role !== null && role !== 'unrelated') {
      return true;
    }
  }
  return false;
}
