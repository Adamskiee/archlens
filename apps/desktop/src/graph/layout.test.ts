import ELK, { type ElkNode } from 'elkjs/lib/elk.bundled.js';
import { describe, expect, it, vi } from 'vitest';
import type { ClusteredGraphView, RuntimeSignals } from '../api/tauri';
import {
  COLLAPSED_CLUSTER_HEIGHT,
  COLLAPSED_CLUSTER_MAX_WIDTH,
  COLLAPSED_CLUSTER_MIN_WIDTH,
  COLLAPSED_CLUSTER_WIDTH,
  ENTITY_NODE_HEIGHT,
  ENTITY_NODE_MAX_WIDTH,
  ENTITY_NODE_MIN_WIDTH,
  ENTITY_NODE_WIDTH,
  applyVisualDecorations,
  computeClusterNodeWidth,
  computeEntityNodeWidth,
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
      const summary = collapsedView.clusters.find((c) => c.id === node.id)!;
      const expectedWidth = computeClusterNodeWidth(summary.label, summary.kind === 'domain');
      expect(node.style?.width).toBe(expectedWidth);
      expect(node.width).toBe(expectedWidth);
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

  it('propagates diff overlay status to entities, clusters, and edges while preserving inferred dashes', async () => {
    const view: ClusteredGraphView = {
      clusters: [
        {
          id: 'domain:orders',
          label: 'Orders',
          kind: 'domain',
          expanded: true,
          node_count: 1,
          layer_counts: { action: 1 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
        {
          id: 'layer:route',
          label: 'Routes',
          kind: 'layer',
          expanded: false,
          node_count: 1,
          layer_counts: { route: 1 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
      ],
      nodes: [
        {
          id: 'action:Pay',
          label: 'Pay',
          layer: 'action',
          parent_cluster_id: 'domain:orders',
          domain: 'Orders',
          file: 'app/Actions/Pay.php',
          line: 10,
          signals: {
            has_lifecycle_hook: false,
            uses_transaction: false,
            uses_row_lock: false,
            uses_after_commit: false,
            extensions: {},
          },
        },
      ],
      edges: [
        {
          id: 'route->pay',
          from: 'layer:route',
          to: 'action:Pay',
          weight: 1,
          kinds: ['route_action'],
          confidence: 'inferred',
        },
      ],
      total_node_count: 2,
      total_edge_count: 1,
    };

    const result = await layoutClusteredGraph(view, {
      selectedNodeId: 'action:Pay',
      diffOverlay: {
        base_ref: 'main',
        changed_files: { 'app/Actions/Pay.php': 'modified' },
        added_node_ids: [],
        modified_node_ids: ['action:Pay'],
        impacted_node_ids: ['route:POST /pay'],
        removed_files: [],
        summary: {
          added_nodes: 0,
          modified_nodes: 1,
          impacted_nodes: 1,
          changed_files: 1,
          removed_files: 0,
        },
        cluster_counts: {
          'domain:orders': { added: 0, modified: 1, impacted: 0 },
          'layer:route': { added: 0, modified: 0, impacted: 1 },
        },
      },
    });

    const entity = result.nodes.find((n) => n.id === 'action:Pay');
    expect(entity?.data.diffStatus).toBe('modified');
    expect(entity?.data.selected).toBe(true);

    const routeCluster = result.nodes.find((n) => n.id === 'layer:route');
    expect(routeCluster?.data.diffCounts).toEqual({ added: 0, modified: 0, impacted: 1 });

    const edge = result.edges.find((e) => e.id === 'route->pay');
    expect(edge?.ariaLabel).toContain('diff: modified');
    expect(edge?.ariaLabel).toContain('incoming caller');
    expect(edge?.className).toBe('arch-edge--diff-modified arch-edge--neighbor-incoming');
    expect(edge?.style).toEqual({
      strokeDasharray: '6 4',
      stroke: '#38bdf8',
      strokeWidth: 2.5,
    });
  });

  it('applies filter, selection, and diff decorations without invoking elk.layout again', async () => {
    const view: ClusteredGraphView = {
      clusters: [
        {
          id: 'domain:orders',
          label: 'Orders',
          kind: 'domain',
          expanded: true,
          node_count: 2,
          layer_counts: { action: 1, model: 1 },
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
      nodes: [
        {
          id: 'action:Pay',
          label: 'Pay',
          layer: 'action',
          parent_cluster_id: 'domain:orders',
          domain: 'Orders',
          file: 'app/Actions/Pay.php',
          line: 10,
          signals: emptySignals(),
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
          id: 'action:Pay->domain:billing',
          from: 'action:Pay',
          to: 'domain:billing',
          weight: 1,
          kinds: ['calls'],
          confidence: 'inferred',
        },
      ],
      total_node_count: 3,
      total_edge_count: 1,
    };

    const layoutSpy = vi.spyOn(ELK.prototype, 'layout');
    try {
      const baseLayout = await layoutClusteredGraph(view);
      expect(layoutSpy).toHaveBeenCalledTimes(1);

      const filtered = applyVisualDecorations(baseLayout, {
        filterQuery: 'pay',
        selectedNodeId: 'action:Pay',
      });
      expect(filtered.nodes.find((n) => n.id === 'domain:orders')?.data.dimmed).toBe(false);
      expect(filtered.nodes.find((n) => n.id === 'domain:billing')?.data.dimmed).toBe(true);
      expect(filtered.nodes.find((n) => n.id === 'action:Pay')?.data.dimmed).toBe(false);
      expect(filtered.nodes.find((n) => n.id === 'action:Pay')?.data.selected).toBe(true);
      expect(filtered.nodes.find((n) => n.id === 'model:Order')?.data.dimmed).toBe(true);
      expect(filtered.nodes.find((n) => n.id === 'model:Order')?.data.selected).toBe(false);

      const diffed = applyVisualDecorations(baseLayout, {
        diffOverlay: {
          base_ref: 'main',
          changed_files: { 'app/Actions/Pay.php': 'added' },
          added_node_ids: ['action:Pay'],
          modified_node_ids: [],
          impacted_node_ids: [],
          removed_files: [],
          summary: {
            added_nodes: 1,
            modified_nodes: 0,
            impacted_nodes: 0,
            changed_files: 1,
            removed_files: 0,
          },
          cluster_counts: {
            'domain:orders': { added: 1, modified: 0, impacted: 0 },
          },
        },
      });
      expect(diffed.nodes.find((n) => n.id === 'action:Pay')?.data.diffStatus).toBe('added');
      expect(diffed.nodes.find((n) => n.id === 'domain:orders')?.data.diffCounts).toEqual({
        added: 1,
        modified: 0,
        impacted: 0,
      });
      const diffedEdge = diffed.edges.find((e) => e.id === 'action:Pay->domain:billing');
      expect(diffedEdge?.ariaLabel).toContain('diff: added');
      expect(diffedEdge?.className).toBe('arch-edge--diff-added');
      expect(diffedEdge?.style).toEqual({
        strokeDasharray: '6 4',
        stroke: '#22c55e',
        strokeWidth: 2,
      });

      const cleared = applyVisualDecorations(baseLayout, { diffOverlay: null });
      expect(cleared.nodes.find((n) => n.id === 'action:Pay')?.data.diffStatus).toBeNull();
      expect(cleared.edges.find((e) => e.id === 'action:Pay->domain:billing')?.className).toBeUndefined();
      expect(cleared.edges.find((e) => e.id === 'action:Pay->domain:billing')?.style).toEqual({
        strokeDasharray: '6 4',
      });

      // Base layout remains unmutated and elk.layout was never called again.
      expect(baseLayout.nodes.find((n) => n.id === 'action:Pay')?.data.selected).toBe(false);
      expect(baseLayout.nodes.find((n) => n.id === 'action:Pay')?.data.diffStatus).toBeNull();
      expect(baseLayout.nodes.find((n) => n.id === 'domain:billing')?.data.dimmed).toBe(false);
      expect(layoutSpy).toHaveBeenCalledTimes(1);
    } finally {
      layoutSpy.mockRestore();
    }
  });

  it('expands entity node height and highlights outgoing edges matching activeMethod', async () => {
    const view: ClusteredGraphView = {
      clusters: [
        {
          id: 'domain:billing',
          label: 'Billing',
          kind: 'domain',
          expanded: true,
          node_count: 3,
          layer_counts: { service: 1, model: 1, job: 1 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
      ],
      nodes: [
        {
          id: 'service:BillingService',
          label: 'BillingService',
          layer: 'service',
          parent_cluster_id: 'domain:billing',
          domain: 'Billing',
          file: 'app/Services/BillingService.php',
          line: 5,
          signals: emptySignals(),
          symbols: [
            { name: 'charge', kind: 'method', visibility: 'public', line: 10 },
            { name: 'refund', kind: 'method', visibility: 'public', line: 25 },
          ],
        },
        {
          id: 'model:Invoice',
          label: 'Invoice',
          layer: 'model',
          parent_cluster_id: 'domain:billing',
          domain: 'Billing',
          file: 'app/Models/Invoice.php',
          line: 3,
          signals: emptySignals(),
        },
        {
          id: 'job:SendReceipt',
          label: 'SendReceipt',
          layer: 'job',
          parent_cluster_id: 'domain:billing',
          domain: 'Billing',
          file: 'app/Jobs/SendReceipt.php',
          line: 3,
          signals: emptySignals(),
        },
      ],
      edges: [
        {
          id: 'service:BillingService->model:Invoice',
          from: 'service:BillingService',
          to: 'model:Invoice',
          weight: 1,
          kinds: ['writes'],
          confidence: 'detected',
          from_methods: ['charge'],
        },
        {
          id: 'service:BillingService->job:SendReceipt',
          from: 'service:BillingService',
          to: 'job:SendReceipt',
          weight: 1,
          kinds: ['dispatches_job'],
          confidence: 'inferred',
          from_methods: ['refund'],
        },
      ],
      total_node_count: 3,
      total_edge_count: 2,
    };

    const collapsed = await layoutClusteredGraph(view);
    const collapsedService = collapsed.nodes.find((n) => n.id === 'service:BillingService');
    expect(collapsedService?.height).toBe(ENTITY_NODE_HEIGHT);

    const expanded = await layoutClusteredGraph(view, {
      expandedNodeIds: new Set(['service:BillingService']),
      activeMethod: { nodeId: 'service:BillingService', methodName: 'charge' },
    });
    const expandedService = expanded.nodes.find((n) => n.id === 'service:BillingService');
    expect(expandedService?.height).toBeGreaterThan(ENTITY_NODE_HEIGHT);
    expect(expandedService?.data.symbolsExpanded).toBe(true);
    expect(expandedService?.data.activeMethodName).toBe('charge');

    const chargeEdge = expanded.edges.find(
      (e) => e.id === 'service:BillingService->model:Invoice',
    );
    const refundEdge = expanded.edges.find(
      (e) => e.id === 'service:BillingService->job:SendReceipt',
    );
    expect(chargeEdge?.className).toContain('arch-edge--method-match');
    expect(chargeEdge?.style?.opacity).toBe(1);
    expect(chargeEdge?.ariaLabel).toContain('from method charge');
    expect(refundEdge?.className).toContain('arch-edge--dimmed');
    expect(refundEdge?.style?.opacity).toBe(0.16);
  });

  it('hides filtered edges and updates entity fanIn/fanOut degrees without re-running ELK', async () => {
    const view: ClusteredGraphView = {
      clusters: [
        {
          id: 'domain:orders',
          label: 'Orders',
          kind: 'domain',
          expanded: true,
          node_count: 2,
          layer_counts: { action: 1, model: 1 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
      ],
      nodes: [
        {
          id: 'action:Pay',
          label: 'Pay',
          layer: 'action',
          parent_cluster_id: 'domain:orders',
          domain: 'Orders',
          file: 'app/Actions/Pay.php',
          line: 10,
          signals: emptySignals(),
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
          id: 'pay->order-writes',
          from: 'action:Pay',
          to: 'model:Order',
          weight: 2,
          kinds: ['writes'],
          confidence: 'detected',
        },
        {
          id: 'pay->order-inferred',
          from: 'action:Pay',
          to: 'model:Order',
          weight: 1,
          kinds: ['calls'],
          confidence: 'inferred',
        },
      ],
      total_node_count: 2,
      total_edge_count: 3,
    };

    const layoutSpy = vi.spyOn(ELK.prototype, 'layout');
    try {
      const baseLayout = await layoutClusteredGraph(view);
      expect(layoutSpy).toHaveBeenCalledTimes(1);

      const unfiltered = applyVisualDecorations(baseLayout);
      expect(unfiltered.nodes.find((n) => n.id === 'action:Pay')?.data.fanIn).toBe(0);
      expect(unfiltered.nodes.find((n) => n.id === 'action:Pay')?.data.fanOut).toBe(3);
      expect(unfiltered.nodes.find((n) => n.id === 'model:Order')?.data.fanIn).toBe(3);
      expect(unfiltered.nodes.find((n) => n.id === 'model:Order')?.data.fanOut).toBe(0);
      expect(unfiltered.edges.every((e) => e.hidden === false)).toBe(true);

      const hideInferred = applyVisualDecorations(baseLayout, {
        edgeFilter: { hiddenEdgeKinds: new Set(), showInferred: false },
      });
      expect(hideInferred.edges.find((e) => e.id === 'pay->order-writes')?.hidden).toBe(false);
      expect(hideInferred.edges.find((e) => e.id === 'pay->order-inferred')?.hidden).toBe(true);
      expect(hideInferred.nodes.find((n) => n.id === 'action:Pay')?.data.fanOut).toBe(2);
      expect(hideInferred.nodes.find((n) => n.id === 'model:Order')?.data.fanIn).toBe(2);

      const hideWrites = applyVisualDecorations(baseLayout, {
        edgeFilter: { hiddenEdgeKinds: new Set(['writes']), showInferred: true },
      });
      expect(hideWrites.edges.find((e) => e.id === 'pay->order-writes')?.hidden).toBe(true);
      expect(hideWrites.edges.find((e) => e.id === 'pay->order-inferred')?.hidden).toBe(false);
      expect(hideWrites.nodes.find((n) => n.id === 'action:Pay')?.data.fanOut).toBe(1);

      const cleared = applyVisualDecorations(baseLayout, { edgeFilter: null });
      expect(cleared.edges.every((e) => e.hidden === false)).toBe(true);
      expect(cleared.nodes.find((n) => n.id === 'action:Pay')?.data.fanOut).toBe(3);

      const multiSelected = applyVisualDecorations(baseLayout, {
        selectedNodeId: 'action:Pay',
        selectedNodeIds: new Set(['action:Pay', 'model:Order']),
      });
      const payNode = multiSelected.nodes.find((n) => n.id === 'action:Pay');
      const orderNode = multiSelected.nodes.find((n) => n.id === 'model:Order');
      expect(payNode?.selected).toBe(true);
      expect(payNode?.data.selected).toBe(true);
      expect(payNode?.data.dimmed).toBe(false);
      expect(orderNode?.selected).toBe(true);
      expect(orderNode?.data.selected).toBe(true);
      expect(orderNode?.data.dimmed).toBe(false);
      expect(orderNode?.data.neighborRole).toBe('selected');

      expect(layoutSpy).toHaveBeenCalledTimes(1);
    } finally {
      layoutSpy.mockRestore();
    }
  });

  it('computes responsive entity and cluster node widths clamped to min and max bounds', () => {
    expect(ENTITY_NODE_MIN_WIDTH).toBe(200);
    expect(ENTITY_NODE_MAX_WIDTH).toBe(340);
    expect(COLLAPSED_CLUSTER_MIN_WIDTH).toBe(220);
    expect(COLLAPSED_CLUSTER_MAX_WIDTH).toBe(360);
    expect(ENTITY_NODE_WIDTH).toBeGreaterThan(0);
    expect(COLLAPSED_CLUSTER_WIDTH).toBeGreaterThan(0);

    expect(computeEntityNodeWidth('User')).toBe(ENTITY_NODE_MIN_WIDTH);
    expect(computeEntityNodeWidth('OrderFulfillmentCoordinatorService')).toBeGreaterThan(210);
    expect(computeEntityNodeWidth('OrderFulfillmentCoordinatorService')).toBeLessThan(
      ENTITY_NODE_MAX_WIDTH,
    );
    expect(computeEntityNodeWidth('X'.repeat(120))).toBe(ENTITY_NODE_MAX_WIDTH);

    expect(computeClusterNodeWidth('Auth')).toBe(COLLAPSED_CLUSTER_MIN_WIDTH);
    const mediumWithoutFocus = computeClusterNodeWidth('CustomerSubscriptions');
    const mediumWithFocus = computeClusterNodeWidth('CustomerSubscriptions', true);
    expect(mediumWithFocus).toBeGreaterThan(mediumWithoutFocus);
    expect(computeClusterNodeWidth('Y'.repeat(120), true)).toBe(COLLAPSED_CLUSTER_MAX_WIDTH);
  });

  it('applies responsive widths to ELK input and React Flow nodes for long entity and cluster names', async () => {
    const longEntityLabel = 'ProcessInternationalSettlementTransactionAction';
    const longClusterLabel = 'EnterpriseBillingAndSubscriptionLifecycle';
    const view: ClusteredGraphView = {
      clusters: [
        {
          id: 'domain:orders',
          label: 'Orders',
          kind: 'domain',
          expanded: true,
          node_count: 2,
          layer_counts: { action: 2 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
        {
          id: 'domain:enterprise-billing',
          label: longClusterLabel,
          kind: 'domain',
          expanded: false,
          node_count: 5,
          layer_counts: { service: 5 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
      ],
      nodes: [
        {
          id: 'action:Short',
          label: 'Pay',
          layer: 'action',
          parent_cluster_id: 'domain:orders',
          domain: 'Orders',
          file: 'app/Actions/Pay.php',
          line: 10,
          signals: emptySignals(),
        },
        {
          id: 'action:Long',
          label: longEntityLabel,
          layer: 'action',
          parent_cluster_id: 'domain:orders',
          domain: 'Orders',
          file: 'app/Actions/ProcessInternationalSettlementTransactionAction.php',
          line: 10,
          signals: emptySignals(),
        },
      ],
      edges: [],
      total_node_count: 7,
      total_edge_count: 0,
    };

    const layoutSpy = vi.spyOn(ELK.prototype, 'layout');
    try {
      const result = await layoutClusteredGraph(view);
      const elkGraph = layoutSpy.mock.calls[0]?.[0] as ElkNode | undefined;
      const expectedShortWidth = computeEntityNodeWidth('Pay');
      const expectedLongWidth = computeEntityNodeWidth(longEntityLabel);
      const expectedClusterWidth = computeClusterNodeWidth(longClusterLabel, true);

      const elkOrders = elkGraph?.children?.find((c) => c.id === 'domain:orders');
      expect(elkOrders?.children?.find((c) => c.id === 'action:Short')?.width).toBe(
        expectedShortWidth,
      );
      expect(elkOrders?.children?.find((c) => c.id === 'action:Long')?.width).toBe(
        expectedLongWidth,
      );
      expect(elkGraph?.children?.find((c) => c.id === 'domain:enterprise-billing')?.width).toBe(
        expectedClusterWidth,
      );

      const shortNode = result.nodes.find((n) => n.id === 'action:Short');
      const longNode = result.nodes.find((n) => n.id === 'action:Long');
      const longCluster = result.nodes.find((n) => n.id === 'domain:enterprise-billing');

      expect(shortNode?.width).toBe(expectedShortWidth);
      expect(shortNode?.style?.width).toBe(expectedShortWidth);
      expect(longNode?.width).toBe(expectedLongWidth);
      expect(longNode?.style?.width).toBe(expectedLongWidth);
      expect(longCluster?.width).toBe(expectedClusterWidth);
      expect(longCluster?.style?.width).toBe(expectedClusterWidth);
      expect(expectedLongWidth).toBeGreaterThan(expectedShortWidth);
    } finally {
      layoutSpy.mockRestore();
    }
  });

  it('injects synthetic deleted nodes and attaches node diff spans from diffOverlay', async () => {
    const view: ClusteredGraphView = {
      clusters: [
        {
          id: 'domain:billing',
          label: 'Billing',
          kind: 'domain',
          expanded: true,
          node_count: 1,
          layer_counts: { service: 1 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
      ],
      nodes: [
        {
          id: 'service:BillingService',
          label: 'BillingService',
          layer: 'service',
          parent_cluster_id: 'domain:billing',
          domain: 'Billing',
          file: 'app/Services/BillingService.php',
          line: 5,
          signals: emptySignals(),
          symbols: [
            { name: 'charge', kind: 'method', visibility: 'public', line: 10 },
            { name: 'refund', kind: 'method', visibility: 'public', line: 25 },
          ],
        },
      ],
      edges: [],
      total_node_count: 1,
      total_edge_count: 0,
    };

    const result = await layoutClusteredGraph(view, {
      diffOverlay: {
        base_ref: 'main',
        changed_files: {
          'app/Services/BillingService.php': 'modified',
          'app/Models/OldInvoice.php': 'removed',
        },
        added_node_ids: [],
        modified_node_ids: ['service:BillingService'],
        impacted_node_ids: [],
        removed_files: ['app/Models/OldInvoice.php'],
        deleted_node_ids: ['deleted:app/Models/OldInvoice.php'],
        deleted_nodes: [
          {
            id: 'deleted:app/Models/OldInvoice.php',
            file: 'app/Models/OldInvoice.php',
            label: 'OldInvoice.php',
            domain: null,
          },
        ],
        node_diff_spans: {
          'service:BillingService': {
            changed_methods: ['charge'],
            outside_method_lines: [2],
            has_outside_method_changes: true,
          },
        },
        summary: {
          added_nodes: 0,
          modified_nodes: 1,
          impacted_nodes: 0,
          changed_files: 2,
          removed_files: 1,
          deleted_nodes: 1,
        },
        cluster_counts: {
          'domain:billing': { added: 0, modified: 1, impacted: 0 },
        },
      },
    });

    const deletedNode = result.nodes.find((n) => n.id === 'deleted:app/Models/OldInvoice.php');
    expect(deletedNode).toBeDefined();
    expect(deletedNode?.type).toBe('entity');
    expect(deletedNode?.data.diffStatus).toBe('deleted');
    expect((deletedNode?.data as { node: { label: string; file: string | null } }).node.label).toBe(
      'OldInvoice.php',
    );
    expect((deletedNode?.data as { node: { file: string | null } }).node.file).toBe(
      'app/Models/OldInvoice.php',
    );

    const modifiedNode = result.nodes.find((n) => n.id === 'service:BillingService');
    expect(modifiedNode?.data.diffStatus).toBe('modified');
    expect(modifiedNode?.data.diffSpans).toEqual({
      changed_methods: ['charge'],
      outside_method_lines: [2],
      has_outside_method_changes: true,
    });
  });

  it('binds outgoing edge sourceHandle to matching symbol when source node is expanded and falls back otherwise', async () => {
    const view: ClusteredGraphView = {
      clusters: [
        {
          id: 'domain:billing',
          label: 'Billing',
          kind: 'domain',
          expanded: true,
          node_count: 3,
          layer_counts: { service: 1, model: 2 },
          signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
        },
      ],
      nodes: [
        {
          id: 'service:BillingService',
          label: 'BillingService',
          layer: 'service',
          parent_cluster_id: 'domain:billing',
          domain: 'Billing',
          file: 'app/Services/BillingService.php',
          line: 1,
          signals: emptySignals(),
          symbols: [
            { name: 'gateway', kind: 'property', visibility: 'private', line: 3 },
            { name: 'charge', kind: 'method', visibility: 'public', line: 10 },
          ],
        },
        {
          id: 'model:Invoice',
          label: 'Invoice',
          layer: 'model',
          parent_cluster_id: 'domain:billing',
          domain: 'Billing',
          file: 'app/Models/Invoice.php',
          line: 1,
          signals: emptySignals(),
        },
        {
          id: 'model:Receipt',
          label: 'Receipt',
          layer: 'model',
          parent_cluster_id: 'domain:billing',
          domain: 'Billing',
          file: 'app/Models/Receipt.php',
          line: 1,
          signals: emptySignals(),
        },
      ],
      edges: [
        {
          id: 'svc->invoice',
          from: 'service:BillingService',
          to: 'model:Invoice',
          weight: 1,
          kinds: ['writes'],
          confidence: 'detected',
          from_methods: ['charge'],
        },
        {
          id: 'svc->receipt',
          from: 'service:BillingService',
          to: 'model:Receipt',
          weight: 1,
          kinds: ['writes'],
          confidence: 'detected',
          from_methods: ['unmatchedMethod'],
        },
      ],
      total_node_count: 3,
      total_edge_count: 2,
    };

    const collapsed = await layoutClusteredGraph(view);
    expect(collapsed.edges.find((e) => e.id === 'svc->invoice')?.sourceHandle).toBeUndefined();
    expect(collapsed.edges.find((e) => e.id === 'svc->receipt')?.sourceHandle).toBeUndefined();

    const expanded = await layoutClusteredGraph(view, {
      expandedNodeIds: new Set(['service:BillingService']),
    });
    expect(expanded.edges.find((e) => e.id === 'svc->invoice')?.sourceHandle).toBe('sym-src:charge');
    expect(expanded.edges.find((e) => e.id === 'svc->receipt')?.sourceHandle).toBeUndefined();

    const redecoratedCollapsed = applyVisualDecorations(expanded, {
      expandedNodeIds: new Set(),
    });
    expect(
      redecoratedCollapsed.edges.find((e) => e.id === 'svc->invoice')?.sourceHandle,
    ).toBeUndefined();
  });
});
