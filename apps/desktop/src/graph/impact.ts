import type { ImpactResponse } from '../api/tauri';

export type ImpactRole = 'target' | 'depth-1' | 'depth-2plus' | 'unrelated';

export interface ImpactHighlightMap {
  targetId: string;
  targetLabel: string;
  maxDepth: number;
  depthsByNodeId: Record<string, number>;
  impactedCount: number;
}

/** Normalizes a backend ImpactResponse into a minimum-hop lookup map for canvas highlighting. */
export function buildImpactHighlight(
  targetId: string,
  targetLabel: string,
  response: ImpactResponse,
  maxDepth: number,
): ImpactHighlightMap {
  const depthsByNodeId: Record<string, number> = { [targetId]: 0 };

  const sortedDepths = Object.keys(response.depths)
    .map((key) => Number.parseInt(key, 10))
    .filter((depth) => Number.isFinite(depth) && depth >= 1)
    .sort((a, b) => a - b);

  for (const depth of sortedDepths) {
    const hits = response.depths[String(depth)] ?? [];
    for (const hit of hits) {
      const existing = depthsByNodeId[hit.node_id];
      if (existing === undefined || depth < existing) {
        depthsByNodeId[hit.node_id] = depth;
      }
    }
  }

  const impactedCount = Math.max(0, Object.keys(depthsByNodeId).length - 1);
  return {
    targetId,
    targetLabel,
    maxDepth,
    depthsByNodeId,
    impactedCount,
  };
}

/** Returns the visual role of a node when Impact Mode is active, or null otherwise. */
export function getImpactRole(
  highlight: ImpactHighlightMap | null | undefined,
  nodeId: string,
): ImpactRole | null {
  if (!highlight) {
    return null;
  }
  const depth = highlight.depthsByNodeId[nodeId];
  if (depth === undefined) {
    return 'unrelated';
  }
  if (depth === 0) {
    return 'target';
  }
  if (depth === 1) {
    return 'depth-1';
  }
  return 'depth-2plus';
}

/** Returns the smallest impact depth among the given member node IDs, or null if none match. */
export function getMinImpactDepth(
  highlight: ImpactHighlightMap | null | undefined,
  memberNodeIds: string[],
): number | null {
  if (!highlight || memberNodeIds.length === 0) {
    return null;
  }
  let minDepth: number | null = null;
  for (const id of memberNodeIds) {
    const depth = highlight.depthsByNodeId[id];
    if (depth === undefined) {
      continue;
    }
    if (minDepth === null || depth < minDepth) {
      minDepth = depth;
    }
  }
  return minDepth;
}
