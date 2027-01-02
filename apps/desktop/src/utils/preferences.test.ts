import { describe, expect, it } from 'vitest';
import {
  MAX_RECENT_PROJECTS,
  PANEL_SIZES_KEY,
  PANEL_SIZE_BOUNDS,
  clampPanelSize,
  loadColorScheme,
  loadEditorCommand,
  loadPanelSizes,
  loadRecentProjects,
  loadThemePalette,
  removeRecentProject,
  saveColorScheme,
  saveEditorCommand,
  savePanelSizes,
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

  it('clamps panel sizes and falls back to default for non-finite values', () => {
    const bounds = { default: 300, min: 200, max: 500 };
    expect(clampPanelSize(100, bounds)).toBe(200);
    expect(clampPanelSize(900, bounds)).toBe(500);
    expect(clampPanelSize(345.6, bounds)).toBe(346);
    expect(clampPanelSize(Number.NaN, bounds)).toBe(300);
    expect(clampPanelSize(Number.POSITIVE_INFINITY, bounds)).toBe(300);
    expect(clampPanelSize(Number.NEGATIVE_INFINITY, bounds)).toBe(300);
  });

  it('persists panel sizes, clamps out-of-range values, and falls back on invalid JSON', () => {
    const storage = createMemoryStorage();
    const defaults = {
      sidebarWidth: PANEL_SIZE_BOUNDS.sidebarWidth.default,
      inspectorWidth: PANEL_SIZE_BOUNDS.inspectorWidth.default,
      bottomPanelHeight: PANEL_SIZE_BOUNDS.bottomPanelHeight.default,
    };
    expect(loadPanelSizes(storage)).toEqual(defaults);
    expect(loadPanelSizes(null)).toEqual(defaults);

    storage.setItem(PANEL_SIZES_KEY, '{not valid json');
    expect(loadPanelSizes(storage)).toEqual(defaults);

    storage.setItem(
      PANEL_SIZES_KEY,
      JSON.stringify({
        sidebarWidth: 50,
        inspectorWidth: 9999,
        bottomPanelHeight: 'bad',
      }),
    );
    expect(loadPanelSizes(storage)).toEqual({
      sidebarWidth: PANEL_SIZE_BOUNDS.sidebarWidth.min,
      inspectorWidth: PANEL_SIZE_BOUNDS.inspectorWidth.max,
      bottomPanelHeight: PANEL_SIZE_BOUNDS.bottomPanelHeight.default,
    });

    const saved = savePanelSizes(
      {
        sidebarWidth: 1000,
        inspectorWidth: 10,
        bottomPanelHeight: 280,
      },
      storage,
    );
    expect(saved).toEqual({
      sidebarWidth: PANEL_SIZE_BOUNDS.sidebarWidth.max,
      inspectorWidth: PANEL_SIZE_BOUNDS.inspectorWidth.min,
      bottomPanelHeight: 280,
    });
    expect(loadPanelSizes(storage)).toEqual(saved);

    const valid = {
      sidebarWidth: 320,
      inspectorWidth: 420,
      bottomPanelHeight: 260,
    };
    expect(savePanelSizes(valid, storage)).toEqual(valid);
    expect(loadPanelSizes(storage)).toEqual(valid);
  });
});
