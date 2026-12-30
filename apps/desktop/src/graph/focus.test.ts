import { describe, expect, it } from 'vitest';
import type { ClusteredGraphView, ClusterSummary, ClusteredNode } from '../api/tauri';
import {
  canPruneNode,
  computeFocusWorkingSet,
  createEmptyFocusState,
  enterFocusCanvas,
  exitFocusCanvas,
  pruneNode,
  restoreAllPrunedNodes,
  restorePrunedNode,
  toggleFocusCanvas,
  togglePinNode,
} from './focus';

const emptySignals = {
  has_lifecycle_hook: false,
  uses_transaction: false,
  uses_row_lock: false,
  uses_after_commit: false,
  extensions: {},
};

const emptySignalCounts = {
  lifecycle_hook: 0,
  transaction: 0,
  row_lock: 0,
  after_commit: 0,
};

function makeCluster(
  id: string,
  label: string,
  expanded: boolean,
  nodeCount: number,
): ClusterSummary {
  return {
    id,
    label,
    kind: 'domain',
    expanded,
    node_count: nodeCount,
    layer_counts: {},
    signal_counts: emptySignalCounts,
  };
}

function makeNode(id: string, label: string, layer: string, parentClusterId: string): ClusteredNode {
  return {
    id,
    label,
    layer,
    parent_cluster_id: parentClusterId,
    domain: parentClusterId,
    file: `${label}.php`,
    line: 10,
    signals: emptySignals,
  };
}

function makeGraphView(): ClusteredGraphView {
  return {
    clusters: [
      makeCluster('domain:orders', 'Orders', true, 3),
      makeCluster('domain:billing', 'Billing', false, 2),
      makeCluster('domain:audit', 'Audit', true, 1),
    ],
    nodes: [
      makeNode('route:create', 'POST /orders', 'route', 'domain:orders'),
      makeNode('action:create', 'CreateOrder', 'action', 'domain:orders'),
      makeNode('model:order', 'Order', 'model', 'domain:orders'),
      makeNode('job:audit', 'AuditLogJob', 'job', 'domain:audit'),
    ],
    edges: [
      {
        id: 'e1',
        from: 'route:create',
        to: 'action:create',
        weight: 1,
        kinds: ['calls'],
        confidence: 'detected',
      },
      {
        id: 'e2',
        from: 'action:create',
        to: 'model:order',
        weight: 1,
        kinds: ['writes'],
        confidence: 'detected',
      },
      {
        id: 'e3',
        from: 'action:create',
        to: 'domain:billing',
        weight: 1,
        kinds: ['dispatches'],
        confidence: 'detected',
      },
      {
        id: 'e4',
        from: 'model:order',
        to: 'job:audit',
        weight: 1,
        kinds: ['triggers'],
        confidence: 'inferred',
      },
    ],
    total_node_count: 6,
    total_edge_count: 4,
  };
}

