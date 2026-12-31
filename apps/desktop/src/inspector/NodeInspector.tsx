import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import {
  getGitDiffHunk,
  getSourceSnippet,
  openInIde,
  type DiffMode,
  type EdgeDetail,
  type GitDiffHunk,
  type NodeDetails,
  type RuntimeSignals,
  type SourceSnippet,
} from '../api/tauri';
import type { DiffStatus } from '../graph/layout';
import { filterSymbols, groupSymbolsByKind, visibilityMarker } from '../graph/symbols';
import { buildEditorOpenCommand } from '../utils/shell';

type PeekMode = 'source' | 'diff';

export interface NodeInspectorProps {
  details: NodeDetails | null;
  loading: boolean;
  error: string | null;
  diffStatus: DiffStatus | null;
  diffActive?: boolean;
  diffBaseRef?: string | null;
  diffMode?: DiffMode;
  editorCommand?: string;
  impactActive?: boolean;
  impactDepth?: number;
  impactLoading?: boolean;
  activeMethodName?: string | null;
  onSelectMethod?: (nodeId: string, methodName: string) => void;
  onImpactDepthChange?: (depth: number) => void;
  onTriggerImpact?: (nodeId: string, label: string, depth: number) => void;
  onClearImpact?: () => void;
  flowLoading?: boolean;
  onTraceFlow?: (nodeId: string, label: string, depth: number) => void;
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

interface CollapsibleSectionProps {
  title: string;
  count?: number;
  defaultOpen?: boolean;
  className?: string;
  resetKey?: string | null;
  children: ReactNode;
}

function CollapsibleSection({
  title,
  count,
  defaultOpen = false,
  className,
  resetKey,
  children,
}: CollapsibleSectionProps) {
  const [open, setOpen] = useState(defaultOpen);
  const panelId = useId();
  const prevResetKeyRef = useRef(resetKey);

  useEffect(() => {
    if (prevResetKeyRef.current !== resetKey) {
      prevResetKeyRef.current = resetKey;
      setOpen(defaultOpen);
    }
  }, [resetKey, defaultOpen]);

  const sectionClass = className
    ? `arch-inspector-section ${className}`
    : 'arch-inspector-section';
  const heading = count !== undefined ? `${title} (${count})` : title;

  return (
    <section className={sectionClass}>
      <button
        type="button"
        className="arch-inspector-collapse-btn"
        aria-expanded={open}
        aria-controls={panelId}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span className="arch-inspector-section-title">{heading}</span>
        <span className="arch-inspector-collapse-chevron" aria-hidden="true">
          {open ? '▾' : '▸'}
        </span>
      </button>
      {open && (
        <div id={panelId} className="arch-inspector-collapse-body">
          {children}
        </div>
      )}
    </section>
  );
}

function formatEdgeMeta(edge: EdgeDetail): string {
  const parts = [edge.kind];
  if (edge.confidence === 'inferred') {
    parts.push('inferred');
  }
  if (edge.from_method) {
    parts.push(`method: ${edge.from_method}`);
  }
  if (edge.label) {
    parts.push(edge.label);
  }
  return parts.join(' · ');
}

function EdgeList({
  title,
  edges,
  resetKey,
  onSelectNeighbor,
}: {
  title: string;
  edges: EdgeDetail[];
  resetKey: string | null;
  onSelectNeighbor: (nodeId: string, clusterId: string) => void;
}) {
  return (
    <CollapsibleSection
      title={title}
      count={edges.length}
      defaultOpen={false}
      resetKey={resetKey}
    >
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
              <div className="arch-inspector-edge-meta arch-inspector-edge-meta--inline">
                {formatEdgeMeta(edge)}
              </div>
            </li>
          ))}
        </ul>
      )}
    </CollapsibleSection>
  );
}

