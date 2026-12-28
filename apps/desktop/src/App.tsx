import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import {
  getClusteredGraph,
  getContextMarkdown,
  getGitDiffOverlay,
  getNodeDetails,
  openProject,
  type ClusteredGraphView,
  type GitDiffOverlay,
  type NodeDetails,
  type ProjectSummary,
} from './api/tauri';
import { Canvas } from './graph/Canvas';
import {
  applyVisualDecorations,
  layoutClusteredGraph,
  type DiffStatus,
  type GraphLayoutResult,
} from './graph/layout';
import { NodeInspector } from './inspector/NodeInspector';

const MAX_EXPAND_ALL_NODES = 250;

function formatError(err: unknown): string {
  if (err instanceof Error) {
    return err.message;
  }
  if (typeof err === 'string') {
    return err;
  }
  return 'An unexpected error occurred.';
}

function getPathBasename(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, '');
  const parts = trimmed.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

function getNodeDiffStatus(overlay: GitDiffOverlay | null, nodeId: string | null): DiffStatus | null {
  if (!overlay || !nodeId) {
    return null;
  }
  if (overlay.added_node_ids.includes(nodeId)) {
    return 'added';
  }
  if (overlay.modified_node_ids.includes(nodeId)) {
    return 'modified';
  }
  if (overlay.impacted_node_ids.includes(nodeId)) {
    return 'impacted';
  }
  return null;
}

