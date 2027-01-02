import { memo, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Handle, Position, useStoreApi, type Node, type NodeProps } from '@xyflow/react';
import type { RuntimeSignals } from '../api/tauri';
import type { EntityNodeData } from './layout';
import {
  NeighborExpandContext,
  NeighborPicker,
  type NeighborPickerDirection,
} from './NeighborPicker';
import {
  getExpandableSymbols,
  INLINE_SYMBOL_HEADER_PADDING,
  INLINE_SYMBOL_ROW_HEIGHT,
  MAX_INLINE_SYMBOLS,
  symbolSourceHandleId,
  visibilityMarker,
} from './symbols';
import { ENTITY_NODE_HEIGHT } from './layout';
import './nodes.css';

/** Clamps a symbol handle's vertical offset so scrolled-out rows anchor cleanly to the list edge. */
export function clampHandleTop(rowCenterY: number, listTop: number, listBottom: number): number {
  if (listBottom < listTop) {
    return rowCenterY;
  }
  return Math.max(listTop, Math.min(listBottom, rowCenterY));
}

/** Provides an initial vertical offset for a per-symbol handle before DOM measurement runs. */
export function estimateSymbolHandleTop(rowIndex: number): number {
  return (
    ENTITY_NODE_HEIGHT +
    INLINE_SYMBOL_HEADER_PADDING * 0.25 +
    rowIndex * INLINE_SYMBOL_ROW_HEIGHT +
    INLINE_SYMBOL_ROW_HEIGHT / 2
  );
}

export type EntityFlowNode = Node<EntityNodeData, 'entity'>;

type AccentCategory = 'diff' | 'impact' | 'neighbor' | 'layer';

function getEntitySignals(signals: RuntimeSignals): string[] {
  const labels: string[] = [];
  if (signals.has_lifecycle_hook) {
    labels.push('lifecycle');
  }
  if (signals.uses_transaction) {
    labels.push('tx');
  }
  if (signals.uses_row_lock) {
    labels.push('lock');
  }
  if (signals.uses_after_commit) {
    labels.push('after-commit');
  }
  return labels;
}

function compactFileLocation(file: string | null, line: number | null): string | null {
  if (!file) {
    return null;
  }
  const normalized = file.replace(/\\/g, '/');
  const lastSlash = normalized.lastIndexOf('/');
  const basename = lastSlash >= 0 ? normalized.slice(lastSlash + 1) : normalized;
  return `${basename}${line !== null ? `:${line}` : ''}`;
}

function resolveAccentCategory(
  diffStatus: EntityNodeData['diffStatus'],
  impactTone: 'target' | 'depth-1' | 'depth-2plus' | null,
  neighborTone: 'incoming' | 'outgoing' | 'both' | null,
): AccentCategory {
  if (diffStatus) {
    return 'diff';
  }
  if (impactTone) {
    return 'impact';
  }
  if (neighborTone) {
    return 'neighbor';
  }
  return 'layer';
}

