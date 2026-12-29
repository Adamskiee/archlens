import { useState } from 'react';

/** Compact collapsible visual legend explaining edges, runtime signals, and diff overlay colors. */
export function GraphLegend() {
  const [expanded, setExpanded] = useState(false);

  return (
    <div className="arch-legend" aria-label="Graph legend">
      <button
        type="button"
        className="arch-legend-toggle"
        aria-expanded={expanded}
        onClick={() => setExpanded((prev) => !prev)}
      >
        {expanded ? 'Legend −' : 'Legend +'}
      </button>

      {expanded && (
        <div className="arch-legend-body">
          <div className="arch-legend-group">
            <span className="arch-legend-heading">Edges</span>
            <div className="arch-legend-row">
              <span className="arch-legend-line arch-legend-line--solid" />
              <span>Detected</span>
            </div>
            <div className="arch-legend-row">
              <span className="arch-legend-line arch-legend-line--dashed" />
              <span>Inferred</span>
            </div>
            <div className="arch-legend-row">
              <span className="arch-legend-line arch-legend-line--incoming" />
              <span>Caller (incoming)</span>
            </div>
            <div className="arch-legend-row">
              <span className="arch-legend-line arch-legend-line--outgoing" />
              <span>Dependency (outgoing)</span>
            </div>
          </div>

          <div className="arch-legend-group">
            <span className="arch-legend-heading">Signals</span>
            <div className="arch-legend-pills">
              <span className="arch-pill arch-pill--signal-lifecycle">lifecycle</span>
              <span className="arch-pill arch-pill--signal-tx">tx</span>
              <span className="arch-pill arch-pill--signal-lock">lock</span>
              <span className="arch-pill arch-pill--signal-after-commit">after-commit</span>
            </div>
          </div>

          <div className="arch-legend-group">
            <span className="arch-legend-heading">Diff</span>
            <div className="arch-legend-pills">
              <span className="arch-pill arch-pill--diff-added">+ added</span>
              <span className="arch-pill arch-pill--diff-modified">~ modified</span>
              <span className="arch-pill arch-pill--diff-impacted">! impacted</span>
            </div>
          </div>

          <div className="arch-legend-group">
            <span className="arch-legend-heading">Impact Mode</span>
            <div className="arch-legend-pills">
              <span className="arch-pill arch-pill--impact-target">target</span>
              <span className="arch-pill arch-pill--impact-depth-1">hop 1</span>
              <span className="arch-pill arch-pill--impact-depth-2plus">hop 2+</span>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
