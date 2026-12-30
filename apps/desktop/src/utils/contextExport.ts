import type { FocusCanvasState } from '../graph/focus';

export type ContextExportStatus = 'idle' | 'copying' | 'copied' | 'error';

export interface ContextExportFeedback {
  status: ContextExportStatus;
  count: number;
  error: string | null;
}

export const IDLE_CONTEXT_EXPORT_FEEDBACK: ContextExportFeedback = {
  status: 'idle',
  count: 0,
  error: null,
};

export interface ResolveContextTargetsInput {
  selectedNodeId: string | null;
  multiSelectedNodeIds: ReadonlySet<string>;
  focus: FocusCanvasState;
}

/**
 * Resolves the deduplicated, deterministically sorted target node IDs to export
 * as an AI context packet.
 *
 * Priority order:
 * 1. Explicit multi-selection (when 2+ nodes are selected).
 * 2. Active Focus Canvas curated set (anchor + pinned nodes + selected non-pruned node).
 * 3. Single selected node.
 */
export function resolveContextTargetIds(input: ResolveContextTargetsInput): string[] {
  const { selectedNodeId, multiSelectedNodeIds, focus } = input;
  const ids = new Set<string>();

  if (multiSelectedNodeIds.size > 1) {
    for (const id of multiSelectedNodeIds) {
      if (id) {
        ids.add(id);
      }
    }
    return Array.from(ids).sort();
  }

  if (focus.active) {
    if (focus.anchorNodeId) {
      ids.add(focus.anchorNodeId);
    }
    for (const pinnedId of focus.pinnedNodeIds) {
      if (pinnedId && !focus.prunedNodeIds.has(pinnedId)) {
        ids.add(pinnedId);
      }
    }
    if (selectedNodeId && !focus.prunedNodeIds.has(selectedNodeId)) {
      ids.add(selectedNodeId);
    }
    return Array.from(ids).sort();
  }

  if (selectedNodeId) {
    return [selectedNodeId];
  }

  return [];
}

/**
 * Returns the updated multi-selection state after clicking an entity node.
 * When `additive` is false, replaces the selection with just `nodeId`.
 * When `additive` is true, toggles `nodeId` in the selection set.
 */
export function updateMultiSelection(
  current: ReadonlySet<string>,
  nodeId: string | null,
  additive: boolean,
): { selectedNodeId: string | null; multiSelectedNodeIds: Set<string> } {
  if (!nodeId) {
    return { selectedNodeId: null, multiSelectedNodeIds: new Set() };
  }

  if (!additive) {
    return { selectedNodeId: nodeId, multiSelectedNodeIds: new Set([nodeId]) };
  }

  const next = new Set(current);
  if (next.has(nodeId)) {
    next.delete(nodeId);
    const fallback = Array.from(next).at(-1) ?? null;
    return { selectedNodeId: fallback, multiSelectedNodeIds: next };
  }

  next.add(nodeId);
  return { selectedNodeId: nodeId, multiSelectedNodeIds: next };
}

/**
 * Executes the multi-target context markdown export and clipboard write,
 * returning structured confirmation or error feedback.
 */
export async function exportContextMarkdown(
  targetIds: readonly string[],
  deps: {
    getContextMarkdown: (targetIds: string[]) => Promise<string>;
    writeText: (text: string) => Promise<void>;
    formatError?: (err: unknown) => string;
  },
): Promise<ContextExportFeedback> {
  const uniqueTargets = Array.from(new Set(targetIds.filter(Boolean))).sort();
  if (uniqueTargets.length === 0) {
    return {
      status: 'error',
      count: 0,
      error: 'Select or focus at least one node to copy AI context.',
    };
  }

  try {
    const markdown = await deps.getContextMarkdown(uniqueTargets);
    await deps.writeText(markdown);
    return {
      status: 'copied',
      count: uniqueTargets.length,
      error: null,
    };
  } catch (err) {
    const message = deps.formatError
      ? deps.formatError(err)
      : err instanceof Error
        ? err.message
        : String(err);
    return {
      status: 'error',
      count: uniqueTargets.length,
      error: message,
    };
  }
}

/** Formats the button label for the Copy Focused View as AI Context action. */
export function formatContextCopyLabel(
  feedback: ContextExportFeedback,
  targetCount: number,
  mode: 'focused' | 'selection',
): string {
  if (feedback.status === 'copying') {
    return 'Copying AI Context…';
  }
  if (feedback.status === 'copied') {
    const noun = feedback.count === 1 ? 'node' : 'nodes';
    return `Copied ${feedback.count} ${noun}`;
  }
  if (feedback.status === 'error') {
    return 'Copy Failed — Retry';
  }
  if (mode === 'selection') {
    return `Copy AI Context (${targetCount})`;
  }
  return targetCount > 1
    ? `Copy Focused View as AI Context (${targetCount})`
    : 'Copy Focused View as AI Context';
}
