import type { WorktreeInfo } from '../api/tauri';

export interface WorktreeSwitcherProps {
  worktrees: WorktreeInfo[];
  disabled?: boolean;
  onSelectWorktree: (path: string) => void;
}

function getPathBasename(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, '');
  const parts = trimmed.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

/** Formats a concise accessible option label with branch name and dirty status. */
export function formatWorktreeOptionLabel(worktree: WorktreeInfo): string {
  const name = worktree.branch
    ? worktree.branch
    : worktree.is_detached
      ? `detached (${getPathBasename(worktree.path)})`
      : getPathBasename(worktree.path);
  const status = worktree.dirty_count > 0 ? `${worktree.dirty_count}` : 'clean';
  return `${name} (${status})`;
}

/** Compact toolbar switcher shown only when a repository has multiple sibling worktrees. */
export function WorktreeSwitcher({
  worktrees,
  disabled = false,
  onSelectWorktree,
}: WorktreeSwitcherProps) {
  if (worktrees.length <= 1) {
    return null;
  }

  const currentWorktree = worktrees.find((wt) => wt.is_current) ?? worktrees[0];

  return (
    <select
      className="arch-editor-select arch-worktree-select"
      aria-label="Switch Git worktree"
      title={`Active worktree: ${currentWorktree.path}`}
      value={currentWorktree.path}
      disabled={disabled}
      onChange={(event) => {
        const nextPath = event.target.value;
        if (nextPath && nextPath !== currentWorktree.path) {
          onSelectWorktree(nextPath);
        }
      }}
    >
      {worktrees.map((worktree) => (
        <option key={worktree.path} value={worktree.path} title={worktree.path}>
          {formatWorktreeOptionLabel(worktree)}
        </option>
      ))}
    </select>
  );
}
