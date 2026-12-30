import type { Edge, Node } from '@xyflow/react';
import type {
  ClusteredEdge,
  GraphEdge,
  StructuralAlert,
  StructuralDiffResponse,
} from '../api/tauri';
import type { GraphLayoutResult } from './layout';

export interface EdgeStructuralFlags {
  added: boolean;
  crossDomain: boolean;
  newCycle: boolean;
}

export interface StructuralDiffLookup {
  addedEdgeRefs: Set<string>;
  removedEdges: GraphEdge[];
  addedEdges: GraphEdge[];
  crossDomainEdgeRefs: Set<string>;
  cycleEdgeRefs: Set<string>;
  cycleNodeIds: Set<string>;
  lostSignalsByNodeId: Map<string, string[]>;
}

const STRUCTURAL_EDGE_COLORS = {
  cycle: '#ef4444',
  crossDomain: '#ec4899',
  added: '#22c55e',
} as const;

export function makeEdgeRef(from: string, to: string): string {
  return `${from}->${to}`;
}

export function formatSignalLabel(field: string): string {
  switch (field) {
    case 'uses_row_lock':
      return 'row lock';
    case 'uses_after_commit':
      return 'after-commit dispatch';
    case 'uses_transaction':
      return 'transaction';
    case 'has_lifecycle_hook':
      return 'lifecycle hook';
    default:
      return field;
  }
}

export function buildStructuralDiffLookup(
  structuralDiff: StructuralDiffResponse | null,
): StructuralDiffLookup {
  const addedEdgeRefs = new Set<string>();
  const crossDomainEdgeRefs = new Set<string>();
  const cycleEdgeRefs = new Set<string>();
  const cycleNodeIds = new Set<string>();
  const lostSignalsByNodeId = new Map<string, string[]>();

  if (!structuralDiff) {
    return {
      addedEdgeRefs,
      removedEdges: [],
      addedEdges: [],
      crossDomainEdgeRefs,
      cycleEdgeRefs,
      cycleNodeIds,
      lostSignalsByNodeId,
    };
  }

  for (const edge of structuralDiff.diff.edges.added) {
    addedEdgeRefs.add(makeEdgeRef(edge.from, edge.to));
  }

  for (const alert of structuralDiff.alerts) {
    if (alert.kind === 'cross_domain_edge') {
      for (const ref of alert.edge_refs ?? []) {
        crossDomainEdgeRefs.add(ref);
      }
    } else if (alert.kind === 'new_cycle') {
      for (const ref of alert.edge_refs ?? []) {
        cycleEdgeRefs.add(ref);
      }
      for (const nodeId of alert.node_ids ?? []) {
        cycleNodeIds.add(nodeId);
      }
    } else if (alert.kind === 'lost_signal' && alert.signal_field) {
      for (const nodeId of alert.node_ids ?? []) {
        const existing = lostSignalsByNodeId.get(nodeId) ?? [];
        if (!existing.includes(alert.signal_field)) {
          existing.push(alert.signal_field);
        }
        lostSignalsByNodeId.set(nodeId, existing);
      }
    }
  }

  return {
    addedEdgeRefs,
    removedEdges: structuralDiff.diff.edges.removed,
    addedEdges: structuralDiff.diff.edges.added,
    crossDomainEdgeRefs,
    cycleEdgeRefs,
    cycleNodeIds,
    lostSignalsByNodeId,
  };
}

/**
 * Applies structural diff edge and node annotations (added edges, cross-domain
 * coupling, newly introduced cycles, and lost signal metadata) on top of the
 * decorated graph layout without altering ELK coordinates or core node components.
 */