function classifyDiffLine(line: string): string {
  if (line.startsWith('@@')) {
    return 'arch-peek-diff-line arch-peek-diff-hunk';
  }
  if (line.startsWith('+++') || line.startsWith('---') || line.startsWith('diff --git')) {
    return 'arch-peek-diff-line arch-peek-diff-meta';
  }
  if (line.startsWith('+')) {
    return 'arch-peek-diff-line arch-peek-diff-add';
  }
  if (line.startsWith('-')) {
    return 'arch-peek-diff-line arch-peek-diff-del';
  }
  return 'arch-peek-diff-line';
}

/** Right-hand sidebar displaying metadata, signals, edges, and copy actions for a selected node. */
export function NodeInspector({
  details,
  loading,
  error,
  diffStatus,
  diffActive = false,
  diffBaseRef = null,
  diffMode,
  editorCommand = 'code',
  impactActive = false,
  impactDepth = 3,
  impactLoading = false,
  activeMethodName = null,
  onSelectMethod,
  onImpactDepthChange,
  onTriggerImpact,
  onClearImpact,
  flowLoading = false,
  onTraceFlow,
  onClose,
  onSelectNeighbor,
  onCopyContext,
}: NodeInspectorProps) {
  const [feedback, setFeedback] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [copyingContext, setCopyingContext] = useState(false);
  const [openingIde, setOpeningIde] = useState(false);
  const [peekOpen, setPeekOpen] = useState(false);
  const [peekMode, setPeekMode] = useState<PeekMode>('source');
  const [peekLoading, setPeekLoading] = useState(false);
  const [peekError, setPeekError] = useState<string | null>(null);
  const [snippet, setSnippet] = useState<SourceSnippet | null>(null);
  const [diffHunk, setDiffHunk] = useState<GitDiffHunk | null>(null);
  const [symbolQuery, setSymbolQuery] = useState('');
  const feedbackTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const peekRequestIdRef = useRef(0);
  const peekOpenRef = useRef(false);
  peekOpenRef.current = peekOpen;

  const selectedNodeId = details?.node.id ?? null;
  const canShowDiff =
    diffActive && (diffStatus === 'added' || diffStatus === 'modified') && Boolean(details?.node.file);

  const clearFeedbackTimer = () => {
    if (feedbackTimerRef.current !== null) {
      clearTimeout(feedbackTimerRef.current);
      feedbackTimerRef.current = null;
    }
  };

  const showFeedback = (message: string) => {
    clearFeedbackTimer();
    setFeedback(message);
    feedbackTimerRef.current = setTimeout(() => {
      feedbackTimerRef.current = null;
      setFeedback(null);
    }, 3000);
  };

  const fetchPeekContent = async (mode: PeekMode, nodeDetails: NodeDetails | null) => {
    if (!nodeDetails?.node.file) {
      setSnippet(null);
      setDiffHunk(null);
      setPeekError(null);
      setPeekLoading(false);
      return;
    }
    const requestId = ++peekRequestIdRef.current;
    setPeekLoading(true);
    setPeekError(null);
    try {
      if (mode === 'diff') {
        const result =
          diffMode !== undefined
            ? await getGitDiffHunk(nodeDetails.node.file, diffBaseRef, diffMode)
            : await getGitDiffHunk(nodeDetails.node.file, diffBaseRef);
        if (requestId === peekRequestIdRef.current) {
          setDiffHunk(result);
        }
      } else {
        const result = await getSourceSnippet(nodeDetails.node.file, nodeDetails.node.line);
        if (requestId === peekRequestIdRef.current) {
          setSnippet(result);
        }
      }
    } catch (err) {
      if (requestId === peekRequestIdRef.current) {
        if (mode === 'diff') {
          setDiffHunk(null);
        } else {
          setSnippet(null);
        }
        setPeekError(err instanceof Error ? err.message : String(err));
      }
    } finally {
      if (requestId === peekRequestIdRef.current) {
        setPeekLoading(false);
      }
    }
  };

  useEffect(() => {
    clearFeedbackTimer();
    setFeedback(null);
    setActionError(null);
    peekRequestIdRef.current += 1;
    setSnippet(null);
    setDiffHunk(null);
    setPeekError(null);
    setPeekLoading(false);
    setSymbolQuery('');
    const nextMode: PeekMode =
      diffActive && (diffStatus === 'added' || diffStatus === 'modified') ? 'diff' : 'source';
    setPeekMode(nextMode);
    if (peekOpenRef.current && details?.node.file) {
      void fetchPeekContent(nextMode, details);
    }
  }, [selectedNodeId]);

  useEffect(() => {
    return () => {
      clearFeedbackTimer();
    };
  }, []);

  const handleCopyContext = async () => {
    if (!details) {
      return;
    }
    setCopyingContext(true);
    setActionError(null);
    clearFeedbackTimer();
    setFeedback(null);
    try {
      await onCopyContext(details.node.id);
      showFeedback('Context packet copied');
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setCopyingContext(false);
    }
  };

  const handleOpenInIde = async () => {
    if (!details?.node.file) {
      return;
    }
    setOpeningIde(true);
    setActionError(null);
    clearFeedbackTimer();
    setFeedback(null);
    try {
      await openInIde(details.node.file, details.node.line, editorCommand);
      showFeedback('Opened in editor');
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setOpeningIde(false);
    }
  };

  const handleCopyOpenCommand = async () => {
    if (!details?.abs_file) {
      return;
    }
    setActionError(null);
    clearFeedbackTimer();
    setFeedback(null);
    try {
      const cmd = buildEditorOpenCommand(details.abs_file, details.node.line, editorCommand);
      await writeText(cmd);
      showFeedback('Open command copied');
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleTogglePeek = () => {
    const nextOpen = !peekOpen;
    peekOpenRef.current = nextOpen;
    setPeekOpen(nextOpen);
    if (nextOpen && details?.node.file) {
      const targetMode: PeekMode = canShowDiff ? peekMode : 'source';
      if (!canShowDiff && peekMode === 'diff') {
        setPeekMode('source');
      }
      void fetchPeekContent(targetMode, details);
    }
  };

  const handleSelectPeekMode = (mode: PeekMode) => {
    setPeekMode(mode);
    if (peekOpen && details?.node.file) {
      void fetchPeekContent(mode, details);
    }
  };

  const signalItems = details ? formatSignalList(details.node.signals) : [];
  const allSymbols = details?.node.symbols ?? [];
  const filteredSymbols = filterSymbols(allSymbols, symbolQuery);
  const symbolGroups = groupSymbolsByKind(filteredSymbols);
  const fileLocation = details?.node.file
    ? `${details.node.file}${details.node.line !== null ? `:${details.node.line}` : ''}`
    : null;

  const metaParts: string[] = [];
  if (details) {
    metaParts.push(details.node.layer);
    if (details.node.domain) {
      metaParts.push(details.node.domain);
    }
    if (diffStatus) {
      metaParts.push(diffStatus);
    }
  }
  const hasSymbolQuery = symbolQuery.trim().length > 0;

  return (
    <aside className="arch-inspector" aria-label="Node inspector">
      <div className="arch-inspector-header">
        <div className="arch-inspector-title-group">
          <h2 className="arch-inspector-title" title={details?.node.id}>
            {details ? details.node.label : 'Node Inspector'}
          </h2>
          {details && (
            <p className="arch-inspector-meta-line">{metaParts.join(' · ')}</p>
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
        {loading && (
          <p className="arch-inspector-empty" aria-live="polite">
            Loading node details…
          </p>
        )}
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
              <div className="arch-inspector-actions">
                <button
                  type="button"
                  className="arch-btn arch-btn--primary"
                  onClick={() => void handleCopyContext()}
                  disabled={copyingContext}
                >
                  {copyingContext ? 'Copying…' : 'Copy Context Packet'}
                </button>
                <button
                  type="button"
                  className="arch-btn"
                  onClick={() => void handleOpenInIde()}
                  disabled={!details.node.file || openingIde}
                >
                  {openingIde ? 'Opening…' : 'Open in IDE'}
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
                      ? 'Computing…'
                      : impactActive
                        ? 'Exit Impact Mode'
                        : 'Impact Mode'}
                  </button>
                </div>
              )}
              {onTraceFlow && (
                <div className="arch-inspector-impact-row">
                  <button
                    type="button"
                    className="arch-btn"
                    disabled={flowLoading}
                    onClick={() => onTraceFlow(details.node.id, details.node.label, impactDepth)}
                  >
                    {flowLoading ? 'Tracing…' : 'Trace Downstream Flow'}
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

            {details.node.file && (
              <section className="arch-inspector-section arch-peek-section">
                <button
                  type="button"
                  className="arch-btn arch-peek-toggle"
                  aria-expanded={peekOpen}
                  aria-controls="arch-peek-drawer"
                  onClick={handleTogglePeek}
                >
                  <span>{canShowDiff ? 'Source / Diff Peek' : 'Source Peek'}</span>
                  <span aria-hidden="true">{peekOpen ? '▾' : '▸'}</span>
                </button>

                {peekOpen && (
                  <div id="arch-peek-drawer" className="arch-peek-drawer">
                    {canShowDiff && (
                      <div className="arch-peek-tabs" role="tablist" aria-label="Peek view mode">
                        <button
                          type="button"
                          role="tab"
                          aria-selected={peekMode === 'source'}
                          className={
                            peekMode === 'source' ? 'arch-btn arch-btn--active' : 'arch-btn'
                          }
                          onClick={() => handleSelectPeekMode('source')}
                        >
                          Source
                        </button>
                        <button
                          type="button"
                          role="tab"
                          aria-selected={peekMode === 'diff'}
                          className={
                            peekMode === 'diff' ? 'arch-btn arch-btn--active' : 'arch-btn'
                          }
                          onClick={() => handleSelectPeekMode('diff')}
                        >
                          Diff Hunk
                        </button>
                      </div>
                    )}

                    {peekLoading && (
                      <p className="arch-inspector-empty" aria-live="polite">
                        {peekMode === 'diff' ? 'Loading diff hunk…' : 'Loading source snippet…'}
                      </p>
                    )}

                    {peekError && (
                      <p className="arch-inspector-error" role="alert">
                        {peekError}
                      </p>
                    )}

                    {!peekLoading && !peekError && peekMode === 'source' && snippet && (
                      <div className="arch-peek-code-wrap">
                        <pre className="arch-peek-code">
                          <code>
                            {snippet.lines.map((entry) => {
                              const isFocus =
                                snippet.focus_line !== null &&
                                entry.line_number === snippet.focus_line;
                              return (
                                <span
                                  key={entry.line_number}
                                  className={
                                    isFocus
                                      ? 'arch-peek-line arch-peek-line--focus'
                                      : 'arch-peek-line'
                                  }
                                >
                                  <span className="arch-peek-lineno">{entry.line_number}</span>
                                  <span className="arch-peek-text">{entry.content}</span>
                                </span>
                              );
                            })}
                          </code>
                        </pre>
                        {snippet.truncated && (
                          <p className="arch-peek-meta">
                            {`Showing lines ${snippet.start_line}–${snippet.end_line} of ${snippet.total_lines}.`}
                          </p>
                        )}
                      </div>
                    )}

                    {!peekLoading && !peekError && peekMode === 'diff' && diffHunk && (
                      <div className="arch-peek-code-wrap">
                        {diffHunk.diff.length === 0 ? (
                          <p className="arch-inspector-empty">
                            {`No diff hunk available against ${diffHunk.base_ref}.`}
                          </p>
                        ) : (
                          <>
                            <pre className="arch-peek-code">
                              <code>
                                {diffHunk.diff.split('\n').map((line, idx) => (
                                  <span key={idx} className={classifyDiffLine(line)}>
                                    {line}
                                  </span>
                                ))}
                              </code>
                            </pre>
                            <p className="arch-peek-meta">
                              {`Diff vs ${diffHunk.base_ref}${diffHunk.truncated ? ' (truncated)' : ''}`}
                            </p>
                          </>
                        )}
                      </div>
                    )}
                  </div>
                )}
              </section>
            )}

            {signalItems.length > 0 && (
              <CollapsibleSection
                title="Runtime Signals"
                defaultOpen={true}
                resetKey={selectedNodeId}
              >
                <div className="arch-inspector-signals">
                  {signalItems.map((item) => (
                    <span key={item.key} className={`arch-pill arch-pill--signal-${item.key}`}>
                      {item.label}
                    </span>
                  ))}
                </div>
              </CollapsibleSection>
            )}

            {allSymbols.length > 0 && (
              <CollapsibleSection
                title={
                  hasSymbolQuery
                    ? `Symbol Outline (${filteredSymbols.length} of ${allSymbols.length})`
                    : 'Symbol Outline'
                }
                count={hasSymbolQuery ? undefined : allSymbols.length}
                defaultOpen={false}
                className="arch-symbol-outline"
                resetKey={selectedNodeId}
              >
                <input
                  type="search"
                  className="arch-symbol-search"
                  aria-label="Filter symbols"
                  placeholder="Filter symbols…"
                  spellCheck={false}
                  autoComplete="off"
                  value={symbolQuery}
                  onChange={(event) => setSymbolQuery(event.target.value)}
                />
                {symbolGroups.length === 0 ? (
                  <p className="arch-inspector-empty">No matching symbols</p>
                ) : (
                  <div className="arch-symbol-groups">
                    {symbolGroups.map((group) => (
                      <div key={group.kind} className="arch-symbol-group">
                        <div className="arch-symbol-group-label">{group.label}</div>
                        <ul className="arch-symbol-list">
                          {group.items.map((sym, index) => {
                            const marker = visibilityMarker(sym.visibility);
                            const isActive = activeMethodName === sym.name;
                            const isHighlightable = Boolean(onSelectMethod);
                            return (
                              <li
                                key={`${sym.kind}-${sym.name}-${sym.line}-${index}`}
                                className={
                                  isActive
                                    ? 'arch-symbol-item arch-symbol-item--active'
                                    : 'arch-symbol-item'
                                }
                              >
                                <div className="arch-symbol-row">
                                  <span
                                    className={`arch-symbol-vis arch-symbol-vis--${sym.visibility ?? 'public'}`}
                                    title={marker.label}
                                  >
                                    <span aria-hidden="true">{marker.symbol}</span>
                                    <span className="sr-only">{`${marker.label} `}</span>
                                  </span>
                                  {isHighlightable ? (
                                    <button
                                      type="button"
                                      className="arch-symbol-name-btn"
                                      aria-pressed={isActive}
                                      onClick={() => onSelectMethod?.(details.node.id, sym.name)}
                                    >
                                      {sym.name}
                                    </button>
                                  ) : (
                                    <span className="arch-symbol-name">{sym.name}</span>
                                  )}
                                  <span className="arch-symbol-line">{`L${sym.line}`}</span>
                                </div>
                                {sym.signature && (
                                  <div className="arch-symbol-signature" title={sym.signature}>
                                    {sym.signature}
                                  </div>
                                )}
                              </li>
                            );
                          })}
                        </ul>
                      </div>
                    ))}
                  </div>
                )}
              </CollapsibleSection>
            )}

            <EdgeList
              title="Incoming Edges"
              edges={details.incoming}
              resetKey={selectedNodeId}
              onSelectNeighbor={onSelectNeighbor}
            />
            <EdgeList
              title="Outgoing Edges"
              edges={details.outgoing}
              resetKey={selectedNodeId}
              onSelectNeighbor={onSelectNeighbor}
            />
          </>
        )}
      </div>
    </aside>
  );
}
