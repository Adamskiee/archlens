import { createContext, useRef, type KeyboardEvent } from 'react';
import type { HiddenNeighborEntry } from './focus';

export type NeighborPickerDirection = 'incoming' | 'outgoing';

export type ExpandNeighborsHandler = (anchorNodeId: string, neighborIds: string[]) => void;

/**
 * Context provided by CanvasInner so EntityNode can trigger neighbor expansion
 * while Canvas captures the anchor node's pre-layout screen position.
 */
export const NeighborExpandContext = createContext<ExpandNeighborsHandler | null>(null);

export interface NeighborPickerProps {
  anchorNodeId: string;
  anchorLabel: string;
  direction: NeighborPickerDirection;
  entries: ReadonlyArray<HiddenNeighborEntry>;
  onAdd: (anchorNodeId: string, neighborIds: string[]) => void;
  onClose: () => void;
}

/** Lightweight popover listing hidden incoming or outgoing neighbors for single or bulk expansion. */
export function NeighborPicker({
  anchorNodeId,
  anchorLabel,
  direction,
  entries,
  onAdd,
  onClose,
}: NeighborPickerProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const title =
    direction === 'incoming'
      ? `Hidden callers (+${entries.length})`
      : `Hidden deps (+${entries.length})`;
  const dialogLabel = `Hidden ${direction} neighbors for ${anchorLabel}`;

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
      return;
    }

    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') {
      return;
    }

    const container = containerRef.current;
    if (!container) {
      return;
    }
    const buttons = Array.from(container.querySelectorAll<HTMLButtonElement>('button'));
    if (buttons.length === 0) {
      return;
    }
    const currentIndex = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const delta = event.key === 'ArrowDown' ? 1 : -1;
    const nextIndex =
      currentIndex === -1
        ? delta === 1
          ? 0
          : buttons.length - 1
        : (currentIndex + delta + buttons.length) % buttons.length;
    event.preventDefault();
    event.stopPropagation();
    buttons[nextIndex]?.focus();
  };

  return (
    <div
      ref={containerRef}
      role="dialog"
      aria-label={dialogLabel}
      className={`arch-neighbor-picker arch-neighbor-picker--${direction} nodrag nopan`}
      onClick={(event) => event.stopPropagation()}
      onMouseDown={(event) => event.stopPropagation()}
      onWheel={(event) => event.stopPropagation()}
      onKeyDown={handleKeyDown}
    >
      <div className="arch-neighbor-picker-header">
        <span className="arch-neighbor-picker-title">{title}</span>
        {entries.length > 0 && (
          <button
            type="button"
            className="arch-neighbor-picker-add-all"
            aria-label={`Add all ${entries.length} hidden ${direction} neighbors`}
            onClick={() => {
              onAdd(
                anchorNodeId,
                entries.map((entry) => entry.id),
              );
              onClose();
            }}
          >
            Add all
          </button>
        )}
      </div>
      <ul className="arch-neighbor-picker-list">
        {entries.map((entry) => (
          <li key={entry.id}>
            <button
              type="button"
              className="arch-neighbor-picker-item"
              onClick={() => {
                onAdd(anchorNodeId, [entry.id]);
                onClose();
              }}
            >
              <span className="arch-neighbor-picker-item-label" title={entry.id}>
                {entry.label}
              </span>
              <span className="arch-neighbor-picker-item-meta">
                <span className="arch-badge arch-badge--layer">{entry.layer}</span>
                {entry.kinds.length > 0 && (
                  <span className="arch-pill arch-pill--muted">{entry.kinds.join(', ')}</span>
                )}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
