import { memo } from 'react';
import { Handle, Position, type Node, type NodeProps } from '@xyflow/react';
import type { SignalCounts } from '../api/tauri';
import type { ClusterNodeData } from './layout';

export type ClusterFlowNode = Node<ClusterNodeData, 'cluster'>;

const MAX_LAYER_BADGES = 3;

function getSignalBadges(counts: SignalCounts): Array<{ key: string; label: string; count: number }> {
  const badges: Array<{ key: string; label: string; count: number }> = [];
  if (counts.lifecycle_hook > 0) {
    badges.push({ key: 'lifecycle', label: 'lifecycle', count: counts.lifecycle_hook });
  }
  if (counts.transaction > 0) {
    badges.push({ key: 'tx', label: 'tx', count: counts.transaction });
  }
  if (counts.row_lock > 0) {
    badges.push({ key: 'lock', label: 'lock', count: counts.row_lock });
  }
  if (counts.after_commit > 0) {
    badges.push({ key: 'after-commit', label: 'after-commit', count: counts.after_commit });
  }
  return badges;
}

function getTopLayerEntries(layerCounts: Record<string, number>): Array<[string, number]> {
  return Object.entries(layerCounts)
    .filter(([, count]) => count > 0)
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .slice(0, MAX_LAYER_BADGES);
}

function ClusterNodeComponent({ data }: NodeProps<ClusterFlowNode>) {
  const {
    summary,
    onToggleCluster,
    onFocusCluster,
    dimmed,
    diffCounts,
    impactDepth,
    neighborRole,
  } = data;
  const topLayers = getTopLayerEntries(summary.layer_counts);
  const totalLayers = Object.keys(summary.layer_counts).length;
  const hiddenLayers = Math.max(0, totalLayers - topLayers.length);
  const signalBadges = getSignalBadges(summary.signal_counts);
  const canFocus = summary.kind === 'domain' && Boolean(onFocusCluster);
  const hasDiff =
    (diffCounts?.added ?? 0) > 0 ||
    (diffCounts?.modified ?? 0) > 0 ||
    (diffCounts?.impacted ?? 0) > 0;
  const diffTone =
    (diffCounts?.added ?? 0) > 0
      ? 'added'
      : (diffCounts?.modified ?? 0) > 0
        ? 'modified'
        : (diffCounts?.impacted ?? 0) > 0
          ? 'impacted'
          : null;
  const impactTone =
    impactDepth === 0
      ? 'target'
      : impactDepth === 1
        ? 'depth-1'
        : impactDepth !== null && impactDepth !== undefined && impactDepth >= 2
          ? 'depth-2plus'
          : null;

  const neighborTone =
    neighborRole === 'incoming' || neighborRole === 'outgoing' || neighborRole === 'both'
      ? neighborRole
      : null;

  const rootClassName = [
    'arch-cluster',
    summary.expanded ? 'arch-cluster--expanded' : 'arch-cluster--collapsed',
    `arch-cluster--kind-${summary.kind}`,
    diffTone ? `arch-cluster--diff-${diffTone}` : '',
    impactTone ? `arch-cluster--impact-${impactTone}` : '',
    neighborTone ? `arch-cluster--neighbor-${neighborTone}` : '',
    dimmed ? 'arch-node--dimmed' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div
      className={rootClassName}
      onDoubleClick={() => onToggleCluster?.(summary.id)}
    >
      <Handle type="target" position={Position.Left} isConnectable={false} className="arch-handle" />

      <div className="arch-cluster-header nodrag">
        <div className="arch-cluster-title-row">
          <button
            type="button"
            className="arch-cluster-header-btn nodrag nopan"
            aria-expanded={summary.expanded}
            onClick={(event) => {
              event.stopPropagation();
              onToggleCluster?.(summary.id);
            }}
          >
            <span className={`arch-badge arch-badge--kind-${summary.kind}`}>{summary.kind}</span>
            <span className="arch-cluster-label" title={summary.label}>
              {summary.label}
            </span>
            <span className="arch-cluster-count" title={`${summary.node_count} entities`}>
              {summary.node_count}
            </span>
          </button>
          {canFocus && (
            <button
              type="button"
              className="arch-cluster-focus nodrag nopan"
              aria-label={`Focus ${summary.label} domain`}
              title={`Isolate ${summary.label} feature subgraph`}
              onClick={(event) => {
                event.stopPropagation();
                onFocusCluster?.(summary);
              }}
            >
              Focus
            </button>
          )}
          <button
            type="button"
            className="arch-cluster-toggle nodrag nopan"
            aria-expanded={summary.expanded}
            aria-label={`${summary.expanded ? 'Collapse' : 'Expand'} ${summary.label} cluster`}
            onClick={(event) => {
              event.stopPropagation();
              onToggleCluster?.(summary.id);
            }}
          >
            {summary.expanded ? '−' : '+'}
          </button>
        </div>

        {(topLayers.length > 0 || signalBadges.length > 0 || hasDiff) && (
          <div className="arch-cluster-meta">
            {(diffCounts?.added ?? 0) > 0 && (
              <span className="arch-pill arch-pill--diff-added">
                {`+${diffCounts?.added}`}
                <span className="sr-only"> added</span>
              </span>
            )}
            {(diffCounts?.modified ?? 0) > 0 && (
              <span className="arch-pill arch-pill--diff-modified">
                {`~${diffCounts?.modified}`}
                <span className="sr-only"> modified</span>
              </span>
            )}
            {(diffCounts?.impacted ?? 0) > 0 && (
              <span className="arch-pill arch-pill--diff-impacted">
                {`!${diffCounts?.impacted}`}
                <span className="sr-only"> impacted</span>
              </span>
            )}
            {topLayers.map(([layer, count]) => (
              <span key={layer} className="arch-pill arch-pill--layer">
                {`${layer}: ${count}`}
              </span>
            ))}
            {hiddenLayers > 0 && (
              <span className="arch-pill arch-pill--muted">{`+${hiddenLayers}`}</span>
            )}
            {signalBadges.map((signal) => (
              <span key={signal.key} className={`arch-pill arch-pill--signal-${signal.key}`}>
                {`${signal.label}: ${signal.count}`}
              </span>
            ))}
          </div>
        )}
      </div>

      <Handle type="source" position={Position.Right} isConnectable={false} className="arch-handle" />
    </div>
  );
}

export const ClusterNode = memo(ClusterNodeComponent);
