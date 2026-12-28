import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { NodeInspector } from './NodeInspector';
import type { NodeDetails } from '../api/tauri';

const sampleDetails: NodeDetails = {
  node: {
    id: 'action:CreateOrder',
    label: 'CreateOrder',
    layer: 'action',
    domain: 'Orders',
    file: 'app/Actions/CreateOrder.php',
    line: 14,
    signals: {
      has_lifecycle_hook: false,
      uses_transaction: true,
      uses_row_lock: true,
      uses_after_commit: false,
      extensions: {
        laravel: {
          route_key: 'uuid',
        },
      },
    },
  },
  parent_cluster_id: 'domain:orders',
  abs_file: '/repo/app/Actions/CreateOrder.php',
  incoming: [
    {
      from: 'route:POST /orders',
      to: 'action:CreateOrder',
      other_id: 'route:POST /orders',
      other_label: 'POST /orders',
      other_layer: 'route',
      other_cluster_id: 'layer:route',
      kind: 'route_action',
      confidence: 'detected',
      label: null,
      from_method: null,
      file: 'routes/web.php',
      line: 10,
    },
  ],
  outgoing: [
    {
      from: 'action:CreateOrder',
      to: 'model:Order',
      other_id: 'model:Order',
      other_label: 'Order',
      other_layer: 'model',
      other_cluster_id: 'domain:orders',
      kind: 'writes',
      confidence: 'inferred',
      label: null,
      from_method: 'handle',
      file: 'app/Actions/CreateOrder.php',
      line: 22,
    },
  ],
};

describe('NodeInspector', () => {
  it('renders node metadata, runtime signals, edges, and copy buttons', () => {
    const html = renderToStaticMarkup(
      <NodeInspector
        details={sampleDetails}
        loading={false}
        error={null}
        diffStatus="modified"
        onClose={vi.fn()}
        onSelectNeighbor={vi.fn()}
        onCopyContext={vi.fn().mockResolvedValue(undefined)}
      />,
    );

    expect(html).toContain('CreateOrder');
    expect(html).toContain('Orders');
    expect(html).toContain('modified');
    expect(html).toContain('app/Actions/CreateOrder.php:14');
    expect(html).toContain('Copy Context Packet');
    expect(html).toContain('Copy Open Command');
    expect(html).toContain('transaction');
    expect(html).toContain('row lock');
    expect(html).toContain('laravel.route_key=&quot;uuid&quot;');
    expect(html).toContain('Incoming Edges (1)');
    expect(html).toContain('POST /orders');
    expect(html).toContain('Outgoing Edges (1)');
    expect(html).toContain('Order');
    expect(html).toContain('inferred');
    expect(html).toContain('method: handle');
  });

  it('renders loading and error states cleanly', () => {
    const html = renderToStaticMarkup(
      <NodeInspector
        details={null}
        loading
        error="Node lookup failed"
        diffStatus={null}
        onClose={vi.fn()}
        onSelectNeighbor={vi.fn()}
        onCopyContext={vi.fn().mockResolvedValue(undefined)}
      />,
    );

    expect(html).toContain('Loading node details...');
    expect(html).toContain('Node lookup failed');
  });
});
