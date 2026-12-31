import type { Node } from '@xyflow/react';
import { describe, expect, it } from 'vitest';
import {
  applyPositionOverrides,
  buildNodePositionsKey,
  clearNodePositions,
  loadNodePositions,
  saveNodePositions,
  type NodePositionMap,
} from './nodePositions';

function createMemoryStorage() {
  const map = new Map<string, string>();
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => {
      map.set(key, value);
    },
    removeItem: (key: string) => {
      map.delete(key);
    },
  };
}

function makeNode(id: string, x: number, y: number): Node {
  return {
    id,
    position: { x, y },
    data: { label: id },
  };
}

describe('nodePositions', () => {
  it('builds distinct scoped keys per project root and view key', () => {
    const k1 = buildNodePositionsKey('/repo/a', 'full');
    const k2 = buildNodePositionsKey('/repo/a', 'focus:orders');
    const k3 = buildNodePositionsKey('/repo/b', 'full');

    expect(k1).not.toBe(k2);
    expect(k1).not.toBe(k3);
    expect(k2).not.toBe(k3);
  });

  it('round-trips saved positions through storage', () => {
    const storage = createMemoryStorage();
    const key = buildNodePositionsKey('/repo/a', 'full');
    const positions: NodePositionMap = {
      'node-1': { x: 120, y: 240 },
      'node-2': { x: -45, y: 300.5 },
    };

    saveNodePositions(key, positions, storage);
    expect(loadNodePositions(key, storage)).toEqual(positions);
  });

  it('returns an empty map for missing keys, corrupt JSON, or invalid entries', () => {
    const storage = createMemoryStorage();
    const key = buildNodePositionsKey('/repo/a', 'full');

    expect(loadNodePositions(key, storage)).toEqual({});

    storage.setItem(key, '{not-valid-json');
    expect(loadNodePositions(key, storage)).toEqual({});

    storage.setItem(key, JSON.stringify(['not', 'an', 'object']));
    expect(loadNodePositions(key, storage)).toEqual({});

    storage.setItem(
      key,
      JSON.stringify({
        valid: { x: 10, y: 20 },
        nanX: { x: 'bad', y: 20 },
        missingY: { x: 10 },
        nullVal: null,
      }),
    );
    expect(loadNodePositions(key, storage)).toEqual({
      valid: { x: 10, y: 20 },
    });
  });

  it('merges overrides over moved nodes while preserving unmoved and new nodes', () => {
    const nodes = [
      makeNode('moved', 0, 0),
      makeNode('unmoved', 100, 150),
      makeNode('new-node', 300, 400),
    ];
    const overrides: NodePositionMap = {
      moved: { x: 55, y: 77 },
      stale: { x: 999, y: 999 },
    };

    const result = applyPositionOverrides(nodes, overrides);
    expect(result[0].position).toEqual({ x: 55, y: 77 });
    expect(result[1].position).toEqual({ x: 100, y: 150 });
    expect(result[2].position).toEqual({ x: 300, y: 400 });
    expect(result[1]).toBe(nodes[1]);
    expect(result[2]).toBe(nodes[2]);
    expect(result).toHaveLength(3);
  });

  it('returns the original array reference when overrides are empty', () => {
    const nodes = [makeNode('a', 10, 20)];
    expect(applyPositionOverrides(nodes, {})).toBe(nodes);
  });

  it('clears stored overrides for one scope without affecting other scopes', () => {
    const storage = createMemoryStorage();
    const keyA = buildNodePositionsKey('/repo/a', 'full');
    const keyB = buildNodePositionsKey('/repo/a', 'focus:billing');

    saveNodePositions(keyA, { a: { x: 1, y: 2 } }, storage);
    saveNodePositions(keyB, { b: { x: 3, y: 4 } }, storage);

    clearNodePositions(keyA, storage);

    expect(loadNodePositions(keyA, storage)).toEqual({});
    expect(loadNodePositions(keyB, storage)).toEqual({ b: { x: 3, y: 4 } });
  });
});
