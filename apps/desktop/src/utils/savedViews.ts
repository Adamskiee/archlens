import type { SerializableFocusSnapshot } from './navigationHistory';

export const SAVED_VIEWS_KEY = 'archseam.savedViews';

export interface SavedView {
  id: string;
  name: string;
  focus: SerializableFocusSnapshot;
  selectedNodeId: string | null;
  createdAt: string;
}

export interface SaveViewInput {
  name: string;
  focus: SerializableFocusSnapshot;
  selectedNodeId: string | null;
}

type KeyValueStorage = Pick<Storage, 'getItem' | 'setItem'>;
type SavedViewsMap = Record<string, SavedView[]>;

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

/** Normalizes a repository root path so saved views map consistently across slash styles. */
export function normalizeProjectRoot(projectRoot: string): string {
  const normalized = projectRoot.trim().replace(/\\/g, '/');
  if (normalized === '/') {
    return '/';
  }
  return normalized.replace(/\/+$/, '');
}

function isStringArray(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((item) => typeof item === 'string');
}

function parseSavedView(value: unknown): SavedView | null {
  if (!value || typeof value !== 'object') {
    return null;
  }
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.id !== 'string' || !candidate.id.trim()) {
    return null;
  }
  if (typeof candidate.name !== 'string' || !candidate.name.trim()) {
    return null;
  }
  if (
    candidate.selectedNodeId !== null &&
    candidate.selectedNodeId !== undefined &&
    typeof candidate.selectedNodeId !== 'string'
  ) {
    return null;
  }
  if (!candidate.focus || typeof candidate.focus !== 'object') {
    return null;
  }
  const focus = candidate.focus as Record<string, unknown>;
  if (typeof focus.active !== 'boolean') {
    return null;
  }
  if (
    focus.anchorNodeId !== null &&
    focus.anchorNodeId !== undefined &&
    typeof focus.anchorNodeId !== 'string'
  ) {
    return null;
  }
  if (!isStringArray(focus.pinnedNodeIds) || !isStringArray(focus.prunedNodeIds)) {
    return null;
  }
  return {
    id: candidate.id,
    name: candidate.name.trim(),
    selectedNodeId: candidate.selectedNodeId ?? null,
    focus: {
      active: focus.active,
      anchorNodeId: focus.anchorNodeId ?? null,
      pinnedNodeIds: [...focus.pinnedNodeIds],
      prunedNodeIds: [...focus.prunedNodeIds],
    },
    createdAt:
      typeof candidate.createdAt === 'string' && candidate.createdAt
        ? candidate.createdAt
        : new Date(0).toISOString(),
  };
}

function readAllSavedViews(storage?: KeyValueStorage | null): SavedViewsMap {
  const target = resolveStorage(storage);
  if (!target) {
    return {};
  }
  try {
    const raw = target.getItem(SAVED_VIEWS_KEY);
    if (!raw) {
      return {};
    }
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return {};
    }
    const map: SavedViewsMap = {};
    for (const [key, list] of Object.entries(parsed as Record<string, unknown>)) {
      if (!Array.isArray(list)) {
        continue;
      }
      const valid = list
        .map((entry) => parseSavedView(entry))
        .filter((entry): entry is SavedView => entry !== null);
      if (valid.length > 0) {
        map[key] = valid;
      }
    }
    return map;
  } catch {
    return {};
  }
}

function writeAllSavedViews(map: SavedViewsMap, storage?: KeyValueStorage | null): void {
  const target = resolveStorage(storage);
  if (!target) {
    return;
  }
  try {
    target.setItem(SAVED_VIEWS_KEY, JSON.stringify(map));
  } catch {
    // Ignore storage quota or access errors.
  }
}

function createViewId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `view-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

/** Loads all saved views scoped to the given repository root path. */
export function loadSavedViews(
  projectRoot: string,
  storage?: KeyValueStorage | null,
): SavedView[] {
  const key = normalizeProjectRoot(projectRoot);
  if (!key) {
    return [];
  }
  const map = readAllSavedViews(storage);
  return map[key] ? [...map[key]] : [];
}

/** Saves a new named view for the given repository root and returns the updated list. */
export function saveView(
  projectRoot: string,
  input: SaveViewInput,
  storage?: KeyValueStorage | null,
): SavedView[] {
  const key = normalizeProjectRoot(projectRoot);
  const trimmedName = input.name.trim();
  const map = readAllSavedViews(storage);
  const current = map[key] ?? [];
  if (!key || !trimmedName) {
    return [...current];
  }

  const nextView: SavedView = {
    id: createViewId(),
    name: trimmedName,
    selectedNodeId: input.selectedNodeId,
    focus: {
      active: input.focus.active,
      anchorNodeId: input.focus.anchorNodeId,
      pinnedNodeIds: [...input.focus.pinnedNodeIds],
      prunedNodeIds: [...input.focus.prunedNodeIds],
    },
    createdAt: new Date().toISOString(),
  };

  const nextList = [nextView, ...current];
  map[key] = nextList;
  writeAllSavedViews(map, storage);
  return [...nextList];
}

/** Renames an existing saved view by ID within the given repository root. */
export function renameView(
  projectRoot: string,
  viewId: string,
  newName: string,
  storage?: KeyValueStorage | null,
): SavedView[] {
  const key = normalizeProjectRoot(projectRoot);
  const trimmedName = newName.trim();
  const map = readAllSavedViews(storage);
  const current = map[key] ?? [];
  if (!key || !trimmedName) {
    return [...current];
  }

  const nextList = current.map((view) =>
    view.id === viewId ? { ...view, name: trimmedName } : view,
  );
  map[key] = nextList;
  writeAllSavedViews(map, storage);
  return [...nextList];
}

/** Deletes a saved view by ID within the given repository root. */
export function deleteView(
  projectRoot: string,
  viewId: string,
  storage?: KeyValueStorage | null,
): SavedView[] {
  const key = normalizeProjectRoot(projectRoot);
  const map = readAllSavedViews(storage);
  const current = map[key] ?? [];
  if (!key) {
    return [...current];
  }

  const nextList = current.filter((view) => view.id !== viewId);
  if (nextList.length > 0) {
    map[key] = nextList;
  } else {
    delete map[key];
  }
  writeAllSavedViews(map, storage);
  return [...nextList];
}
