import { memo } from 'react';
import { Handle, Position, type Node, type NodeProps } from '@xyflow/react';
import type { RuntimeSignals } from '../api/tauri';
import type { EntityNodeData } from './layout';

export type EntityFlowNode = Node<EntityNodeData, 'entity'>;

function getEntitySignals(signals: RuntimeSignals): Array<{ key: string; label: string }> {
  const pills: Array<{ key: string; label: string }> = [];
  if (signals.has_lifecycle_hook) {
    pills.push({ key: 'lifecycle', label: 'lifecycle' });
  }
  if (signals.uses_transaction) {
    pills.push({ key: 'tx', label: 'tx' });
  }
  if (signals.uses_row_lock) {
    pills.push({ key: 'lock', label: 'lock' });
  }
  if (signals.uses_after_commit) {
    pills.push({ key: 'after-commit', label: 'after-commit' });
  }
  return pills;
}

function EntityNodeComponent({ data }: NodeProps<EntityFlowNode>) {
  const { node, dimmed, diffStatus, impactRole, impactDepth, neighborRole, selected, pinned } = data;
  const signalPills = getEntitySignals(node.signals);
  const fileLocation = node.file
    ? `${node.file}${node.line !== null ? `:${node.line}` : ''}`
    : null;
  const impactTone =
    impactRole === 'target' || impactRole === 'depth-1' || impactRole === 'depth-2plus'
      ? impactRole
      : null;
  const impactLabel =
    impactTone === 'target'
      ? 'target'
      : impactTone === 'depth-1'
        ? 'hop 1'
        : impactTone === 'depth-2plus'
          ? `hop ${impactDepth ?? '2+'}`
          : null;
  const neighborTone =
    neighborRole === 'incoming' || neighborRole === 'outgoing' || neighborRole === 'both'
      ? neighborRole
      : null;
  const neighborLabel =
    neighborTone === 'incoming'
      ? 'caller'
      : neighborTone === 'outgoing'
        ? 'dep'
        : neighborTone === 'both'
          ? 'both'
          : null;

  const rootClassName = [
    'arch-entity',
    diffStatus ? `arch-entity--diff-${diffStatus}` : '',
    impactTone ? `arch-entity--impact-${impactTone}` : '',
    neighborTone ? `arch-entity--neighbor-${neighborTone}` : '',
    selected ? 'arch-entity--selected' : '',
    pinned ? 'arch-entity--pinned' : '',
    dimmed ? 'arch-node--dimmed' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div className={rootClassName}>
      <Handle type="target" position={Position.Left} isConnectable={false} className="arch-handle" />

      <div className="arch-entity-top">
        <span className="arch-badge arch-badge--layer">{node.layer}</span>
        {impactLabel && (
          <span className={`arch-pill arch-pill--impact-${impactTone}`}>{impactLabel}</span>
        )}
        {neighborLabel && (
          <span className={`arch-pill arch-pill--neighbor-${neighborTone}`}>{neighborLabel}</span>
        )}
        {pinned && (
          <span className="arch-pill arch-pill--pinned" aria-label="pinned">
            pinned
          </span>
        )}
        {diffStatus && (
          <span className={`arch-pill arch-pill--diff-${diffStatus}`}>{diffStatus}</span>
        )}
        {signalPills.length > 0 && (
          <div className="arch-entity-signals">
            {signalPills.map((signal) => (
              <span key={signal.key} className={`arch-pill arch-pill--signal-${signal.key}`}>
                {signal.label}
              </span>
            ))}
          </div>
        )}
      </div>

      <div className="arch-entity-label" title={node.id}>
        {node.label}
      </div>

      {fileLocation && (
        <div className="arch-entity-file" title={fileLocation}>
          {fileLocation}
        </div>
      )}

      <Handle type="source" position={Position.Right} isConnectable={false} className="arch-handle" />
    </div>
  );
}

export const EntityNode = memo(EntityNodeComponent);
