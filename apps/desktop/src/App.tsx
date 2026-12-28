import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import type { Edge, Node } from '@xyflow/react';
import {
  getClusteredGraph,
  openProject,
  type ClusteredGraphView,
  type ProjectSummary,
} from './api/tauri';
import { Canvas } from './graph/Canvas';
import { layoutClusteredGraph } from './graph/layout';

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

export function App() {
  const [projectSummary, setProjectSummary] = useState<ProjectSummary | null>(null);
  const [graphView, setGraphView] = useState<ClusteredGraphView | null>(null);
  const [expandedClusters, setExpandedClusters] = useState<string[]>([]);
  const [layoutElements, setLayoutElements] = useState<{ nodes: Node[]; edges: Edge[] }>({
    nodes: [],
    edges: [],
  });
  const [filterQuery, setFilterQuery] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const expandedClustersRef = useRef<string[]>([]);
  const requestIdRef = useRef(0);

  useEffect(() => {
    expandedClustersRef.current = expandedClusters;
  }, [expandedClusters]);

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
    [],
  );

  const handleOpenFolder = useCallback(async () => {
    try {
      const selected = await open({ directory: true, multiple: false });
      const selectedPath = Array.isArray(selected) ? (selected[0] ?? null) : selected;
      if (!selectedPath) {
        return;
      }
      setFilterQuery('');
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

  useEffect(() => {
    if (!graphView) {
      setLayoutElements({ nodes: [], edges: [] });
      return;
    }
    let cancelled = false;
    void layoutClusteredGraph(graphView, {
      onToggleCluster: handleToggleCluster,
      filterQuery,
    })
      .then((elements) => {
        if (!cancelled) {
          setLayoutElements(elements);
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
  }, [filterQuery, graphView, handleToggleCluster]);

  const hasProject = projectSummary !== null;
  const hasClusters = (graphView?.clusters.length ?? 0) > 0;
  const projectBasename = useMemo(
    () => (projectSummary ? getPathBasename(projectSummary.project_root) : null),
    [projectSummary],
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

        {hasClusters && <Canvas nodes={layoutElements.nodes} edges={layoutElements.edges} />}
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
