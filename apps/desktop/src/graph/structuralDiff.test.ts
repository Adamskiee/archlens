import { describe, expect, it } from 'vitest';
import type { StructuralDiffResponse } from '../api/tauri';
import type { GraphLayoutResult } from './layout';
import {
  applyStructuralDiffDecorations,
  buildStructuralDiffLookup,
  filterAlertsByKind,
  formatSignalLabel,
} from './structuralDiff';

function makeFixture(): StructuralDiffResponse {
  return {
    base_ref: 'main',
    diff_mode: 'merge_base',
    merge_base: 'abc1234',
    diff: {
      nodes: { added: [], removed: [], modified: [] },
      edges: {
        added: [
          {
            from: 'orders:Create',
            to: 'billing:Charge',
            kind: 'calls',
            confidence: 'detected',
            label: null,
            from_method: null,
            file: null,
            line: null,
          },
          {
            from: 'billing:Charge',
            to: 'orders:Create',
            kind: 'calls',
            confidence: 'detected',
            label: null,
            from_method: null,
            file: null,
            line: null,
          },
          {
            from: 'orders:Create',
            to: 'orders:Audit',
            kind: 'calls',
            confidence: 'detected',
            label: null,
            from_method: null,
            file: null,
            line: null,
          },
        ],
        removed: [
          {
            from: 'orders:Create',
            to: 'orders:OldGuard',
            kind: 'calls',
            confidence: 'detected',
            label: null,
            from_method: null,
            file: null,
            line: null,
          },
        ],
        modified: [],
      },
      summary: {
        added_nodes: 0,
        removed_nodes: 0,
        modified_nodes: 1,
        added_edges: 3,
        removed_edges: 1,
        modified_edges: 0,
        by_layer: {},
        by_domain: {},
        by_edge_kind: {},
      },
    },
    alerts: [
      {
        id: 'lost-signal:orders:Create:uses_row_lock',
        kind: 'lost_signal',
        severity: 'critical',
        title: 'Lost row lock on Create',
        message: 'Node `orders:Create` dropped runtime signal `uses_row_lock` (true -> false).',
        node_ids: ['orders:Create'],
        signal_field: 'uses_row_lock',
      },
      {
        id: 'new-cycle:billing:Charge|orders:Create',
        kind: 'new_cycle',
        severity: 'critical',
        title: 'New circular dependency (2 nodes)',
        message: 'Cycle introduced involving: Charge <-> Create.',
        node_ids: ['billing:Charge', 'orders:Create'],
        edge_refs: ['orders:Create->billing:Charge', 'billing:Charge->orders:Create'],
      },
      {
        id: 'cross-domain:orders:Create->billing:Charge:calls',
        kind: 'cross_domain_edge',
        severity: 'warning',
        title: 'Cross-domain edge: Orders -> Billing',
        message: '`Create` (Orders) now has a `calls` edge to `Charge` (Billing).',
        node_ids: ['orders:Create', 'billing:Charge'],
        edge_refs: ['orders:Create->billing:Charge'],
      },
    ],
    alert_counts: {
      total: 3,
      critical: 2,
      warning: 1,
      lost_signals: 1,
      new_cycles: 1,
      cross_domain_edges: 1,
    },
    base_diagnostics: [],
  };
}

