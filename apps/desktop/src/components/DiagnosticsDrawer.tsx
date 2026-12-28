import { useMemo, useState } from 'react';
import type { DiagnosticSeverity, ScanDiagnostic } from '../api/tauri';

export interface DiagnosticsDrawerProps {
  open: boolean;
  diagnostics: ScanDiagnostic[];
  loading: boolean;
  error: string | null;
  onClose: () => void;
}

type SeverityFilter = 'all' | DiagnosticSeverity;

/** Side drawer listing scan diagnostics with severity filtering. */
export function DiagnosticsDrawer({
  open,
  diagnostics,
  loading,
  error,
  onClose,
}: DiagnosticsDrawerProps) {
  const [filter, setFilter] = useState<SeverityFilter>('all');

  const counts = useMemo(() => {
    let errors = 0;
    let warnings = 0;
    for (const diag of diagnostics) {
      if (diag.severity === 'error') {
        errors += 1;
      } else {
        warnings += 1;
      }
    }
    return { all: diagnostics.length, error: errors, warning: warnings };
  }, [diagnostics]);

  const filtered = useMemo(
    () => (filter === 'all' ? diagnostics : diagnostics.filter((diag) => diag.severity === filter)),
    [diagnostics, filter],
  );

  if (!open) {
    return null;
  }

  return (
    <aside className="arch-diagnostics-drawer" aria-label="Scan diagnostics">
      <div className="arch-inspector-header">
        <div className="arch-inspector-title-group">
          <h2 className="arch-inspector-title">{`Diagnostics (${counts.all})`}</h2>
          <div className="arch-diagnostics-filters" role="tablist" aria-label="Filter diagnostics by severity">
            <button
              type="button"
              role="tab"
              aria-selected={filter === 'all'}
              className={
                filter === 'all'
                  ? 'arch-pill arch-pill--filter-active'
                  : 'arch-pill arch-pill--muted'
              }
              onClick={() => setFilter('all')}
            >
              {`All (${counts.all})`}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={filter === 'error'}
              className={
                filter === 'error'
                  ? 'arch-pill arch-pill--diag-error arch-pill--filter-active'
                  : 'arch-pill arch-pill--diag-error'
              }
              onClick={() => setFilter('error')}
            >
              {`Errors (${counts.error})`}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={filter === 'warning'}
              className={
                filter === 'warning'
                  ? 'arch-pill arch-pill--diag-warning arch-pill--filter-active'
                  : 'arch-pill arch-pill--diag-warning'
              }
              onClick={() => setFilter('warning')}
            >
              {`Warnings (${counts.warning})`}
            </button>
          </div>
        </div>
        <button
          type="button"
          className="arch-btn arch-inspector-close"
          aria-label="Close diagnostics drawer"
          onClick={onClose}
        >
          Close
        </button>
      </div>

      <div className="arch-inspector-body">
        {loading && <p className="arch-inspector-empty">Loading diagnostics...</p>}
        {error && (
          <div className="arch-banner arch-banner--error" role="alert">
            <span className="arch-banner-text">{error}</span>
          </div>
        )}
        {!loading && !error && filtered.length === 0 && (
          <p className="arch-inspector-empty">
            {counts.all === 0
              ? 'No diagnostics reported for this scan.'
              : 'No diagnostics match the selected severity.'}
          </p>
        )}
        {!loading && !error && filtered.length > 0 && (
          <ul className="arch-diagnostics-list">
            {filtered.map((diag, index) => (
              <li
                key={`${diag.adapter}-${diag.path ?? ''}-${index}`}
                className={`arch-diagnostic-item arch-diagnostic-item--${diag.severity}`}
              >
                <div className="arch-diagnostic-meta">
                  <span className={`arch-pill arch-pill--diag-${diag.severity}`}>
                    {diag.severity}
                  </span>
                  <span className="arch-pill arch-pill--layer">{diag.adapter}</span>
                </div>
                {diag.path && (
                  <div className="arch-diagnostic-path" title={diag.path}>
                    {diag.path}
                  </div>
                )}
                <p className="arch-diagnostic-message">{diag.message}</p>
              </li>
            ))}
          </ul>
        )}
      </div>
    </aside>
  );
}