export function applyStructuralDiffDecorations(
  layout: GraphLayoutResult,
  structuralDiff: StructuralDiffResponse | null,
): GraphLayoutResult {
  if (!structuralDiff || (layout.nodes.length === 0 && layout.edges.length === 0)) {
    return layout;
  }

  const lookup = buildStructuralDiffLookup(structuralDiff);
  const hasEdgeHighlights =
    lookup.addedEdgeRefs.size > 0 ||
    lookup.crossDomainEdgeRefs.size > 0 ||
    lookup.cycleEdgeRefs.size > 0;
  const hasNodeHighlights =
    lookup.cycleNodeIds.size > 0 || lookup.lostSignalsByNodeId.size > 0;

  if (!hasEdgeHighlights && !hasNodeHighlights) {
    return layout;
  }

  const edges: Edge[] = hasEdgeHighlights
    ? layout.edges.map((flowEdge) => {
        const data = flowEdge.data as
          | ({ edge?: ClusteredEdge } & Record<string, unknown>)
          | undefined;
        const clusteredEdge = data?.edge;
        const ref = clusteredEdge
          ? makeEdgeRef(clusteredEdge.from, clusteredEdge.to)
          : makeEdgeRef(flowEdge.source, flowEdge.target);

        const flags: EdgeStructuralFlags = {
          added: lookup.addedEdgeRefs.has(ref),
          crossDomain: lookup.crossDomainEdgeRefs.has(ref),
          newCycle: lookup.cycleEdgeRefs.has(ref),
        };

        if (!flags.added && !flags.crossDomain && !flags.newCycle) {
          return flowEdge;
        }

        const style: Record<string, string | number> = {
          ...(flowEdge.style as Record<string, string | number> | undefined),
        };
        const classes = [flowEdge.className ?? ''];
        const ariaParts = [flowEdge.ariaLabel ?? ''];

        if (flags.added) {
          classes.push('arch-edge--structural-added');
          ariaParts.push('added edge');
          if (!flags.newCycle && !flags.crossDomain) {
            style.stroke = STRUCTURAL_EDGE_COLORS.added;
            style.strokeWidth = 2.5;
          }
        }
        if (flags.crossDomain) {
          classes.push('arch-edge--cross-domain');
          ariaParts.push('cross-domain edge');
          if (!flags.newCycle) {
            style.stroke = STRUCTURAL_EDGE_COLORS.crossDomain;
            style.strokeWidth = 3;
            style.strokeDasharray = '8 4';
          }
        }
        if (flags.newCycle) {
          classes.push('arch-edge--cycle');
          ariaParts.push('new circular dependency');
          style.stroke = STRUCTURAL_EDGE_COLORS.cycle;
          style.strokeWidth = 3;
        }

        return {
          ...flowEdge,
          className: classes.filter(Boolean).join(' '),
          ariaLabel: ariaParts.filter(Boolean).join(', '),
          style,
          data: {
            ...data,
            structuralFlags: flags,
          },
        };
      })
    : layout.edges;

  const nodes: Node[] = hasNodeHighlights
    ? layout.nodes.map((flowNode) => {
        if (flowNode.type !== 'entity') {
          return flowNode;
        }
        const lostSignals = lookup.lostSignalsByNodeId.get(flowNode.id);
        const inCycle = lookup.cycleNodeIds.has(flowNode.id);
        if (!lostSignals && !inCycle) {
          return flowNode;
        }
        const classes = [flowNode.className ?? ''];
        if (lostSignals && lostSignals.length > 0) {
          classes.push('arch-node--lost-signal');
        }
        if (inCycle) {
          classes.push('arch-node--cycle');
        }
        return {
          ...flowNode,
          className: classes.filter(Boolean).join(' '),
          data: {
            ...flowNode.data,
            lostSignals: lostSignals ?? [],
            inNewCycle: inCycle,
          },
        };
      })
    : layout.nodes;

  return { nodes, edges };
}

export function filterAlertsByKind(
  alerts: StructuralAlert[],
  filter: 'all' | 'lost_signal' | 'new_cycle' | 'cross_domain_edge',
): StructuralAlert[] {
  if (filter === 'all') {
    return alerts;
  }
  return alerts.filter((alert) => alert.kind === filter);
}
