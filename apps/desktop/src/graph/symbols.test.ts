import { describe, expect, it } from 'vitest';
import type { ClusteredEdge, NodeSymbol } from '../api/tauri';
import {
  computeExpandedEntityHeight,
  edgeMatchesMethod,
  filterSymbols,
  findMatchingEdgeIds,
  getExpandableSymbols,
  groupSymbolsByKind,
  INLINE_SYMBOL_HEADER_PADDING,
  INLINE_SYMBOL_OVERFLOW_NOTE_HEIGHT,
  INLINE_SYMBOL_ROW_HEIGHT,
  MAX_INLINE_SYMBOLS,
  visibilityMarker,
} from './symbols';

const sampleSymbols: NodeSymbol[] = [
  { name: 'OrderService', kind: 'class', visibility: 'public', line: 5 },
  {
    name: 'createOrder',
    kind: 'method',
    visibility: 'public',
    signature: 'createOrder(array $data): Order',
    line: 20,
  },
  {
    name: 'validateItems',
    kind: 'method',
    visibility: 'private',
    signature: 'validateItems(array $items): void',
    line: 45,
  },
  {
    name: 'formatReceipt',
    kind: 'function',
    visibility: 'protected',
    signature: 'formatReceipt(Order $order): string',
    line: 12,
  },
  { name: 'ORDER_STATUSES', kind: 'export', visibility: 'public', line: 80 },
];

describe('symbol helpers', () => {
  it('selects expandable methods, functions, and exports sorted by line number', () => {
    const expandable = getExpandableSymbols(sampleSymbols);
    expect(expandable.map((s) => s.name)).toEqual([
      'formatReceipt',
      'createOrder',
      'validateItems',
      'ORDER_STATUSES',
    ]);
  });

  it('falls back to all symbols when no method/function/export entries exist', () => {
    const onlyTypes: NodeSymbol[] = [
      { name: 'OrderInterface', kind: 'interface', line: 3 },
      { name: 'OrderStatus', kind: 'enum', line: 10 },
    ];
    expect(getExpandableSymbols(onlyTypes).map((s) => s.name)).toEqual([
      'OrderInterface',
      'OrderStatus',
    ]);
    expect(getExpandableSymbols(undefined)).toEqual([]);
  });

  it('filters symbols by name, kind, visibility, signature, and line number', () => {
    expect(filterSymbols(sampleSymbols, '   ')).toHaveLength(sampleSymbols.length);
    expect(filterSymbols(sampleSymbols, 'create').map((s) => s.name)).toEqual(['createOrder']);
    expect(filterSymbols(sampleSymbols, 'private').map((s) => s.name)).toEqual(['validateItems']);
    expect(filterSymbols(sampleSymbols, 'export').map((s) => s.name)).toEqual(['ORDER_STATUSES']);
    expect(filterSymbols(sampleSymbols, 'Order $order').map((s) => s.name)).toEqual([
      'formatReceipt',
    ]);
    expect(filterSymbols(sampleSymbols, '45').map((s) => s.name)).toEqual(['validateItems']);
  });

  it('groups symbols in deterministic kind order with line-sorted items', () => {
    const groups = groupSymbolsByKind(sampleSymbols);
    expect(groups.map((g) => g.label)).toEqual(['Classes', 'Methods', 'Functions', 'Exports']);
    expect(groups[1].items.map((s) => s.name)).toEqual(['createOrder', 'validateItems']);
  });

  it('maps visibility modifiers to compact markers and labels', () => {
    expect(visibilityMarker('public')).toEqual({ symbol: '+', label: 'public' });
    expect(visibilityMarker(undefined)).toEqual({ symbol: '+', label: 'public' });
    expect(visibilityMarker('protected')).toEqual({ symbol: '#', label: 'protected' });
    expect(visibilityMarker('private')).toEqual({ symbol: '-', label: 'private' });
  });

  it('matches outgoing edges by exact trimmed from_methods entry', () => {
    const edges: ClusteredEdge[] = [
      {
        id: 'svc->repo',
        from: 'service:OrderService',
        to: 'model:Order',
        weight: 2,
        kinds: ['writes', 'reads'],
        confidence: 'detected',
        from_methods: ['createOrder', 'cancelOrder'],
      },
      {
        id: 'svc->mailer',
        from: 'service:OrderService',
        to: 'job:SendReceipt',
        weight: 1,
        kinds: ['dispatches_job'],
        confidence: 'inferred',
        from_methods: ['sendEmail'],
      },
      {
        id: 'ctrl->svc',
        from: 'controller:OrderController',
        to: 'service:OrderService',
        weight: 1,
        kinds: ['calls'],
        confidence: 'detected',
        from_methods: ['createOrder'],
      },
    ];

    expect(edgeMatchesMethod(edges[0], 'service:OrderService', 'createOrder')).toBe(true);
    expect(edgeMatchesMethod(edges[0], 'service:OrderService', ' createOrder ')).toBe(true);
    expect(edgeMatchesMethod(edges[1], 'service:OrderService', 'createOrder')).toBe(false);
    expect(edgeMatchesMethod(edges[2], 'service:OrderService', 'createOrder')).toBe(false);

    const matched = findMatchingEdgeIds(edges, 'service:OrderService', 'createOrder');
    expect([...matched]).toEqual(['svc->repo']);
  });

  it('computes bounded expanded entity heights for ELK layout', () => {
    expect(computeExpandedEntityHeight(68, 0)).toBe(68);
    expect(computeExpandedEntityHeight(68, 3)).toBe(
      68 + INLINE_SYMBOL_HEADER_PADDING + 3 * INLINE_SYMBOL_ROW_HEIGHT,
    );
    expect(computeExpandedEntityHeight(68, MAX_INLINE_SYMBOLS + 5)).toBe(
      68 +
        INLINE_SYMBOL_HEADER_PADDING +
        MAX_INLINE_SYMBOLS * INLINE_SYMBOL_ROW_HEIGHT +
        INLINE_SYMBOL_OVERFLOW_NOTE_HEIGHT,
    );
  });
});
