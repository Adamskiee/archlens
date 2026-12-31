import type { FocusCanvasState } from '../graph/focus';

export const MAX_HISTORY_LENGTH = 50;

export interface SerializableFocusSnapshot {
  active: boolean;
  anchorNodeId: string | null;
  pinnedNodeIds: string[];
  prunedNodeIds: string[];
}

export interface NavigationHistoryEntry {
  key: string;
  label: string;
  selectedNodeId: string | null;
  focus: SerializableFocusSnapshot;
}

export interface NavigationHistoryState {
  entries: NavigationHistoryEntry[];
  index: number;
}

export interface BreadcrumbItem {
  index: number;
  key: string;
  label: string;
  isCurrent: boolean;
}

function sortUniqueIds(ids: Iterable<string>): string[] {
  return Array.from(new Set(ids)).sort();
}

/** Converts a runtime FocusCanvasState with Sets into a deterministic, JSON-serializable snapshot. */
export function serializeFocusState(state: FocusCanvasState): SerializableFocusSnapshot {
  return {
    active: state.active,
    anchorNodeId: state.anchorNodeId,
    pinnedNodeIds: sortUniqueIds(state.pinnedNodeIds),
    prunedNodeIds: sortUniqueIds(state.prunedNodeIds),
  };
}

/** Restores a runtime FocusCanvasState with Sets from a serialized snapshot. */
export function deserializeFocusState(snapshot: SerializableFocusSnapshot): FocusCanvasState {
  return {
    active: snapshot.active,
    anchorNodeId: snapshot.anchorNodeId,
    pinnedNodeIds: new Set(snapshot.pinnedNodeIds),
    prunedNodeIds: new Set(snapshot.prunedNodeIds),
  };
}

/** Builds a canonical deduplication key for a selection + Focus Canvas snapshot. */
export function buildNavigationKey(
  selectedNodeId: string | null,
  focus: SerializableFocusSnapshot,
): string {
  const pinned = sortUniqueIds(focus.pinnedNodeIds).join(',');
  const pruned = sortUniqueIds(focus.prunedNodeIds).join(',');
  return [
    selectedNodeId ?? '',
    focus.active ? '1' : '0',
    focus.anchorNodeId ?? '',
    pinned,
    pruned,
  ].join('|');
}

/** Formats a breadcrumb label reflecting the active focus anchor, selected node, and pin/prune counts. */
export function formatNavigationLabel(
  selectedLabel: string | null,
  anchorLabel: string | null,
  selectedNodeId: string | null,
  focus: SerializableFocusSnapshot,
): string {
  if (!focus.active) {
    return selectedLabel ?? 'Full Map';
  }
  const hasSeparateSelection =
    selectedNodeId !== null && selectedNodeId !== focus.anchorNodeId && selectedLabel !== null;
  const label = hasSeparateSelection ? selectedLabel : `Focus: ${anchorLabel ?? 'Canvas'}`;
  const extras: string[] = [];
  if (focus.pinnedNodeIds.length > 0) {
    extras.push(`+${focus.pinnedNodeIds.length} pinned`);
  }
  if (focus.prunedNodeIds.length > 0) {
    extras.push(`-${focus.prunedNodeIds.length} pruned`);
  }
  return extras.length > 0 ? `${label} (${extras.join(', ')})` : label;
}

/** Creates a new navigation history stack, optionally seeded with an initial entry. */
export function createHistory(initial?: NavigationHistoryEntry): NavigationHistoryState {
  if (!initial) {
    return { entries: [], index: -1 };
  }
  return { entries: [initial], index: 0 };
}

/**
 * Pushes a new entry onto the history stack:
 * - Skips if the entry has the same key as the current entry.
 * - Truncates any forward branch entries ahead of the current cursor.
 * - Caps stack length at `maxLength` by dropping oldest entries from the front.
 */
export function pushHistory(
  history: NavigationHistoryState,
  entry: NavigationHistoryEntry,
  maxLength: number = MAX_HISTORY_LENGTH,
): NavigationHistoryState {
  const current = history.index >= 0 ? history.entries[history.index] : undefined;
  if (current && current.key === entry.key) {
    return history;
  }

  const branch = history.index >= 0 ? history.entries.slice(0, history.index + 1) : [];
  branch.push(entry);

  const safeCap = Math.max(1, maxLength);
  const overflow = branch.length > safeCap ? branch.length - safeCap : 0;
  const entries = overflow > 0 ? branch.slice(overflow) : branch;

  return {
    entries,
    index: entries.length - 1,
  };
}

/** Returns true when there is a prior history entry to navigate back to. */
export function canGoBack(history: NavigationHistoryState): boolean {
  return history.index > 0;
}

/** Returns true when there is a forward history entry to navigate forward to. */
export function canGoForward(history: NavigationHistoryState): boolean {
  return history.index >= 0 && history.index < history.entries.length - 1;
}

/** Moves the history cursor one step backward without modifying entries. */
export function goBack(history: NavigationHistoryState): NavigationHistoryState {
  if (!canGoBack(history)) {
    return history;
  }
  return { ...history, index: history.index - 1 };
}

/** Moves the history cursor one step forward without modifying entries. */
export function goForward(history: NavigationHistoryState): NavigationHistoryState {
  if (!canGoForward(history)) {
    return history;
  }
  return { ...history, index: history.index + 1 };
}

