import { describe, expect, it, vi } from 'vitest';
import type { ImpactResponse } from '../api/tauri';
import { buildImpactHighlight, getImpactRole, getMinImpactDepth } from './impact';
import { applyVisualDecorations, type ClusterNodeData, type EntityNodeData, type GraphLayoutResult } from './layout';

const emptySignals = {
  has_lifecycle_hook: false,
  uses_transaction: false,
  uses_row_lock: false,
  uses_after_commit: false,
  extensions: {},
};

describe('impact highlighting', () => {
  it('maps target, depth-1, depth-2+, and unrelated nodes using minimum hop depth', () => {
    const response: ImpactResponse = {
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
        '2': [
          {
            node_id: 'route:POST /orders',
            target_id: 'action:CreateOrder',
            edge: {
              from: 'route:POST /orders',
              to: 'action:CreateOrder',
              kind: 'route_action',
              confidence: 'detected',
              label: null,
              from_method: null,
              file: null,
              line: null,
            },
          },
          // Duplicate hit at deeper hop must not overwrite hop 1.
          {
            node_id: 'action:CreateOrder',
            target_id: 'model:Order',
            edge: {
              from: 'action:CreateOrder',
              to: 'model:Order',
              kind: 'reads',
              confidence: 'inferred',
              label: null,
              from_method: null,
              file: null,
              line: null,
            },
          },
        ],
      },
    };

    const highlight = buildImpactHighlight('model:Order', 'Order', response, 3);
    expect(highlight.impactedCount).toBe(2);
    expect(highlight.depthsByNodeId).toEqual({
      'model:Order': 0,
      'action:CreateOrder': 1,
      'route:POST /orders': 2,
    });

    expect(getImpactRole(highlight, 'model:Order')).toBe('target');
    expect(getImpactRole(highlight, 'action:CreateOrder')).toBe('depth-1');
    expect(getImpactRole(highlight, 'route:POST /orders')).toBe('depth-2plus');
    expect(getImpactRole(highlight, 'model:User')).toBe('unrelated');
    expect(getImpactRole(null, 'model:Order')).toBeNull();
    expect(getMinImpactDepth(highlight, ['route:POST /orders', 'action:CreateOrder'])).toBe(1);
    expect(getMinImpactDepth(highlight, ['model:User'])).toBeNull();
  });

  it('decorates nodes and edges for Impact Mode without losing onFocusCluster callback', () => {
    const onFocusCluster = vi.fn();
    const layout: GraphLayoutResult = {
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
              node_count: 2,
              layer_counts: { action: 1, model: 1 },
              signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
            },
            dimmed: false,
          } satisfies ClusterNodeData,
        },
        {
          id: 'model:Order',
          type: 'entity',
          parentId: 'domain:orders',
          position: { x: 10, y: 10 },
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
          id: 'action:CreateOrder',
          type: 'entity',
          parentId: 'domain:orders',
          position: { x: 20, y: 20 },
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
          id: 'model:User',
          type: 'entity',
          parentId: 'domain:orders',
          position: { x: 30, y: 30 },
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
          id: 'e1',
          source: 'action:CreateOrder',
          target: 'model:Order',
          data: {
            edge: {
              id: 'e1',
              from: 'action:CreateOrder',
              to: 'model:Order',
              weight: 1,
              kinds: ['writes'],
              confidence: 'detected',
            },
          },
        },
        {
          id: 'e2',
          source: 'action:CreateOrder',
          target: 'model:User',
          data: {
            edge: {
              id: 'e2',
              from: 'action:CreateOrder',
              to: 'model:User',
              weight: 1,
              kinds: ['reads'],
              confidence: 'detected',
            },
          },
        },
      ],
    };

    const highlight = buildImpactHighlight(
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
      onFocusCluster,
      impactHighlight: highlight,
    });

    const cluster = decorated.nodes.find((n) => n.id === 'domain:orders')?.data as ClusterNodeData;
    expect(cluster.onFocusCluster).toBe(onFocusCluster);
    expect(cluster.impactDepth).toBe(0);
    expect(cluster.dimmed).toBe(false);

    const target = decorated.nodes.find((n) => n.id === 'model:Order')?.data as EntityNodeData;
    expect(target.impactRole).toBe('target');
    expect(target.dimmed).toBe(false);

    const hop1 = decorated.nodes.find((n) => n.id === 'action:CreateOrder')?.data as EntityNodeData;
    expect(hop1.impactRole).toBe('depth-1');
    expect(hop1.dimmed).toBe(false);

    const unrelated = decorated.nodes.find((n) => n.id === 'model:User')?.data as EntityNodeData;
    expect(unrelated.impactRole).toBe('unrelated');
    expect(unrelated.dimmed).toBe(true);

    const impactedEdge = decorated.edges.find((e) => e.id === 'e1');
    expect(impactedEdge?.className).toContain('arch-edge--impact-depth-1');
    const unrelatedEdge = decorated.edges.find((e) => e.id === 'e2');
    expect(unrelatedEdge?.style?.opacity).toBe(0.16);
  });
});
