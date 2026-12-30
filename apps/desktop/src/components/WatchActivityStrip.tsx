import { useState } from 'react';
import type { WatchActivity } from '../api/tauri';
import { formatWatchActivitySummary } from '../utils/watchActivity';

export interface WatchActivityStripProps {
  active: boolean;
  entries: readonly WatchActivity[];
  nowMs?: number;
  onFocusNode: (nodeId: string) => void;
}

/** Compact live Watch activity strip showing recent graph deltas with click-to-focus. */
export function WatchActivityStrip({
  active,
  entries,
  nowMs,
  onFocusNode,
}: WatchActivityStripProps) {
  const [expanded, setExpanded] = useState(false);

  if (!active || entries.length === 0) {
    return null;
  }

  const latest = entries[0];
  const primaryTarget = latest.changes.find((entry) => entry.change !== 'removed') ?? null;
  const latestSummary = formatWatchActivitySummary(latest, nowMs);

  return (
    <div className="arch-watch-strip" role="status" aria-live="polite" aria-label="Live watch activity">
      <div className="arch-watch-strip-row">
        <span className="arch-watch-strip-dot" aria-hidden="true" />
        <span className="arch-watch-strip-badge">Live</span>
        {primaryTarget ? (
          <button
            type="button"
            className="arch-watch-strip-summary arch-watch-strip-summary--btn"
            title={`Focus ${primaryTarget.label}`}
            onClick={() => onFocusNode(primaryTarget.id)}
          >
            {latestSummary}
          </button>
        ) : (
          <span className="arch-watch-strip-summary">{latestSummary}</span>
        )}
        {entries.length > 1 && (
          <button
            type="button"
            className="arch-watch-strip-toggle"
            aria-expanded={expanded}
            onClick={() => setExpanded((prev) => !prev)}
          >
            {expanded ? 'Hide log' : `History (${entries.length})`}
          </button>
        )}
      </div>

      {expanded && (
        <ul className="arch-watch-strip-list">
          {entries.map((entry, idx) => {
            const target = entry.changes.find((change) => change.change !== 'removed') ?? null;
            const summary = formatWatchActivitySummary(entry, nowMs);
            return (
              <li key={`${entry.timestamp_ms}-${idx}`} className="arch-watch-strip-item">
                {target ? (
                  <button
                    type="button"
                    className="arch-watch-strip-item-btn"
                    title={`Focus ${target.label}`}
                    onClick={() => onFocusNode(target.id)}
                  >
                    {summary}
                  </button>
                ) : (
                  <span className="arch-watch-strip-item-text">{summary}</span>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
