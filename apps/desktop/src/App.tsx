import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import {
  getClusteredGraph,
  getContextMarkdown,
  getDiagnostics,
  getGitDiffOverlay,
  getNodeDetails,
  openProject,
  type ClusteredGraphView,
  type GitDiffOverlay,
  type NodeDetails,
  type ProjectSummary,
  type ScanDiagnostic,
  type SearchNodeResult,
} from './api/tauri';
import { DiagnosticsDrawer } from './components/DiagnosticsDrawer';
import { RemovedFilesBar } from './components/RemovedFilesBar';
import { SearchModal } from './components/SearchModal';
import { Canvas, type FocusTarget } from './graph/Canvas';
import {
  applyVisualDecorations,
  layoutClusteredGraph,
  type DiffStatus,
  type GraphLayoutResult,
} from './graph/layout';
import { NodeInspector } from './inspector/NodeInspector';
import {
  loadEditorCommand,
  loadRecentProjects,
  removeRecentProject,
  saveEditorCommand,
  saveRecentProject,
} from './utils/preferences';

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
  const [selectedEdgeId, setSelectedEdgeId] = useState<string | null>(null);
  const [focusTarget, setFocusTarget] = useState<FocusTarget | null>(null);
  const [nodeDetails, setNodeDetails] = useState<NodeDetails | null>(null);
  const [detailsLoading, setDetailsLoading] = useState(false);
  const [detailsError, setDetailsError] = useState<string | null>(null);

  const [searchOpen, setSearchOpen] = useState(false);
  const [diagnosticsOpen, setDiagnosticsOpen] = useState(false);
  const [diagnostics, setDiagnostics] = useState<ScanDiagnostic[]>([]);
  const [diagnosticsLoading, setDiagnosticsLoading] = useState(false);
  const [diagnosticsError, setDiagnosticsError] = useState<string | null>(null);

  const [recentProjects, setRecentProjects] = useState<string[]>(() => loadRecentProjects());
  const [recentMenuOpen, setRecentMenuOpen] = useState(false);
  const [editorCommand, setEditorCommand] = useState<string>(() => loadEditorCommand());

  const expandedClustersRef = useRef<string[]>([]);
  const requestIdRef = useRef(0);
  const diffRequestIdRef = useRef(0);
  const detailsRequestIdRef = useRef(0);
  const diagnosticsRequestIdRef = useRef(0);
  const focusNonceRef = useRef(0);
  const diffEnabledRef = useRef(false);
  const baseRefRef = useRef('main');
  const searchOpenRef = useRef(false);
  const diagnosticsOpenRef = useRef(false);
  const hasProjectRef = useRef(false);

  useEffect(() => {
    expandedClustersRef.current = expandedClusters;
  }, [expandedClusters]);

  useEffect(() => {
    diffEnabledRef.current = diffEnabled;
  }, [diffEnabled]);

  useEffect(() => {
    baseRefRef.current = baseRef;
  }, [baseRef]);

  useEffect(() => {
    searchOpenRef.current = searchOpen;
  }, [searchOpen]);

  useEffect(() => {
    diagnosticsOpenRef.current = diagnosticsOpen;
  }, [diagnosticsOpen]);

  useEffect(() => {
    hasProjectRef.current = projectSummary !== null;
  }, [projectSummary]);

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
        setRecentProjects(saveRecentProject(summary.project_root));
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

  const openProjectByPath = useCallback(
    async (selectedPath: string) => {
      setRecentMenuOpen(false);
      setFilterQuery('');
      setSelectedNodeId(null);
      setSelectedEdgeId(null);
      setNodeDetails(null);
      setDiffOverlay(null);
      setDiagnosticsOpen(false);
      setDiagnostics([]);
      setSearchOpen(false);
      await scanAndLoadProject(selectedPath, false, []);
    },
    [scanAndLoadProject],
  );

  const handleOpenFolder = useCallback(async () => {
    try {
      const selected = await open({ directory: true, multiple: false });
      const selectedPath = Array.isArray(selected) ? (selected[0] ?? null) : selected;
      if (!selectedPath) {
        return;
      }
      await openProjectByPath(selectedPath);
    } catch (err) {
      setError(formatError(err));
    }
  }, [openProjectByPath]);

  const handleRemoveRecentProject = useCallback((projectPath: string) => {
    setRecentProjects(removeRecentProject(projectPath));
  }, []);

  const handleEditorCommandChange = useCallback((nextCommand: string) => {
    const saved = saveEditorCommand(nextCommand);
    setEditorCommand(saved);
  }, []);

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

  const focusAndSelectNode = useCallback(
    (nodeId: string, clusterId: string) => {
      if (!expandedClustersRef.current.includes(clusterId)) {
        const nextExpanded = [...expandedClustersRef.current, clusterId];
        void loadGraphForClusters(nextExpanded);
      }
      setSelectedEdgeId(null);
      setSelectedNodeId(nodeId);
      setFocusTarget({ nodeId, nonce: ++focusNonceRef.current });
    },
    [loadGraphForClusters],
  );

  const handleSelectNeighbor = useCallback(
    (nodeId: string, clusterId: string) => {
      focusAndSelectNode(nodeId, clusterId);
    },
    [focusAndSelectNode],
  );

  const handleSelectSearchResult = useCallback(
    (result: SearchNodeResult) => {
      focusAndSelectNode(result.id, result.parent_cluster_id);
    },
    [focusAndSelectNode],
  );

  const handleCopyContext = useCallback(async (nodeId: string) => {
    const markdown = await getContextMarkdown([nodeId]);
    await navigator.clipboard.writeText(markdown);
  }, []);

  const handleOpenDiagnostics = useCallback(async () => {
    if (!projectSummary) {
      return;
    }
    if (diagnosticsOpenRef.current) {
      setDiagnosticsOpen(false);
      return;
    }
    setDiagnosticsOpen(true);
    const requestId = ++diagnosticsRequestIdRef.current;
    setDiagnosticsLoading(true);
    setDiagnosticsError(null);
    try {
      const items = await getDiagnostics();
      if (requestId === diagnosticsRequestIdRef.current) {
        setDiagnostics(items);
      }
    } catch (err) {
      if (requestId === diagnosticsRequestIdRef.current) {
        setDiagnostics([]);
        setDiagnosticsError(formatError(err));
      }
    } finally {
      if (requestId === diagnosticsRequestIdRef.current) {
        setDiagnosticsLoading(false);
      }
    }
  }, [projectSummary]);

  // Global Cmd/Ctrl+K and Escape shortcuts.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
        if (!hasProjectRef.current) {
          return;
        }
        event.preventDefault();
        setSearchOpen((prev) => !prev);
        return;
      }

      if (event.key === 'Escape') {
        if (searchOpenRef.current) {
          event.preventDefault();
          setSearchOpen(false);
          return;
        }
        if (diagnosticsOpenRef.current) {
          event.preventDefault();
          setDiagnosticsOpen(false);
          return;
        }
        setRecentMenuOpen(false);
        setSelectedNodeId(null);
        setSelectedEdgeId(null);
        detailsRequestIdRef.current += 1;
        setNodeDetails(null);
        setDetailsError(null);
        setDetailsLoading(false);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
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
        selectedEdgeId,
      }),
    [
      baseLayoutElements,
      diffEnabled,
      diffOverlay,
      filterQuery,
      handleToggleCluster,
      selectedEdgeId,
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
          {recentProjects.length > 0 && (
            <div className="arch-recent-anchor">
              <button
                type="button"
                className="arch-btn"
                aria-expanded={recentMenuOpen}
                onClick={() => setRecentMenuOpen((prev) => !prev)}
                disabled={loading}
              >
                Recent
              </button>
              {recentMenuOpen && (
                <div className="arch-recent-menu" role="menu" aria-label="Recent projects">
                  {recentProjects.map((projectPath) => (
                    <div key={projectPath} className="arch-recent-menu-row">
                      <button
                        type="button"
                        className="arch-recent-menu-open"
                        title={projectPath}
                        onClick={() => void openProjectByPath(projectPath)}
                      >
                        {getPathBasename(projectPath)}
                      </button>
                      <button
                        type="button"
                        className="arch-recent-menu-remove"
                        aria-label={`Remove ${projectPath} from recent projects`}
                        onClick={() => handleRemoveRecentProject(projectPath)}
                      >
                        ×
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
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
          <button
            type="button"
            className="arch-btn"
            onClick={handleApplyDiffRef}
            disabled={!hasProject || diffLoading}
          >
            Apply
          </button>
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
            className="arch-btn arch-search-trigger"
            onClick={() => setSearchOpen(true)}
            disabled={!hasProject}
            title="Search all nodes (Cmd/Ctrl+K)"
          >
            <span>Search</span>
            <kbd className="arch-kbd">⌘K</kbd>
          </button>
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

      {diffEnabled && diffOverlay && (
        <RemovedFilesBar
          baseRef={diffOverlay.base_ref}
          removedFiles={diffOverlay.removed_files}
        />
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

            {recentProjects.length > 0 && (
              <div className="arch-recent-empty">
                <h2 className="arch-recent-empty-title">Recent Projects</h2>
                <ul className="arch-recent-empty-list">
                  {recentProjects.map((projectPath) => (
                    <li key={projectPath} className="arch-recent-empty-item">
                      <button
                        type="button"
                        className="arch-recent-empty-btn"
                        title={projectPath}
                        onClick={() => void openProjectByPath(projectPath)}
                      >
                        <span className="arch-recent-empty-name">
                          {getPathBasename(projectPath)}
                        </span>
                        <span className="arch-recent-empty-path">{projectPath}</span>
                      </button>
                      <button
                        type="button"
                        className="arch-recent-menu-remove"
                        aria-label={`Remove ${projectPath} from recent projects`}
                        onClick={() => handleRemoveRecentProject(projectPath)}
                      >
                        ×
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            )}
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
            focusTarget={focusTarget}
            onSelectEntity={handleSelectEntity}
            onSelectEdge={setSelectedEdgeId}
          />
        )}

        {selectedNodeId && (
          <NodeInspector
            details={nodeDetails}
            loading={detailsLoading}
            error={detailsError}
            diffStatus={selectedDiffStatus}
            editorCommand={editorCommand}
            onEditorCommandChange={handleEditorCommandChange}
            onClose={() => handleSelectEntity(null)}
            onSelectNeighbor={handleSelectNeighbor}
            onCopyContext={handleCopyContext}
          />
        )}

        <DiagnosticsDrawer
          open={diagnosticsOpen}
          diagnostics={diagnostics}
          loading={diagnosticsLoading}
          error={diagnosticsError}
          onClose={() => setDiagnosticsOpen(false)}
        />
      </main>

      <SearchModal
        open={searchOpen}
        onClose={() => setSearchOpen(false)}
        onSelect={handleSelectSearchResult}
      />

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
              <button
                type="button"
                className={
                  projectSummary.error_count > 0
                    ? 'arch-status-btn arch-status-item--error'
                    : projectSummary.warning_count > 0
                      ? 'arch-status-btn arch-status-item--warning'
                      : 'arch-status-btn'
                }
                aria-expanded={diagnosticsOpen}
                onClick={() => void handleOpenDiagnostics()}
              >
                {`Diagnostics: ${projectSummary.diagnostic_count} (${projectSummary.error_count} errors, ${projectSummary.warning_count} warnings)`}
              </button>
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
