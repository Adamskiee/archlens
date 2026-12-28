import { describe, expect, it } from 'vitest';
import type { ClusteredGraphView, RuntimeSignals } from '../api/tauri';
import {
  COLLAPSED_CLUSTER_HEIGHT,
  COLLAPSED_CLUSTER_WIDTH,
  ENTITY_NODE_HEIGHT,
  ENTITY_NODE_WIDTH,
  layoutClusteredGraph,
} from './layout';

function emptySignals(): RuntimeSignals {
  return {
    has_lifecycle_hook: false,
    uses_transaction: false,
    uses_row_lock: false,
    uses_after_commit: false,
    extensions: {},
  };
}

describe('layoutClusteredGraph', () => {
  it('returns empty nodes and edges when view has no clusters', async () => {
    const emptyView: ClusteredGraphView = {
      clusters: [],
      nodes: [],
      edges: [],
      total_node_count: 0,
      total_edge_count: 0,
    };

    const result = await layoutClusteredGraph(emptyView);
    expect(result).toEqual({ nodes: [], edges: [] });
  });

  it('produces only cluster nodes with positive dimensions for collapsed view', async () => {
    const collapsedView: ClusteredGraphView = {
      clusters: [
        {
          id: 'layer:route',
          label: 'route',
          kind: 'layer',
          expanded: false,
          node_count: 2,
          layer_counts: { route: 2 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
        {
          id: 'domain:orders',
          label: 'Orders',
          kind: 'domain',
          expanded: false,
          node_count: 3,
          layer_counts: { action: 2, model: 1 },
          signal_counts: { lifecycle_hook: 0, transaction: 1, row_lock: 0, after_commit: 0 },
        },
      ],
      nodes: [],
      edges: [
        {
          id: 'layer:route->domain:orders',
          from: 'layer:route',
          to: 'domain:orders',
          weight: 2,
          kinds: ['route_action'],
          confidence: 'detected',
        },
      ],
      total_node_count: 5,
      total_edge_count: 2,
    };

    const result = await layoutClusteredGraph(collapsedView);

    expect(result.nodes).toHaveLength(2);
    expect(result.nodes.every((node) => node.type === 'cluster')).toBe(true);
    for (const node of result.nodes) {
      expect(node.style?.width).toBe(COLLAPSED_CLUSTER_WIDTH);
      expect(node.style?.height).toBe(COLLAPSED_CLUSTER_HEIGHT);
      expect(Number(node.style?.width)).toBeGreaterThan(0);
      expect(Number(node.style?.height)).toBeGreaterThan(0);
      expect(Number.isFinite(node.position.x)).toBe(true);
      expect(Number.isFinite(node.position.y)).toBe(true);
    }
    expect(result.edges).toHaveLength(1);
  });

  it('produces parent cluster node wrapping child entity nodes when expanded', async () => {
    const expandedView: ClusteredGraphView = {
      clusters: [
        {
          id: 'domain:orders',
          label: 'Orders',
          kind: 'domain',
          expanded: true,
          node_count: 2,
          layer_counts: { action: 1, model: 1 },
          signal_counts: { lifecycle_hook: 0, transaction: 1, row_lock: 0, after_commit: 0 },
        },
      ],
      nodes: [
        {
          id: 'action:CreateOrder',
          label: 'CreateOrder',
          layer: 'action',
          parent_cluster_id: 'domain:orders',
          domain: 'Orders',
          file: 'app/Actions/CreateOrder.php',
          line: 8,
          signals: { ...emptySignals(), uses_transaction: true },
        },
        {
          id: 'model:Order',
          label: 'Order',
          layer: 'model',
          parent_cluster_id: 'domain:orders',
          domain: 'Orders',
          file: 'app/Models/Order.php',
          line: 5,
          signals: emptySignals(),
        },
      ],
      edges: [
        {
          id: 'action:CreateOrder->model:Order',
          from: 'action:CreateOrder',
          to: 'model:Order',
          weight: 1,
          kinds: ['writes'],
          confidence: 'detected',
        },
      ],
      total_node_count: 2,
      total_edge_count: 1,
    };

    const result = await layoutClusteredGraph(expandedView);

    expect(result.nodes).toHaveLength(3);
    const parentNode = result.nodes[0];
    expect(parentNode.id).toBe('domain:orders');
    expect(parentNode.type).toBe('cluster');
    expect(Number(parentNode.style?.width)).toBeGreaterThan(ENTITY_NODE_WIDTH);
    expect(Number(parentNode.style?.height)).toBeGreaterThan(ENTITY_NODE_HEIGHT);

    const childNodes = result.nodes.slice(1);
    expect(childNodes).toHaveLength(2);
    for (const child of childNodes) {
      expect(child.type).toBe('entity');
      expect(child.parentId).toBe('domain:orders');
      expect(child.extent).toBe('parent');
      expect(child.position.x).toBeGreaterThanOrEqual(24);
      expect(child.position.y).toBeGreaterThanOrEqual(56);
    }
  });

  it('maps edge weight labels and inferred dashed stroke styles accurately', async () => {
    const view: ClusteredGraphView = {
      clusters: [
        {
          id: 'layer:route',
          label: 'route',
          kind: 'layer',
          expanded: false,
          node_count: 2,
          layer_counts: { route: 2 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
        {
          id: 'domain:orders',
          label: 'Orders',
          kind: 'domain',
          expanded: false,
          node_count: 2,
          layer_counts: { action: 2 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
        {
          id: 'domain:billing',
          label: 'Billing',
          kind: 'domain',
          expanded: false,
          node_count: 1,
          layer_counts: { service: 1 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
      ],
      nodes: [],
      edges: [
        {
          id: 'route->orders',
          from: 'layer:route',
          to: 'domain:orders',
          weight: 3,
          kinds: ['route_action'],
          confidence: 'detected',
        },
        {
          id: 'orders->billing',
          from: 'domain:orders',
          to: 'domain:billing',
          weight: 1,
          kinds: ['calls'],
          confidence: 'inferred',
        },
      ],
      total_node_count: 5,
      total_edge_count: 4,
    };

    const result = await layoutClusteredGraph(view);

    const detectedWeighted = result.edges.find((e) => e.id === 'route->orders');
    const inferredSingle = result.edges.find((e) => e.id === 'orders->billing');

    expect(detectedWeighted).toBeDefined();
    expect(detectedWeighted?.label).toBe('3');
    expect(detectedWeighted?.style).toBeUndefined();

    expect(inferredSingle).toBeDefined();
    expect(inferredSingle?.label).toBeUndefined();
    expect(inferredSingle?.style).toEqual({ strokeDasharray: '6 4' });
  });
});
