export const EXPAND_ALL_WARNING_THRESHOLD = 250;
export const PROGRESSIVE_REVEAL_BATCH_SIZE = 120;

export interface RevealableCluster {
  id: string;
  node_count: number;
}

/**
 * Returns true when expanding every cluster at once exceeds the recommended
 * interactive threshold for layout and canvas rendering.
 */
export function shouldWarnOnExpandAll(totalNodeCount: number): boolean {
  return totalNodeCount > EXPAND_ALL_WARNING_THRESHOLD;
}

/**
 * Computes the next expanded cluster ID list by adding collapsed clusters until
 * the batch node budget is reached. Always advances by at least one collapsed
 * cluster so oversized clusters never stall progressive reveal.
 */
export function computeNextRevealBatch(
  clusters: ReadonlyArray<RevealableCluster>,
  expandedClusterIds: ReadonlySet<string>,
  batchSize: number = PROGRESSIVE_REVEAL_BATCH_SIZE,
): string[] {
  const nextExpanded = Array.from(expandedClusterIds);
  let addedClusters = 0;
  let addedNodes = 0;

  for (const cluster of clusters) {
    if (expandedClusterIds.has(cluster.id)) {
      continue;
    }
    if (addedClusters > 0 && addedNodes + cluster.node_count > batchSize) {
      break;
    }
    nextExpanded.push(cluster.id);
    addedClusters += 1;
    addedNodes += cluster.node_count;
  }

  return nextExpanded;
}
