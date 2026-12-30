import { memo } from 'react';
import { Handle, Position, type Node, type NodeProps } from '@xyflow/react';
import type { RuntimeSignals } from '../api/tauri';
import type { EntityNodeData } from './layout';
import { getExpandableSymbols, MAX_INLINE_SYMBOLS, visibilityMarker } from './symbols';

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
  const {
    node,
    dimmed,
    diffStatus,
    impactRole,
    impactDepth,
    neighborRole,
    selected,
    pinned,
    isRecentlyModified,
    fanIn = 0,
    fanOut = 0,
    symbolsExpanded,
    activeMethodName,
    onToggleExpand,
    onSelectMethod,
  } = data;
  const signalPills = getEntitySignals(node.signals);
  const allExpandableSymbols = getExpandableSymbols(node.symbols);
  const symbolCount = allExpandableSymbols.length;
  const expandableSymbols = symbolsExpanded ? allExpandableSymbols : [];
  const fileLocation = node.file
    ? `${node.file}${node.line !== null ? `:${node.line}` : ''}`
    : null;
  const hasCoupling = fanIn > 0 || fanOut > 0;
  const couplingLabel = `Incoming: ${fanIn}, Outgoing: ${fanOut}`;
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
    symbolsExpanded && expandableSymbols.length > 0 ? 'arch-entity--expanded' : '',
    diffStatus ? `arch-entity--diff-${diffStatus}` : '',
    impactTone ? `arch-entity--impact-${impactTone}` : '',
    neighborTone ? `arch-entity--neighbor-${neighborTone}` : '',
    selected ? 'arch-entity--selected' : '',
    pinned ? 'arch-entity--pinned' : '',
    isRecentlyModified ? 'arch-entity--recently-modified' : '',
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
        {symbolCount > 0 && (
          <button
            type="button"
            className={
              symbolsExpanded
                ? 'arch-entity-symbols-toggle arch-entity-symbols-toggle--expanded nodrag'
                : 'arch-entity-symbols-toggle nodrag'
            }
            aria-expanded={Boolean(symbolsExpanded)}
            aria-label={`${symbolsExpanded ? 'Collapse' : 'Expand'} ${symbolCount} ${symbolCount === 1 ? 'symbol' : 'symbols'} in ${node.label}`}
            title={`${symbolsExpanded ? 'Collapse' : 'Expand'} ${symbolCount} ${symbolCount === 1 ? 'symbol' : 'symbols'}`}
            onClick={(event) => {
              event.stopPropagation();
              onToggleExpand?.(node.id);
            }}
          >
            <span className="arch-entity-symbols-chevron" aria-hidden="true">
              {symbolsExpanded ? '▾' : '▸'}
            </span>
            <span className="arch-entity-symbols-count">{symbolCount}</span>
          </button>
        )}
      </div>

      <div className="arch-entity-label" title={node.id}>
        {node.label}
      </div>

      {(fileLocation || hasCoupling) && (
        <div className="arch-entity-footer">
          {fileLocation ? (
            <div className="arch-entity-file" title={fileLocation}>
              {fileLocation}
            </div>
          ) : (
            <span />
          )}
          {hasCoupling && (
            <span
              className="arch-entity-coupling"
              title={couplingLabel}
              aria-label={couplingLabel}
            >
              {`↓${fanIn} ↑${fanOut}`}
            </span>
          )}
        </div>
      )}

      {symbolsExpanded && expandableSymbols.length > 0 && (
        <div className="arch-entity-symbol-list nodrag" role="group" aria-label={`${node.label} symbols`}>
          {expandableSymbols.map((sym, index) => {
            const marker = visibilityMarker(sym.visibility);
            const isActive = activeMethodName === sym.name;
            return (
              <button
                key={`${sym.kind}-${sym.name}-${sym.line}-${index}`}
                type="button"
                className={
                  isActive
                    ? 'arch-entity-symbol-btn arch-entity-symbol-btn--active'
                    : 'arch-entity-symbol-btn'
                }
                aria-pressed={isActive}
                title={sym.signature ?? `${marker.label} ${sym.kind} ${sym.name} (line ${sym.line})`}
                onClick={(event) => {
                  event.stopPropagation();
                  onSelectMethod?.(node.id, sym.name);
                }}
              >
                <span
                  className={`arch-symbol-vis arch-symbol-vis--${sym.visibility ?? 'public'}`}
                  aria-hidden="true"
                >
                  {marker.symbol}
                </span>
                <span className="arch-entity-symbol-name">{sym.name}</span>
                <span className="arch-entity-symbol-line">{`:${sym.line}`}</span>
              </button>
            );
          })}
          {expandableSymbols.length > MAX_INLINE_SYMBOLS && (
            <div className="arch-entity-symbol-overflow">
              {`${expandableSymbols.length} symbols (scroll for more)`}
            </div>
          )}
        </div>
      )}

      <Handle type="source" position={Position.Right} isConnectable={false} className="arch-handle" />
    </div>
  );
}

export const EntityNode = memo(EntityNodeComponent);
