import { useCallback, useEffect, useRef, useState } from 'react';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import {
  getPrReviewMarkdown,
  listGitHubPrs,
  loadGitHubPrReview,
  postGitHubPrComment,
  type PrReviewResult,
  type PullRequestSummary,
  type StructuralDiffResponse,
} from '../api/tauri';
import { RemovedFilesBar } from './RemovedFilesBar';
import { StructuralDiffAlerts } from './StructuralDiffAlerts';

export interface PrReviewPanelProps {
  projectLoaded: boolean;
  activePrReview: PrReviewResult | null;
  onLoadPrReview: (result: PrReviewResult) => void;
  onExitPrReview: () => void;
  onSelectNode?: (nodeId: string) => void;
}

function formatError(err: unknown): string {
  if (err instanceof Error) {
    return err.message;
  }
  if (typeof err === 'string') {
    return err;
  }
  return 'An unexpected error occurred.';
}

function toStructuralDiffResponse(result: PrReviewResult): StructuralDiffResponse {
  return {
    base_ref: result.pr.base_ref,
    diff_mode: 'merge_base',
    merge_base: result.merge_base,
    diff: result.diff,
    alerts: result.alerts,
    alert_counts: result.alert_counts,
    base_diagnostics: result.base_diagnostics,
  };
}

/**
 * Sidebar/drawer panel for browsing open GitHub pull requests, loading an
 * architecture diff review onto the canvas, copying Markdown summaries, and
 * posting confirmed review comments via the `gh` CLI.
 */
