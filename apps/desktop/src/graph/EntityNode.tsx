import { memo, useContext, useEffect, useRef, useState } from 'react';
import { Handle, Position, type Node, type NodeProps } from '@xyflow/react';
import type { RuntimeSignals } from '../api/tauri';
import type { EntityNodeData } from './layout';
import {
  NeighborExpandContext,
  NeighborPicker,
  type NeighborPickerDirection,
} from './NeighborPicker';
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
    hiddenNeighbors,
    onToggleExpand,
    onSelectMethod,
  } = data;
  const expandNeighbors = useContext(NeighborExpandContext);
  const [openPicker, setOpenPicker] = useState<NeighborPickerDirection | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const incomingBadgeRef = useRef<HTMLButtonElement | null>(null);
  const outgoingBadgeRef = useRef<HTMLButtonElement | null>(null);

  const hiddenIncoming = hiddenNeighbors?.incoming ?? [];
  const hiddenOutgoing = hiddenNeighbors?.outgoing ?? [];

  useEffect(() => {
    if (!openPicker) {
      return;
    }
    const activeEntries = openPicker === 'incoming' ? hiddenIncoming : hiddenOutgoing;
    if (activeEntries.length === 0) {
      setOpenPicker(null);
      return;
    }
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target;
      if (rootRef.current && target instanceof globalThis.Node && !rootRef.current.contains(target)) {
        setOpenPicker(null);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        const badgeRef = openPicker === 'incoming' ? incomingBadgeRef : outgoingBadgeRef;
        setOpenPicker(null);
        badgeRef.current?.focus();
      }
    };
    document.addEventListener('mousedown', handlePointerDown);
    document.addEventListener('keydown', handleKeyDown);
    return () => {
      document.removeEventListener('mousedown', handlePointerDown);
      document.removeEventListener('keydown', handleKeyDown);
    };
  }, [hiddenIncoming.length, hiddenOutgoing.length, openPicker]);

  const closePicker = (returnFocus = false) => {
    const prev = openPicker;
    setOpenPicker(null);
    if (returnFocus && prev) {
      const badgeRef = prev === 'incoming' ? incomingBadgeRef : outgoingBadgeRef;
      badgeRef.current?.focus();
    }
  };

  const handleAddNeighbors = (anchorNodeId: string, neighborIds: string[]) => {
    expandNeighbors?.(anchorNodeId, neighborIds);
  };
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
    openPicker ? 'arch-entity--picker-open' : '',
    dimmed ? 'arch-node--dimmed' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div ref={rootRef} className={rootClassName}>
      <Handle type="target" position={Position.Left} isConnectable={false} className="arch-handle" />
      {hiddenIncoming.length > 0 && (
        <button
          ref={incomingBadgeRef}
          type="button"
          className="arch-neighbor-badge arch-neighbor-badge--incoming nodrag nopan"
          aria-expanded={openPicker === 'incoming'}
          aria-haspopup="dialog"
          aria-label={`Show ${hiddenIncoming.length} hidden incoming ${hiddenIncoming.length === 1 ? 'neighbor' : 'neighbors'} for ${node.label}`}
          title={`Expand hidden incoming neighbors (+${hiddenIncoming.length})`}
          onClick={(event) => {
            event.stopPropagation();
            setOpenPicker((prev) => (prev === 'incoming' ? null : 'incoming'));
          }}
        >
          {`+${hiddenIncoming.length}`}
        </button>
      )}
      {openPicker === 'incoming' && hiddenIncoming.length > 0 && (
        <NeighborPicker
          anchorNodeId={node.id}
          anchorLabel={node.label}
          direction="incoming"
          entries={hiddenIncoming}
          onAdd={handleAddNeighbors}
          onClose={() => closePicker(true)}
        />
      )}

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
      {hiddenOutgoing.length > 0 && (
        <button
          ref={outgoingBadgeRef}
          type="button"
          className="arch-neighbor-badge arch-neighbor-badge--outgoing nodrag nopan"
          aria-expanded={openPicker === 'outgoing'}
          aria-haspopup="dialog"
          aria-label={`Show ${hiddenOutgoing.length} hidden outgoing ${hiddenOutgoing.length === 1 ? 'neighbor' : 'neighbors'} for ${node.label}`}
          title={`Expand hidden outgoing neighbors (+${hiddenOutgoing.length})`}
          onClick={(event) => {
            event.stopPropagation();
            setOpenPicker((prev) => (prev === 'outgoing' ? null : 'outgoing'));
          }}
        >
          {`+${hiddenOutgoing.length}`}
        </button>
      )}
      {openPicker === 'outgoing' && hiddenOutgoing.length > 0 && (
        <NeighborPicker
          anchorNodeId={node.id}
          anchorLabel={node.label}
          direction="outgoing"
          entries={hiddenOutgoing}
          onAdd={handleAddNeighbors}
          onClose={() => closePicker(true)}
        />
      )}
    </div>
  );
}

export const EntityNode = memo(EntityNodeComponent);
