import { renderToStaticMarkup } from 'react-dom/server';
import { ReactFlowProvider } from '@xyflow/react';
import { describe, expect, it, vi } from 'vitest';
import type { ClusterNodeData, EntityNodeData } from './layout';
import { ClusterNode } from './ClusterNode';
import { EntityNode, clampHandleTop } from './EntityNode';
import { NeighborPicker } from './NeighborPicker';

function makeNodeProps<TType extends string, TData extends Record<string, unknown>>(
  id: string,
  type: TType,
  data: TData,
) {
  return {
    id,
    type,
    data,
    selected: false,
    isConnectable: false,
    zIndex: 0,
    positionAbsoluteX: 0,
    positionAbsoluteY: 0,
    dragging: false,
    draggable: false,
    selectable: true,
    deletable: false,
  };
}

describe('ClusterNode and EntityNode rendering', () => {
  it('renders ClusterNode without badges or pills, with kind cue, accessible toggle, inline diff text, and plain-text escaping', () => {
    const data: ClusterNodeData = {
      summary: {
        id: 'domain:orders',
        label: '<script>Orders</script>',
        kind: 'domain',
        expanded: false,
        node_count: 4,
        layer_counts: { action: 2, model: 1, controller: 1 },
        signal_counts: { lifecycle_hook: 1, transaction: 2, row_lock: 0, after_commit: 1 },
      },
      onToggleCluster: vi.fn(),
      dimmed: true,
    };

    const html = renderToStaticMarkup(
      <ReactFlowProvider>
        <ClusterNode {...makeNodeProps('domain:orders', 'cluster', data)} />
      </ReactFlowProvider>,
    );

    expect(html).toContain('arch-cluster--collapsed');
    expect(html).toContain('arch-cluster-top');
    expect(html).toContain('arch-cluster-header-btn');
    expect(html).toContain('arch-node--dimmed');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('arch-cluster-kind');
    expect(html).toContain('>domain<');
    expect(html).toContain('&lt;script&gt;Orders&lt;/script&gt;');
    expect(html.indexOf('arch-cluster-top')).toBeLessThan(html.indexOf('arch-cluster-header-btn'));
    expect(html.indexOf('arch-cluster-header-btn')).toBeLessThan(html.indexOf('arch-cluster-label'));
    expect(html).not.toContain('<script>Orders</script>');
    expect(html).not.toContain('arch-badge');
    expect(html).not.toContain('arch-pill');
    expect(html).not.toContain('action: 2');
    expect(html).not.toContain('lifecycle: 1');
    expect(html).not.toContain('tx: 2');
    expect(html).not.toContain('after-commit: 1');
  });

  it('renders expanded ClusterNode frame without dimming when dimmed is false', () => {
    const data: ClusterNodeData = {
      summary: {
        id: 'layer:route',
        label: 'route',
        kind: 'layer',
        expanded: true,
        node_count: 2,
        layer_counts: { route: 2 },
        signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
      },
      dimmed: false,
    };

    const html = renderToStaticMarkup(
      <ReactFlowProvider>
        <ClusterNode {...makeNodeProps('layer:route', 'cluster', data)} />
      </ReactFlowProvider>,
    );

    expect(html).toContain('arch-cluster--expanded');
    expect(html).not.toContain('arch-node--dimmed');
    expect(html).toContain('aria-expanded="true"');
  });

  it('renders EntityNode cleanly without badge/pill clutter, showing layer text, compact file footer, signal marker, and escaped label', () => {
    const data: EntityNodeData = {
      node: {
        id: 'action:CreateOrder',
        label: 'Create<Order>',
        layer: 'action',
        parent_cluster_id: 'domain:orders',
        domain: 'Orders',
        file: 'app/Actions/CreateOrder.php',
        line: 14,
        signals: {
          has_lifecycle_hook: false,
          uses_transaction: true,
          uses_row_lock: true,
          uses_after_commit: false,
          extensions: {},
        },
      },
      dimmed: false,
    };

    const html = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode {...makeNodeProps('action:CreateOrder', 'entity', data)} />
      </ReactFlowProvider>,
    );

    expect(html).not.toContain('arch-badge');
    expect(html).not.toContain('arch-pill');
    expect(html).toContain('arch-entity-layer');
    expect(html).toContain('>action<');
    expect(html).toContain('Create&lt;Order&gt;');
    expect(html).not.toContain('Create<Order>');
    expect(html).toContain('title="action:CreateOrder"');
    expect(html).toContain('title="app/Actions/CreateOrder.php:14"');
    expect(html).toContain('CreateOrder.php:14');
    expect(html).toContain('arch-entity-signal-marker');
    expect(html).toContain('2 signals: tx, lock');
  });

  it('renders compact inline diff summary on ClusterNode and state accent/accessible metadata on EntityNode', () => {
    const clusterHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <ClusterNode
          {...makeNodeProps('domain:orders', 'cluster', {
            summary: {
              id: 'domain:orders',
              label: 'Orders',
              kind: 'domain',
              expanded: false,
              node_count: 3,
              layer_counts: { action: 3 },
              signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
            },
            dimmed: false,
            diffCounts: { added: 1, modified: 2, impacted: 3 },
          } satisfies ClusterNodeData)}
        />
      </ReactFlowProvider>,
    );

    expect(clusterHtml).not.toContain('arch-badge');
    expect(clusterHtml).not.toContain('arch-pill');
    expect(clusterHtml).toContain('arch-cluster--diff-added');
    expect(clusterHtml).toContain('arch-cluster-diff');
    expect(clusterHtml).toContain('+1');
    expect(clusterHtml).toContain('<span class="sr-only"> added</span>');
    expect(clusterHtml).toContain('~2');
    expect(clusterHtml).toContain('<span class="sr-only"> modified</span>');
    expect(clusterHtml).toContain('!3');
    expect(clusterHtml).toContain('<span class="sr-only"> impacted</span>');

    const entityHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('action:Pay', 'entity', {
            node: {
              id: 'action:Pay',
              label: 'Pay',
              layer: 'action',
              parent_cluster_id: 'domain:orders',
              domain: 'Orders',
              file: 'app/Actions/Pay.php',
              line: 5,
              signals: {
                has_lifecycle_hook: false,
                uses_transaction: false,
                uses_row_lock: false,
                uses_after_commit: false,
                extensions: {},
              },
            },
            dimmed: false,
            diffStatus: 'modified',
            selected: true,
            pinned: true,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );

    expect(entityHtml).not.toContain('arch-badge');
    expect(entityHtml).not.toContain('arch-pill');
    expect(entityHtml).toContain('arch-entity--diff-modified');
    expect(entityHtml).toContain('arch-entity--selected');
    expect(entityHtml).toContain('arch-entity--pinned');
    expect(entityHtml).toContain('data-accent="diff"');
    expect(entityHtml).toContain('aria-label="pinned"');
    expect(entityHtml).toContain('modified');
  });

  it('renders Focus button only on domain clusters and exposes impact state via accent and aria-label on entities', () => {
    const domainHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <ClusterNode
          {...makeNodeProps('domain:orders', 'cluster', {
            summary: {
              id: 'domain:orders',
              label: 'Orders',
              kind: 'domain',
              expanded: false,
              node_count: 2,
              layer_counts: { action: 2 },
              signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
            },
            onFocusCluster: vi.fn(),
            dimmed: false,
          } satisfies ClusterNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(domainHtml).toContain('arch-cluster-focus');
    expect(domainHtml).toContain('Focus Orders domain');

    const layerHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <ClusterNode
          {...makeNodeProps('layer:route', 'cluster', {
            summary: {
              id: 'layer:route',
              label: 'Routes',
              kind: 'layer',
              expanded: false,
              node_count: 2,
              layer_counts: { route: 2 },
              signal_counts: { lifecycle_hook: 0, transaction: 0, row_lock: 0, after_commit: 0 },
            },
            onFocusCluster: vi.fn(),
            dimmed: false,
          } satisfies ClusterNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(layerHtml).not.toContain('arch-cluster-focus');

    const impactEntityHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('action:Pay', 'entity', {
            node: {
              id: 'action:Pay',
              label: 'Pay',
              layer: 'action',
              parent_cluster_id: 'domain:orders',
              domain: 'Orders',
              file: 'app/Actions/Pay.php',
              line: 5,
              signals: {
                has_lifecycle_hook: false,
                uses_transaction: false,
                uses_row_lock: false,
                uses_after_commit: false,
                extensions: {},
              },
            },
            dimmed: false,
            impactRole: 'depth-1',
            impactDepth: 1,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(impactEntityHtml).not.toContain('arch-pill');
    expect(impactEntityHtml).toContain('arch-entity--impact-depth-1');
    expect(impactEntityHtml).toContain('data-accent="impact"');
    expect(impactEntityHtml).toContain('hop 1');
  });

  it('exposes 1-hop neighbor direction via classes, accent state, and aria-label without pills', () => {
    const baseNode = {
      id: 'action:Caller',
      label: 'Caller',
      layer: 'action',
      parent_cluster_id: 'domain:orders',
      domain: 'Orders',
      file: 'app/Actions/Caller.php',
      line: 8,
      signals: {
        has_lifecycle_hook: false,
        uses_transaction: false,
        uses_row_lock: false,
        uses_after_commit: false,
        extensions: {},
      },
    };

    const incomingHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('action:Caller', 'entity', {
            node: baseNode,
            dimmed: false,
            neighborRole: 'incoming',
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(incomingHtml).not.toContain('arch-pill');
    expect(incomingHtml).toContain('arch-entity--neighbor-incoming');
    expect(incomingHtml).toContain('data-accent="neighbor"');
    expect(incomingHtml).toContain('caller');

    const outgoingHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('action:Dep', 'entity', {
            node: { ...baseNode, id: 'action:Dep', label: 'Dep' },
            dimmed: false,
            neighborRole: 'outgoing',
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(outgoingHtml).not.toContain('arch-pill');
    expect(outgoingHtml).toContain('arch-entity--neighbor-outgoing');
    expect(outgoingHtml).toContain('dep');

    const bothHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('action:Both', 'entity', {
            node: { ...baseNode, id: 'action:Both', label: 'Both' },
            dimmed: false,
            neighborRole: 'both',
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(bothHtml).not.toContain('arch-pill');
    expect(bothHtml).toContain('arch-entity--neighbor-both');
    expect(bothHtml).toContain('both');

    const clusterHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <ClusterNode
          {...makeNodeProps('domain:billing', 'cluster', {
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
            neighborRole: 'outgoing',
          } satisfies ClusterNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(clusterHtml).toContain('arch-cluster--neighbor-outgoing');
  });

  it('renders compact symbol count pill and expand toggle, and reveals inline symbols when expanded', () => {
    const nodeWithSymbols = {
      id: 'service:BillingService',
      label: 'BillingService',
      layer: 'service',
      parent_cluster_id: 'domain:billing',
      domain: 'Billing',
      file: 'app/Services/BillingService.php',
      line: 5,
      signals: {
        has_lifecycle_hook: false,
        uses_transaction: false,
        uses_row_lock: false,
        uses_after_commit: false,
        extensions: {},
      },
      symbols: [
        { name: 'BillingService', kind: 'class' as const, visibility: 'public' as const, line: 5 },
        {
          name: 'charge',
          kind: 'method' as const,
          visibility: 'public' as const,
          signature: 'charge(int $cents): bool',
          line: 12,
        },
        {
          name: 'verifySignature',
          kind: 'method' as const,
          visibility: 'private' as const,
          line: 28,
        },
      ],
    };

    const collapsedHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('service:BillingService', 'entity', {
            node: nodeWithSymbols,
            dimmed: false,
            symbolsExpanded: false,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(collapsedHtml).toContain('arch-entity-symbols-toggle');
    expect(collapsedHtml).toContain('aria-expanded="false"');
    expect(collapsedHtml).toContain('▸');
    expect(collapsedHtml).toContain('>2<');
    expect(collapsedHtml).not.toContain('arch-entity-symbol-list');
    expect(collapsedHtml).not.toContain('verifySignature');

    const expandedHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('service:BillingService', 'entity', {
            node: nodeWithSymbols,
            dimmed: false,
            symbolsExpanded: true,
            activeMethodName: 'charge',
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(expandedHtml).toContain('arch-entity--expanded');
    expect(expandedHtml).toContain('aria-expanded="true"');
    expect(expandedHtml).toContain('▾');
    expect(expandedHtml).toContain('arch-entity-symbol-list');
    expect(expandedHtml).toContain('charge');
    expect(expandedHtml).toContain(':12');
    expect(expandedHtml).toContain('verifySignature');
    expect(expandedHtml).toContain(':28');
    expect(expandedHtml).toContain('arch-entity-symbol-btn--active');
    expect(expandedHtml).toContain('aria-pressed="true"');
  });

  it('renders coupling degree badge on EntityNode only when fanIn or fanOut is non-zero', () => {
    const baseNode = {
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
    };

    const zeroHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('action:Pay', 'entity', {
            node: baseNode,
            dimmed: false,
            fanIn: 0,
            fanOut: 0,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(zeroHtml).not.toContain('arch-entity-coupling');

    const coupledHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('action:Pay', 'entity', {
            node: baseNode,
            dimmed: false,
            fanIn: 2,
            fanOut: 5,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(coupledHtml).toContain('arch-entity-coupling');
    expect(coupledHtml).toContain('↓2 ↑5');
    expect(coupledHtml).toContain('aria-label="Incoming: 2, Outgoing: 5"');
    expect(coupledHtml).toContain('title="Incoming: 2, Outgoing: 5"');
  });

  it('renders Focus Canvas +N neighbor badges only when hidden neighbors exist', () => {
    const baseNode = {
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
    };

    const noneHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('action:Pay', 'entity', {
            node: baseNode,
            dimmed: false,
            hiddenNeighbors: null,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(noneHtml).not.toContain('arch-neighbor-badge');

    const bothHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('action:Pay', 'entity', {
            node: baseNode,
            dimmed: false,
            hiddenNeighbors: {
              incoming: [
                {
                  id: 'route:pay',
                  label: 'POST /pay',
                  layer: 'route',
                  kinds: ['calls'],
                  isCluster: false,
                },
              ],
              outgoing: [
                {
                  id: 'model:invoice',
                  label: 'Invoice',
                  layer: 'model',
                  kinds: ['writes'],
                  isCluster: false,
                },
                {
                  id: 'job:receipt',
                  label: 'SendReceipt',
                  layer: 'job',
                  kinds: ['dispatches'],
                  isCluster: false,
                },
              ],
            },
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(bothHtml).toContain('arch-neighbor-badge--incoming');
    expect(bothHtml).toContain('>+1<');
    expect(bothHtml).toContain('aria-label="Show 1 hidden incoming neighbor for Pay"');
    expect(bothHtml).toContain('arch-neighbor-badge--outgoing');
    expect(bothHtml).toContain('>+2<');
    expect(bothHtml).toContain('aria-label="Show 2 hidden outgoing neighbors for Pay"');
  });

  it('renders NeighborPicker dialog with labels, layer badges, edge kinds, and Add all action', () => {
    const html = renderToStaticMarkup(
      <NeighborPicker
        anchorNodeId="action:Pay"
        anchorLabel="Pay"
        direction="outgoing"
        entries={[
          {
            id: 'model:invoice',
            label: 'Invoice',
            layer: 'model',
            kinds: ['reads', 'writes'],
            isCluster: false,
          },
          {
            id: 'job:receipt',
            label: 'Send<Receipt>',
            layer: 'job',
            kinds: ['dispatches'],
            isCluster: false,
          },
        ]}
        onAdd={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-label="Hidden outgoing neighbors for Pay"');
    expect(html).toContain('Hidden deps (+2)');
    expect(html).toContain('Add all');
    expect(html).toContain('aria-label="Add all 2 hidden outgoing neighbors"');
    expect(html).toContain('Invoice');
    expect(html).toContain('model');
    expect(html).toContain('reads, writes');
    expect(html).toContain('Send&lt;Receipt&gt;');
    expect(html).not.toContain('Send<Receipt>');
    expect(html).toContain('job');
    expect(html).toContain('dispatches');
  });

  it('renders deleted EntityNode distinctly with deleted class and accessible label', () => {
    const html = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('deleted:app/Models/OldOrder.php', 'entity', {
            node: {
              id: 'deleted:app/Models/OldOrder.php',
              label: 'OldOrder.php',
              layer: 'deleted',
              parent_cluster_id: '',
              domain: null,
              file: 'app/Models/OldOrder.php',
              line: null,
              signals: {
                has_lifecycle_hook: false,
                uses_transaction: false,
                uses_row_lock: false,
                uses_after_commit: false,
                extensions: {},
              },
            },
            dimmed: false,
            diffStatus: 'deleted',
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );

    expect(html).toContain('arch-entity--diff-deleted');
    expect(html).toContain('data-accent="diff"');
    expect(html).toContain('OldOrder.php');
    expect(html).toContain('deleted');
  });

  it('marks changed methods and outside-method edits on expanded EntityNode and summarizes when collapsed', () => {
    const nodeWithSymbols = {
      id: 'service:BillingService',
      label: 'BillingService',
      layer: 'service',
      parent_cluster_id: 'domain:billing',
      domain: 'Billing',
      file: 'app/Services/BillingService.php',
      line: 5,
      signals: {
        has_lifecycle_hook: false,
        uses_transaction: false,
        uses_row_lock: false,
        uses_after_commit: false,
        extensions: {},
      },
      symbols: [
        { name: 'charge', kind: 'method' as const, visibility: 'public' as const, line: 10 },
        { name: 'refund', kind: 'method' as const, visibility: 'public' as const, line: 25 },
      ],
    };

    const diffSpans = {
      changed_methods: ['charge'],
      outside_method_lines: [2, 3],
      has_outside_method_changes: true,
    };

    const collapsedHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('service:BillingService', 'entity', {
            node: nodeWithSymbols,
            dimmed: false,
            diffStatus: 'modified',
            diffSpans,
            symbolsExpanded: false,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(collapsedHtml).toContain('arch-entity-diff-summary');
    expect(collapsedHtml).toContain('1m +file');
    expect(collapsedHtml).toContain('Diff: 1 changed method, changes outside methods');

    const expandedHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('service:BillingService', 'entity', {
            node: nodeWithSymbols,
            dimmed: false,
            diffStatus: 'modified',
            diffSpans,
            symbolsExpanded: true,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(expandedHtml).toContain('arch-entity-symbol-btn--changed');
    expect(expandedHtml).toContain('arch-entity-diff-outside');
    expect(expandedHtml).toContain('outside methods');
    expect(expandedHtml).toContain('<span class="sr-only"> changed</span>');
  });

  it('renders per-symbol source handles when expanded capped at MAX_INLINE_SYMBOLS and omits them when collapsed', () => {
    const symbols = Array.from({ length: 10 }, (_, idx) => ({
      name: `sym${idx}`,
      kind: 'method' as const,
      visibility: 'public' as const,
      line: idx + 1,
    }));
    const node = {
      id: 'service:ManySymbols',
      label: 'ManySymbols',
      layer: 'service',
      parent_cluster_id: 'domain:billing',
      domain: 'Billing',
      file: 'app/Services/ManySymbols.php',
      line: 1,
      signals: {
        has_lifecycle_hook: false,
        uses_transaction: false,
        uses_row_lock: false,
        uses_after_commit: false,
        extensions: {},
      },
      symbols,
    };

    const collapsedHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('service:ManySymbols', 'entity', {
            node,
            dimmed: false,
            symbolsExpanded: false,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(collapsedHtml).not.toContain('arch-handle--symbol');
    expect(collapsedHtml).not.toContain('sym-src:');

    const expandedHtml = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('service:ManySymbols', 'entity', {
            node,
            dimmed: false,
            symbolsExpanded: true,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    expect(expandedHtml).toContain('arch-handle--symbol');
    expect(expandedHtml).toContain('arch-handle--header');
    expect(expandedHtml).toContain('data-handleid="sym-src:sym0"');
    expect(expandedHtml).toContain('data-handleid="sym-src:sym7"');
    expect(expandedHtml).toContain('data-handleid="sym-src:sym8"');
    // Handles must render outside the scrollable symbol list so scrollbar width/clipping cannot misalign edges.
    expect(expandedHtml.indexOf('data-handleid="sym-src:sym0"')).toBeGreaterThan(
      expandedHtml.indexOf('arch-entity-symbol-overflow'),
    );
  });

  it('deduplicates handle IDs when a property and method share the same name', () => {
    const node: EntityNodeData['node'] = {
      id: 'model:Order',
      label: 'Order',
      layer: 'model',
      parent_cluster_id: 'domain:orders',
      domain: 'Orders',
      file: 'app/Models/Order.php',
      line: 1,
      signals: {
        has_lifecycle_hook: false,
        uses_transaction: false,
        uses_row_lock: false,
        uses_after_commit: false,
        extensions: {},
      },
      symbols: [
        { name: 'user', kind: 'property', visibility: 'protected', line: 10 },
        { name: 'user', kind: 'method', visibility: 'public', line: 22 },
      ],
    };

    const html = renderToStaticMarkup(
      <ReactFlowProvider>
        <EntityNode
          {...makeNodeProps('model:Order', 'entity', {
            node,
            dimmed: false,
            symbolsExpanded: true,
          } satisfies EntityNodeData)}
        />
      </ReactFlowProvider>,
    );
    const occurrences = html.split('data-handleid="sym-src:user"').length - 1;
    expect(occurrences).toBe(1);
  });

  it('clamps scrolled symbol handle positions within the visible symbol list bounds', () => {
    expect(clampHandleTop(120, 80, 260)).toBe(120);
    expect(clampHandleTop(40, 80, 260)).toBe(80);
    expect(clampHandleTop(320, 80, 260)).toBe(260);
    expect(clampHandleTop(120, 200, 100)).toBe(120);
  });
});
