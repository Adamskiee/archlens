import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { StructuralDiffResponse } from '../api/tauri';
import { StructuralDiffAlerts } from './StructuralDiffAlerts';

function makeResponse(overrides?: Partial<StructuralDiffResponse>): StructuralDiffResponse {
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
        added_edges: 1,
        removed_edges: 1,
        modified_edges: 0,
        by_layer: {},
        by_domain: {},
        by_edge_kind: {},
      },
    },
    alerts: [
      {
        id: 'lost-signal:orders:Create:uses_after_commit',
        kind: 'lost_signal',
        severity: 'critical',
        title: 'Lost after-commit dispatch on Create',
        message:
          'Node `orders:Create` dropped runtime signal `uses_after_commit` (true -> false).',
        node_ids: ['orders:Create'],
        signal_field: 'uses_after_commit',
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
    ...overrides,
  };
}

describe('StructuralDiffAlerts', () => {
  it('renders loading and error states cleanly', () => {
    const loadingHtml = renderToStaticMarkup(<StructuralDiffAlerts data={null} loading />);
    expect(loadingHtml).toContain('Computing structural diff alerts…');

    const errorHtml = renderToStaticMarkup(
      <StructuralDiffAlerts data={null} error="base ref not found" />,
    );
    expect(errorHtml).toContain('Structural diff unavailable: base ref not found');
  });

  it('renders clean state when there are no regressions or edge changes', () => {
    const html = renderToStaticMarkup(
      <StructuralDiffAlerts
        data={makeResponse({
          alerts: [],
          alert_counts: {
            total: 0,
            critical: 0,
            warning: 0,
            lost_signals: 0,
            new_cycles: 0,
            cross_domain_edges: 0,
          },
          diff: {
            nodes: { added: [], removed: [], modified: [] },
            edges: { added: [], removed: [], modified: [] },
            summary: {
              added_nodes: 0,
              removed_nodes: 0,
              modified_nodes: 0,
              added_edges: 0,
              removed_edges: 0,
              modified_edges: 0,
              by_layer: {},
              by_domain: {},
              by_edge_kind: {},
            },
          },
        })}
      />,
    );
    expect(html).toContain('Clean');
    expect(html).toContain('No structural regressions or edge changes vs main');
  });

  it('renders collapsed summary pills for lost signals, cycles, cross-domain, and edge counts', () => {
    const html = renderToStaticMarkup(<StructuralDiffAlerts data={makeResponse()} />);
    expect(html).toContain('Structural Alerts vs main');
    expect(html).toContain('1 lost signal');
    expect(html).toContain('1 new cycle');
    expect(html).toContain('1 cross-domain');
    expect(html).toContain('+1 / −1 edges');
    expect(html).toContain('aria-expanded="false"');
  });

  it('expands to show lost runtime signals, cycles, cross-domain alerts, and edge lists', async () => {
    vi.resetModules();
    vi.doMock('react', async () => {
      const actual = await vi.importActual<typeof import('react')>('react');
      let callIndex = 0;
      return {
        ...actual,
        useState: (initial: unknown) => {
          callIndex += 1;
          // First useState is `expanded` -> force true; second is `activeTab` -> keep 'all'.
          if (callIndex === 1) {
            return [true, vi.fn()];
          }
          return [initial, vi.fn()];
        },
      };
    });
    const { StructuralDiffAlerts: ExpandedAlerts } = await import('./StructuralDiffAlerts');
    const html = renderToStaticMarkup(
      <ExpandedAlerts data={makeResponse()} onFocusNode={vi.fn()} />,
    );
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain('role="tooltip"');
    expect(html).toContain('aria-describedby=');
    expect(html).toContain('arch-structural-tab-desc');
    expect(html).toContain('All (3)');
    expect(html).toContain('Lost Signals (1)');
    expect(html).toContain('Cycles (1)');
    expect(html).toContain('Cross-Domain (1)');
    expect(html).toContain('Edges (+1/−1)');
    expect(html).toContain('Lost after-commit dispatch on Create');
    expect(html).toContain('after-commit dispatch');
    expect(html).toContain('New circular dependency (2 nodes)');
    expect(html).toContain('Cross-domain edge: Orders -&gt; Billing');
    expect(html).toContain('Severed / Removed Edges (1)');
    expect(html).toContain('orders:OldGuard');
    expect(html).toContain('Added Edges (1)');
    expect(html).toContain('billing:Charge');
    expect(html).toContain('orders:Create');
    expect(html).toMatch(/circular dependency|Directed Acyclic Graph/i);
    expect(html).toMatch(/bounded contexts/i);
    expect(html).toMatch(/runtime safety guard/i);
    vi.doUnmock('react');
  });
});
