import type { Node } from '@xyflow/react';

export interface NodePosition {
  x: number;
  y: number;
}

export type NodePositionMap = Record<string, NodePosition>;

export const NODE_POSITIONS_KEY_PREFIX = 'archseam.nodePositions:';

type KeyValueStorage = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

function resolveStorage(storage?: KeyValueStorage | null): KeyValueStorage | null {
  if (storage !== undefined) {
    return storage;
  }
  try {
    return typeof localStorage !== 'undefined' ? localStorage : null;
  } catch {
    return null;
  }
}

/** Builds a storage key scoped to a project root and view identifier. */
export function buildNodePositionsKey(projectRoot: string, viewKey: string): string {
  const normalizedRoot = projectRoot.trim();
  const normalizedView = viewKey.trim() || 'default';
  return `${NODE_POSITIONS_KEY_PREFIX}${encodeURIComponent(normalizedRoot)}:${encodeURIComponent(normalizedView)}`;
}

/** Loads persisted node position overrides for the given scope key. */
export function loadNodePositions(
  scopeKey: string,
  storage?: KeyValueStorage | null,
): NodePositionMap {
  const target = resolveStorage(storage);
  if (!target || !scopeKey) {
    return {};
  }
  try {
    const raw = target.getItem(scopeKey);
    if (!raw) {
      return {};
    }
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return {};
    }
    const result: NodePositionMap = {};
    for (const [nodeId, value] of Object.entries(parsed)) {
      if (!value || typeof value !== 'object' || Array.isArray(value)) {
        continue;
      }
      const candidate = value as Record<string, unknown>;
      if (
        typeof candidate.x === 'number' &&
        Number.isFinite(candidate.x) &&
        typeof candidate.y === 'number' &&
        Number.isFinite(candidate.y)
      ) {
        result[nodeId] = { x: candidate.x, y: candidate.y };
      }
    }
    return result;
  } catch {
    return {};
  }
}

/** Persists node position overrides for the given scope key. */
export function saveNodePositions(
  scopeKey: string,
  positions: NodePositionMap,
  storage?: KeyValueStorage | null,
): void {
  const target = resolveStorage(storage);
  if (!target || !scopeKey) {
    return;
  }
  try {
    target.setItem(scopeKey, JSON.stringify(positions));
  } catch {
    // Ignore storage quota or access errors.
  }
}

/** Removes persisted node position overrides for the given scope key. */
export function clearNodePositions(
  scopeKey: string,
  storage?: KeyValueStorage | null,
): void {
  const target = resolveStorage(storage);
  if (!target || !scopeKey) {
    return;
  }
  try {
    target.removeItem(scopeKey);
  } catch {
    // Ignore storage access errors.
  }
}

/** Merges persisted position overrides over layout nodes, preserving unmoved and new nodes. */
export function applyPositionOverrides(
  nodes: Node[],
  overrides: NodePositionMap,
): Node[] {
  if (Object.keys(overrides).length === 0) {
    return nodes;
  }
  return nodes.map((node) => {
    if (!Object.prototype.hasOwnProperty.call(overrides, node.id)) {
      return node;
    }
    const override = overrides[node.id];
    return {
      ...node,
      position: { x: override.x, y: override.y },
    };
  });
}