export function App() {
  const [projectSummary, setProjectSummary] = useState<ProjectSummary | null>(null);
  const [graphView, setGraphView] = useState<ClusteredGraphView | null>(null);
  const [expandedClusters, setExpandedClusters] = useState<string[]>([]);
  const [baseLayoutElements, setBaseLayoutElements] = useState<GraphLayoutResult>({
    nodes: [],
    edges: [],
  });
  const [filterQuery, setFilterQuery] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [diffEnabled, setDiffEnabled] = useState(false);
  const [baseRef, setBaseRef] = useState('main');
  const [diffOverlay, setDiffOverlay] = useState<GitDiffOverlay | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);

  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [nodeDetails, setNodeDetails] = useState<NodeDetails | null>(null);
  const [detailsLoading, setDetailsLoading] = useState(false);
  const [detailsError, setDetailsError] = useState<string | null>(null);

  const expandedClustersRef = useRef<string[]>([]);
  const requestIdRef = useRef(0);
  const diffRequestIdRef = useRef(0);
  const detailsRequestIdRef = useRef(0);
  const diffEnabledRef = useRef(false);
  const baseRefRef = useRef('main');

  useEffect(() => {
    expandedClustersRef.current = expandedClusters;
  }, [expandedClusters]);

  useEffect(() => {
    diffEnabledRef.current = diffEnabled;
  }, [diffEnabled]);

  useEffect(() => {
    baseRefRef.current = baseRef;
  }, [baseRef]);

  const fetchDiffOverlay = useCallback(async (requestedRef?: string) => {
    const requestId = ++diffRequestIdRef.current;
    setDiffLoading(true);
    try {
      const refToUse = (requestedRef ?? baseRefRef.current).trim();
      const overlay = await getGitDiffOverlay(refToUse || undefined);
      if (requestId !== diffRequestIdRef.current) {
        return;
      }
      setDiffOverlay(overlay);
      if (!refToUse && overlay.base_ref) {
        setBaseRef(overlay.base_ref);
      }
    } catch (err) {
      if (requestId !== diffRequestIdRef.current) {
        return;
      }
      setDiffOverlay(null);
      setError(formatError(err));
    } finally {
      if (requestId === diffRequestIdRef.current) {
        setDiffLoading(false);
      }
    }
  }, []);

  const loadGraphForClusters = useCallback(async (nextExpanded: string[]) => {
    const requestId = ++requestIdRef.current;
    setLoading(true);
    setError(null);
    try {
      const view = await getClusteredGraph(nextExpanded);
      if (requestId !== requestIdRef.current) {
        return;
      }
      expandedClustersRef.current = nextExpanded;
      setExpandedClusters(nextExpanded);
      setGraphView(view);
    } catch (err) {
      if (requestId !== requestIdRef.current) {
        return;
      }
      setError(formatError(err));
    } finally {
      if (requestId === requestIdRef.current) {
        setLoading(false);
      }
    }
  }, []);

  const handleToggleCluster = useCallback(
    (clusterId: string) => {
      const current = expandedClustersRef.current;
      const nextExpanded = current.includes(clusterId)
        ? current.filter((id) => id !== clusterId)
        : [...current, clusterId];
      void loadGraphForClusters(nextExpanded);
    },
    [loadGraphForClusters],
  );

  const scanAndLoadProject = useCallback(
    async (projectPath: string, forceFull: boolean, nextExpanded: string[]) => {
      const requestId = ++requestIdRef.current;
      setLoading(true);
      setError(null);
      try {
        const summary = await openProject(projectPath, forceFull, false);
        const view = await getClusteredGraph(nextExpanded);
        if (requestId !== requestIdRef.current) {
          return;
        }
        expandedClustersRef.current = nextExpanded;
        setExpandedClusters(nextExpanded);
        setProjectSummary(summary);
        setGraphView(view);
        if (diffEnabledRef.current) {
          void fetchDiffOverlay();
        }
      } catch (err) {
        if (requestId !== requestIdRef.current) {
          return;
        }
        setError(formatError(err));
      } finally {
        if (requestId === requestIdRef.current) {
          setLoading(false);
        }
      }
    },
    [fetchDiffOverlay],
  );

  const handleOpenFolder = useCallback(async () => {
    try {
      const selected = await open({ directory: true, multiple: false });
      const selectedPath = Array.isArray(selected) ? (selected[0] ?? null) : selected;
      if (!selectedPath) {
        return;
      }
      setFilterQuery('');
      setSelectedNodeId(null);
      setNodeDetails(null);
      setDiffOverlay(null);
      await scanAndLoadProject(selectedPath, false, []);
    } catch (err) {
      setError(formatError(err));
    }
  }, [scanAndLoadProject]);

  const handleRefresh = useCallback(() => {
    if (!projectSummary) {
      return;
    }
    void scanAndLoadProject(projectSummary.project_root, false, expandedClustersRef.current);
  }, [projectSummary, scanAndLoadProject]);

  const handleForceRescan = useCallback(() => {
    if (!projectSummary) {
      return;
    }
    void scanAndLoadProject(projectSummary.project_root, true, expandedClustersRef.current);
  }, [projectSummary, scanAndLoadProject]);

  const handleExpandAll = useCallback(() => {
    if (!graphView) {
      return;
    }
    if (graphView.total_node_count > MAX_EXPAND_ALL_NODES) {
      setError(
        `This repository has ${graphView.total_node_count} nodes (above the ${MAX_EXPAND_ALL_NODES}-node Expand All safety limit). Expand individual clusters instead.`,
      );
      return;
    }
    const allClusterIds = graphView.clusters.map((cluster) => cluster.id);
    void loadGraphForClusters(allClusterIds);
  }, [graphView, loadGraphForClusters]);

  const handleCollapseAll = useCallback(() => {
    void loadGraphForClusters([]);
  }, [loadGraphForClusters]);

  const handleToggleDiff = useCallback(() => {
    const nextEnabled = !diffEnabledRef.current;
    diffEnabledRef.current = nextEnabled;
    setDiffEnabled(nextEnabled);
    if (nextEnabled) {
      setError(null);
      void fetchDiffOverlay();
    } else {
      diffRequestIdRef.current += 1;
      setDiffOverlay(null);
      setDiffLoading(false);
    }
  }, [fetchDiffOverlay]);

  const handleApplyDiffRef = useCallback(() => {
    if (!projectSummary) {
      return;
    }
    diffEnabledRef.current = true;
    setDiffEnabled(true);
    setError(null);
    void fetchDiffOverlay(baseRefRef.current);
  }, [fetchDiffOverlay, projectSummary]);

  const handleSelectEntity = useCallback((nodeId: string | null) => {
    setSelectedNodeId(nodeId);
    if (!nodeId) {
      detailsRequestIdRef.current += 1;
      setNodeDetails(null);
      setDetailsError(null);
      setDetailsLoading(false);
    }
  }, []);

  const handleSelectNeighbor = useCallback(
    (nodeId: string, clusterId: string) => {
      if (!expandedClustersRef.current.includes(clusterId)) {
        const nextExpanded = [...expandedClustersRef.current, clusterId];
        void loadGraphForClusters(nextExpanded);
      }
      setSelectedNodeId(nodeId);
    },
    [loadGraphForClusters],
  );

  const handleCopyContext = useCallback(async (nodeId: string) => {
    const markdown = await getContextMarkdown([nodeId]);
    await navigator.clipboard.writeText(markdown);
  }, []);

  useEffect(() => {
    if (!selectedNodeId || !projectSummary) {
      return;
    }
    const requestId = ++detailsRequestIdRef.current;
    setDetailsLoading(true);
    setDetailsError(null);
    void getNodeDetails(selectedNodeId)
      .then((details) => {
        if (requestId === detailsRequestIdRef.current) {
          setNodeDetails(details);
        }
      })
      .catch((err) => {
        if (requestId === detailsRequestIdRef.current) {
          setNodeDetails(null);
          setDetailsError(formatError(err));
        }
      })
      .finally(() => {
        if (requestId === detailsRequestIdRef.current) {
          setDetailsLoading(false);
        }
      });
  }, [projectSummary, selectedNodeId]);

  useEffect(() => {
    if (!graphView) {
      setBaseLayoutElements({ nodes: [], edges: [] });
      return;
    }
    let cancelled = false;
    void layoutClusteredGraph(graphView)
      .then((elements) => {
        if (!cancelled) {
          setBaseLayoutElements(elements);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setError(formatError(err));
        }
      });

    return () => {
      cancelled = true;
    };
  }, [graphView]);

  const layoutElements = useMemo(
    () =>
      applyVisualDecorations(baseLayoutElements, {
        onToggleCluster: handleToggleCluster,
        filterQuery,
        diffOverlay: diffEnabled ? diffOverlay : null,
        selectedNodeId,
      }),
    [
      baseLayoutElements,
      diffEnabled,
      diffOverlay,
      filterQuery,
      handleToggleCluster,
      selectedNodeId,
    ],
  );

  const hasProject = projectSummary !== null;
  const hasClusters = (graphView?.clusters.length ?? 0) > 0;
  const projectBasename = useMemo(
    () => (projectSummary ? getPathBasename(projectSummary.project_root) : null),
    [projectSummary],
  );
  const selectedDiffStatus = useMemo(
    () => (diffEnabled ? getNodeDiffStatus(diffOverlay, selectedNodeId) : null),
    [diffEnabled, diffOverlay, selectedNodeId],
  );

  return (
    <div className="arch-app">
      <header className="arch-toolbar">
        <div className="arch-toolbar-group">
          <span className="arch-brand">ArchLens</span>
          <button
            type="button"
            className="arch-btn arch-btn--primary"
            onClick={() => void handleOpenFolder()}
            disabled={loading}
          >
            Open Folder
          </button>
          <button
            type="button"
            className="arch-btn"
            onClick={handleRefresh}
            disabled={!hasProject || loading}
          >
            Refresh
          </button>
          <button
            type="button"
            className="arch-btn"
            onClick={handleForceRescan}
            disabled={!hasProject || loading}
          >
            Force Rescan
          </button>
        </div>

        <div className="arch-toolbar-group">
          <button
            type="button"
            className={diffEnabled ? 'arch-btn arch-btn--active' : 'arch-btn'}
            aria-pressed={diffEnabled}
            onClick={handleToggleDiff}
            disabled={!hasProject || loading || diffLoading}
          >
            Diff Overlay
          </button>
          <input
            type="text"
            className="arch-ref-input"
            aria-label="Base Git ref for diff overlay"
            placeholder="main"
            value={baseRef}
            onChange={(event) => setBaseRef(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                handleApplyDiffRef();
              }
            }}
            disabled={!hasProject || diffLoading}
          />
          {diffEnabled && diffOverlay && (
            <span
              className="arch-diff-summary"
              title={`Diff against ${diffOverlay.base_ref}: ${diffOverlay.summary.changed_files} changed files`}
            >
              <span className="arch-pill arch-pill--diff-added">{`+${diffOverlay.summary.added_nodes}`}</span>
              <span className="arch-pill arch-pill--diff-modified">{`~${diffOverlay.summary.modified_nodes}`}</span>
              <span className="arch-pill arch-pill--diff-impacted">{`!${diffOverlay.summary.impacted_nodes}`}</span>
            </span>
          )}
        </div>

        <div className="arch-toolbar-group">
          <button
            type="button"
            className="arch-btn"
            onClick={handleExpandAll}
            disabled={!hasClusters || loading}
          >
            Expand All
          </button>
          <button
            type="button"
            className="arch-btn"
            onClick={handleCollapseAll}
            disabled={!hasClusters || expandedClusters.length === 0 || loading}
          >
            Collapse All
          </button>
          <input
            type="search"
            className="arch-filter-input"
            aria-label="Filter visible clusters and entities"
            placeholder="Filter nodes or clusters..."
            value={filterQuery}
            onChange={(event) => setFilterQuery(event.target.value)}
            disabled={!hasClusters}
          />
        </div>
      </header>

      {error && (
        <div className="arch-banner arch-banner--error" role="alert">
          <span className="arch-banner-text">{error}</span>
          <button
            type="button"
            className="arch-banner-close"
            aria-label="Dismiss error"
            onClick={() => setError(null)}
          >
            Dismiss
          </button>
        </div>
      )}

      <main className="arch-main">
        {loading && (
          <div className="arch-loading-pill" role="status" aria-live="polite">
            Scanning architecture graph...
          </div>
        )}

        {!hasProject && !loading && (
          <section className="arch-empty-state">
            <h1 className="arch-empty-title">No project opened</h1>
            <p className="arch-empty-subtitle">
              Open a local repository folder to inspect its domain and layer architecture graph.
            </p>
            <button
              type="button"
              className="arch-btn arch-btn--primary"
              onClick={() => void handleOpenFolder()}
            >
              Open Folder
            </button>
          </section>
        )}

        {hasProject && !hasClusters && !loading && (
          <section className="arch-empty-state">
            <h1 className="arch-empty-title">No architecture entities found</h1>
            <p className="arch-empty-subtitle">
              ArchLens scanned this folder but did not detect any architectural clusters.
            </p>
          </section>
        )}

        {hasClusters && (
          <Canvas
            nodes={layoutElements.nodes}
            edges={layoutElements.edges}
            onSelectEntity={handleSelectEntity}
          />
        )}

        {selectedNodeId && (
          <NodeInspector
            details={nodeDetails}
            loading={detailsLoading}
            error={detailsError}
            diffStatus={selectedDiffStatus}
            onClose={() => handleSelectEntity(null)}
            onSelectNeighbor={handleSelectNeighbor}
            onCopyContext={handleCopyContext}
          />
        )}
      </main>

      <footer className="arch-statusbar">
        {projectSummary ? (
          <>
            <div className="arch-status-group">
              <span className="arch-status-item arch-status-item--strong" title={projectSummary.project_root}>
                {projectBasename}
              </span>
              <span className="arch-status-sep">|</span>
              <span className="arch-status-item">
                {`${projectSummary.node_count} nodes`}
              </span>
              <span className="arch-status-item">
                {`${projectSummary.edge_count} edges`}
              </span>
              <span className="arch-status-item">
                {`${projectSummary.cluster_count} clusters`}
              </span>
            </div>

            <div className="arch-status-group">
              <span className="arch-status-item">
                {`Cache: ${projectSummary.reused_files} reused / ${projectSummary.updated_files} updated / ${projectSummary.removed_files} removed`}
              </span>
              <span className="arch-status-sep">|</span>
              <span
                className={
                  projectSummary.error_count > 0
                    ? 'arch-status-item arch-status-item--error'
                    : projectSummary.warning_count > 0
                      ? 'arch-status-item arch-status-item--warning'
                      : 'arch-status-item'
                }
              >
                {`Diagnostics: ${projectSummary.diagnostic_count} (${projectSummary.error_count} errors, ${projectSummary.warning_count} warnings)`}
              </span>
            </div>
          </>
        ) : (
          <div className="arch-status-group">
            <span className="arch-status-item">Ready</span>
          </div>
        )}
      </footer>
    </div>
  );
}

export default App;
