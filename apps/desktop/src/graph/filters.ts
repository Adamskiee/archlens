import type { ClusteredEdge } from '../api/tauri';

export interface EdgeFilterState {
  /** Edge kinds explicitly hidden by the user. */
  hiddenEdgeKinds: ReadonlySet<string>;
  /** Whether edges with `confidence === 'inferred'` remain visible. */
  showInferred: boolean;
}

export interface NodeDegree {
  /** Weighted incoming edge count targeting the node. */
  fanIn: number;
  /** Weighted outgoing edge count originating from the node. */
  fanOut: number;
}

/** Returns sorted unique edge kinds present in the given edge list. */
export function collectEdgeKinds(edges: readonly ClusteredEdge[]): string[] {
  const kinds = new Set<string>();
  for (const edge of edges) {
    for (const kind of edge.kinds) {
      const normalized = kind.trim();
      if (normalized.length > 0) {
        kinds.add(normalized);
      }
    }
  }
  return Array.from(kinds).sort((a, b) => a.localeCompare(b));
}

/** Checks whether an edge should remain visible under the active filter state. */
export function matchesEdgeFilter(
  edge: ClusteredEdge,
  filter: EdgeFilterState | null | undefined,
): boolean {
  if (!filter) {
    return true;
  }
  if (!filter.showInferred && edge.confidence === 'inferred') {
    return false;
  }
  if (filter.hiddenEdgeKinds.size === 0 || edge.kinds.length === 0) {
    return true;
  }
  return edge.kinds.some((kind) => !filter.hiddenEdgeKinds.has(kind));
}

/**
 * Computes incoming (fan-in) and outgoing (fan-out) degrees for each node id.
 *
 * Uses `edge.weight` (defaulting to 1 when non-positive) so collapsed and bundled
 * edges preserve accurate underlying coupling counts.
 */
export function computeNodeDegrees(edges: readonly ClusteredEdge[]): Map<string, NodeDegree> {
  const degrees = new Map<string, NodeDegree>();

  const ensureDegree = (id: string): NodeDegree => {
    let entry = degrees.get(id);
    if (!entry) {
      entry = { fanIn: 0, fanOut: 0 };
      degrees.set(id, entry);
    }
    return entry;
  };

  for (const edge of edges) {
    const weight = Number.isFinite(edge.weight) && edge.weight > 0 ? edge.weight : 1;
    ensureDegree(edge.from).fanOut += weight;
    ensureDegree(edge.to).fanIn += weight;
  }

  return degrees;
}
