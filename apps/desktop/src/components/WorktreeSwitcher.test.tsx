import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { WorktreeInfo } from '../api/tauri';
import { formatWorktreeOptionLabel, WorktreeSwitcher } from './WorktreeSwitcher';

const mainWorktree: WorktreeInfo = {
  path: '/repo/main',
  branch: 'main',
  is_current: true,
  is_main: true,
  dirty_count: 0,
  is_bare: false,
  is_detached: false,
};

const featureWorktree: WorktreeInfo = {
  path: '/repo/.worktrees/feat-alpha',
  branch: 'feat/alpha',
  is_current: false,
  is_main: false,
  dirty_count: 3,
  is_bare: false,
  is_detached: false,
};

const detachedWorktree: WorktreeInfo = {
  path: '/repo/.worktrees/hotfix-snap',
  branch: null,
  is_current: false,
  is_main: false,
  dirty_count: 1,
  is_bare: false,
  is_detached: true,
};

describe('WorktreeSwitcher', () => {
  it('renders nothing when there are zero or one worktrees', () => {
    expect(
      renderToStaticMarkup(
        <WorktreeSwitcher worktrees={[]} onSelectWorktree={vi.fn()} />,
      ),
    ).toBe('');

    expect(
      renderToStaticMarkup(
        <WorktreeSwitcher worktrees={[mainWorktree]} onSelectWorktree={vi.fn()} />,
      ),
    ).toBe('');
  });

  it('renders an accessible select with branch names and dirty counts', () => {
    const html = renderToStaticMarkup(
      <WorktreeSwitcher
        worktrees={[mainWorktree, featureWorktree, detachedWorktree]}
        onSelectWorktree={vi.fn()}
      />,
    );

    expect(html).toContain('aria-label="Switch Git worktree"');
    expect(html).toContain('main (clean)');
    expect(html).toContain('feat/alpha (3)');
    expect(html).toContain('detached (hotfix-snap) (1)');
    expect(html).toContain('value="/repo/main"');
    expect(html).toContain('value="/repo/.worktrees/feat-alpha"');
    expect(html).toContain('selected=""');
  });

  it('formats option labels cleanly for branch and detached worktrees', () => {
    expect(formatWorktreeOptionLabel(mainWorktree)).toBe('main (clean)');
    expect(formatWorktreeOptionLabel(featureWorktree)).toBe('feat/alpha (3)');
    expect(formatWorktreeOptionLabel(detachedWorktree)).toBe('detached (hotfix-snap) (1)');
  });
});
