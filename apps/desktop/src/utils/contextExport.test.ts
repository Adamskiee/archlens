import { describe, expect, it, vi } from 'vitest';
import { createEmptyFocusState, type FocusCanvasState } from '../graph/focus';
import {
  exportContextMarkdown,
  formatContextCopyLabel,
  resolveContextTargetIds,
  updateMultiSelection,
} from './contextExport';

function makeFocus(overrides: Partial<FocusCanvasState>): FocusCanvasState {
  return {
    ...createEmptyFocusState(),
    ...overrides,
  };
}

describe('resolveContextTargetIds', () => {
  it('returns empty array when nothing is selected or focused', () => {
    expect(
      resolveContextTargetIds({
        selectedNodeId: null,
        multiSelectedNodeIds: new Set(),
        focus: createEmptyFocusState(),
      }),
    ).toEqual([]);
  });

  it('returns single selected node when not in Focus Canvas and no multi-select', () => {
    expect(
      resolveContextTargetIds({
        selectedNodeId: 'model:Order',
        multiSelectedNodeIds: new Set(['model:Order']),
        focus: createEmptyFocusState(),
      }),
    ).toEqual(['model:Order']);
  });

  it('prefers explicit multi-selection (2+ nodes) and sorts deterministically', () => {
    const focus = makeFocus({
      active: true,
      anchorNodeId: 'route:orders',
      pinnedNodeIds: new Set(['job:notify']),
    });
    expect(
      resolveContextTargetIds({
        selectedNodeId: 'model:Order',
        multiSelectedNodeIds: new Set(['service:Pay', 'model:Order', 'action:Create']),
        focus,
      }),
    ).toEqual(['action:Create', 'model:Order', 'service:Pay']);
  });

  it('returns anchor, pinned, and non-pruned selected nodes in Focus Canvas', () => {
    const focus = makeFocus({
      active: true,
      anchorNodeId: 'route:orders',
      pinnedNodeIds: new Set(['model:Order', 'job:pruned']),
      prunedNodeIds: new Set(['job:pruned']),
    });
    expect(
      resolveContextTargetIds({
        selectedNodeId: 'action:Create',
        multiSelectedNodeIds: new Set(['action:Create']),
        focus,
      }),
    ).toEqual(['action:Create', 'model:Order', 'route:orders']);
  });

  it('omits pruned selected node from Focus Canvas targets', () => {
    const focus = makeFocus({
      active: true,
      anchorNodeId: 'route:orders',
      pinnedNodeIds: new Set(['model:Order']),
      prunedNodeIds: new Set(['job:hidden']),
    });
    expect(
      resolveContextTargetIds({
        selectedNodeId: 'job:hidden',
        multiSelectedNodeIds: new Set(['job:hidden']),
        focus,
      }),
    ).toEqual(['model:Order', 'route:orders']);
  });
});

describe('updateMultiSelection', () => {
  it('replaces selection on plain click', () => {
    const result = updateMultiSelection(new Set(['a', 'b']), 'c', false);
    expect(result.selectedNodeId).toBe('c');
    expect(Array.from(result.multiSelectedNodeIds)).toEqual(['c']);
  });

  it('clears selection on pane click (null)', () => {
    const result = updateMultiSelection(new Set(['a', 'b']), null, false);
    expect(result.selectedNodeId).toBeNull();
    expect(result.multiSelectedNodeIds.size).toBe(0);
  });

  it('adds and removes nodes on additive click', () => {
    const added = updateMultiSelection(new Set(['a']), 'b', true);
    expect(added.selectedNodeId).toBe('b');
    expect(Array.from(added.multiSelectedNodeIds).sort()).toEqual(['a', 'b']);

    const removed = updateMultiSelection(added.multiSelectedNodeIds, 'b', true);
    expect(removed.selectedNodeId).toBe('a');
    expect(Array.from(removed.multiSelectedNodeIds)).toEqual(['a']);

    const cleared = updateMultiSelection(removed.multiSelectedNodeIds, 'a', true);
    expect(cleared.selectedNodeId).toBeNull();
    expect(cleared.multiSelectedNodeIds.size).toBe(0);
  });
});

describe('exportContextMarkdown', () => {
  it('returns error feedback when target list is empty without invoking backend', async () => {
    const getContextMarkdown = vi.fn();
    const writeText = vi.fn();

    const result = await exportContextMarkdown([], { getContextMarkdown, writeText });

    expect(result).toEqual({
      status: 'error',
      count: 0,
      error: 'Select or focus at least one node to copy AI context.',
    });
    expect(getContextMarkdown).not.toHaveBeenCalled();
    expect(writeText).not.toHaveBeenCalled();
  });

  it('invokes getContextMarkdown with deduplicated sorted targets and writes to clipboard', async () => {
    const getContextMarkdown = vi.fn().mockResolvedValue('# Context Packet');
    const writeText = vi.fn().mockResolvedValue(undefined);

    const result = await exportContextMarkdown(
      ['service:Pay', 'model:Order', 'service:Pay'],
      { getContextMarkdown, writeText },
    );

    expect(getContextMarkdown).toHaveBeenCalledWith(['model:Order', 'service:Pay']);
    expect(writeText).toHaveBeenCalledWith('# Context Packet');
    expect(result).toEqual({
      status: 'copied',
      count: 2,
      error: null,
    });
  });

  it('returns error feedback when getContextMarkdown rejects', async () => {
    const getContextMarkdown = vi.fn().mockRejectedValue(new Error('backend failure'));
    const writeText = vi.fn();

    const result = await exportContextMarkdown(['model:Order'], {
      getContextMarkdown,
      writeText,
    });

    expect(result).toEqual({
      status: 'error',
      count: 1,
      error: 'backend failure',
    });
    expect(writeText).not.toHaveBeenCalled();
  });

  it('returns error feedback when clipboard write rejects', async () => {
    const getContextMarkdown = vi.fn().mockResolvedValue('# Context');
    const writeText = vi.fn().mockRejectedValue(new Error('clipboard denied'));

    const result = await exportContextMarkdown(['model:Order'], {
      getContextMarkdown,
      writeText,
    });

    expect(result).toEqual({
      status: 'error',
      count: 1,
      error: 'clipboard denied',
    });
  });
});

describe('formatContextCopyLabel', () => {
  it('formats idle, copying, copied, and error labels', () => {
    expect(formatContextCopyLabel({ status: 'idle', count: 0, error: null }, 1, 'focused')).toBe(
      'Copy Focused View as AI Context',
    );
    expect(formatContextCopyLabel({ status: 'idle', count: 0, error: null }, 3, 'focused')).toBe(
      'Copy Focused View as AI Context (3)',
    );
    expect(formatContextCopyLabel({ status: 'idle', count: 0, error: null }, 2, 'selection')).toBe(
      'Copy AI Context (2)',
    );
    expect(
      formatContextCopyLabel({ status: 'copying', count: 2, error: null }, 2, 'focused'),
    ).toBe('Copying AI Context…');
    expect(
      formatContextCopyLabel({ status: 'copied', count: 1, error: null }, 1, 'focused'),
    ).toBe('Copied 1 node');
    expect(
      formatContextCopyLabel({ status: 'copied', count: 3, error: null }, 3, 'focused'),
    ).toBe('Copied 3 nodes');
    expect(
      formatContextCopyLabel({ status: 'error', count: 2, error: 'boom' }, 2, 'focused'),
    ).toBe('Copy Failed — Retry');
  });
});
