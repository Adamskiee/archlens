import { describe, expect, it } from 'vitest';
import {
  MAX_RECENT_PROJECTS,
  loadColorScheme,
  loadEditorCommand,
  loadRecentProjects,
  loadThemePalette,
  removeRecentProject,
  saveColorScheme,
  saveEditorCommand,
  saveRecentProject,
  saveThemePalette,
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

  it('persists theme palette and defaults to aqua', () => {
    const storage = createMemoryStorage();
    expect(loadThemePalette(storage)).toBe('aqua');

    expect(saveThemePalette('neutral', storage)).toBe('neutral');
    expect(loadThemePalette(storage)).toBe('neutral');

    storage.setItem('archseam.themePalette', 'unknown');
    expect(loadThemePalette(storage)).toBe('aqua');

    expect(saveThemePalette('aqua', storage)).toBe('aqua');
    expect(loadThemePalette(storage)).toBe('aqua');
  });

  it('persists color scheme and defaults to system', () => {
    const storage = createMemoryStorage();
    expect(loadColorScheme(storage)).toBe('system');

    expect(saveColorScheme('light', storage)).toBe('light');
    expect(loadColorScheme(storage)).toBe('light');

    expect(saveColorScheme('dark', storage)).toBe('dark');
    expect(loadColorScheme(storage)).toBe('dark');

    storage.setItem('archseam.colorScheme', 'unknown');
    expect(loadColorScheme(storage)).toBe('system');

    expect(saveColorScheme('system', storage)).toBe('system');
    expect(loadColorScheme(storage)).toBe('system');
  });
});
