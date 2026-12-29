import { MarkerType } from '@xyflow/react';
import { describe, expect, it } from 'vitest';
import { buildImpactHighlight } from './impact';
import {
  applyVisualDecorations,
  type ClusterNodeData,
  type EntityNodeData,
  type GraphLayoutResult,
} from './layout';
import {
  buildNeighborHighlight,
  getNeighborEdgeDirection,
  getNeighborNodeRole,
  hasActiveNeighborInCluster,
} from './neighbors';

const emptySignals = {
  has_lifecycle_hook: false,
  uses_transaction: false,
  uses_row_lock: false,
  uses_after_commit: false,
  extensions: {},
};

function makeLayout(): GraphLayoutResult {
  return {
    nodes: [
      {
        id: 'domain:orders',
        type: 'cluster',
        position: { x: 0, y: 0 },
        data: {
          summary: {
            id: 'domain:orders',
            label: 'Orders',
            kind: 'domain',
            expanded: true,
            node_count: 3,
            layer_counts: { route: 1, action: 1, model: 1 },
            signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
          },
          dimmed: false,
        } satisfies ClusterNodeData,
      },
      {
        id: 'domain:billing',
        type: 'cluster',
        position: { x: 500, y: 0 },
        data: {
          summary: {
            id: 'domain:billing',
            label: 'Billing',
            kind: 'domain',
            expanded: false,
            node_count: 2,
            layer_counts: { action: 2 },
            signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
          },
          dimmed: false,
        } satisfies ClusterNodeData,
      },
      {
        id: 'domain:unrelated',
        type: 'cluster',
        position: { x: 900, y: 0 },
        data: {
          summary: {
            id: 'domain:unrelated',
            label: 'Unrelated',
            kind: 'domain',
            expanded: false,
            node_count: 1,
            layer_counts: { model: 1 },
            signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
          },
          dimmed: false,
        } satisfies ClusterNodeData,
      },
      {
        id: 'route:POST /orders',
        type: 'entity',
        parentId: 'domain:orders',
        position: { x: 10, y: 10 },
        data: {
          node: {
            id: 'route:POST /orders',
            label: 'POST /orders',
            layer: 'route',
            parent_cluster_id: 'domain:orders',
            domain: 'Orders',
            file: 'routes/api.php',
            line: 12,
            signals: emptySignals,
          },
          dimmed: false,
        } satisfies EntityNodeData,
      },
      {
        id: 'action:CreateOrder',
        type: 'entity',
        parentId: 'domain:orders',
        position: { x: 250, y: 10 },
        data: {
          node: {
            id: 'action:CreateOrder',
            label: 'CreateOrder',
            layer: 'action',
            parent_cluster_id: 'domain:orders',
            domain: 'Orders',
            file: 'app/Actions/CreateOrder.php',
            line: 10,
            signals: emptySignals,
          },
          dimmed: false,
        } satisfies EntityNodeData,
      },
      {
        id: 'model:Order',
        type: 'entity',
        parentId: 'domain:orders',
        position: { x: 250, y: 120 },
        data: {
          node: {
            id: 'model:Order',
            label: 'Order',
            layer: 'model',
            parent_cluster_id: 'domain:orders',
            domain: 'Orders',
            file: 'app/Models/Order.php',
            line: 5,
            signals: emptySignals,
          },
          dimmed: false,
        } satisfies EntityNodeData,
      },
      {
        id: 'model:User',
        type: 'entity',
        parentId: 'domain:orders',
        position: { x: 250, y: 240 },
        data: {
          node: {
            id: 'model:User',
            label: 'User',
            layer: 'model',
            parent_cluster_id: 'domain:orders',
            domain: 'Orders',
            file: 'app/Models/User.php',
            line: 3,
            signals: emptySignals,
          },
          dimmed: false,
        } satisfies EntityNodeData,
      },
    ],
    edges: [
      {
        id: 'e-in',
        source: 'route:POST /orders',
        target: 'action:CreateOrder',
        data: {
          edge: {
            id: 'e-in',
            from: 'route:POST /orders',
            to: 'action:CreateOrder',
            weight: 1,
            kinds: ['route_action'],
            confidence: 'detected',
          },
        },
      },
      {
        id: 'e-out',
        source: 'action:CreateOrder',
        target: 'model:Order',
        data: {
          edge: {
            id: 'e-out',
            from: 'action:CreateOrder',
            to: 'model:Order',
            weight: 1,
            kinds: ['writes'],
            confidence: 'detected',
          },
        },
      },
      {
        id: 'e-cluster-out',
        source: 'action:CreateOrder',
        target: 'domain:billing',
        data: {
          edge: {
            id: 'e-cluster-out',
            from: 'action:CreateOrder',
            to: 'domain:billing',
            weight: 1,
            kinds: ['calls'],
            confidence: 'inferred',
          },
        },
      },
      {
        id: 'e-unrelated',
        source: 'model:Order',
        target: 'model:User',
        data: {
          edge: {
            id: 'e-unrelated',
            from: 'model:Order',
            to: 'model:User',
            weight: 1,
            kinds: ['reads'],
            confidence: 'detected',
          },
        },
      },
    ],
  };
}

