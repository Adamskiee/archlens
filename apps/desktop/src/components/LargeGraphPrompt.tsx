import { EXPAND_ALL_WARNING_THRESHOLD, PROGRESSIVE_REVEAL_BATCH_SIZE } from '../graph/largeGraph';

export interface LargeGraphPromptProps {
  open: boolean;
  totalNodeCount: number;
  revealedNodeCount: number;
  remainingClusterCount: number;
  batchSize?: number;
  busy?: boolean;
  onRevealBatch: () => void;
  onExpandAll: () => void;
  onDismiss: () => void;
}

/**
 * Inline confirmation banner shown before expanding graphs above the
 * recommended node threshold, offering progressive batch reveal or an
 * explicit full-expand override.
 */
export function LargeGraphPrompt({
  open,
  totalNodeCount,
  revealedNodeCount,
  remainingClusterCount,
  batchSize = PROGRESSIVE_REVEAL_BATCH_SIZE,
  busy = false,
  onRevealBatch,
  onExpandAll,
  onDismiss,
}: LargeGraphPromptProps) {
  if (!open) {
    return null;
  }

  const canRevealBatch = !busy && remainingClusterCount > 0;
  const clusterWord = remainingClusterCount === 1 ? 'cluster' : 'clusters';

  return (
    <div
      className="arch-banner"
      role="region"
      aria-label="Large graph reveal prompt"
      style={{
        backgroundColor: 'var(--bg-elevated)',
        borderBottom: '1px solid var(--border-subtle)',
        color: 'var(--text-primary)',
        flexWrap: 'wrap',
      }}
    >
      <div className="arch-banner-mode-group" style={{ flex: 1, minWidth: '240px', flexWrap: 'wrap' }}>
        <span
          className="arch-badge"
          style={{
            backgroundColor: 'rgba(252, 211, 77, 0.14)',
            borderColor: 'var(--warning-text)',
            color: 'var(--warning-text)',
          }}
        >
          Large Graph
        </span>
        <span className="arch-banner-text" style={{ color: 'var(--text-secondary)' }}>
          <strong style={{ color: 'var(--text-primary)' }}>
            {`${totalNodeCount} total nodes`}
          </strong>
          {` (${revealedNodeCount} revealed, ${remainingClusterCount} collapsed ${clusterWord}). `}
          {`Expanding above ${EXPAND_ALL_WARNING_THRESHOLD} nodes at once may slow layout and rendering performance. Reveal in ~${batchSize}-node batches or expand all anyway.`}
        </span>
      </div>
      <div className="arch-toolbar-group">
        <button
          type="button"
          className="arch-btn"
          style={{
            backgroundColor: 'var(--accent-primary)',
            borderColor: 'var(--accent-primary)',
            color: 'var(--accent-primary-text)',
          }}
          disabled={!canRevealBatch}
          onClick={onRevealBatch}
        >
          Reveal Next Batch
        </button>
        <button
          type="button"
          className="arch-btn"
          disabled={busy}
          onClick={onExpandAll}
        >
          Expand All Anyway
        </button>
        <button
          type="button"
          className="arch-btn"
          disabled={busy}
          onClick={onDismiss}
        >
          Dismiss
        </button>
      </div>
    </div>
  );
}
