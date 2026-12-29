import { describe, expect, it } from 'vitest';
import {
  MAX_RECENT_PROJECTS,
  loadEditorCommand,
  loadRecentProjects,
  removeRecentProject,
  saveEditorCommand,
  saveRecentProject,
} from './preferences';

function createMemoryStorage() {
  const map = new Map<string, string>();
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => {
      map.set(key, value);
    },
  };
}

describe('preferences storage helpers', () => {
  it('saves, dedupes, caps, and removes recent projects', () => {
    const storage = createMemoryStorage();
    expect(loadRecentProjects(storage)).toEqual([]);

    saveRecentProject('/repo/a', storage);
    saveRecentProject('/repo/b', storage);
    saveRecentProject('/repo/a', storage);
    expect(loadRecentProjects(storage)).toEqual(['/repo/a', '/repo/b']);

    for (let i = 0; i < MAX_RECENT_PROJECTS + 3; i += 1) {
      saveRecentProject(`/repo/${i}`, storage);
    }
    expect(loadRecentProjects(storage)).toHaveLength(MAX_RECENT_PROJECTS);

    const afterRemove = removeRecentProject(`/repo/${MAX_RECENT_PROJECTS + 2}`, storage);
    expect(afterRemove).not.toContain(`/repo/${MAX_RECENT_PROJECTS + 2}`);
  });

  it('persists editor command and defaults to code', () => {
    const storage = createMemoryStorage();
    expect(loadEditorCommand(storage)).toBe('code');

    saveEditorCommand('cursor', storage);
    expect(loadEditorCommand(storage)).toBe('cursor');

    saveEditorCommand('   ', storage);
    expect(loadEditorCommand(storage)).toBe('code');
  });
});
