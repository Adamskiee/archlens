import { useState } from 'react';
import type { StructuralAlert, StructuralDiffResponse } from '../api/tauri';
import { formatSignalLabel } from '../graph/structuralDiff';
import { getStructuralAlertMeta } from '../utils/descriptions';
import { HelpTooltip } from './HelpTooltip';

export type StructuralAlertTab =
  | 'all'
  | 'lost_signal'
  | 'new_cycle'
  | 'cross_domain_edge'
  | 'edges';

export interface StructuralDiffAlertsProps {
  data: StructuralDiffResponse | null;
  loading?: boolean;
  error?: string | null;
  onFocusNode?: (nodeId: string) => void;
}

function alertKindBadge(kind: StructuralAlert['kind']): { label: string; className: string } {
  switch (kind) {
    case 'lost_signal':
      return { label: 'Lost Signal', className: 'arch-pill arch-pill--diag-error' };
    case 'new_cycle':
      return { label: 'New Cycle', className: 'arch-pill arch-pill--cycle' };
    case 'cross_domain_edge':
      return { label: 'Cross-Domain', className: 'arch-pill arch-pill--cross-domain' };
  }
}

/**
 * Collapsible review bar surfacing structural diff alerts (lost runtime safety
 * signals, newly introduced cycles, cross-domain coupling) and added/removed edges.
 */