describe('Focus Canvas working-set state', () => {
  it('returns the unmodified view when Focus Canvas is inactive', () => {
    const view = makeGraphView();
    const state = createEmptyFocusState();
    expect(computeFocusWorkingSet(view, state)).toBe(view);
  });

  it('isolates the anchor node, its 1-hop neighbors, and hides unconnected clusters', () => {
    const view = makeGraphView();
    const state = enterFocusCanvas(createEmptyFocusState(), 'action:create');
    const focused = computeFocusWorkingSet(view, state);

    expect(focused.nodes.map((node) => node.id)).toEqual([
      'route:create',
      'action:create',
      'model:order',
    ]);
    expect(focused.clusters.map((cluster) => cluster.id)).toEqual([
      'domain:orders',
      'domain:billing',
    ]);
    expect(focused.edges.map((edge) => edge.id)).toEqual(['e1', 'e2', 'e3']);
    // 3 expanded entity nodes + 2 nodes inside collapsed domain:billing
    expect(focused.total_node_count).toBe(5);
    expect(focused.total_edge_count).toBe(3);
  });

  it('toggles into Focus Canvas, re-anchors on another node, and toggles back to Full Map', () => {
    let state = createEmptyFocusState();
    expect(toggleFocusCanvas(state, null).active).toBe(false);

    state = toggleFocusCanvas(state, 'action:create');
    expect(state.active).toBe(true);
    expect(state.anchorNodeId).toBe('action:create');

    state = togglePinNode(state, 'job:audit');
    state = toggleFocusCanvas(state, 'model:order');
    expect(state.active).toBe(true);
    expect(state.anchorNodeId).toBe('model:order');
    expect(state.pinnedNodeIds.has('job:audit')).toBe(true);

    // Toggling on the same anchor exits Focus Canvas.
    state = toggleFocusCanvas(state, 'model:order');
    expect(state.active).toBe(false);
    expect(state.anchorNodeId).toBeNull();
    expect(state.pinnedNodeIds.size).toBe(0);
    expect(state.prunedNodeIds.size).toBe(0);
  });

  it('keeps pinned nodes visible even when unconnected to the anchor', () => {
    const view = makeGraphView();
    let state = enterFocusCanvas(createEmptyFocusState(), 'route:create');
    state = togglePinNode(state, 'job:audit');

    const focused = computeFocusWorkingSet(view, state);
    expect(focused.nodes.map((node) => node.id)).toEqual([
      'route:create',
      'action:create',
      'job:audit',
    ]);
    expect(focused.clusters.map((cluster) => cluster.id)).toEqual([
      'domain:orders',
      'domain:audit',
    ]);
    expect(focused.edges.map((edge) => edge.id)).toEqual(['e1']);
  });

  it('prunes non-pinned neighbors and filters their edges out of the working set', () => {
    const view = makeGraphView();
    let state = enterFocusCanvas(createEmptyFocusState(), 'action:create');
    state = pruneNode(state, 'route:create');
    state = pruneNode(state, 'domain:billing');

    const focused = computeFocusWorkingSet(view, state);
    expect(focused.nodes.map((node) => node.id)).toEqual(['action:create', 'model:order']);
    expect(focused.clusters.map((cluster) => cluster.id)).toEqual(['domain:orders']);
    expect(focused.edges.map((edge) => edge.id)).toEqual(['e2']);
  });

  it('prevents pruning pinned nodes and the anchor node, and allows unpinning before pruning', () => {
    let state = enterFocusCanvas(createEmptyFocusState(), 'action:create');
    expect(canPruneNode(state, 'action:create')).toBe(false);
    expect(pruneNode(state, 'action:create')).toBe(state);

    state = togglePinNode(state, 'route:create');
    expect(canPruneNode(state, 'route:create')).toBe(false);
    expect(pruneNode(state, 'route:create')).toBe(state);

    state = togglePinNode(state, 'route:create');
    expect(canPruneNode(state, 'route:create')).toBe(true);
    state = pruneNode(state, 'route:create');
    expect(state.prunedNodeIds.has('route:create')).toBe(true);
  });

  it('restores pruned nodes individually, via pinning, or all at once', () => {
    let state = enterFocusCanvas(createEmptyFocusState(), 'action:create');
    state = pruneNode(state, 'route:create');
    state = pruneNode(state, 'model:order');
    expect(state.prunedNodeIds.size).toBe(2);

    state = togglePinNode(state, 'route:create');
    expect(state.pinnedNodeIds.has('route:create')).toBe(true);
    expect(state.prunedNodeIds.has('route:create')).toBe(false);

    state = restorePrunedNode(state, 'model:order');
    expect(state.prunedNodeIds.size).toBe(0);

    state = pruneNode(state, 'model:order');
    state = restoreAllPrunedNodes(state);
    expect(state.prunedNodeIds.size).toBe(0);
  });

  it('returns to Full Map cleanly when exiting Focus Canvas', () => {
    const view = makeGraphView();
    let state = enterFocusCanvas(createEmptyFocusState(), 'action:create');
    state = togglePinNode(state, 'job:audit');
    state = pruneNode(state, 'route:create');

    const exited = exitFocusCanvas(state);
    expect(exited.active).toBe(false);
    expect(exited.anchorNodeId).toBeNull();
    expect(exited.pinnedNodeIds.size).toBe(0);
    expect(exited.prunedNodeIds.size).toBe(0);
    expect(computeFocusWorkingSet(view, exited)).toBe(view);
  });

  it('falls back to the full view when the anchor node is not currently visible', () => {
    const view = makeGraphView();
    const state = enterFocusCanvas(createEmptyFocusState(), 'missing:node');
    expect(computeFocusWorkingSet(view, state)).toBe(view);
  });
});