function EntityNodeComponent({ data }: NodeProps<EntityFlowNode>) {
  const {
    node,
    dimmed,
    diffStatus,
    diffSpans,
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
  const store = useStoreApi();
  const [openPicker, setOpenPicker] = useState<NeighborPickerDirection | null>(null);
  const [handleTops, setHandleTops] = useState<Record<string, number>>({});
  const handleTopsRef = useRef<Record<string, number>>({});
  const rootRef = useRef<HTMLDivElement | null>(null);
  const symbolListRef = useRef<HTMLDivElement | null>(null);
  const rowRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const syncRafRef = useRef<number | null>(null);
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

  const signalLabels = getEntitySignals(node.signals);
  const signalSummary =
    signalLabels.length > 0
      ? `${signalLabels.length} ${signalLabels.length === 1 ? 'signal' : 'signals'}: ${signalLabels.join(', ')}`
      : null;

  const allExpandableSymbols = useMemo(
    () => getExpandableSymbols(node.symbols),
    [node.symbols],
  );
  const symbolCount = allExpandableSymbols.length;
  const expandableSymbols = useMemo(
    () => (symbolsExpanded ? allExpandableSymbols : []),
    [allExpandableSymbols, symbolsExpanded],
  );
  const handleSymbols = useMemo(() => {
    const seen = new Set<string>();
    const result: typeof expandableSymbols = [];
    // Prefer methods/functions/exports over properties if names collide (e.g., PHP `$user` and `user()`).
    const ordered = [...expandableSymbols].sort((a, b) => {
      const aProp = a.kind === 'property' ? 1 : 0;
      const bProp = b.kind === 'property' ? 1 : 0;
      return aProp - bProp;
    });
    for (const sym of ordered) {
      const id = symbolSourceHandleId(sym.name);
      if (!seen.has(id)) {
        seen.add(id);
        result.push(sym);
      }
    }
    return result;
  }, [expandableSymbols]);

  const measureHandlePositions = useCallback(() => {
    const root = rootRef.current;
    const list = symbolListRef.current;
    if (!root || !list || !symbolsExpanded || handleSymbols.length === 0) {
      return;
    }
    const rootRect = root.getBoundingClientRect();
    const listRect = list.getBoundingClientRect();
    const scaleY = root.offsetHeight > 0 && rootRect.height > 0 ? rootRect.height / root.offsetHeight : 1;
    const listTop = (listRect.top - rootRect.top) / scaleY;
    const listBottom = (listRect.bottom - rootRect.top) / scaleY;

    const nextTops: Record<string, number> = {};
    let changed = false;
    for (const sym of handleSymbols) {
      const handleId = symbolSourceHandleId(sym.name);
      const row = rowRefs.current.get(handleId);
      if (!row) {
        continue;
      }
      const rowRect = row.getBoundingClientRect();
      const rowCenterY = (rowRect.top + rowRect.height / 2 - rootRect.top) / scaleY;
      nextTops[handleId] = Math.round(clampHandleTop(rowCenterY, listTop, listBottom) * 10) / 10;
    }

    const prev = handleTopsRef.current;
    const prevKeys = Object.keys(prev);
    const nextKeys = Object.keys(nextTops);
    if (prevKeys.length !== nextKeys.length) {
      changed = true;
    } else {
      for (const key of nextKeys) {
        if (prev[key] !== nextTops[key]) {
          changed = true;
          break;
        }
      }
    }
    if (changed) {
      handleTopsRef.current = nextTops;
      setHandleTops(nextTops);
    }
  }, [handleSymbols, symbolsExpanded]);

  const scheduleHandleSync = useCallback(() => {
    if (typeof requestAnimationFrame === 'undefined') {
      measureHandlePositions();
      return;
    }
    if (syncRafRef.current !== null) {
      return;
    }
    syncRafRef.current = requestAnimationFrame(() => {
      syncRafRef.current = null;
      measureHandlePositions();
    });
  }, [measureHandlePositions]);

  // Notify React Flow using the DOM node element directly because useUpdateNodeInternals()
  // does not CSS-escape backslashes in PHP namespace IDs (e.g. `class:App\Domains\...`).
  const notifyNodeInternals = useCallback(() => {
    const nodeElement = rootRef.current?.closest('.react-flow__node') as HTMLDivElement | null;
    if (!nodeElement) {
      return;
    }
    const { updateNodeInternals } = store.getState();
    const updates = new Map([[node.id, { id: node.id, nodeElement, force: true }]]);
    if (typeof requestAnimationFrame === 'undefined') {
      updateNodeInternals(updates, { triggerFitView: false });
      return;
    }
    requestAnimationFrame(() => updateNodeInternals(updates, { triggerFitView: false }));
  }, [node.id, store]);

  // Notify React Flow AFTER React commits the updated handle `top` styles (or collapse) to the DOM.
  useLayoutEffect(() => {
    if (symbolsExpanded && Object.keys(handleTops).length === 0) {
      return;
    }
    notifyNodeInternals();
  }, [handleTops, notifyNodeInternals, symbolsExpanded]);

  useLayoutEffect(() => {
    if (!symbolsExpanded || handleSymbols.length === 0) {
      if (Object.keys(handleTopsRef.current).length > 0) {
        handleTopsRef.current = {};
        setHandleTops({});
      }
      return;
    }
    measureHandlePositions();
    scheduleHandleSync();
  }, [handleSymbols.length, measureHandlePositions, scheduleHandleSync, symbolsExpanded]);

  // Re-measure when the card or symbol list resizes (fonts, flex reflow, dynamic diff markers).
  useEffect(() => {
    if (!symbolsExpanded || handleSymbols.length === 0 || typeof ResizeObserver === 'undefined') {
      return;
    }
    const observer = new ResizeObserver(() => {
      scheduleHandleSync();
    });
    if (rootRef.current) {
      observer.observe(rootRef.current);
    }
    if (symbolListRef.current) {
      observer.observe(symbolListRef.current);
    }
    return () => {
      observer.disconnect();
    };
  }, [handleSymbols.length, scheduleHandleSync, symbolsExpanded]);

  useEffect(() => {
    return () => {
      if (syncRafRef.current !== null && typeof cancelAnimationFrame !== 'undefined') {
        cancelAnimationFrame(syncRafRef.current);
      }
    };
  }, []);
  const changedMethodSet = new Set(diffSpans?.changed_methods ?? []);
  const changedMethodCount = changedMethodSet.size;
  const hasOutsideChanges = Boolean(diffSpans?.has_outside_method_changes);
  const showCollapsedDiffSummary =
    diffStatus !== 'deleted' &&
    !(symbolsExpanded && (expandableSymbols.length > 0 || hasOutsideChanges)) &&
    (changedMethodCount > 0 || hasOutsideChanges);
  const collapsedDiffParts: string[] = [];
  if (changedMethodCount > 0) {
    collapsedDiffParts.push(`${changedMethodCount}m`);
  }
  if (hasOutsideChanges) {
    collapsedDiffParts.push('+file');
  }
  const collapsedDiffText = collapsedDiffParts.join(' ');
  const collapsedDiffTitleParts: string[] = [];
  if (changedMethodCount > 0) {
    collapsedDiffTitleParts.push(
      `${changedMethodCount} changed ${changedMethodCount === 1 ? 'method' : 'methods'}`,
    );
  }
  if (hasOutsideChanges) {
    collapsedDiffTitleParts.push('changes outside methods');
  }
  const collapsedDiffLabel =
    collapsedDiffTitleParts.length > 0 ? `Diff: ${collapsedDiffTitleParts.join(', ')}` : null;

  const fileLocation = node.file
    ? `${node.file}${node.line !== null ? `:${node.line}` : ''}`
    : null;
  const shortFileLocation = compactFileLocation(node.file, node.line);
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

  const accentCategory = resolveAccentCategory(diffStatus, impactTone, neighborTone);
  const statusDetails = [
    node.layer,
    diffStatus,
    impactLabel,
    neighborLabel,
    pinned ? 'pinned' : null,
    signalSummary,
  ].filter(Boolean);
  const nodeAriaLabel = `${node.label}, ${statusDetails.join(', ')}`;

  const isCardExpanded = Boolean(
    symbolsExpanded && (expandableSymbols.length > 0 || hasOutsideChanges),
  );
  const rootClassName = [
    'arch-entity',
    isCardExpanded ? 'arch-entity--expanded' : '',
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
    <div
      ref={rootRef}
      className={rootClassName}
      data-accent={accentCategory}
      aria-label={nodeAriaLabel}
    >
      <Handle
        type="target"
        position={Position.Left}
        isConnectable={false}
        className={isCardExpanded ? 'arch-handle arch-handle--header' : 'arch-handle'}
      />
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
        <div className="arch-entity-meta-left">
          <span className="arch-entity-layer">{node.layer}</span>
        </div>
        <div className="arch-entity-meta-right">
          {pinned && (
            <span
              className="arch-entity-pin-marker"
              aria-label="pinned"
              title="Pinned node"
            >
              ●
            </span>
          )}
          {showCollapsedDiffSummary && collapsedDiffLabel && (
            <span
              className="arch-entity-diff-summary"
              title={collapsedDiffLabel}
              aria-label={collapsedDiffLabel}
            >
              {collapsedDiffText}
            </span>
          )}
          {signalSummary && (
            <span
              className="arch-entity-signal-marker"
              title={signalSummary}
              aria-label={signalSummary}
            >
              <span className="arch-entity-signal-dot" aria-hidden="true" />
              {signalLabels.length}
            </span>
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
      </div>

      <div className="arch-entity-label" title={node.id}>
        {node.label}
      </div>

      {(shortFileLocation || hasCoupling) && (
        <div className="arch-entity-footer">
          {shortFileLocation ? (
            <div className="arch-entity-file" title={fileLocation ?? undefined}>
              {shortFileLocation}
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

      {symbolsExpanded && (expandableSymbols.length > 0 || hasOutsideChanges) && (
        <div
          ref={symbolListRef}
          className="arch-entity-symbol-list nodrag"
          role="group"
          aria-label={`${node.label} symbols`}
          onScroll={scheduleHandleSync}
        >
          {expandableSymbols.map((sym, index) => {
            const marker = visibilityMarker(sym.visibility);
            const isActive = activeMethodName === sym.name;
            const isChanged = changedMethodSet.has(sym.name);
            const symbolTitle = sym.signature ?? `${marker.label} ${sym.kind} ${sym.name} (line ${sym.line})`;
            const handleId = symbolSourceHandleId(sym.name);
            const isHandleOwner = handleSymbols.includes(sym);
            return (
              <button
                key={`${sym.kind}-${sym.name}-${sym.line}-${index}`}
                ref={(el) => {
                  if (!isHandleOwner) {
                    return;
                  }
                  if (el) {
                    rowRefs.current.set(handleId, el);
                  } else {
                    rowRefs.current.delete(handleId);
                  }
                }}
                type="button"
                className={[
                  'arch-entity-symbol-btn',
                  isActive ? 'arch-entity-symbol-btn--active' : '',
                  isChanged ? 'arch-entity-symbol-btn--changed' : '',
                ]
                  .filter(Boolean)
                  .join(' ')}
                aria-pressed={isActive}
                title={isChanged ? `${symbolTitle} — changed` : symbolTitle}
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
                {isChanged && (
                  <>
                    <span className="arch-entity-diff-marker" aria-hidden="true">~</span>
                    <span className="sr-only"> changed</span>
                  </>
                )}
              </button>
            );
          })}
          {hasOutsideChanges && (
            <div
              className="arch-entity-diff-outside"
              title={`Changes outside methods (lines: ${(diffSpans?.outside_method_lines ?? []).join(', ')})`}
              aria-label="Changes outside methods"
            >
              <span className="arch-entity-diff-marker" aria-hidden="true">~</span>
              <span>outside methods</span>
            </div>
          )}
          {expandableSymbols.length > MAX_INLINE_SYMBOLS && (
            <div className="arch-entity-symbol-overflow">
              {`${expandableSymbols.length} symbols (scroll for more)`}
            </div>
          )}
        </div>
      )}

      {symbolsExpanded &&
        handleSymbols.map((sym, index) => {
          const handleId = symbolSourceHandleId(sym.name);
          const top = handleTops[handleId] ?? estimateSymbolHandleTop(index);
          return (
            <Handle
              key={handleId}
              type="source"
              position={Position.Right}
              id={handleId}
              isConnectable={false}
              className="arch-handle arch-handle--symbol"
              style={{ top: `${top}px` }}
            />
          );
        })}

      <Handle
        type="source"
        position={Position.Right}
        isConnectable={false}
        className={isCardExpanded ? 'arch-handle arch-handle--header' : 'arch-handle'}
      />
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
