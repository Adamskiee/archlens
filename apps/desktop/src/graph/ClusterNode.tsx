import { memo } from 'react';
import { Handle, Position, type Node, type NodeProps } from '@xyflow/react';
import type { ClusterNodeData } from './layout';
import './nodes.css';

export type ClusterFlowNode = Node<ClusterNodeData, 'cluster'>;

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

  const canFocus = summary.kind === 'domain' && Boolean(onFocusCluster);
  const addedCount = diffCounts?.added ?? 0;
  const modifiedCount = diffCounts?.modified ?? 0;
  const impactedCount = diffCounts?.impacted ?? 0;
  const hasDiff = addedCount > 0 || modifiedCount > 0 || impactedCount > 0;
  const diffTone =
    addedCount > 0
      ? 'added'
      : modifiedCount > 0
        ? 'modified'
        : impactedCount > 0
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
        <div className="arch-cluster-top">
          <div className="arch-cluster-meta-left">
            <span className={`arch-cluster-kind arch-cluster-kind--${summary.kind}`}>
              {summary.kind}
            </span>
            <span className="arch-cluster-count" title={`${summary.node_count} entities`}>
              {summary.node_count}
            </span>
          </div>
          <div className="arch-cluster-meta-right">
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
        </div>

        <button
          type="button"
          className="arch-cluster-header-btn nodrag nopan"
          aria-expanded={summary.expanded}
          onClick={(event) => {
            event.stopPropagation();
            onToggleCluster?.(summary.id);
          }}
        >
          <span className="arch-cluster-label" title={summary.label}>
            {summary.label}
          </span>
        </button>

        {hasDiff && (
          <div className="arch-cluster-diff">
            {addedCount > 0 && (
              <span className="arch-cluster-diff-added">
                {`+${addedCount}`}
                <span className="sr-only"> added</span>
              </span>
            )}
            {modifiedCount > 0 && (
              <span className="arch-cluster-diff-modified">
                {`~${modifiedCount}`}
                <span className="sr-only"> modified</span>
              </span>
            )}
            {impactedCount > 0 && (
              <span className="arch-cluster-diff-impacted">
                {`!${impactedCount}`}
                <span className="sr-only"> impacted</span>
              </span>
            )}
          </div>
        )}
      </div>

      <Handle type="source" position={Position.Right} isConnectable={false} className="arch-handle" />
    </div>
  );
}

export const ClusterNode = memo(ClusterNodeComponent);
