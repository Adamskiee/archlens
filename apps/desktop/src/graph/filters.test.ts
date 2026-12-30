import { describe, expect, it } from 'vitest';
import type { ClusteredEdge } from '../api/tauri';
import {
  collectEdgeKinds,
  computeNodeDegrees,
  matchesEdgeFilter,
  type EdgeFilterState,
} from './filters';

function makeEdge(
  id: string,
  from: string,
  to: string,
  kinds: string[],
  confidence: 'detected' | 'inferred' = 'detected',
  weight = 1,
): ClusteredEdge {
  return { id, from, to, kinds, confidence, weight };
}

describe('graph/filters', () => {
  it('collects unique sorted edge kinds and ignores blank entries', () => {
    const edges = [
      makeEdge('e1', 'a', 'b', ['writes', 'imports']),
      makeEdge('e2', 'b', 'c', ['calls', ' ', 'imports']),
      makeEdge('e3', 'c', 'd', ['route_action']),
    ];

    expect(collectEdgeKinds(edges)).toEqual(['calls', 'imports', 'route_action', 'writes']);
    expect(collectEdgeKinds([])).toEqual([]);
  });

  it('filters inferred edges when showInferred is false', () => {
    const detected = makeEdge('e1', 'a', 'b', ['calls'], 'detected');
    const inferred = makeEdge('e2', 'a', 'c', ['calls'], 'inferred');
    const filter: EdgeFilterState = {
      hiddenEdgeKinds: new Set(),
      showInferred: false,
    };

    expect(matchesEdgeFilter(detected, filter)).toBe(true);
    expect(matchesEdgeFilter(inferred, filter)).toBe(false);
    expect(matchesEdgeFilter(inferred, null)).toBe(true);
  });

  it('hides edges only when all of their kinds are hidden', () => {
    const singleKind = makeEdge('e1', 'a', 'b', ['imports']);
    const multiKind = makeEdge('e2', 'a', 'c', ['imports', 'calls']);
    const noKinds = makeEdge('e3', 'a', 'd', []);

    const hideImports: EdgeFilterState = {
      hiddenEdgeKinds: new Set(['imports']),
      showInferred: true,
    };
    expect(matchesEdgeFilter(singleKind, hideImports)).toBe(false);
    expect(matchesEdgeFilter(multiKind, hideImports)).toBe(true);
    expect(matchesEdgeFilter(noKinds, hideImports)).toBe(true);

    const hideBoth: EdgeFilterState = {
      hiddenEdgeKinds: new Set(['imports', 'calls']),
      showInferred: true,
    };
    expect(matchesEdgeFilter(multiKind, hideBoth)).toBe(false);
  });

  it('computes weighted fan-in and fan-out degrees per node', () => {
    const edges = [
      makeEdge('e1', 'a', 'b', ['calls'], 'detected', 2),
      makeEdge('e2', 'c', 'b', ['imports'], 'inferred', 1),
      makeEdge('e3', 'b', 'd', ['writes'], 'detected', 3),
      makeEdge('e4', 'd', 'd', ['calls'], 'detected', 0),
    ];

    const degrees = computeNodeDegrees(edges);

    expect(degrees.get('a')).toEqual({ fanIn: 0, fanOut: 2 });
    expect(degrees.get('b')).toEqual({ fanIn: 3, fanOut: 3 });
    expect(degrees.get('c')).toEqual({ fanIn: 0, fanOut: 1 });
    expect(degrees.get('d')).toEqual({ fanIn: 4, fanOut: 1 });
    expect(degrees.get('missing')).toBeUndefined();
  });
});
