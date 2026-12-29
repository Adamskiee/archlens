export const RECENT_PROJECTS_KEY = 'archlens.recentProjects';
export const EDITOR_PREFERENCE_KEY = 'archlens.editorCommand';
export const MAX_RECENT_PROJECTS = 8;

type KeyValueStorage = Pick<Storage, 'getItem' | 'setItem'>;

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

/** Loads the deduplicated list of recently opened project paths from storage. */
export function loadRecentProjects(storage?: KeyValueStorage | null): string[] {
  const target = resolveStorage(storage);
  if (!target) {
    return [];
  }
  try {
    const raw = target.getItem(RECENT_PROJECTS_KEY);
    if (!raw) {
      return [];
    }
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) {
      return [];
    }
    const seen = new Set<string>();
    const result: string[] = [];
    for (const item of parsed) {
      if (typeof item !== 'string') {
        continue;
      }
      const trimmed = item.trim();
      if (!trimmed || seen.has(trimmed)) {
        continue;
      }
      seen.add(trimmed);
      result.push(trimmed);
      if (result.length >= MAX_RECENT_PROJECTS) {
        break;
      }
    }
    return result;
  } catch {
    return [];
  }
}

/** Adds a project path to the front of the recent projects list, deduping and capping length. */
export function saveRecentProject(
  projectPath: string,
  storage?: KeyValueStorage | null,
): string[] {
  const trimmed = projectPath.trim();
  const current = loadRecentProjects(storage);
  if (!trimmed) {
    return current;
  }
  const next = [trimmed, ...current.filter((entry) => entry !== trimmed)].slice(
    0,
    MAX_RECENT_PROJECTS,
  );
  const target = resolveStorage(storage);
  if (target) {
    try {
      target.setItem(RECENT_PROJECTS_KEY, JSON.stringify(next));
    } catch {
      // Ignore storage quota or access errors.
    }
  }
  return next;
}

/** Removes a project path from the recent projects list. */
export function removeRecentProject(
  projectPath: string,
  storage?: KeyValueStorage | null,
): string[] {
  const next = loadRecentProjects(storage).filter((entry) => entry !== projectPath);
  const target = resolveStorage(storage);
  if (target) {
    try {
      target.setItem(RECENT_PROJECTS_KEY, JSON.stringify(next));
    } catch {
      // Ignore storage quota or access errors.
    }
  }
  return next;
}

/** Loads the preferred editor command (preset id or custom command/template). */
export function loadEditorCommand(storage?: KeyValueStorage | null): string {
  const target = resolveStorage(storage);
  if (!target) {
    return 'code';
  }
  try {
    const raw = target.getItem(EDITOR_PREFERENCE_KEY)?.trim();
    return raw || 'code';
  } catch {
    return 'code';
  }
}

/** Persists the preferred editor command (preset id or custom command/template). */
export function saveEditorCommand(command: string, storage?: KeyValueStorage | null): string {
  const normalized = command.trim() || 'code';
  const target = resolveStorage(storage);
  if (target) {
    try {
      target.setItem(EDITOR_PREFERENCE_KEY, normalized);
    } catch {
      // Ignore storage quota or access errors.
    }
  }
  return normalized;
}