describe('structuralDiff helpers', () => {
  it('formats known runtime signal labels cleanly', () => {
    expect(formatSignalLabel('uses_row_lock')).toBe('row lock');
    expect(formatSignalLabel('uses_after_commit')).toBe('after-commit dispatch');
    expect(formatSignalLabel('uses_transaction')).toBe('transaction');
    expect(formatSignalLabel('has_lifecycle_hook')).toBe('lifecycle hook');
    expect(formatSignalLabel('extensions.laravel.custom')).toBe('extensions.laravel.custom');
  });

  it('builds lookup sets for added/removed edges, cycles, cross-domain, and lost signals', () => {
    const lookup = buildStructuralDiffLookup(makeFixture());
    expect(lookup.addedEdgeRefs.has('orders:Create->billing:Charge')).toBe(true);
    expect(lookup.addedEdgeRefs.has('orders:Create->orders:Audit')).toBe(true);
    expect(lookup.removedEdges).toHaveLength(1);
    expect(lookup.removedEdges[0].to).toBe('orders:OldGuard');
    expect(lookup.crossDomainEdgeRefs.has('orders:Create->billing:Charge')).toBe(true);
    expect(lookup.cycleEdgeRefs.has('billing:Charge->orders:Create')).toBe(true);
    expect(lookup.cycleNodeIds.has('orders:Create')).toBe(true);
    expect(lookup.lostSignalsByNodeId.get('orders:Create')).toEqual(['uses_row_lock']);
  });

  it('decorates edges and entity nodes with structural flags and priority styling', () => {
    const layout: GraphLayoutResult = {
      nodes: [
        {
          id: 'orders:Create',
          type: 'entity',
          position: { x: 0, y: 0 },
          data: { label: 'Create' },
        },
        {
          id: 'orders:Audit',
          type: 'entity',
          position: { x: 100, y: 0 },
          data: { label: 'Audit' },
        },
      ],
      edges: [
        {
          id: 'orders:Create->billing:Charge',
          source: 'orders:Create',
          target: 'billing:Charge',
          data: {
            edge: {
              id: 'orders:Create->billing:Charge',
              from: 'orders:Create',
              to: 'billing:Charge',
              weight: 1,
              kinds: ['calls'],
              confidence: 'detected',
            },
          },
        },
        {
          id: 'orders:Create->orders:Audit',
          source: 'orders:Create',
          target: 'orders:Audit',
          data: {
            edge: {
              id: 'orders:Create->orders:Audit',
              from: 'orders:Create',
              to: 'orders:Audit',
              weight: 1,
              kinds: ['calls'],
              confidence: 'detected',
            },
          },
        },
      ],
    };

    const decorated = applyStructuralDiffDecorations(layout, makeFixture());

    const cycleCrossEdge = decorated.edges[0];
    expect(cycleCrossEdge.className).toContain('arch-edge--structural-added');
    expect(cycleCrossEdge.className).toContain('arch-edge--cross-domain');
    expect(cycleCrossEdge.className).toContain('arch-edge--cycle');
    expect(cycleCrossEdge.style?.stroke).toBe('#ef4444');
    expect(cycleCrossEdge.ariaLabel).toContain('new circular dependency');
    expect(cycleCrossEdge.ariaLabel).toContain('cross-domain edge');

    const addedOnlyEdge = decorated.edges[1];
    expect(addedOnlyEdge.className).toContain('arch-edge--structural-added');
    expect(addedOnlyEdge.className).not.toContain('arch-edge--cycle');
    expect(addedOnlyEdge.style?.stroke).toBe('#22c55e');

    const createNode = decorated.nodes[0];
    expect(createNode.className).toContain('arch-node--lost-signal');
    expect(createNode.className).toContain('arch-node--cycle');
    expect(createNode.data.lostSignals).toEqual(['uses_row_lock']);
    expect(createNode.data.inNewCycle).toBe(true);

    const auditNode = decorated.nodes[1];
    expect(auditNode.className ?? '').not.toContain('arch-node--lost-signal');
  });

  it('returns the original layout untouched when structural diff is null', () => {
    const layout: GraphLayoutResult = { nodes: [], edges: [] };
    expect(applyStructuralDiffDecorations(layout, null)).toBe(layout);
  });

  it('filters alerts by category kind', () => {
    const alerts = makeFixture().alerts;
    expect(filterAlertsByKind(alerts, 'all')).toHaveLength(3);
    expect(filterAlertsByKind(alerts, 'lost_signal')).toHaveLength(1);
    expect(filterAlertsByKind(alerts, 'new_cycle')).toHaveLength(1);
    expect(filterAlertsByKind(alerts, 'cross_domain_edge')).toHaveLength(1);
  });
});