export function StructuralDiffAlerts({
  data,
  loading = false,
  error = null,
  onFocusNode,
}: StructuralDiffAlertsProps) {
  const [expanded, setExpanded] = useState(false);
  const [activeTab, setActiveTab] = useState<StructuralAlertTab>('all');

  if (loading && !data) {
    return (
      <div className="arch-structural-bar" role="status" aria-live="polite">
        <span className="arch-structural-status">Computing structural diff alerts…</span>
      </div>
    );
  }

  if (error && !data) {
    return (
      <div className="arch-structural-bar arch-structural-bar--error" role="status">
        <span className="arch-structural-status">{`Structural diff unavailable: ${error}`}</span>
      </div>
    );
  }

  if (!data) {
    return null;
  }

  const { alert_counts: counts, diff, alerts, base_ref: baseRef } = data;
  const addedEdges = diff.edges.added;
  const removedEdges = diff.edges.removed;
  const hasAnything = counts.total > 0 || addedEdges.length > 0 || removedEdges.length > 0;

  if (!hasAnything) {
    return (
      <div className="arch-structural-bar arch-structural-bar--clean" role="status">
        <span className="arch-pill arch-pill--diff-added">Clean</span>
        <span className="arch-structural-status">
          {`No structural regressions or edge changes vs ${baseRef}`}
        </span>
      </div>
    );
  }

  const visibleAlerts =
    activeTab === 'all'
      ? alerts
      : activeTab === 'edges'
        ? []
        : alerts.filter((alert) => alert.kind === activeTab);
  const showEdges = activeTab === 'all' || activeTab === 'edges';
  const activeMeta = getStructuralAlertMeta(activeTab);

  return (
    <section className="arch-structural-bar" aria-label="Structural diff review alerts">
      <button
        type="button"
        className="arch-structural-toggle"
        aria-expanded={expanded}
        onClick={() => setExpanded((prev) => !prev)}
      >
        <span className="arch-structural-title">{`Structural Alerts vs ${baseRef}`}</span>
        <span className="arch-structural-pills">
          {counts.lost_signals > 0 && (
            <span className="arch-pill arch-pill--diag-error">
              {`${counts.lost_signals} lost ${counts.lost_signals === 1 ? 'signal' : 'signals'}`}
            </span>
          )}
          {counts.new_cycles > 0 && (
            <span className="arch-pill arch-pill--cycle">
              {`${counts.new_cycles} new ${counts.new_cycles === 1 ? 'cycle' : 'cycles'}`}
            </span>
          )}
          {counts.cross_domain_edges > 0 && (
            <span className="arch-pill arch-pill--cross-domain">
              {`${counts.cross_domain_edges} cross-domain`}
            </span>
          )}
          {(addedEdges.length > 0 || removedEdges.length > 0) && (
            <span className="arch-pill arch-pill--muted">
              {`+${addedEdges.length} / −${removedEdges.length} edges`}
            </span>
          )}
        </span>
        <span className="arch-removed-chevron">{expanded ? 'Hide' : 'Show'}</span>
      </button>

      {expanded && (
        <div className="arch-structural-body">
          <div className="arch-structural-tabs" role="group" aria-label="Filter structural alerts">
            {(
              [
                ['all', `All (${counts.total})`],
                ['lost_signal', `Lost Signals (${counts.lost_signals})`],
                ['new_cycle', `Cycles (${counts.new_cycles})`],
                ['cross_domain_edge', `Cross-Domain (${counts.cross_domain_edges})`],
                ['edges', `Edges (+${addedEdges.length}/−${removedEdges.length})`],
              ] as const
            ).map(([tab, label]) => {
              const meta = getStructuralAlertMeta(tab);
              return (
                <HelpTooltip key={tab} description={`${meta.summary} ${meta.whyItMatters}`}>
                  <button
                    type="button"
                    className={
                      activeTab === tab
                        ? 'arch-pill arch-pill--muted arch-pill--filter-active'
                        : 'arch-pill arch-pill--muted'
                    }
                    aria-pressed={activeTab === tab}
                    onClick={() => setActiveTab(tab)}
                  >
                    {label}
                  </button>
                </HelpTooltip>
              );
            })}
          </div>

          <p className="arch-structural-tab-desc">{`${activeMeta.summary} ${activeMeta.whyItMatters}`}</p>

          {visibleAlerts.length > 0 && (
            <ul className="arch-structural-list">
              {visibleAlerts.map((alert) => {
                const badge = alertKindBadge(alert.kind);
                const alertMeta = getStructuralAlertMeta(alert.kind);
                return (
                  <li
                    key={alert.id}
                    className={`arch-structural-item arch-structural-item--${alert.severity}`}
                  >
                    <div className="arch-structural-item-header">
                      <HelpTooltip description={`${alertMeta.summary} ${alertMeta.whyItMatters}`}>
                        <span className={badge.className} tabIndex={0}>
                          {badge.label}
                        </span>
                      </HelpTooltip>
                      <span className="arch-structural-item-title">{alert.title}</span>
                      {alert.signal_field && (
                        <span className="arch-pill arch-pill--muted">
                          {formatSignalLabel(alert.signal_field)}
                        </span>
                      )}
                    </div>
                    <p className="arch-structural-item-msg">{alert.message}</p>
                    {alert.node_ids && alert.node_ids.length > 0 && onFocusNode && (
                      <div className="arch-structural-node-links">
                        {alert.node_ids.map((nodeId) => (
                          <button
                            key={nodeId}
                            type="button"
                            className="arch-structural-node-btn"
                            onClick={() => onFocusNode(nodeId)}
                          >
                            {nodeId}
                          </button>
                        ))}
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          )}

          {showEdges && (addedEdges.length > 0 || removedEdges.length > 0) && (
            <div className="arch-structural-edges">
              {removedEdges.length > 0 && (
                <div className="arch-structural-edge-group">
                  <div className="arch-structural-edge-heading">
                    {`Severed / Removed Edges (${removedEdges.length})`}
                  </div>
                  <ul className="arch-structural-edge-list">
                    {removedEdges.map((edge, idx) => (
                      <li
                        key={`rem-${edge.from}-${edge.to}-${edge.kind}-${idx}`}
                        className="arch-structural-edge-item arch-structural-edge-item--removed"
                      >
                        {`− ${edge.from} —${edge.kind}→ ${edge.to}`}
                      </li>
                    ))}
                  </ul>
                </div>
              )}

              {addedEdges.length > 0 && (
                <div className="arch-structural-edge-group">
                  <div className="arch-structural-edge-heading">
                    {`Added Edges (${addedEdges.length})`}
                  </div>
                  <ul className="arch-structural-edge-list">
                    {addedEdges.map((edge, idx) => (
                      <li
                        key={`add-${edge.from}-${edge.to}-${edge.kind}-${idx}`}
                        className="arch-structural-edge-item arch-structural-edge-item--added"
                      >
                        {`+ ${edge.from} —${edge.kind}→ ${edge.to}`}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
}
