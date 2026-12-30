import { describe, expect, it } from 'vitest';
import {
  SAVED_VIEWS_KEY,
  deleteView,
  loadSavedViews,
  normalizeProjectRoot,
  renameView,
  saveView,
} from './savedViews';

function createMemoryStorage() {
  const map = new Map<string, string>();
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => {
      map.set(key, value);
    },
  };
}

describe('savedViews storage helpers', () => {
  it('normalizes trailing slashes and Windows separators in project roots', () => {
    expect(normalizeProjectRoot(' /repo/alpha/// ')).toBe('/repo/alpha');
    expect(normalizeProjectRoot('C:\\repo\\alpha\\')).toBe('C:/repo/alpha');
    expect(normalizeProjectRoot('/')).toBe('/');
  });

  it('saves, renames, isolates per repository, and deletes views', () => {
    const storage = createMemoryStorage();

    const afterSaveA = saveView(
      '/repo/alpha/',
      {
        name: 'Checkout Flow',
        selectedNodeId: 'svc:checkout',
        focus: {
          active: true,
          anchorNodeId: 'svc:checkout',
          pinnedNodeIds: ['db:orders'],
          prunedNodeIds: ['util:logger'],
        },
      },
      storage,
    );
    expect(afterSaveA).toHaveLength(1);
    expect(afterSaveA[0].name).toBe('Checkout Flow');
    expect(loadSavedViews('/repo/alpha', storage)).toHaveLength(1);
    expect(loadSavedViews('/repo/beta', storage)).toEqual([]);

    saveView(
      '/repo/beta',
      {
        name: 'Billing Map',
        selectedNodeId: 'svc:billing',
        focus: {
          active: false,
          anchorNodeId: null,
          pinnedNodeIds: [],
          prunedNodeIds: [],
        },
      },
      storage,
    );
    expect(loadSavedViews('/repo/alpha', storage)).toHaveLength(1);
    expect(loadSavedViews('/repo/beta', storage)).toHaveLength(1);

    const viewId = afterSaveA[0].id;
    const afterRename = renameView('/repo/alpha', viewId, 'Checkout Core', storage);
    expect(afterRename[0].name).toBe('Checkout Core');
    expect(loadSavedViews('/repo/alpha', storage)[0].name).toBe('Checkout Core');
    // Blank rename should be ignored.
    expect(renameView('/repo/alpha', viewId, '   ', storage)[0].name).toBe('Checkout Core');

    const afterDelete = deleteView('/repo/alpha', viewId, storage);
    expect(afterDelete).toEqual([]);
    expect(loadSavedViews('/repo/alpha', storage)).toEqual([]);
    // Other repository remains untouched.
    expect(loadSavedViews('/repo/beta', storage)).toHaveLength(1);
  });

  it('handles corrupt JSON and missing storage gracefully', () => {
    const storage = createMemoryStorage();
    storage.setItem(SAVED_VIEWS_KEY, '{not valid json');
    expect(loadSavedViews('/repo/alpha', storage)).toEqual([]);

    storage.setItem(SAVED_VIEWS_KEY, JSON.stringify(['not', 'a', 'map']));
    expect(loadSavedViews('/repo/alpha', storage)).toEqual([]);

    storage.setItem(
      SAVED_VIEWS_KEY,
      JSON.stringify({
        '/repo/alpha': [
          { bad: true },
          {
            id: 'valid-1',
            name: 'Valid View',
            selectedNodeId: null,
            focus: { active: false, anchorNodeId: null, pinnedNodeIds: [], prunedNodeIds: [] },
            createdAt: '2026-01-01T00:00:00.000Z',
          },
        ],
      }),
    );
    const loaded = loadSavedViews('/repo/alpha', storage);
    expect(loaded).toHaveLength(1);
    expect(loaded[0].id).toBe('valid-1');

    expect(loadSavedViews('/repo/alpha', null)).toEqual([]);
  });

  it('ignores storage quota errors when saving views', () => {
    const quotaStorage = {
      getItem: () => null,
      setItem: () => {
        throw new Error('QuotaExceededError');
      },
    };
    const result = saveView(
      '/repo/alpha',
      {
        name: 'Temp View',
        selectedNodeId: null,
        focus: { active: false, anchorNodeId: null, pinnedNodeIds: [], prunedNodeIds: [] },
      },
      quotaStorage,
    );
    expect(result).toHaveLength(1);
    expect(result[0].name).toBe('Temp View');
  });
});
