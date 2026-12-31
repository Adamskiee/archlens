import { INFERRED_EDGE_META, getEdgeKindMeta } from '../utils/descriptions';
import { HelpTooltip } from './HelpTooltip';

export interface EdgeFilterBarProps {
  kinds: readonly string[];
  hiddenKinds: ReadonlySet<string>;
  showInferred: boolean;
  onToggleKind: (kind: string) => void;
  onToggleInferred: () => void;
  onReset: () => void;
}

/** Compact filter chip bar for toggling edge kinds and inferred edges on the canvas. */
export function EdgeFilterBar({
  kinds,
  hiddenKinds,
  showInferred,
  onToggleKind,
  onToggleInferred,
  onReset,
}: EdgeFilterBarProps) {
  if (kinds.length === 0) {
    return null;
  }

  const hasActiveFilter = hiddenKinds.size > 0 || !showInferred;

  return (
    <div className="arch-edge-filter-bar" role="toolbar" aria-label="Edge filters">
      <span className="arch-edge-filter-label">Edges</span>
      <div className="arch-edge-filter-chips">
        {kinds.map((kind) => {
          const active = !hiddenKinds.has(kind);
          const meta = getEdgeKindMeta(kind);
          return (
            <HelpTooltip key={kind} description={meta.description}>
              <button
                type="button"
                className={
                  active
                    ? 'arch-edge-filter-chip arch-edge-filter-chip--active'
                    : 'arch-edge-filter-chip'
                }
                aria-pressed={active}
                aria-label={active ? `Hide ${meta.label} edges` : `Show ${meta.label} edges`}
                onClick={() => onToggleKind(kind)}
              >
                {meta.label}
              </button>
            </HelpTooltip>
          );
        })}
        <HelpTooltip description={INFERRED_EDGE_META.description}>
          <button
            type="button"
            className={
              showInferred
                ? 'arch-edge-filter-chip arch-edge-filter-chip--inferred arch-edge-filter-chip--active'
                : 'arch-edge-filter-chip arch-edge-filter-chip--inferred'
            }
            aria-pressed={showInferred}
            aria-label={showInferred ? 'Hide inferred edges' : 'Show inferred edges'}
            onClick={onToggleInferred}
          >
            {INFERRED_EDGE_META.label}
          </button>
        </HelpTooltip>
        {hasActiveFilter && (
          <button
            type="button"
            className="arch-edge-filter-reset"
            onClick={onReset}
            title="Show all edge kinds and inferred edges"
          >
            Reset
          </button>
        )}
      </div>
    </div>
  );
}
