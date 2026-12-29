import { useEffect, useState } from 'react';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import type { EdgeDetail, NodeDetails, RuntimeSignals } from '../api/tauri';
import type { DiffStatus } from '../graph/layout';
import { buildEditorOpenCommand, EDITOR_OPTIONS } from '../utils/shell';

export interface NodeInspectorProps {
  details: NodeDetails | null;
  loading: boolean;
  error: string | null;
  diffStatus: DiffStatus | null;
  editorCommand?: string;
  onEditorCommandChange?: (command: string) => void;
  impactActive?: boolean;
  impactDepth?: number;
  impactLoading?: boolean;
  onImpactDepthChange?: (depth: number) => void;
  onTriggerImpact?: (nodeId: string, label: string, depth: number) => void;
  onClearImpact?: () => void;
  onClose: () => void;
  onSelectNeighbor: (nodeId: string, clusterId: string) => void;
  onCopyContext: (nodeId: string) => Promise<void>;
}

function formatSignalList(signals: RuntimeSignals): Array<{ key: string; label: string }> {
  const items: Array<{ key: string; label: string }> = [];
  if (signals.has_lifecycle_hook) {
    items.push({ key: 'lifecycle', label: 'lifecycle hook' });
  }
  if (signals.uses_transaction) {
    items.push({ key: 'tx', label: 'transaction' });
  }
  if (signals.uses_row_lock) {
    items.push({ key: 'lock', label: 'row lock' });
  }
  if (signals.uses_after_commit) {
    items.push({ key: 'after-commit', label: 'after-commit' });
  }
  for (const [namespace, entries] of Object.entries(signals.extensions ?? {})) {
    for (const [key, value] of Object.entries(entries)) {
      items.push({
        key: `ext-${namespace}-${key}`,
        label: `${namespace}.${key}=${JSON.stringify(value)}`,
      });
    }
  }
  return items;
}