describe('1-hop neighbor highlighting', () => {
  it('computes incoming, outgoing, bidirectional, self-loop, and unrelated roles', () => {
    const nodes = [{ id: 'a' }, { id: 'b' }, { id: 'c' }, { id: 'd' }, { id: 'e' }];
    const edges = [
      { id: 'in-1', source: 'a', target: 'b' },
      { id: 'out-1', source: 'b', target: 'c' },
      { id: 'both-in', source: 'd', target: 'b' },
      { id: 'both-out', source: 'b', target: 'd' },
      { id: 'self', source: 'b', target: 'b' },
      { id: 'other', source: 'c', target: 'e' },
      { id: 'hidden', source: 'missing', target: 'b' },
    ];

    const highlight = buildNeighborHighlight('b', nodes, edges);
    expect(highlight).not.toBeNull();
    expect(getNeighborNodeRole(highlight, 'b')).toBe('selected');
    expect(getNeighborNodeRole(highlight, 'a')).toBe('incoming');
    expect(getNeighborNodeRole(highlight, 'c')).toBe('outgoing');
    expect(getNeighborNodeRole(highlight, 'd')).toBe('both');
    expect(getNeighborNodeRole(highlight, 'e')).toBe('unrelated');

    expect(getNeighborEdgeDirection(highlight, 'in-1')).toBe('incoming');
    expect(getNeighborEdgeDirection(highlight, 'out-1')).toBe('outgoing');
    expect(getNeighborEdgeDirection(highlight, 'both-in')).toBe('incoming');
    expect(getNeighborEdgeDirection(highlight, 'both-out')).toBe('outgoing');
    expect(getNeighborEdgeDirection(highlight, 'self')).toBe('both');
    expect(getNeighborEdgeDirection(highlight, 'other')).toBeNull();
    expect(getNeighborEdgeDirection(highlight, 'hidden')).toBeNull();

    expect(hasActiveNeighborInCluster(highlight, ['e'])).toBe(false);
    expect(hasActiveNeighborInCluster(highlight, ['e', 'c'])).toBe(true);
  });

  it('returns null when no node is selected or when selected node is not visible', () => {
    const nodes = [{ id: 'a' }, { id: 'b' }];
    const edges = [{ id: 'e1', source: 'a', target: 'b' }];

    expect(buildNeighborHighlight(null, nodes, edges)).toBeNull();
    expect(buildNeighborHighlight(undefined, nodes, edges)).toBeNull();
    expect(buildNeighborHighlight('collapsed:node', nodes, edges)).toBeNull();
    expect(getNeighborNodeRole(null, 'a')).toBeNull();
    expect(getNeighborEdgeDirection(null, 'e1')).toBeNull();
  });

  it('decorates nodes and edges with distinct direction cues and dims unrelated items without moving positions', () => {
    const layout = makeLayout();
    const originalPositions = new Map(layout.nodes.map((node) => [node.id, { ...node.position }]));

    const decorated = applyVisualDecorations(layout, {
      selectedNodeId: 'action:CreateOrder',
    });

    for (const node of decorated.nodes) {
      expect(node.position).toEqual(originalPositions.get(node.id));
    }

    const ordersCluster = decorated.nodes.find((n) => n.id === 'domain:orders')?.data as ClusterNodeData;
    expect(ordersCluster.dimmed).toBe(false);

    const billingCluster = decorated.nodes.find((n) => n.id === 'domain:billing')?.data as ClusterNodeData;
    expect(billingCluster.dimmed).toBe(false);
    expect(billingCluster.neighborRole).toBe('outgoing');

    const unrelatedCluster = decorated.nodes.find((n) => n.id === 'domain:unrelated')?.data as ClusterNodeData;
    expect(unrelatedCluster.dimmed).toBe(true);
    expect(unrelatedCluster.neighborRole).toBe('unrelated');

    const selected = decorated.nodes.find((n) => n.id === 'action:CreateOrder')?.data as EntityNodeData;
    expect(selected.neighborRole).toBe('selected');
    expect(selected.dimmed).toBe(false);

    const incomingNode = decorated.nodes.find((n) => n.id === 'route:POST /orders')?.data as EntityNodeData;
    expect(incomingNode.neighborRole).toBe('incoming');
    expect(incomingNode.dimmed).toBe(false);

    const outgoingNode = decorated.nodes.find((n) => n.id === 'model:Order')?.data as EntityNodeData;
    expect(outgoingNode.neighborRole).toBe('outgoing');
    expect(outgoingNode.dimmed).toBe(false);

    const unrelatedNode = decorated.nodes.find((n) => n.id === 'model:User')?.data as EntityNodeData;
    expect(unrelatedNode.neighborRole).toBe('unrelated');
    expect(unrelatedNode.dimmed).toBe(true);

    const incomingEdge = decorated.edges.find((e) => e.id === 'e-in');
    const outgoingEdge = decorated.edges.find((e) => e.id === 'e-out');
    const unrelatedEdge = decorated.edges.find((e) => e.id === 'e-unrelated');

    expect(incomingEdge?.className).toContain('arch-edge--neighbor-incoming');
    expect(incomingEdge?.ariaLabel).toContain('incoming caller');
    expect(incomingEdge?.markerEnd).toEqual({ type: MarkerType.ArrowClosed, color: '#38bdf8' });

    expect(outgoingEdge?.className).toContain('arch-edge--neighbor-outgoing');
    expect(outgoingEdge?.ariaLabel).toContain('outgoing dependency');
    expect(outgoingEdge?.markerEnd).toEqual({ type: MarkerType.ArrowClosed, color: '#f59e0b' });
    expect(incomingEdge?.style?.stroke).not.toBe(outgoingEdge?.style?.stroke);

    expect(unrelatedEdge?.className).toContain('arch-edge--dimmed');
    expect(unrelatedEdge?.style?.opacity).toBe(0.16);
  });

  it('clears neighbor highlight when selection is cleared', () => {
    const layout = makeLayout();
    const cleared = applyVisualDecorations(layout, { selectedNodeId: null });

    for (const node of cleared.nodes) {
      expect((node.data as { dimmed: boolean }).dimmed).toBe(false);
    }
    for (const edge of cleared.edges) {
      expect(edge.className ?? '').not.toContain('arch-edge--dimmed');
      expect(edge.className ?? '').not.toContain('arch-edge--neighbor-');
      expect(edge.style?.opacity).toBeUndefined();
    }
  });

  it('lets Impact Mode take precedence over 1-hop neighbor highlighting', () => {
    const layout = makeLayout();
    const impactHighlight = buildImpactHighlight(
      'model:Order',
      'Order',
      {
        depths: {
          '1': [
            {
              node_id: 'action:CreateOrder',
              target_id: 'model:Order',
              edge: {
                from: 'action:CreateOrder',
                to: 'model:Order',
                kind: 'writes',
                confidence: 'detected',
                label: null,
                from_method: null,
                file: null,
                line: null,
              },
            },
          ],
        },
      },
      2,
    );

    const decorated = applyVisualDecorations(layout, {
      selectedNodeId: 'action:CreateOrder',
      impactHighlight,
    });

    const target = decorated.nodes.find((n) => n.id === 'model:Order')?.data as EntityNodeData;
    expect(target.impactRole).toBe('target');
    expect(target.neighborRole).toBeNull();

    const edge = decorated.edges.find((e) => e.id === 'e-out');
    expect(edge?.className).toContain('arch-edge--impact-depth-1');
    expect(edge?.className ?? '').not.toContain('arch-edge--neighbor-');
  });
});