/** Jumps the history cursor directly to a valid entry index. */
export function jumpToHistory(
  history: NavigationHistoryState,
  targetIndex: number,
): NavigationHistoryState {
  if (
    !Number.isInteger(targetIndex) ||
    targetIndex < 0 ||
    targetIndex >= history.entries.length ||
    targetIndex === history.index
  ) {
    return history;
  }
  return { ...history, index: targetIndex };
}

/** Returns the active breadcrumb trail from the start of history through the current cursor. */
export function buildBreadcrumbs(history: NavigationHistoryState): BreadcrumbItem[] {
  if (history.index < 0 || history.entries.length === 0) {
    return [];
  }
  return history.entries.slice(0, history.index + 1).map((entry, idx) => ({
    index: idx,
    key: entry.key,
    label: entry.label,
    isCurrent: idx === history.index,
  }));
}

/**
 * Appends an entry to the opt-in pinned breadcrumb trail:
 * - Skips if an entry with the same key is already pinned.
 * - Caps trail length at `maxLength` by dropping oldest entries from the front.
 */
export function pinBreadcrumb(
  trail: NavigationHistoryEntry[],
  entry: NavigationHistoryEntry,
  maxLength: number = MAX_HISTORY_LENGTH,
): NavigationHistoryEntry[] {
  if (trail.some((item) => item.key === entry.key)) {
    return trail;
  }
  const next = [...trail, entry];
  const safeCap = Math.max(1, maxLength);
  const overflow = next.length > safeCap ? next.length - safeCap : 0;
  return overflow > 0 ? next.slice(overflow) : next;
}

/** Returns an empty opt-in pinned breadcrumb trail. */
export function clearBreadcrumbs(): NavigationHistoryEntry[] {
  return [];
}

/** Removes the pinned breadcrumb entry matching `key`, returning the same array if absent. */
export function removeBreadcrumb(
  trail: NavigationHistoryEntry[],
  key: string,
): NavigationHistoryEntry[] {
  const index = trail.findIndex((item) => item.key === key);
  if (index === -1) {
    return trail;
  }
  return [...trail.slice(0, index), ...trail.slice(index + 1)];
}

/**
 * Removes all navigation history entries matching `key` and adjusts the cursor index
 * so Back/Forward navigation skips removed entries cleanly.
 */
export function removeHistoryEntry(
  history: NavigationHistoryState,
  key: string,
): NavigationHistoryState {
  if (history.entries.length === 0 || !history.entries.some((entry) => entry.key === key)) {
    return history;
  }
  const entries: NavigationHistoryEntry[] = [];
  let removedAtOrBefore = 0;
  for (let i = 0; i < history.entries.length; i += 1) {
    const entry = history.entries[i];
    if (entry.key === key) {
      if (i <= history.index) {
        removedAtOrBefore += 1;
      }
      continue;
    }
    entries.push(entry);
  }
  if (entries.length === 0) {
    return { entries: [], index: -1 };
  }
  const nextIndex = Math.max(0, Math.min(history.index - removedAtOrBefore, entries.length - 1));
  return { entries, index: nextIndex };
}

/** Maps opt-in pinned breadcrumb entries into display items, marking `currentKey` as current. */
export function toPinnedBreadcrumbItems(
  trail: NavigationHistoryEntry[],
  currentKey: string | null,
): BreadcrumbItem[] {
  return trail.map((entry, index) => ({
    index,
    key: entry.key,
    label: entry.label,
    isCurrent: currentKey !== null && entry.key === currentKey,
  }));
}

const FULL_MAP_FOCUS: SerializableFocusSnapshot = {
  active: false,
  anchorNodeId: null,
  pinnedNodeIds: [],
  prunedNodeIds: [],
};

/**
 * Builds the ordered list of Alt+Left / Alt+Right navigation stops:
 * Full Map is always included as the leading exception, followed by pinned breadcrumbs.
 */
export function buildPinnedNavigationStops(
  trail: NavigationHistoryEntry[],
): NavigationHistoryEntry[] {
  const fullMapKey = buildNavigationKey(null, FULL_MAP_FOCUS);
  if (trail.some((entry) => entry.key === fullMapKey)) {
    return trail;
  }
  const fullMapEntry: NavigationHistoryEntry = {
    key: fullMapKey,
    label: 'Full Map',
    selectedNodeId: null,
    focus: FULL_MAP_FOCUS,
  };
  return [fullMapEntry, ...trail];
}

/**
 * Returns the previous stop for Alt+Left across Full Map and pinned breadcrumbs.
 * If the current view is unpinned, jumps back to the last stop (most recent pin or Full Map).
 */
export function findPrevPinnedStop(
  trail: NavigationHistoryEntry[],
  currentKey: string,
): NavigationHistoryEntry | null {
  const stops = buildPinnedNavigationStops(trail);
  const idx = stops.findIndex((entry) => entry.key === currentKey);
  if (idx === -1) {
    return stops[stops.length - 1] ?? null;
  }
  return idx > 0 ? stops[idx - 1] : null;
}

/**
 * Returns the next stop for Alt+Right across Full Map and pinned breadcrumbs.
 */
export function findNextPinnedStop(
  trail: NavigationHistoryEntry[],
  currentKey: string,
): NavigationHistoryEntry | null {
  const stops = buildPinnedNavigationStops(trail);
  const idx = stops.findIndex((entry) => entry.key === currentKey);
  if (idx === -1 || idx >= stops.length - 1) {
    return null;
  }
  return stops[idx + 1];
}
