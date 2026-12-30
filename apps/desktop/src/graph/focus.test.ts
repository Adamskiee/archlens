import { describe, expect, it } from 'vitest';
import type {
  ClusteredGraphView,
  ClusterSummary,
  ClusteredNode,
  GitDiffOverlay,
} from '../api/tauri';
import {
  addNodesToFocusWorkingSet,
  canPruneNode,
  computeAnchoredViewport,
  computeFocusWorkingSet,
  computeHiddenNeighborsByNode,
  createEmptyFocusState,
  enterFocusCanvas,
  enterFocusWithNodes,
  exitFocusCanvas,
  filterViewByDiffIsolation,
  getNodeAbsolutePosition,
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

function makeDiffOverlay(overrides: Partial<GitDiffOverlay> = {}): GitDiffOverlay {
  return {
    base_ref: 'main',
    diff_mode: 'merge_base',
    merge_base: 'abc1234',
    changed_files: {},
    added_node_ids: ['model:order'],
    modified_node_ids: ['action:create'],
    impacted_node_ids: ['route:create'],
    removed_files: ['src/Deleted.php'],
    summary: {
      added_nodes: 1,
      modified_nodes: 1,
      impacted_nodes: 1,
      changed_files: 3,
      removed_files: 1,
    },
    cluster_counts: {
      'domain:orders': { added: 1, modified: 1, impacted: 1 },
      'domain:billing': { added: 0, modified: 0, impacted: 1 },
      'domain:audit': { added: 0, modified: 0, impacted: 0 },
    },
    ...overrides,
  };
}

describe('filterViewByDiffIsolation', () => {
  it('returns the unmodified view for all mode or when overlay is null', () => {
    const view = makeGraphView();
    const overlay = makeDiffOverlay();
    expect(filterViewByDiffIsolation(view, null, 'changed_only')).toBe(view);
    expect(filterViewByDiffIsolation(view, overlay, 'all')).toBe(view);
  });

  it('keeps only added and modified nodes and prunes empty expanded clusters in changed_only mode', () => {
    const view = makeGraphView();
    const overlay = makeDiffOverlay();

    const filtered = filterViewByDiffIsolation(view, overlay, 'changed_only');
    expect(filtered.nodes.map((n) => n.id)).toEqual(['action:create', 'model:order']);
    // domain:audit (expanded, no changed nodes) and domain:billing (collapsed, impacted only) are pruned.
    expect(filtered.clusters.map((c) => c.id)).toEqual(['domain:orders']);
    expect(filtered.edges.map((e) => e.id)).toEqual(['e2']);
    expect(filtered.total_node_count).toBe(2);
    expect(filtered.total_edge_count).toBe(1);
    // Removed files remain available on the overlay independently of node filtering.
    expect(overlay.removed_files).toEqual(['src/Deleted.php']);
  });

  it('includes impacted nodes and impacted collapsed clusters in changed_and_impacted mode', () => {
    const view = makeGraphView();
    const overlay = makeDiffOverlay();

    const filtered = filterViewByDiffIsolation(view, overlay, 'changed_and_impacted');
    expect(filtered.nodes.map((n) => n.id)).toEqual([
      'route:create',
      'action:create',
      'model:order',
    ]);
    // domain:audit (expanded, no changed/impacted nodes) is pruned; domain:billing (collapsed, impacted) is kept.
    expect(filtered.clusters.map((c) => c.id)).toEqual(['domain:orders', 'domain:billing']);
    expect(filtered.edges.map((e) => e.id)).toEqual(['e1', 'e2', 'e3']);
    expect(filtered.total_node_count).toBe(5);
    expect(filtered.total_edge_count).toBe(3);
  });
});

describe('Focus Canvas hidden neighbors and expansion', () => {
  it('counts hidden incoming and outgoing neighbors relative to the working set', () => {
    const view = makeGraphView();
    const state = enterFocusCanvas(createEmptyFocusState(), 'action:create');
    const working = computeFocusWorkingSet(view, state);

    const hidden = computeHiddenNeighborsByNode(view, working);
    // model:order is visible and has hidden outgoing edge e4 to job:audit
    expect(hidden.get('model:order')).toEqual({
      incoming: [],
      outgoing: [
        {
          id: 'job:audit',
          label: 'AuditLogJob',
          layer: 'job',
          kinds: ['triggers'],
          isCluster: false,
        },
      ],
    });
    // action:create already sees all its direct neighbors
    expect(hidden.get('action:create')).toBeUndefined();
    expect(hidden.get('route:create')).toBeUndefined();
  });

  it('deduplicates multiple edges to the same hidden neighbor and merges sorted edge kinds', () => {
    const view = makeGraphView();
    view.edges.push({
      id: 'e4-dup',
      from: 'model:order',
      to: 'job:audit',
      weight: 1,
      kinds: ['dispatches', 'triggers'],
      confidence: 'detected',
    });
    const state = enterFocusCanvas(createEmptyFocusState(), 'action:create');
    const working = computeFocusWorkingSet(view, state);

    const hidden = computeHiddenNeighborsByNode(view, working);
    expect(hidden.get('model:order')?.outgoing).toEqual([
      {
        id: 'job:audit',
        label: 'AuditLogJob',
        layer: 'job',
        kinds: ['dispatches', 'triggers'],
        isCluster: false,
      },
    ]);
  });

  it('reports pruned collapsed clusters and entities as hidden neighbors', () => {
    const view = makeGraphView();
    let state = enterFocusCanvas(createEmptyFocusState(), 'action:create');
    state = pruneNode(state, 'route:create');
    state = pruneNode(state, 'domain:billing');
    const working = computeFocusWorkingSet(view, state);

    const hidden = computeHiddenNeighborsByNode(view, working);
    expect(hidden.get('action:create')).toEqual({
      incoming: [
        {
          id: 'route:create',
          label: 'POST /orders',
          layer: 'route',
          kinds: ['calls'],
          isCluster: false,
        },
      ],
      outgoing: [
        {
          id: 'domain:billing',
          label: 'Billing',
          layer: 'domain',
          kinds: ['dispatches'],
          isCluster: true,
        },
      ],
    });
  });

  it('enterFocusWithNodes anchors on the start node and pins the chain nodes', () => {
    const view = makeGraphView();
    const state = enterFocusWithNodes('route:create', [
      'route:create',
      'action:create',
      'model:order',
      'job:audit',
    ]);
    expect(state.active).toBe(true);
    expect(state.anchorNodeId).toBe('route:create');
    expect(state.pinnedNodeIds.has('route:create')).toBe(false);
    expect(Array.from(state.pinnedNodeIds).sort()).toEqual([
      'action:create',
      'job:audit',
      'model:order',
    ]);
    expect(state.prunedNodeIds.size).toBe(0);

    const working = computeFocusWorkingSet(view, state);
    expect(working.nodes.map((n) => n.id)).toEqual([
      'route:create',
      'action:create',
      'model:order',
      'job:audit',
    ]);
  });

  it('respects edgeFilter when counting hidden neighbors', () => {
    const view = makeGraphView();
    const state = enterFocusCanvas(createEmptyFocusState(), 'action:create');
    const working = computeFocusWorkingSet(view, state);

    const hidden = computeHiddenNeighborsByNode(view, working, {
      hiddenEdgeKinds: new Set(['triggers']),
      showInferred: true,
    });
    expect(hidden.size).toBe(0);

    const hiddenInferred = computeHiddenNeighborsByNode(view, working, {
      hiddenEdgeKinds: new Set(),
      showInferred: false,
    });
    expect(hiddenInferred.size).toBe(0);
  });

  it('expands single or multiple hidden neighbors into the working set and clears pruned overrides', () => {
    const view = makeGraphView();
    let state = enterFocusCanvas(createEmptyFocusState(), 'action:create');
    state = pruneNode(state, 'route:create');
    state = pruneNode(state, 'domain:billing');

    // No-op when inactive
    const inactive = createEmptyFocusState();
    expect(addNodesToFocusWorkingSet(inactive, ['job:audit'])).toBe(inactive);

    // Single expansion pulls in job:audit
    state = addNodesToFocusWorkingSet(state, ['job:audit']);
    expect(state.pinnedNodeIds.has('job:audit')).toBe(true);
    let working = computeFocusWorkingSet(view, state);
    expect(working.nodes.map((node) => node.id)).toContain('job:audit');

    // Bulk expansion restores pruned neighbors and pins them (anchor is not duplicated in pinnedNodeIds)
    state = addNodesToFocusWorkingSet(state, ['action:create', 'route:create', 'domain:billing']);
    expect(state.pinnedNodeIds.has('action:create')).toBe(false);
    expect(state.pinnedNodeIds.has('route:create')).toBe(true);
    expect(state.pinnedNodeIds.has('domain:billing')).toBe(true);
    expect(state.prunedNodeIds.size).toBe(0);

    working = computeFocusWorkingSet(view, state);
    expect(computeHiddenNeighborsByNode(view, working).size).toBe(0);
  });
});

describe('viewport anchoring math', () => {
  it('resolves absolute node position by summing ancestor cluster offsets', () => {
    const nodes = [
      { id: 'cluster:a', position: { x: 100, y: 50 } },
      { id: 'node:b', parentId: 'cluster:a', position: { x: 24, y: 56 } },
      { id: 'node:c', position: { x: 400, y: 10 } },
    ];
    expect(getNodeAbsolutePosition(nodes, 'node:b')).toEqual({ x: 124, y: 106 });
    expect(getNodeAbsolutePosition(nodes, 'node:c')).toEqual({ x: 400, y: 10 });
    expect(getNodeAbsolutePosition(nodes, 'missing')).toBeNull();
  });

  it('preserves the anchored node screen position after layout shifts', () => {
    const previousAbs = { x: 100, y: 200 };
    const nextAbs = { x: 300, y: 150 };
    const viewport = { x: 50, y: -20, zoom: 1.5 };

    const anchored = computeAnchoredViewport(previousAbs, nextAbs, viewport);
    const screenBefore = {
      x: previousAbs.x * viewport.zoom + viewport.x,
      y: previousAbs.y * viewport.zoom + viewport.y,
    };
    const screenAfter = {
      x: nextAbs.x * anchored.zoom + anchored.x,
      y: nextAbs.y * anchored.zoom + anchored.y,
    };
    expect(anchored.zoom).toBe(1.5);
    expect(screenAfter).toEqual(screenBefore);
  });
});
