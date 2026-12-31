import { describe, expect, it } from 'vitest';
import {
  computeNextRevealBatch,
  EXPAND_ALL_WARNING_THRESHOLD,
  PROGRESSIVE_REVEAL_BATCH_SIZE,
  shouldWarnOnExpandAll,
} from './largeGraph';

describe('largeGraph', () => {
  it('warns only when total node count exceeds the threshold', () => {
    expect(EXPAND_ALL_WARNING_THRESHOLD).toBe(250);
    expect(PROGRESSIVE_REVEAL_BATCH_SIZE).toBe(120);
    expect(shouldWarnOnExpandAll(0)).toBe(false);
    expect(shouldWarnOnExpandAll(250)).toBe(false);
    expect(shouldWarnOnExpandAll(251)).toBe(true);
    expect(shouldWarnOnExpandAll(400)).toBe(true);
  });

  it('reveals collapsed clusters up to the batch size while preserving already-expanded IDs', () => {
    const clusters = [
      { id: 'c1', node_count: 50 },
      { id: 'c2', node_count: 60 },
      { id: 'c3', node_count: 55 },
      { id: 'c4', node_count: 40 },
    ];

    const next = computeNextRevealBatch(clusters, new Set(['c1']), 120);
    expect(next).toEqual(['c1', 'c2', 'c3']);
  });

  it('always advances by at least one cluster even when its node count exceeds the batch size', () => {
    const clusters = [
      { id: 'huge', node_count: 320 },
      { id: 'small', node_count: 20 },
    ];

    const next = computeNextRevealBatch(clusters, new Set(), 120);
    expect(next).toEqual(['huge']);
  });

  it('returns existing expanded IDs unchanged when all clusters are already expanded', () => {
    const clusters = [
      { id: 'c1', node_count: 100 },
      { id: 'c2', node_count: 180 },
    ];

    const next = computeNextRevealBatch(clusters, new Set(['c1', 'c2']), 120);
    expect(next).toEqual(['c1', 'c2']);
  });

  it('reveals a synthetic 400-node graph across multiple batches without stalling', () => {
    const clusters = [
      { id: 'domain:auth', node_count: 70 },
      { id: 'domain:billing', node_count: 50 },
      { id: 'domain:catalog', node_count: 85 },
      { id: 'domain:orders', node_count: 140 },
      { id: 'domain:shipping', node_count: 55 },
    ];
    const totalNodes = clusters.reduce((sum, cluster) => sum + cluster.node_count, 0);
    expect(totalNodes).toBe(400);
    expect(shouldWarnOnExpandAll(totalNodes)).toBe(true);

    let expanded: string[] = [];
    const steps: string[][] = [];

    for (let i = 0; i < clusters.length; i += 1) {
      const next = computeNextRevealBatch(clusters, new Set(expanded));
      if (next.length === expanded.length) {
        break;
      }
      steps.push(next);
      expanded = next;
    }

    expect(steps).toEqual([
      ['domain:auth', 'domain:billing'],
      ['domain:auth', 'domain:billing', 'domain:catalog'],
      ['domain:auth', 'domain:billing', 'domain:catalog', 'domain:orders'],
      ['domain:auth', 'domain:billing', 'domain:catalog', 'domain:orders', 'domain:shipping'],
    ]);
  });
});