export function PrReviewPanel({
  projectLoaded,
  activePrReview,
  onLoadPrReview,
  onExitPrReview,
  onSelectNode,
}: PrReviewPanelProps) {
  const [prs, setPrs] = useState<PullRequestSummary[]>([]);
  const [loadingList, setLoadingList] = useState(false);
  const [listError, setListError] = useState<string | null>(null);
  const [loadingPrNumber, setLoadingPrNumber] = useState<number | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [copyStatus, setCopyStatus] = useState<'idle' | 'copying' | 'copied' | 'error'>('idle');
  const [actionError, setActionError] = useState<string | null>(null);

  const [previewOpen, setPreviewOpen] = useState(false);
  const [previewBody, setPreviewBody] = useState('');
  const [previewLoading, setPreviewLoading] = useState(false);
  const [posting, setPosting] = useState(false);
  const [commentUrl, setCommentUrl] = useState<string | null>(null);

  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const fetchPrList = useCallback(async () => {
    setLoadingList(true);
    setListError(null);
    try {
      const items = await listGitHubPrs();
      setPrs(items);
    } catch (err) {
      setListError(formatError(err));
    } finally {
      setLoadingList(false);
    }
  }, []);

  useEffect(() => {
    if (!projectLoaded || activePrReview) {
      return;
    }
    void fetchPrList();
  }, [projectLoaded, activePrReview, fetchPrList]);

  useEffect(() => {
    setCopyStatus('idle');
    setActionError(null);
    setPreviewOpen(false);
    setPreviewBody('');
    setCommentUrl(null);
    setLoadError(null);
  }, [activePrReview?.pr.number]);

  const handleSelectPr = useCallback(
    async (prNumber: number) => {
      setLoadingPrNumber(prNumber);
      setLoadError(null);
      try {
        const result = await loadGitHubPrReview(prNumber);
        onLoadPrReview(result);
      } catch (err) {
        setLoadError(formatError(err));
      } finally {
        setLoadingPrNumber(null);
      }
    },
    [onLoadPrReview],
  );

  const handleCopyMarkdown = useCallback(async () => {
    if (!activePrReview) {
      return;
    }
    setCopyStatus('copying');
    setActionError(null);
    try {
      const markdown = await getPrReviewMarkdown(activePrReview.pr.number);
      await writeText(markdown);
      setCopyStatus('copied');
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = setTimeout(() => {
        setCopyStatus('idle');
      }, 2500);
    } catch (err) {
      setCopyStatus('error');
      setActionError(formatError(err));
    }
  }, [activePrReview]);

  const handleOpenPostPreview = useCallback(async () => {
    if (!activePrReview) {
      return;
    }
    setPreviewLoading(true);
    setActionError(null);
    setCommentUrl(null);
    try {
      const markdown = await getPrReviewMarkdown(activePrReview.pr.number);
      setPreviewBody(markdown);
      setPreviewOpen(true);
    } catch (err) {
      setActionError(formatError(err));
    } finally {
      setPreviewLoading(false);
    }
  }, [activePrReview]);

  const handleCancelPreview = useCallback(() => {
    setPreviewOpen(false);
    setActionError(null);
  }, []);

  const handleConfirmPost = useCallback(async () => {
    if (!activePrReview || posting) {
      return;
    }
    setPosting(true);
    setActionError(null);
    try {
      const url = await postGitHubPrComment(activePrReview.pr.number, previewBody);
      setCommentUrl(url);
      setPreviewOpen(false);
    } catch (err) {
      setActionError(formatError(err));
    } finally {
      setPosting(false);
    }
  }, [activePrReview, posting, previewBody]);

  if (!projectLoaded) {
    return (
      <section className="arch-sidebar-section" aria-label="GitHub PR Review">
        <p className="arch-sidebar-empty">Open a project folder first to review GitHub pull requests.</p>
      </section>
    );
  }

  if (activePrReview) {
    const { pr, overlay } = activePrReview;
    const addedCount = overlay.summary.added_nodes;
    const modifiedCount = overlay.summary.modified_nodes;
    const deletedCount =
      overlay.summary.deleted_nodes ??
      overlay.deleted_node_ids?.length ??
      activePrReview.diff.summary.removed_nodes;
    const impactedCount = overlay.summary.impacted_nodes;

    return (
      <section className="arch-sidebar-section" aria-label="Active PR Review">
        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            gap: '6px',
            paddingBottom: '8px',
            borderBottom: '1px solid var(--border-subtle)',
          }}
        >
          <div style={{ display: 'flex', alignItems: 'flex-start', justifyContent: 'space-between', gap: '8px' }}>
            <div style={{ minWidth: 0 }}>
              <div style={{ fontSize: '12px', fontWeight: 700, color: 'var(--text-primary)' }}>
                {`#${pr.number} ${pr.title}`}
              </div>
              <div style={{ fontSize: '11px', color: 'var(--text-muted)', marginTop: '2px' }}>
                {`${pr.head_ref} -> ${pr.base_ref}`}
              </div>
            </div>
            <button
              type="button"
              className="arch-btn"
              onClick={onExitPrReview}
              style={{ flexShrink: 0 }}
            >
              Exit PR Review
            </button>
          </div>

          <div className="arch-sidebar-row" aria-label="PR diff summary counts">
            <span className="arch-pill arch-pill--diff-added">{`+${addedCount} added`}</span>
            <span className="arch-pill arch-pill--diff-modified">{`~${modifiedCount} modified`}</span>
            <span className="arch-pill arch-pill--diag-error">{`−${deletedCount} deleted`}</span>
            <span className="arch-pill arch-pill--diff-impacted">{`!${impactedCount} impacted`}</span>
          </div>
        </div>

        {overlay.removed_files.length > 0 && (
          <RemovedFilesBar
            baseRef={pr.base_ref}
            removedFiles={overlay.removed_files}
          />
        )}

        <StructuralDiffAlerts
          data={toStructuralDiffResponse(activePrReview)}
          onFocusNode={onSelectNode}
        />

        <div className="arch-sidebar-row">
          <button
            type="button"
            className={copyStatus === 'copied' ? 'arch-btn arch-btn--active' : 'arch-btn'}
            onClick={() => void handleCopyMarkdown()}
            disabled={copyStatus === 'copying'}
          >
            {copyStatus === 'copied'
              ? 'Copied!'
              : copyStatus === 'copying'
                ? 'Copying…'
                : 'Copy Markdown'}
          </button>
          <button
            type="button"
            className="arch-btn"
            onClick={() => void handleOpenPostPreview()}
            disabled={previewLoading || posting}
          >
            {previewLoading ? 'Loading preview…' : 'Post Comment to PR…'}
          </button>
        </div>

        {actionError && (
          <div className="arch-banner arch-banner--error" role="alert">
            <span className="arch-banner-text">{actionError}</span>
          </div>
        )}

        {commentUrl && (
          <div className="arch-banner arch-banner--mode" role="status" aria-live="polite">
            <span className="arch-banner-text">
              {'Comment posted: '}
              <a href={commentUrl} target="_blank" rel="noreferrer">
                {commentUrl}
              </a>
            </span>
          </div>
        )}

        {previewOpen && (
          <div
            style={{
              display: 'flex',
              flexDirection: 'column',
              gap: '6px',
              padding: '8px',
              border: '1px solid var(--border-subtle)',
              borderRadius: '6px',
              background: 'var(--bg-elevated)',
            }}
            aria-label="PR comment preview"
          >
            <div style={{ fontSize: '11px', fontWeight: 600, color: 'var(--text-secondary)' }}>
              {`Preview comment for PR #${pr.number}`}
            </div>
            <textarea
              aria-label="PR comment Markdown body"
              value={previewBody}
              onChange={(event) => setPreviewBody(event.target.value)}
              rows={8}
              style={{
                width: '100%',
                resize: 'vertical',
                fontFamily: 'var(--font-mono, monospace)',
                fontSize: '11px',
                padding: '6px',
                borderRadius: '4px',
                border: '1px solid var(--border-subtle)',
                background: 'var(--bg-surface)',
                color: 'var(--text-primary)',
                boxSizing: 'border-box',
              }}
            />
            <div className="arch-sidebar-row" style={{ justifyContent: 'flex-end' }}>
              <button
                type="button"
                className="arch-btn"
                onClick={handleCancelPreview}
                disabled={posting}
              >
                Cancel
              </button>
              <button
                type="button"
                className="arch-btn arch-btn--primary"
                onClick={() => void handleConfirmPost()}
                disabled={posting || !previewBody.trim()}
              >
                {posting ? 'Posting…' : 'Confirm Post'}
              </button>
            </div>
          </div>
        )}
      </section>
    );
  }

  return (
    <section className="arch-sidebar-section" aria-label="Open GitHub pull requests">
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
        <h3 className="arch-sidebar-section-title">Open Pull Requests</h3>
        <button
          type="button"
          className="arch-btn"
          onClick={() => void fetchPrList()}
          disabled={loadingList || loadingPrNumber !== null}
        >
          Refresh
        </button>
      </div>

      {loadError && (
        <div className="arch-banner arch-banner--error" role="alert">
          <span className="arch-banner-text">{loadError}</span>
        </div>
      )}

      {loadingList && (
        <p className="arch-sidebar-empty" role="status" aria-live="polite">
          Loading open pull requests...
        </p>
      )}

      {!loadingList && listError && (
        <div className="arch-banner arch-banner--error" role="alert" style={{ flexDirection: 'column', alignItems: 'flex-start', gap: '6px' }}>
          <span className="arch-banner-text">{listError}</span>
          <button
            type="button"
            className="arch-btn"
            onClick={() => void fetchPrList()}
          >
            Retry
          </button>
        </div>
      )}

      {!loadingList && !listError && prs.length === 0 && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '8px', alignItems: 'flex-start' }}>
          <p className="arch-sidebar-empty">No open pull requests</p>
          <button
            type="button"
            className="arch-btn"
            onClick={() => void fetchPrList()}
          >
            Refresh
          </button>
        </div>
      )}

      {!loadingList && !listError && prs.length > 0 && (
        <ul className="arch-sidebar-list">
          {prs.map((pr) => {
            const isLoadingThis = loadingPrNumber === pr.number;
            return (
              <li key={pr.number}>
                <button
                  type="button"
                  className={
                    isLoadingThis
                      ? 'arch-sidebar-item-btn arch-sidebar-item-btn--active'
                      : 'arch-sidebar-item-btn'
                  }
                  onClick={() => void handleSelectPr(pr.number)}
                  disabled={loadingPrNumber !== null}
                  style={{ flexDirection: 'column', alignItems: 'flex-start', gap: '3px' }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px', width: '100%' }}>
                    <span style={{ fontWeight: 700, color: 'var(--text-muted)', flexShrink: 0 }}>
                      {`#${pr.number}`}
                    </span>
                    <span
                      style={{
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                        flex: '1 1 auto',
                      }}
                    >
                      {pr.title}
                    </span>
                    {pr.is_draft && (
                      <span className="arch-pill arch-pill--muted" style={{ flexShrink: 0 }}>
                        Draft
                      </span>
                    )}
                  </div>
                  <div style={{ fontSize: '11px', color: 'var(--text-muted)', width: '100%' }}>
                    {`${pr.author || 'unknown'} · ${pr.head_ref} -> ${pr.base_ref}`}
                  </div>
                  {isLoadingThis && (
                    <div style={{ fontSize: '11px', color: 'var(--text-secondary)' }} role="status">
                      Loading PR review…
                    </div>
                  )}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
