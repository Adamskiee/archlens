import { describe, expect, it } from 'vitest';
import {
  MAX_HISTORY_LENGTH,
  buildBreadcrumbs,
  buildNavigationKey,
  buildPinnedNavigationStops,
  canGoBack,
  canGoForward,
  clearBreadcrumbs,
  createHistory,
  deserializeFocusState,
  findNextPinnedStop,
  findPrevPinnedStop,
  formatNavigationLabel,
  goBack,
  goForward,
  jumpToHistory,
  pinBreadcrumb,
  pushHistory,
  removeBreadcrumb,
  removeHistoryEntry,
  serializeFocusState,
  toPinnedBreadcrumbItems,
  type NavigationHistoryEntry,
  type SerializableFocusSnapshot,
} from './navigationHistory';

function makeEntry(
  id: string | null,
  label: string,
  focusOverrides: Partial<SerializableFocusSnapshot> = {},
): NavigationHistoryEntry {
  const focus: SerializableFocusSnapshot = {
    active: false,
    anchorNodeId: null,
    pinnedNodeIds: [],
    prunedNodeIds: [],
    ...focusOverrides,
  };
  return {
    key: buildNavigationKey(id, focus),
    label,
    selectedNodeId: id,
    focus,
  };
}

describe('navigationHistory', () => {
  it('starts empty when created without an initial entry', () => {
    const history = createHistory();
    expect(history.entries).toEqual([]);
    expect(history.index).toBe(-1);
    expect(canGoBack(history)).toBe(false);
    expect(canGoForward(history)).toBe(false);
    expect(buildBreadcrumbs(history)).toEqual([]);
  });

  it('pushes entries, deduplicates consecutive identical keys, and navigates back/forward', () => {
    let history = createHistory(makeEntry(null, 'Full Map'));
    history = pushHistory(history, makeEntry('a', 'Node A'));
    // Duplicate consecutive entry should be ignored.
    history = pushHistory(history, makeEntry('a', 'Node A'));
    expect(history.entries).toHaveLength(2);

    history = pushHistory(history, makeEntry('b', 'Node B'));
    expect(history.index).toBe(2);
    expect(canGoBack(history)).toBe(true);
    expect(canGoForward(history)).toBe(false);

    history = goBack(history);
    expect(history.index).toBe(1);
    expect(history.entries[history.index].label).toBe('Node A');
    expect(canGoBack(history)).toBe(true);
    expect(canGoForward(history)).toBe(true);

    history = goForward(history);
    expect(history.index).toBe(2);
    expect(history.entries[history.index].label).toBe('Node B');
    expect(canGoForward(history)).toBe(false);
  });

  it('does not move out of bounds on goBack or goForward', () => {
    const single = createHistory(makeEntry(null, 'Full Map'));
    expect(goBack(single)).toBe(single);
    expect(goForward(single)).toBe(single);
  });

  it('truncates the forward stack when pushing a new branch after going back', () => {
    let history = createHistory(makeEntry(null, 'Full Map'));
    history = pushHistory(history, makeEntry('a', 'Node A'));
    history = pushHistory(history, makeEntry('b', 'Node B'));
    history = pushHistory(history, makeEntry('c', 'Node C'));

    history = goBack(goBack(history));
    expect(history.index).toBe(1);

    history = pushHistory(history, makeEntry('d', 'Node D'));
    expect(history.entries.map((entry) => entry.label)).toEqual([
      'Full Map',
      'Node A',
      'Node D',
    ]);
    expect(history.index).toBe(2);
    expect(canGoForward(history)).toBe(false);
  });

  it('caps stack length at MAX_HISTORY_LENGTH by dropping oldest entries', () => {
    let history = createHistory(makeEntry('0', 'Node 0'));
    for (let i = 1; i < MAX_HISTORY_LENGTH + 15; i += 1) {
      history = pushHistory(history, makeEntry(String(i), `Node ${i}`));
    }
    expect(history.entries).toHaveLength(MAX_HISTORY_LENGTH);
    expect(history.index).toBe(MAX_HISTORY_LENGTH - 1);
    expect(history.entries[0].label).toBe('Node 15');
    expect(history.entries[history.index].label).toBe(`Node ${MAX_HISTORY_LENGTH + 14}`);
  });

  it('jumps directly to valid indices and ignores invalid or unchanged indices', () => {
    let history = createHistory(makeEntry(null, 'Full Map'));
    history = pushHistory(history, makeEntry('a', 'Node A'));
    history = pushHistory(history, makeEntry('b', 'Node B'));

    expect(jumpToHistory(history, -1)).toBe(history);
    expect(jumpToHistory(history, 99)).toBe(history);
    expect(jumpToHistory(history, 2)).toBe(history);
    expect(jumpToHistory(history, 1.5)).toBe(history);

    const jumped = jumpToHistory(history, 0);
    expect(jumped.index).toBe(0);
    expect(canGoBack(jumped)).toBe(false);
    expect(canGoForward(jumped)).toBe(true);
  });

  it('builds breadcrumbs up to the current cursor only', () => {
    let history = createHistory(makeEntry(null, 'Full Map'));
    history = pushHistory(history, makeEntry('a', 'Node A'));
    history = pushHistory(history, makeEntry('b', 'Node B'));
    history = goBack(history);

    expect(buildBreadcrumbs(history)).toEqual([
      { index: 0, key: history.entries[0].key, label: 'Full Map', isCurrent: false },
      { index: 1, key: history.entries[1].key, label: 'Node A', isCurrent: true },
    ]);
  });

  it('serializes and deserializes focus state deterministically', () => {
    const serialized = serializeFocusState({
      active: true,
      anchorNodeId: 'svc:orders',
      pinnedNodeIds: new Set(['z', 'a', 'z']),
      prunedNodeIds: new Set(['y', 'b']),
    });
    expect(serialized).toEqual({
      active: true,
      anchorNodeId: 'svc:orders',
      pinnedNodeIds: ['a', 'z'],
      prunedNodeIds: ['b', 'y'],
    });

    const restored = deserializeFocusState(serialized);
    expect(restored.active).toBe(true);
    expect(restored.anchorNodeId).toBe('svc:orders');
    expect(Array.from(restored.pinnedNodeIds).sort()).toEqual(['a', 'z']);
    expect(Array.from(restored.prunedNodeIds).sort()).toEqual(['b', 'y']);
  });

  it('formats breadcrumb labels using selection, focus anchor, and pin/prune counts', () => {
    const inactive: SerializableFocusSnapshot = {
      active: false,
      anchorNodeId: null,
      pinnedNodeIds: [],
      prunedNodeIds: [],
    };
    expect(formatNavigationLabel(null, null, null, inactive)).toBe('Full Map');
    expect(formatNavigationLabel('VotePollRequest', null, 'req:vote', inactive)).toBe(
      'VotePollRequest',
    );

    const focusedAnchor: SerializableFocusSnapshot = {
      active: true,
      anchorNodeId: 'req:vote',
      pinnedNodeIds: [],
      prunedNodeIds: [],
    };
    expect(formatNavigationLabel('VotePollRequest', 'VotePollRequest', 'req:vote', focusedAnchor)).toBe(
      'Focus: VotePollRequest',
    );

    expect(formatNavigationLabel('PollController', 'VotePollRequest', 'ctrl:poll', focusedAnchor)).toBe(
      'PollController',
    );

    const pinnedAndPruned: SerializableFocusSnapshot = {
      active: true,
      anchorNodeId: 'req:vote',
      pinnedNodeIds: ['model:poll'],
      prunedNodeIds: ['svc:old', 'svc:other'],
    };
    expect(
      formatNavigationLabel('VotePollRequest', 'VotePollRequest', 'req:vote', pinnedAndPruned),
    ).toBe('Focus: VotePollRequest (+1 pinned, -2 pruned)');

    expect(
      formatNavigationLabel('PollController', 'VotePollRequest', 'ctrl:poll', pinnedAndPruned),
    ).toBe('PollController (+1 pinned, -2 pruned)');
  });

  it('pins breadcrumbs, deduplicates by key, and caps length dropping oldest entries', () => {
    const a = makeEntry('a', 'Node A');
    const b = makeEntry('b', 'Node B');
    const c = makeEntry('c', 'Node C');

    let trail = clearBreadcrumbs();
    expect(trail).toEqual([]);

    trail = pinBreadcrumb(trail, a, 2);
    trail = pinBreadcrumb(trail, b, 2);
    expect(trail.map((item) => item.label)).toEqual(['Node A', 'Node B']);

    // Duplicate key is ignored without reordering.
    expect(pinBreadcrumb(trail, a, 2)).toBe(trail);

    // Adding beyond maxLength drops oldest entries from the front.
    trail = pinBreadcrumb(trail, c, 2);
    expect(trail.map((item) => item.label)).toEqual(['Node B', 'Node C']);
  });

  it('removes a single pinned breadcrumb by key without altering others', () => {
    const a = makeEntry('a', 'Node A');
    const b = makeEntry('b', 'Node B');
    const c = makeEntry('c', 'Node C');
    const trail = [a, b, c];

    const withoutB = removeBreadcrumb(trail, b.key);
    expect(withoutB.map((item) => item.label)).toEqual(['Node A', 'Node C']);
    expect(removeBreadcrumb(trail, 'missing-key')).toBe(trail);
  });

  it('removes history entries by key and keeps the cursor valid for Back/Forward', () => {
    let history = createHistory(makeEntry(null, 'Full Map'));
    history = pushHistory(history, makeEntry('a', 'Node A'));
    history = pushHistory(history, makeEntry('b', 'Node B'));
    history = pushHistory(history, makeEntry('c', 'Node C'));

    const missing = removeHistoryEntry(history, 'does-not-exist');
    expect(missing).toBe(history);

    // Removing the current entry steps cursor back to the previous remaining entry.
    const removedCurrent = removeHistoryEntry(history, history.entries[3].key);
    expect(removedCurrent.entries.map((entry) => entry.label)).toEqual([
      'Full Map',
      'Node A',
      'Node B',
    ]);
    expect(removedCurrent.index).toBe(2);

    // Removing an earlier entry shifts the cursor back so it points to the same entry.
    const removedMiddle = removeHistoryEntry(removedCurrent, removedCurrent.entries[1].key);
    expect(removedMiddle.entries.map((entry) => entry.label)).toEqual(['Full Map', 'Node B']);
    expect(removedMiddle.index).toBe(1);
    expect(removedMiddle.entries[removedMiddle.index].label).toBe('Node B');

    // Removing the only remaining entry yields an empty history.
    const single = createHistory(makeEntry('x', 'Only'));
    expect(removeHistoryEntry(single, single.entries[0].key)).toEqual({
      entries: [],
      index: -1,
    });
  });

  it('converts pinned trail entries into BreadcrumbItem objects with isCurrent flag', () => {
    const a = makeEntry('a', 'Node A');
    const b = makeEntry('b', 'Node B');
    const trail = [a, b];

    expect(toPinnedBreadcrumbItems(trail, b.key)).toEqual([
      { index: 0, key: a.key, label: 'Node A', isCurrent: false },
      { index: 1, key: b.key, label: 'Node B', isCurrent: true },
    ]);
    expect(toPinnedBreadcrumbItems(trail, null)).toEqual([
      { index: 0, key: a.key, label: 'Node A', isCurrent: false },
      { index: 1, key: b.key, label: 'Node B', isCurrent: false },
    ]);
    expect(toPinnedBreadcrumbItems([], a.key)).toEqual([]);
  });

  it('restricts Alt+Left / Alt+Right stops to Full Map plus pinned breadcrumbs', () => {
    const fullMap = makeEntry(null, 'Full Map');
    const a = makeEntry('a', 'Node A');
    const b = makeEntry('b', 'Node B');
    const unpinned = makeEntry('u', 'Unpinned');

    // Empty pinned trail still includes Full Map as an exception.
    expect(buildPinnedNavigationStops([]).map((e) => e.label)).toEqual(['Full Map']);
    expect(findPrevPinnedStop([], fullMap.key)).toBeNull();
    expect(findPrevPinnedStop([], unpinned.key)?.label).toBe('Full Map');
    expect(findNextPinnedStop([], fullMap.key)).toBeNull();

    // With pinned nodes A and B, stops are Full Map -> A -> B.
    const trail = [a, b];
    expect(buildPinnedNavigationStops(trail).map((e) => e.label)).toEqual([
      'Full Map',
      'Node A',
      'Node B',
    ]);
    expect(findPrevPinnedStop(trail, b.key)?.label).toBe('Node A');
    expect(findPrevPinnedStop(trail, a.key)?.label).toBe('Full Map');
    expect(findPrevPinnedStop(trail, fullMap.key)).toBeNull();
    expect(findPrevPinnedStop(trail, unpinned.key)?.label).toBe('Node B');

    expect(findNextPinnedStop(trail, fullMap.key)?.label).toBe('Node A');
    expect(findNextPinnedStop(trail, a.key)?.label).toBe('Node B');
    expect(findNextPinnedStop(trail, b.key)).toBeNull();
    expect(findNextPinnedStop(trail, unpinned.key)).toBeNull();

    // Does not duplicate Full Map if already pinned.
    expect(buildPinnedNavigationStops([fullMap, a]).map((e) => e.label)).toEqual([
      'Full Map',
      'Node A',
    ]);
  });
});