function EdgeList({
  title,
  edges,
  onSelectNeighbor,
}: {
  title: string;
  edges: EdgeDetail[];
  onSelectNeighbor: (nodeId: string, clusterId: string) => void;
}) {
  return (
    <section className="arch-inspector-section">
      <h3 className="arch-inspector-section-title">{`${title} (${edges.length})`}</h3>
      {edges.length === 0 ? (
        <p className="arch-inspector-empty">None</p>
      ) : (
        <ul className="arch-inspector-edge-list">
          {edges.map((edge, index) => (
            <li
              key={`${edge.from}-${edge.to}-${edge.kind}-${edge.from_method ?? ''}-${index}`}
              className="arch-inspector-edge-item"
            >
              <button
                type="button"
                className="arch-inspector-neighbor-btn"
                onClick={() => onSelectNeighbor(edge.other_id, edge.other_cluster_id)}
              >
                <span className="arch-badge arch-badge--layer">{edge.other_layer}</span>
                <span className="arch-inspector-neighbor-label" title={edge.other_id}>
                  {edge.other_label}
                </span>
              </button>
              <div className="arch-inspector-edge-meta">
                <span className="arch-pill arch-pill--layer">{edge.kind}</span>
                {edge.confidence === 'inferred' && (
                  <span className="arch-pill arch-pill--muted">inferred</span>
                )}
                {edge.from_method && (
                  <span className="arch-pill arch-pill--muted">{`method: ${edge.from_method}`}</span>
                )}
                {edge.label && (
                  <span className="arch-pill arch-pill--muted">{edge.label}</span>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** Right-hand sidebar displaying metadata, signals, edges, and copy actions for a selected node. */
export function NodeInspector({
  details,
  loading,
  error,
  diffStatus,
  editorCommand = 'code',
  onEditorCommandChange,
  impactActive = false,
  impactDepth = 3,
  impactLoading = false,
  onImpactDepthChange,
  onTriggerImpact,
  onClearImpact,
  onClose,
  onSelectNeighbor,
  onCopyContext,
}: NodeInspectorProps) {
  const [feedback, setFeedback] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [copyingContext, setCopyingContext] = useState(false);

  const isPreset = EDITOR_OPTIONS.some((option) => option.id === editorCommand);
  const selectValue = isPreset ? editorCommand : 'custom';

  const selectedNodeId = details?.node.id ?? null;

  useEffect(() => {
    setFeedback(null);
    setActionError(null);
  }, [selectedNodeId]);

  const handleCopyContext = async () => {
    if (!details) {
      return;
    }
    setCopyingContext(true);
    setActionError(null);
    setFeedback(null);
    try {
      await onCopyContext(details.node.id);
      setFeedback('Context packet copied');
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setCopyingContext(false);
    }
  };

  const handleCopyOpenCommand = async () => {
    if (!details?.abs_file) {
      return;
    }
    setActionError(null);
    setFeedback(null);
    try {
      const cmd = buildEditorOpenCommand(details.abs_file, details.node.line, editorCommand);
      await writeText(cmd);
      setFeedback('Open command copied');
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    }
  };

  const signalItems = details ? formatSignalList(details.node.signals) : [];
  const fileLocation = details?.node.file
    ? `${details.node.file}${details.node.line !== null ? `:${details.node.line}` : ''}`
    : null;

  return (
    <aside className="arch-inspector" aria-label="Node inspector">
      <div className="arch-inspector-header">
        <div className="arch-inspector-title-group">
          <h2 className="arch-inspector-title" title={details?.node.id}>
            {details ? details.node.label : 'Node Inspector'}
          </h2>
          {details && (
            <div className="arch-inspector-badges">
              <span className="arch-badge arch-badge--layer">{details.node.layer}</span>
              {details.node.domain && (
                <span className="arch-badge arch-badge--kind-domain">{details.node.domain}</span>
              )}
              {diffStatus && (
                <span className={`arch-pill arch-pill--diff-${diffStatus}`}>{diffStatus}</span>
              )}
            </div>
          )}
        </div>
        <button
          type="button"
          className="arch-btn arch-inspector-close"
          aria-label="Close inspector"
          onClick={onClose}
        >
          Close
        </button>
      </div>

      <div className="arch-inspector-body">
        {loading && <p className="arch-inspector-empty">Loading node details...</p>}
        {error && (
          <div className="arch-banner arch-banner--error" role="alert">
            <span className="arch-banner-text">{error}</span>
          </div>
        )}

        {details && !loading && (
          <>
            <section className="arch-inspector-section">
              <h3 className="arch-inspector-section-title">Location</h3>
              <p className="arch-inspector-file">{fileLocation ?? 'No source file recorded'}</p>
              {onEditorCommandChange && (
                <div className="arch-editor-row">
                  <label className="arch-editor-label" htmlFor="arch-editor-select">
                    Editor
                  </label>
                  <select
                    id="arch-editor-select"
                    className="arch-editor-select"
                    value={selectValue}
                    onChange={(event) => {
                      const next = event.target.value;
                      if (next === 'custom') {
                        onEditorCommandChange(isPreset ? 'nvim +{line} {file}' : editorCommand);
                      } else {
                        onEditorCommandChange(next);
                      }
                    }}
                  >
                    {EDITOR_OPTIONS.map((option) => (
                      <option key={option.id} value={option.id}>
                        {option.label}
                      </option>
                    ))}
                    <option value="custom">Custom command...</option>
                  </select>
                  {selectValue === 'custom' && (
                    <input
                      type="text"
                      className="arch-editor-custom-input"
                      aria-label="Custom editor command or template"
                      placeholder="nvim +{line} {file}"
                      value={editorCommand}
                      onChange={(event) => onEditorCommandChange(event.target.value)}
                    />
                  )}
                </div>
              )}
              <div className="arch-inspector-actions">
                <button
                  type="button"
                  className="arch-btn arch-btn--primary"
                  onClick={() => void handleCopyContext()}
                  disabled={copyingContext}
                >
                  {copyingContext ? 'Copying...' : 'Copy Context Packet'}
                </button>
                <button
                  type="button"
                  className="arch-btn"
                  onClick={() => void handleCopyOpenCommand()}
                  disabled={!details.abs_file}
                >
                  Copy Open Command
                </button>
              </div>
              {onTriggerImpact && (
                <div className="arch-inspector-impact-row">
                  <label className="arch-editor-label" htmlFor="arch-impact-depth-select">
                    Impact depth
                  </label>
                  <select
                    id="arch-impact-depth-select"
                    className="arch-editor-select arch-impact-depth-select"
                    aria-label="Impact traversal depth"
                    value={impactDepth}
                    onChange={(event) => {
                      const next = Number.parseInt(event.target.value, 10);
                      if (Number.isFinite(next)) {
                        onImpactDepthChange?.(next);
                      }
                    }}
                  >
                    {[1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map((depth) => (
                      <option key={depth} value={depth}>
                        {`${depth} ${depth === 1 ? 'hop' : 'hops'}`}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className={impactActive ? 'arch-btn arch-btn--active' : 'arch-btn'}
                    disabled={impactLoading}
                    onClick={() => {
                      if (impactActive && onClearImpact) {
                        onClearImpact();
                      } else {
                        onTriggerImpact(details.node.id, details.node.label, impactDepth);
                      }
                    }}
                  >
                    {impactLoading
                      ? 'Computing...'
                      : impactActive
                        ? 'Exit Impact Mode'
                        : 'Impact Mode'}
                  </button>
                </div>
              )}
              {feedback && (
                <p className="arch-inspector-feedback" role="status">
                  {feedback}
                </p>
              )}
              {actionError && (
                <p className="arch-inspector-error" role="alert">
                  {actionError}
                </p>
              )}
            </section>

            <section className="arch-inspector-section">
              <h3 className="arch-inspector-section-title">Runtime Signals</h3>
              {signalItems.length === 0 ? (
                <p className="arch-inspector-empty">None detected</p>
              ) : (
                <div className="arch-inspector-signals">
                  {signalItems.map((item) => (
                    <span key={item.key} className={`arch-pill arch-pill--signal-${item.key}`}>
                      {item.label}
                    </span>
                  ))}
                </div>
              )}
            </section>

            <EdgeList
              title="Incoming Edges"
              edges={details.incoming}
              onSelectNeighbor={onSelectNeighbor}
            />
            <EdgeList
              title="Outgoing Edges"
              edges={details.outgoing}
              onSelectNeighbor={onSelectNeighbor}
            />
          </>
        )}
      </div>
    </aside>
  );
}
