import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import {
  findPaths,
  getClusteredGraph,
  getContextMarkdown,
  getDiagnostics,
  getFeatureSubgraph,
  getGitDiffOverlay,
  getImpact,
  getNodeDetails,
  getStructuralDiff,
  listWorktrees,
  MENU_ACTION_EVENT,
  MENU_OPEN_RECENT_EVENT,
  openProject,
  pickProjectDirectory,
  searchNodes,
  setRecentProjects as syncRecentProjectsMenu,
  startWatch,
  stopWatch,
  switchWorktree,
  traceDownstreamFlow,
  WATCH_UPDATED_EVENT,
  type ClusteredGraphView,
  type ClusterSummary,
  type DiffMode,
  type GitDiffOverlay,
  type MenuAction,
  type NodeDetails,
  type ProjectSummary,
  type PrReviewResult,
  type ScanDiagnostic,
  type SearchNodeResult,
  type StructuralDiffResponse,
  type WatchActivity,
  type WatchUpdatePayload,
  type WorktreeInfo,
} from './api/tauri';
import { ActivityBar, type BottomPanelTab, type SidebarView } from './components/ActivityBar';
import { CommandPalette, type CommandPaletteItem } from './components/CommandPalette';
import { DiagnosticsDrawer } from './components/DiagnosticsDrawer';
import { EdgeFilterBar } from './components/EdgeFilterBar';
import {
  IconActivity,
  IconClose,
  IconCollapseAll,
  IconCommand,
  IconCopy,
  IconExpandAll,
  IconFitView,
  IconFolderOpen,
  IconGitDiff,
  IconPanel,
  IconPath,
  IconPin,
  IconRefresh,
  IconSearch,
  IconSettings,
  IconSidebar,
} from './components/Icons';
import { LargeGraphPrompt } from './components/LargeGraphPrompt';
import { NavigationBar } from './components/NavigationBar';
import { PrReviewPanel } from './components/PrReviewPanel';
import { RemovedFilesBar } from './components/RemovedFilesBar';
import { ResizeHandle } from './components/ResizeHandle';
import { SearchModal } from './components/SearchModal';
import { SettingsModal } from './components/SettingsModal';
import { StructuralDiffAlerts } from './components/StructuralDiffAlerts';
import { WatchActivityStrip } from './components/WatchActivityStrip';
import { WorktreeSwitcher } from './components/WorktreeSwitcher';
import './components/shell.css';
import { Canvas, type FocusTarget, type ViewportAction, type ViewportActionType } from './graph/Canvas';
import { collectEdgeKinds, type EdgeFilterState } from './graph/filters';
import {
  addNodesToFocusWorkingSet,
  canPruneNode,
  computeFocusWorkingSet,
  computeHiddenNeighborsByNode,
  createEmptyFocusState,
  enterFocusWithNodes,
  exitFocusCanvas,
  filterViewByDiffIsolation,
  pruneNode,
  restoreAllPrunedNodes,
  toggleFocusCanvas,
  togglePinNode,
  type DiffIsolationMode,
  type FocusCanvasState,
} from './graph/focus';
import { buildImpactHighlight, type ImpactHighlightMap } from './graph/impact';
import {
  computeNextRevealBatch,
  PROGRESSIVE_REVEAL_BATCH_SIZE,
  shouldWarnOnExpandAll,
} from './graph/largeGraph';
import {
  applyVisualDecorations,
  layoutClusteredGraph,
  type DiffStatus,
  type GraphLayoutResult,
} from './graph/layout';
import {
  applyPositionOverrides,
  buildNodePositionsKey,
  clearNodePositions,
  loadNodePositions,
  saveNodePositions,
  type NodePosition,
  type NodePositionMap,
} from './graph/nodePositions';
import { applyStructuralDiffDecorations } from './graph/structuralDiff';
import {
  exportContextMarkdown,
  formatContextCopyLabel,
  IDLE_CONTEXT_EXPORT_FEEDBACK,
  resolveContextTargetIds,
  updateMultiSelection,
  type ContextExportFeedback,
} from './utils/contextExport';
import type { ActiveMethodSelection } from './graph/symbols';
import { NodeInspector } from './inspector/NodeInspector';
import {
  buildNavigationKey,
  clearBreadcrumbs,
  createHistory,
  deserializeFocusState,
  findNextPinnedStop,
  findPrevPinnedStop,
  formatNavigationLabel,
  pinBreadcrumb,
  removeBreadcrumb,
  removeHistoryEntry,
  pushHistory,
  serializeFocusState,
  toPinnedBreadcrumbItems,
  type NavigationHistoryEntry,
  type NavigationHistoryState,
  type SerializableFocusSnapshot,
} from './utils/navigationHistory';
import { formatShortcut, matchesShortcut, SHORTCUTS } from './utils/shortcuts';
import {
  deleteView,
  loadSavedViews,
  renameView,
  saveView,
  type SavedView,
} from './utils/savedViews';
import {
  PANEL_SIZE_BOUNDS,
  clampPanelSize,
  loadColorScheme,
  loadEditorCommand,
  loadPanelSizes,
  loadRecentProjects,
  loadThemePalette,
  removeRecentProject,
  saveColorScheme,
  saveEditorCommand,
  savePanelSizes,
  saveRecentProject,
  saveThemePalette,
  type ColorScheme,
  type PanelSizes,
  type ThemePalette,
} from './utils/preferences';
import {
  getActivePulsingNodeIds,
  pruneExpiredPulses,
  recordPulsingNodes,
  recordWatchActivity,
} from './utils/watchActivity';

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
  if (overlay.deleted_node_ids?.includes(nodeId)) {
    return 'deleted';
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

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) {
    return false;
  }
  const tag = target.tagName;
  return (
    tag === 'INPUT' ||
    tag === 'TEXTAREA' ||
    tag === 'SELECT' ||
    target.isContentEditable
  );
}

function resolveGraphItemLabel(
  nodeId: string | null,
  graphView: ClusteredGraphView | null,
): string | null {
  if (!nodeId) {
    return null;
  }
  return (
    graphView?.nodes.find((node) => node.id === nodeId)?.label ??
    graphView?.clusters.find((cluster) => cluster.id === nodeId)?.label ??
    nodeId
  );
}

function buildHistoryEntry(
  selectedNodeId: string | null,
  focusState: FocusCanvasState,
  graphView: ClusteredGraphView | null,
): NavigationHistoryEntry {
  const focus = serializeFocusState(focusState);
  const key = buildNavigationKey(selectedNodeId, focus);
  const label = formatNavigationLabel(
    resolveGraphItemLabel(selectedNodeId, graphView),
    resolveGraphItemLabel(focus.anchorNodeId, graphView),
    selectedNodeId,
    focus,
  );
  return { key, label, selectedNodeId, focus };
}

export function App() {
  const [projectSummary, setProjectSummary] = useState<ProjectSummary | null>(null);
  const [graphView, setGraphView] = useState<ClusteredGraphView | null>(null);
  const [expandedClusters, setExpandedClusters] = useState<string[]>([]);
  const [baseLayoutElements, setBaseLayoutElements] = useState<GraphLayoutResult>({
    nodes: [],
    edges: [],
  });
  const [positionOverrides, setPositionOverrides] = useState<NodePositionMap>({});
  const [filterQuery, setFilterQuery] = useState('');
  const [hiddenEdgeKinds, setHiddenEdgeKinds] = useState<string[]>([]);
  const [showInferredEdges, setShowInferredEdges] = useState(true);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [diffEnabled, setDiffEnabled] = useState(false);
  const [baseRef, setBaseRef] = useState('main');
  const [diffMode, setDiffMode] = useState<DiffMode>('merge_base');
  const [diffIsolationMode, setDiffIsolationMode] = useState<DiffIsolationMode>('all');
  const [diffOverlay, setDiffOverlay] = useState<GitDiffOverlay | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);
  const [structuralDiff, setStructuralDiff] = useState<StructuralDiffResponse | null>(null);
  const [structuralDiffLoading, setStructuralDiffLoading] = useState(false);
  const [structuralDiffError, setStructuralDiffError] = useState<string | null>(null);
  const [activePrReview, setActivePrReview] = useState<PrReviewResult | null>(null);
  const [showPrReview, setShowPrReview] = useState(false);

  const [impactHighlight, setImpactHighlight] = useState<ImpactHighlightMap | null>(null);
  const [impactDepth, setImpactDepth] = useState(3);
  const [impactLoading, setImpactLoading] = useState(false);

  const [flowLoading, setFlowLoading] = useState(false);
  const [flowBanner, setFlowBanner] = useState<{
    kind: 'trace' | 'path' | 'empty';
    message: string;
    truncated?: boolean;
  } | null>(null);

  const [focusedDomain, setFocusedDomain] = useState<string | null>(null);
  const [focusDepth, setFocusDepth] = useState(2);
  const [focusCanvasState, setFocusCanvasState] = useState<FocusCanvasState>(() =>
    createEmptyFocusState(),
  );
  const [navHistory, setNavHistory] = useState<NavigationHistoryState>(() =>
    createHistory(buildHistoryEntry(null, createEmptyFocusState(), null)),
  );
  const [pinnedBreadcrumbs, setPinnedBreadcrumbs] = useState<NavigationHistoryEntry[]>([]);
  const [savedViews, setSavedViews] = useState<SavedView[]>([]);

  const [watchEnabled, setWatchEnabled] = useState(false);
  const [watchBusy, setWatchBusy] = useState(false);
  const [watchActivities, setWatchActivities] = useState<WatchActivity[]>([]);
  const [pulsingNodes, setPulsingNodes] = useState<Record<string, number>>({});
  const [watchNowMs, setWatchNowMs] = useState<number>(() => Date.now());
  const [prefersReducedMotion, setPrefersReducedMotion] = useState<boolean>(() => {
    if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
      return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    }
    return false;
  });

  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [multiSelectedNodeIds, setMultiSelectedNodeIds] = useState<Set<string>>(() => new Set());
  const [contextExportFeedback, setContextExportFeedback] = useState<ContextExportFeedback>(
    IDLE_CONTEXT_EXPORT_FEEDBACK,
  );
  const [selectedEdgeId, setSelectedEdgeId] = useState<string | null>(null);
  const [expandedNodes, setExpandedNodes] = useState<string[]>([]);
  const [activeMethod, setActiveMethod] = useState<ActiveMethodSelection | null>(null);
  const [inspectorHidden, setInspectorHidden] = useState(false);
  const [focusTarget, setFocusTarget] = useState<FocusTarget | null>(null);
  const [viewportAction, setViewportAction] = useState<ViewportAction | null>(null);
  const [nodeDetails, setNodeDetails] = useState<NodeDetails | null>(null);
  const [detailsLoading, setDetailsLoading] = useState(false);
  const [detailsError, setDetailsError] = useState<string | null>(null);

  const [searchOpen, setSearchOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [commandPaletteOpen, setCommandPaletteOpen] = useState(false);
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const [activeSidebarView, setActiveSidebarView] = useState<SidebarView>('explorer');
  const [panelOpen, setPanelOpen] = useState(false);
  const [activePanelTab, setActivePanelTab] = useState<BottomPanelTab>('diagnostics');
  const [panelSizes, setPanelSizes] = useState<PanelSizes>(() => loadPanelSizes());
  const [maxBottomHeight, setMaxBottomHeight] = useState<number>(() => {
    if (typeof window === 'undefined') {
      return PANEL_SIZE_BOUNDS.bottomPanelHeight.max;
    }
    return Math.max(
      PANEL_SIZE_BOUNDS.bottomPanelHeight.min,
      Math.min(PANEL_SIZE_BOUNDS.bottomPanelHeight.max, Math.floor(window.innerHeight * 0.45)),
    );
  });
  const [diagnosticsOpen, setDiagnosticsOpen] = useState(false);
  const [diagnostics, setDiagnostics] = useState<ScanDiagnostic[]>([]);
  const [diagnosticsLoading, setDiagnosticsLoading] = useState(false);
  const [diagnosticsError, setDiagnosticsError] = useState<string | null>(null);
  const [largeGraphPromptOpen, setLargeGraphPromptOpen] = useState(false);

  const [recentProjects, setRecentProjects] = useState<string[]>(() => loadRecentProjects());
  const [recentMenuOpen, setRecentMenuOpen] = useState(false);
  const [worktrees, setWorktrees] = useState<WorktreeInfo[]>([]);
  const [editorCommand, setEditorCommand] = useState<string>(() => loadEditorCommand());
  const [themePalette, setThemePalette] = useState<ThemePalette>(() => loadThemePalette());
  const [colorScheme, setColorScheme] = useState<ColorScheme>(() => loadColorScheme());
  const [resolvedColorScheme, setResolvedColorScheme] = useState<'light' | 'dark'>(() => {
    const initial = loadColorScheme();
    if (initial === 'light' || initial === 'dark') {
      return initial;
    }
    if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
      return window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
    }
    return 'dark';
  });

  const expandedClustersRef = useRef<string[]>([]);
  const requestIdRef = useRef(0);
  const worktreeRequestIdRef = useRef(0);
  const diffRequestIdRef = useRef(0);
  const impactRequestIdRef = useRef(0);
  const detailsRequestIdRef = useRef(0);
  const diagnosticsRequestIdRef = useRef(0);
  const focusNonceRef = useRef(0);
  const viewportNonceRef = useRef(0);
  const filterInputRef = useRef<HTMLInputElement | null>(null);
  const diffEnabledRef = useRef(false);
  const baseRefRef = useRef('main');
  const diffModeRef = useRef<DiffMode>('merge_base');
  const activePrReviewRef = useRef<PrReviewResult | null>(null);
  const savedLocalDiffRef = useRef<{
    diffEnabled: boolean;
    diffOverlay: GitDiffOverlay | null;
    structuralDiff: StructuralDiffResponse | null;
  } | null>(null);
  const impactHighlightRef = useRef<ImpactHighlightMap | null>(null);
  const impactDepthRef = useRef(3);
  const focusedDomainRef = useRef<string | null>(null);
  const focusDepthRef = useRef(2);
  const focusCanvasStateRef = useRef<FocusCanvasState>(focusCanvasState);
  const navHistoryRef = useRef<NavigationHistoryState>(navHistory);
  const pinnedBreadcrumbsRef = useRef<NavigationHistoryEntry[]>(pinnedBreadcrumbs);
  const restoringHistoryRef = useRef(false);
  const selectedNodeIdRef = useRef<string | null>(null);
  const multiSelectedNodeIdsRef = useRef<Set<string>>(new Set());
  const contextCopyTimerRef = useRef<number | null>(null);
  const graphViewRef = useRef<ClusteredGraphView | null>(null);
  const searchOpenRef = useRef(false);
  const settingsOpenRef = useRef(false);
  const commandPaletteOpenRef = useRef(false);
  const diagnosticsOpenRef = useRef(false);
  const panelOpenRef = useRef(false);
  const activePanelTabRef = useRef<BottomPanelTab>('diagnostics');
  const hasProjectRef = useRef(false);
  const searchTriggerRef = useRef<HTMLButtonElement | null>(null);
  const settingsTriggerRef = useRef<HTMLButtonElement | null>(null);
  const recentAnchorRef = useRef<HTMLDivElement | null>(null);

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
    diffModeRef.current = diffMode;
  }, [diffMode]);

  useEffect(() => {
    activePrReviewRef.current = activePrReview;
  }, [activePrReview]);

  useEffect(() => {
    impactHighlightRef.current = impactHighlight;
  }, [impactHighlight]);

  useEffect(() => {
    impactDepthRef.current = impactDepth;
  }, [impactDepth]);

  useEffect(() => {
    focusedDomainRef.current = focusedDomain;
  }, [focusedDomain]);

  useEffect(() => {
    focusDepthRef.current = focusDepth;
  }, [focusDepth]);

  useEffect(() => {
    focusCanvasStateRef.current = focusCanvasState;
  }, [focusCanvasState]);

  useEffect(() => {
    navHistoryRef.current = navHistory;
  }, [navHistory]);

  useEffect(() => {
    pinnedBreadcrumbsRef.current = pinnedBreadcrumbs;
  }, [pinnedBreadcrumbs]);

  useEffect(() => {
    if (!projectSummary?.project_root) {
      setSavedViews([]);
      return;
    }
    setSavedViews(loadSavedViews(projectSummary.project_root));
  }, [projectSummary?.project_root]);

  const positionScopeKey = useMemo(() => {
    if (!projectSummary?.project_root) {
      return null;
    }
    if (focusCanvasState.active && focusCanvasState.anchorNodeId) {
      return buildNodePositionsKey(
        projectSummary.project_root,
        `focus:${focusCanvasState.anchorNodeId}`,
      );
    }
    if (focusedDomain) {
      return buildNodePositionsKey(projectSummary.project_root, `domain:${focusedDomain}`);
    }
    return buildNodePositionsKey(projectSummary.project_root, 'full');
  }, [
    focusCanvasState.active,
    focusCanvasState.anchorNodeId,
    focusedDomain,
    projectSummary?.project_root,
  ]);

  useEffect(() => {
    if (!positionScopeKey) {
      setPositionOverrides({});
      return;
    }
    setPositionOverrides(loadNodePositions(positionScopeKey));
  }, [positionScopeKey]);

  const handleNodePositionChange = useCallback(
    (nodeId: string, position: NodePosition) => {
      if (!positionScopeKey) {
        return;
      }
      setPositionOverrides((prev) => {
        const next: NodePositionMap = {
          ...prev,
          [nodeId]: position,
        };
        saveNodePositions(positionScopeKey, next);
        return next;
      });
    },
    [positionScopeKey],
  );

  const hasPositionOverrides = Object.keys(positionOverrides).length > 0;

  const handleResetLayout = useCallback(() => {
    if (!positionScopeKey) {
      return;
    }
    clearNodePositions(positionScopeKey);
    setPositionOverrides({});
  }, [positionScopeKey]);

  useEffect(() => {
    if (!projectSummary) {
      return;
    }
    if (restoringHistoryRef.current) {
      restoringHistoryRef.current = false;
      return;
    }
    const entry = buildHistoryEntry(selectedNodeId, focusCanvasState, graphView);
    setNavHistory((prev) => {
      const next = pushHistory(prev, entry);
      navHistoryRef.current = next;
      return next;
    });
  }, [focusCanvasState, graphView, projectSummary, selectedNodeId]);

  useEffect(() => {
    selectedNodeIdRef.current = selectedNodeId;
  }, [selectedNodeId]);

  useEffect(() => {
    multiSelectedNodeIdsRef.current = multiSelectedNodeIds;
  }, [multiSelectedNodeIds]);

  useEffect(() => {
    return () => {
      if (contextCopyTimerRef.current !== null) {
        window.clearTimeout(contextCopyTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    graphViewRef.current = graphView;
  }, [graphView]);

  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return;
    }
    const mediaQuery = window.matchMedia('(prefers-reduced-motion: reduce)');
    setPrefersReducedMotion(mediaQuery.matches);
    const handleChange = (event: MediaQueryListEvent) => {
      setPrefersReducedMotion(event.matches);
    };
    mediaQuery.addEventListener('change', handleChange);
    return () => mediaQuery.removeEventListener('change', handleChange);
  }, []);

  useEffect(() => {
    const hasPulses = Object.keys(pulsingNodes).length > 0;
    if (!watchEnabled && !hasPulses) {
      return;
    }
    if (watchActivities.length === 0 && !hasPulses) {
      return;
    }
    const timer = window.setInterval(() => {
      const now = Date.now();
      setWatchNowMs(now);
      setPulsingNodes((prev) => {
        const next = pruneExpiredPulses(prev, now);
        return Object.keys(next).length === Object.keys(prev).length ? prev : next;
      });
    }, 1000);
    return () => window.clearInterval(timer);
  }, [pulsingNodes, watchActivities.length, watchEnabled]);

  useEffect(() => {
    searchOpenRef.current = searchOpen;
  }, [searchOpen]);

  useEffect(() => {
    settingsOpenRef.current = settingsOpen;
  }, [settingsOpen]);

  useEffect(() => {
    commandPaletteOpenRef.current = commandPaletteOpen;
  }, [commandPaletteOpen]);

  useEffect(() => {
    document.documentElement.dataset.theme = themePalette;
  }, [themePalette]);

  useEffect(() => {
    const applyResolvedScheme = (isSystemLight: boolean) => {
      const resolved: 'light' | 'dark' =
        colorScheme === 'system' ? (isSystemLight ? 'light' : 'dark') : colorScheme;
      setResolvedColorScheme(resolved);
      document.documentElement.dataset.colorScheme = resolved;
    };

    if (colorScheme !== 'system' || typeof window === 'undefined' || !window.matchMedia) {
      applyResolvedScheme(false);
      return;
    }

    const mediaQuery = window.matchMedia('(prefers-color-scheme: light)');
    applyResolvedScheme(mediaQuery.matches);
    const handleChange = (event: MediaQueryListEvent) => applyResolvedScheme(event.matches);
    mediaQuery.addEventListener('change', handleChange);
    return () => mediaQuery.removeEventListener('change', handleChange);
  }, [colorScheme]);

  useEffect(() => {
    const handleResize = () => {
      setMaxBottomHeight(
        Math.max(
          PANEL_SIZE_BOUNDS.bottomPanelHeight.min,
          Math.min(PANEL_SIZE_BOUNDS.bottomPanelHeight.max, Math.floor(window.innerHeight * 0.45)),
        ),
      );
    };
    window.addEventListener('resize', handleResize);
    return () => window.removeEventListener('resize', handleResize);
  }, []);

  const effectiveBottomPanelHeight = useMemo(
    () =>
      clampPanelSize(panelSizes.bottomPanelHeight, {
        ...PANEL_SIZE_BOUNDS.bottomPanelHeight,
        max: maxBottomHeight,
      }),
    [maxBottomHeight, panelSizes.bottomPanelHeight],
  );

  const updatePanelSize = useCallback(
    (key: keyof PanelSizes, nextSize: number) => {
      setPanelSizes((prev) => {
        const bounds =
          key === 'bottomPanelHeight'
            ? { ...PANEL_SIZE_BOUNDS.bottomPanelHeight, max: maxBottomHeight }
            : PANEL_SIZE_BOUNDS[key];
        const clamped = clampPanelSize(nextSize, bounds);
        if (prev[key] === clamped) {
          return prev;
        }
        return savePanelSizes({ ...prev, [key]: clamped });
      });
    },
    [maxBottomHeight],
  );

  const resetPanelSize = useCallback(
    (key: keyof PanelSizes) => {
      updatePanelSize(key, PANEL_SIZE_BOUNDS[key].default);
    },
    [updatePanelSize],
  );

  useEffect(() => {
    diagnosticsOpenRef.current = diagnosticsOpen;
  }, [diagnosticsOpen]);

  useEffect(() => {
    panelOpenRef.current = panelOpen;
  }, [panelOpen]);

  useEffect(() => {
    activePanelTabRef.current = activePanelTab;
  }, [activePanelTab]);

  useEffect(() => {
    if (!recentMenuOpen) {
      return;
    }
    const onMouseDown = (event: MouseEvent) => {
      const target = event.target;
      if (recentAnchorRef.current && target instanceof Node && !recentAnchorRef.current.contains(target)) {
        setRecentMenuOpen(false);
      }
    };
    document.addEventListener('mousedown', onMouseDown);
    return () => document.removeEventListener('mousedown', onMouseDown);
  }, [recentMenuOpen]);

  useEffect(() => {
    hasProjectRef.current = projectSummary !== null;
  }, [projectSummary]);

  const fetchDiffOverlay = useCallback(async (requestedRef?: string, requestedMode?: DiffMode) => {
    const requestId = ++diffRequestIdRef.current;
    setDiffLoading(true);
    setStructuralDiffLoading(true);
    setStructuralDiffError(null);
    const refToUse = (requestedRef ?? baseRefRef.current).trim();
    const modeToUse = requestedMode ?? diffModeRef.current;
    try {
      const overlay = await getGitDiffOverlay(refToUse || undefined, undefined, modeToUse);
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

    try {
      const structural = await getStructuralDiff(refToUse || undefined, modeToUse);
      if (requestId !== diffRequestIdRef.current) {
        return;
      }
      setStructuralDiff(structural);
    } catch (err) {
      if (requestId !== diffRequestIdRef.current) {
        return;
      }
      setStructuralDiff(null);
      setStructuralDiffError(formatError(err));
    } finally {
      if (requestId === diffRequestIdRef.current) {
        setStructuralDiffLoading(false);
      }
    }
  }, []);

  const fetchImpactHighlight = useCallback(
    async (nodeId: string, label: string, depth: number) => {
      const requestId = ++impactRequestIdRef.current;
      setImpactLoading(true);
      setError(null);
      try {
        const response = await getImpact([nodeId], depth);
        if (requestId !== impactRequestIdRef.current) {
          return;
        }
        const highlight = buildImpactHighlight(nodeId, label, response, depth);
        impactHighlightRef.current = highlight;
        setImpactHighlight(highlight);
      } catch (err) {
        if (requestId !== impactRequestIdRef.current) {
          return;
        }
        impactHighlightRef.current = null;
        setImpactHighlight(null);
        setError(formatError(err));
      } finally {
        if (requestId === impactRequestIdRef.current) {
          setImpactLoading(false);
        }
      }
    },
    [],
  );

  const handleClearImpact = useCallback(() => {
    impactRequestIdRef.current += 1;
    impactHighlightRef.current = null;
    setImpactHighlight(null);
    setImpactLoading(false);
  }, []);

  const handleImpactDepthChange = useCallback(
    (nextDepth: number) => {
      impactDepthRef.current = nextDepth;
      setImpactDepth(nextDepth);
      const current = impactHighlightRef.current;
      if (current) {
        void fetchImpactHighlight(current.targetId, current.targetLabel, nextDepth);
      }
    },
    [fetchImpactHighlight],
  );

  const loadGraphForClusters = useCallback(
    async (nextExpanded: string[], nextFocus?: string | null, nextFocusDepth?: number) => {
      const requestId = ++requestIdRef.current;
      const domain = nextFocus !== undefined ? nextFocus : focusedDomainRef.current;
      const depth = nextFocusDepth ?? focusDepthRef.current;
      setLoading(true);
      setError(null);
      try {
        const view = domain
          ? await getFeatureSubgraph(domain, depth, nextExpanded)
          : await getClusteredGraph(nextExpanded);
        if (requestId !== requestIdRef.current) {
          return;
        }
        expandedClustersRef.current = nextExpanded;
        focusedDomainRef.current = domain;
        focusDepthRef.current = depth;
        setExpandedClusters(nextExpanded);
        setFocusedDomain(domain);
        setFocusDepth(depth);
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

  const handleFocusCluster = useCallback(
    (cluster: ClusterSummary) => {
      if (cluster.kind !== 'domain') {
        return;
      }
      const nextExpanded = expandedClustersRef.current.includes(cluster.id)
        ? expandedClustersRef.current
        : [...expandedClustersRef.current, cluster.id];
      void loadGraphForClusters(nextExpanded, cluster.label, focusDepthRef.current);
    },
    [loadGraphForClusters],
  );

  const handleFocusDepthChange = useCallback(
    (nextDepth: number) => {
      focusDepthRef.current = nextDepth;
      setFocusDepth(nextDepth);
      if (focusedDomainRef.current) {
        void loadGraphForClusters(
          expandedClustersRef.current,
          focusedDomainRef.current,
          nextDepth,
        );
      }
    },
    [loadGraphForClusters],
  );

  const handleClearFocus = useCallback(() => {
    void loadGraphForClusters(expandedClustersRef.current, null);
  }, [loadGraphForClusters]);

  const handleToggleIsolateFocus = useCallback(() => {
    const next = toggleFocusCanvas(focusCanvasStateRef.current, selectedNodeIdRef.current);
    focusCanvasStateRef.current = next;
    setFocusCanvasState(next);
  }, []);

  const handleExitFocusCanvas = useCallback(() => {
    const next = exitFocusCanvas(focusCanvasStateRef.current);
    focusCanvasStateRef.current = next;
    setFocusCanvasState(next);
    setFlowBanner(null);
  }, []);

  const openChainInFocusCanvas = useCallback(
    async (anchorId: string, nodeIds: string[], clusterIds: string[]) => {
      const merged = Array.from(new Set([...expandedClustersRef.current, ...clusterIds])).sort();
      const needsReload = merged.length !== expandedClustersRef.current.length;
      if (needsReload) {
        await loadGraphForClusters(merged);
      }
      const next = enterFocusWithNodes(anchorId, nodeIds);
      focusCanvasStateRef.current = next;
      setFocusCanvasState(next);
      setSelectedNodeId(anchorId);
      setFocusTarget({ nodeId: anchorId, nonce: ++focusNonceRef.current });
    },
    [loadGraphForClusters],
  );

  const handleTraceDownstreamFlow = useCallback(
    async (nodeId: string, label: string, depth: number) => {
      setFlowLoading(true);
      setError(null);
      try {
        const response = await traceDownstreamFlow(nodeId, depth);
        if (response.node_ids.length === 0) {
          setFlowBanner({
            kind: 'empty',
            message: `No downstream flow found from ${label}.`,
          });
          return;
        }
        await openChainInFocusCanvas(nodeId, response.node_ids, response.cluster_ids);
        setFlowBanner({
          kind: 'trace',
          message: `Downstream flow from ${label}: ${response.node_ids.length} ${response.node_ids.length === 1 ? 'node' : 'nodes'} (≤ ${response.max_depth} ${response.max_depth === 1 ? 'hop' : 'hops'})`,
          truncated: response.truncated,
        });
      } catch (err) {
        setError(formatError(err));
      } finally {
        setFlowLoading(false);
      }
    },
    [openChainInFocusCanvas],
  );

  const handleFindPathBetweenSelected = useCallback(async () => {
    const selected = Array.from(multiSelectedNodeIdsRef.current);
    if (selected.length !== 2) {
      return;
    }
    const [fromId, toId] = selected;
    setFlowLoading(true);
    setError(null);
    try {
      const response = await findPaths(fromId, toId, Math.max(impactDepthRef.current, 6));
      if (response.paths.length === 0 || response.node_ids.length === 0) {
        setFlowBanner({
          kind: 'empty',
          message: `No directed path found from ${fromId} to ${toId}.`,
        });
        return;
      }
      await openChainInFocusCanvas(fromId, response.node_ids, response.cluster_ids);
      setFlowBanner({
        kind: 'path',
        message: `Found ${response.paths.length} ${response.paths.length === 1 ? 'path' : 'paths'} from ${fromId} to ${toId} (${response.node_ids.length} nodes)`,
        truncated: response.truncated,
      });
    } catch (err) {
      setError(formatError(err));
    } finally {
      setFlowLoading(false);
    }
  }, [openChainInFocusCanvas]);

  const handleTogglePinSelected = useCallback(() => {
    const nodeId = selectedNodeIdRef.current;
    if (!nodeId) {
      return;
    }
    setFocusCanvasState((prev) => {
      const next = togglePinNode(prev, nodeId);
      focusCanvasStateRef.current = next;
      return next;
    });
  }, []);

  const handlePruneSelected = useCallback(() => {
    const nodeId = selectedNodeIdRef.current;
    if (!nodeId || !canPruneNode(focusCanvasStateRef.current, nodeId)) {
      return;
    }
    setFocusCanvasState((prev) => {
      const next = pruneNode(prev, nodeId);
      focusCanvasStateRef.current = next;
      return next;
    });
    setSelectedNodeId(null);
    detailsRequestIdRef.current += 1;
    setNodeDetails(null);
    setDetailsError(null);
    setDetailsLoading(false);
  }, []);

  const handleRestorePruned = useCallback(() => {
    setFocusCanvasState((prev) => {
      const next = restoreAllPrunedNodes(prev);
      focusCanvasStateRef.current = next;
      return next;
    });
  }, []);

  const handleExpandFocusNeighbors = useCallback(
    (_anchorNodeId: string, neighborIds: string[]) => {
      setFocusCanvasState((prev) => {
        const next = addNodesToFocusWorkingSet(prev, neighborIds);
        focusCanvasStateRef.current = next;
        return next;
      });
    },
    [],
  );

  const applyNavigationSnapshot = useCallback(
    (nextSelectedNodeId: string | null, nextFocusSnapshot: SerializableFocusSnapshot) => {
      const currentFocus = serializeFocusState(focusCanvasStateRef.current);
      const currentKey = buildNavigationKey(selectedNodeIdRef.current, currentFocus);
      const targetKey = buildNavigationKey(nextSelectedNodeId, nextFocusSnapshot);
      if (currentKey === targetKey) {
        return;
      }
      restoringHistoryRef.current = true;
      const restoredFocus = deserializeFocusState(nextFocusSnapshot);
      focusCanvasStateRef.current = restoredFocus;
      setFocusCanvasState(restoredFocus);
      selectedNodeIdRef.current = nextSelectedNodeId;
      setSelectedNodeId(nextSelectedNodeId);
      const nextMulti = nextSelectedNodeId ? new Set([nextSelectedNodeId]) : new Set<string>();
      multiSelectedNodeIdsRef.current = nextMulti;
      setMultiSelectedNodeIds(nextMulti);
      setSelectedEdgeId(null);
      if (nextSelectedNodeId) {
        setDiagnosticsOpen(false);
        setInspectorHidden(false);
        setActiveMethod((prev) => (prev && prev.nodeId !== nextSelectedNodeId ? null : prev));
      } else {
        setActiveMethod(null);
        setInspectorHidden(false);
        detailsRequestIdRef.current += 1;
        setNodeDetails(null);
        setDetailsError(null);
        setDetailsLoading(false);
      }
    },
    [],
  );

  const handleNavBack = useCallback(() => {
    const key = buildNavigationKey(
      selectedNodeIdRef.current,
      serializeFocusState(focusCanvasStateRef.current),
    );
    const target = findPrevPinnedStop(pinnedBreadcrumbsRef.current, key);
    if (!target) {
      return;
    }
    applyNavigationSnapshot(target.selectedNodeId, target.focus);
  }, [applyNavigationSnapshot]);

  const handleNavForward = useCallback(() => {
    const key = buildNavigationKey(
      selectedNodeIdRef.current,
      serializeFocusState(focusCanvasStateRef.current),
    );
    const target = findNextPinnedStop(pinnedBreadcrumbsRef.current, key);
    if (!target) {
      return;
    }
    applyNavigationSnapshot(target.selectedNodeId, target.focus);
  }, [applyNavigationSnapshot]);

  const handlePinBreadcrumb = useCallback(() => {
    if (!hasProjectRef.current) {
      return;
    }
    const entry = buildHistoryEntry(
      selectedNodeIdRef.current,
      focusCanvasStateRef.current,
      graphViewRef.current,
    );
    const wasPinned = pinnedBreadcrumbsRef.current.some((item) => item.key === entry.key);
    setPinnedBreadcrumbs((prev) => {
      const next = wasPinned ? removeBreadcrumb(prev, entry.key) : pinBreadcrumb(prev, entry);
      pinnedBreadcrumbsRef.current = next;
      return next;
    });
    if (wasPinned) {
      setNavHistory((prev) => {
        const next = removeHistoryEntry(prev, entry.key);
        navHistoryRef.current = next;
        return next;
      });
    }
  }, []);

  const handleClearBreadcrumbs = useCallback(() => {
    const next = clearBreadcrumbs();
    pinnedBreadcrumbsRef.current = next;
    setPinnedBreadcrumbs(next);
  }, []);

  const handleJumpBreadcrumb = useCallback(
    (index: number) => {
      const entry = pinnedBreadcrumbsRef.current[index];
      if (!entry) {
        return;
      }
      applyNavigationSnapshot(entry.selectedNodeId, entry.focus);
    },
    [applyNavigationSnapshot],
  );

  const handleSaveView = useCallback(
    (name: string) => {
      if (!projectSummary) {
        return;
      }
      const nextViews = saveView(projectSummary.project_root, {
        name,
        selectedNodeId: selectedNodeIdRef.current,
        focus: serializeFocusState(focusCanvasStateRef.current),
      });
      setSavedViews(nextViews);
    },
    [projectSummary],
  );

  const handleOpenSavedView = useCallback(
    (view: SavedView) => {
      applyNavigationSnapshot(view.selectedNodeId, view.focus);
      const nextEntry: NavigationHistoryEntry = {
        key: buildNavigationKey(view.selectedNodeId, view.focus),
        label: view.name,
        selectedNodeId: view.selectedNodeId,
        focus: view.focus,
      };
      setNavHistory((prev) => {
        const next = pushHistory(prev, nextEntry);
        navHistoryRef.current = next;
        return next;
      });
    },
    [applyNavigationSnapshot],
  );

  const handleRenameSavedView = useCallback(
    (viewId: string, newName: string) => {
      if (!projectSummary) {
        return;
      }
      setSavedViews(renameView(projectSummary.project_root, viewId, newName));
    },
    [projectSummary],
  );

  const handleDeleteSavedView = useCallback(
    (viewId: string) => {
      if (!projectSummary) {
        return;
      }
      setSavedViews(deleteView(projectSummary.project_root, viewId));
    },
    [projectSummary],
  );

  const handleToggleWatch = useCallback(async () => {
    if (!projectSummary || watchBusy) {
      return;
    }
    setWatchBusy(true);
    setError(null);
    try {
      if (watchEnabled) {
        const active = await stopWatch();
        setWatchEnabled(active);
      } else {
        const active = await startWatch();
        setWatchEnabled(active);
      }
    } catch (err) {
      setError(formatError(err));
    } finally {
      setWatchBusy(false);
    }
  }, [projectSummary, watchBusy, watchEnabled]);

  const refreshWorktrees = useCallback(async () => {
    const requestId = ++worktreeRequestIdRef.current;
    try {
      const discovered = await listWorktrees();
      if (requestId === worktreeRequestIdRef.current) {
        setWorktrees(discovered);
      }
    } catch {
      if (requestId === worktreeRequestIdRef.current) {
        setWorktrees([]);
      }
    }
  }, []);

  const resetWorkspaceViewState = useCallback(() => {
    setFilterQuery('');
    setHiddenEdgeKinds([]);
    setShowInferredEdges(true);
    setSelectedNodeId(null);
    setSelectedEdgeId(null);
    setExpandedNodes([]);
    setActiveMethod(null);
    setNodeDetails(null);
    setDetailsError(null);
    setDetailsLoading(false);
    detailsRequestIdRef.current += 1;
    diffRequestIdRef.current += 1;
    diffEnabledRef.current = false;
    setDiffEnabled(false);
    baseRefRef.current = 'main';
    setBaseRef('main');
    diffModeRef.current = 'merge_base';
    setDiffMode('merge_base');
    setDiffIsolationMode('all');
    setDiffOverlay(null);
    setDiffLoading(false);
    setStructuralDiff(null);
    setStructuralDiffLoading(false);
    setStructuralDiffError(null);
    activePrReviewRef.current = null;
    savedLocalDiffRef.current = null;
    setActivePrReview(null);
    setShowPrReview(false);
    handleClearImpact();
    focusedDomainRef.current = null;
    setFocusedDomain(null);
    const resetFocus = exitFocusCanvas();
    focusCanvasStateRef.current = resetFocus;
    setFocusCanvasState(resetFocus);
    const resetHistory = createHistory(buildHistoryEntry(null, resetFocus, null));
    navHistoryRef.current = resetHistory;
    setNavHistory(resetHistory);
    const resetPinned = clearBreadcrumbs();
    pinnedBreadcrumbsRef.current = resetPinned;
    setPinnedBreadcrumbs(resetPinned);
    restoringHistoryRef.current = false;
    setWatchEnabled(false);
    setWatchActivities([]);
    setPulsingNodes({});
    setDiagnosticsOpen(false);
    setDiagnostics([]);
    setDiagnosticsError(null);
    setSearchOpen(false);
    setSettingsOpen(false);
  }, [handleClearImpact]);

  const scanAndLoadProject = useCallback(
    async (projectPath: string, forceFull: boolean, nextExpanded: string[]) => {
      const requestId = ++requestIdRef.current;
      setLoading(true);
      setError(null);
      try {
        const summary = await openProject(projectPath, forceFull, false);
        const domain = focusedDomainRef.current;
        const view = domain
          ? await getFeatureSubgraph(domain, focusDepthRef.current, nextExpanded)
          : await getClusteredGraph(nextExpanded);
        if (requestId !== requestIdRef.current) {
          return;
        }
        expandedClustersRef.current = nextExpanded;
        setExpandedClusters(nextExpanded);
        setProjectSummary(summary);
        setGraphView(view);
        setRecentProjects(saveRecentProject(summary.project_root));
        void refreshWorktrees();
        if (diffEnabledRef.current) {
          void fetchDiffOverlay();
        }
        const currentImpact = impactHighlightRef.current;
        if (currentImpact) {
          void fetchImpactHighlight(
            currentImpact.targetId,
            currentImpact.targetLabel,
            impactDepthRef.current,
          );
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
    [fetchDiffOverlay, fetchImpactHighlight, refreshWorktrees],
  );

  const openProjectByPath = useCallback(
    async (selectedPath: string) => {
      setRecentMenuOpen(false);
      resetWorkspaceViewState();
      await scanAndLoadProject(selectedPath, false, []);
    },
    [resetWorkspaceViewState, scanAndLoadProject],
  );

  const handleSwitchWorktree = useCallback(
    async (targetPath: string) => {
      const requestId = ++requestIdRef.current;
      setRecentMenuOpen(false);
      resetWorkspaceViewState();
      setLoading(true);
      setError(null);
      try {
        const summary = await switchWorktree(targetPath, false);
        const view = await getClusteredGraph([]);
        if (requestId !== requestIdRef.current) {
          return;
        }
        expandedClustersRef.current = [];
        setExpandedClusters([]);
        setProjectSummary(summary);
        setGraphView(view);
        setRecentProjects(saveRecentProject(summary.project_root));
        void refreshWorktrees();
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
    [refreshWorktrees, resetWorkspaceViewState],
  );

  const handleOpenFolder = useCallback(async () => {
    try {
      const selectedPath = await pickProjectDirectory();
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

  const handleThemePaletteChange = useCallback((nextPalette: ThemePalette) => {
    const saved = saveThemePalette(nextPalette);
    setThemePalette(saved);
  }, []);

  const handleColorSchemeChange = useCallback((nextScheme: ColorScheme) => {
    const saved = saveColorScheme(nextScheme);
    setColorScheme(saved);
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
    if (shouldWarnOnExpandAll(graphView.total_node_count)) {
      setLargeGraphPromptOpen(true);
      return;
    }
    setLargeGraphPromptOpen(false);
    const allClusterIds = graphView.clusters.map((cluster) => cluster.id);
    void loadGraphForClusters(allClusterIds);
  }, [graphView, loadGraphForClusters]);

  const handleRevealNextBatch = useCallback(() => {
    if (!graphView) {
      return;
    }
    const nextExpanded = computeNextRevealBatch(
      graphView.clusters,
      new Set(expandedClustersRef.current),
      PROGRESSIVE_REVEAL_BATCH_SIZE,
    );
    if (nextExpanded.length >= graphView.clusters.length) {
      setLargeGraphPromptOpen(false);
    }
    void loadGraphForClusters(nextExpanded);
  }, [graphView, loadGraphForClusters]);

  const handleExpandAllAnyway = useCallback(() => {
    if (!graphView) {
      return;
    }
    setLargeGraphPromptOpen(false);
    const allClusterIds = graphView.clusters.map((cluster) => cluster.id);
    void loadGraphForClusters(allClusterIds);
  }, [graphView, loadGraphForClusters]);

  const handleCollapseAll = useCallback(() => {
    setLargeGraphPromptOpen(false);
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
      setStructuralDiff(null);
      setStructuralDiffLoading(false);
      setStructuralDiffError(null);
    }
  }, [fetchDiffOverlay]);

  const handleApplyDiffRef = useCallback(() => {
    if (!projectSummary) {
      return;
    }
    diffEnabledRef.current = true;
    setDiffEnabled(true);
    setError(null);
    void fetchDiffOverlay(baseRefRef.current, diffModeRef.current);
  }, [fetchDiffOverlay, projectSummary]);

  const handleDiffModeChange = useCallback(
    (nextMode: DiffMode) => {
      diffModeRef.current = nextMode;
      setDiffMode(nextMode);
      if (diffEnabledRef.current && projectSummary) {
        setError(null);
        void fetchDiffOverlay(baseRefRef.current, nextMode);
      }
    },
    [fetchDiffOverlay, projectSummary],
  );

  const handleLoadPrReview = useCallback(
    (result: PrReviewResult) => {
      if (!activePrReviewRef.current) {
        savedLocalDiffRef.current = {
          diffEnabled: diffEnabledRef.current,
          diffOverlay,
          structuralDiff,
        };
      }
      diffRequestIdRef.current += 1;
      activePrReviewRef.current = result;
      setActivePrReview(result);
      setShowPrReview(true);
      diffEnabledRef.current = true;
      setDiffEnabled(true);
      setDiffOverlay({
        ...result.overlay,
        cluster_counts: result.cluster_counts,
      });
      setDiffLoading(false);
      setStructuralDiff({
        base_ref: result.pr.base_ref,
        diff_mode: 'merge_base',
        merge_base: result.merge_base,
        diff: result.diff,
        alerts: result.alerts,
        alert_counts: result.alert_counts,
        base_diagnostics: result.base_diagnostics,
      });
      setStructuralDiffLoading(false);
      setStructuralDiffError(null);
    },
    [diffOverlay, structuralDiff],
  );

  const handleExitPrReview = useCallback(() => {
    const saved = savedLocalDiffRef.current;
    savedLocalDiffRef.current = null;
    activePrReviewRef.current = null;
    setActivePrReview(null);
    diffRequestIdRef.current += 1;
    if (saved) {
      diffEnabledRef.current = saved.diffEnabled;
      setDiffEnabled(saved.diffEnabled);
      setDiffOverlay(saved.diffOverlay);
      setStructuralDiff(saved.structuralDiff);
    } else {
      diffEnabledRef.current = false;
      setDiffEnabled(false);
      setDiffOverlay(null);
      setStructuralDiff(null);
    }
    setDiffLoading(false);
    setStructuralDiffLoading(false);
    setStructuralDiffError(null);
  }, []);

  const handleSelectEntity = useCallback(
    (nodeId: string | null, options?: { additive?: boolean }) => {
      const next = updateMultiSelection(
        multiSelectedNodeIdsRef.current,
        nodeId,
        Boolean(options?.additive),
      );
      multiSelectedNodeIdsRef.current = next.multiSelectedNodeIds;
      setMultiSelectedNodeIds(next.multiSelectedNodeIds);
      selectedNodeIdRef.current = next.selectedNodeId;
      setSelectedNodeId(next.selectedNodeId);
      if (next.selectedNodeId) {
        setDiagnosticsOpen(false);
        setInspectorHidden(false);
        setActiveMethod((prev) =>
          prev && prev.nodeId !== next.selectedNodeId ? null : prev,
        );
      } else {
        setActiveMethod(null);
        setInspectorHidden(false);
        detailsRequestIdRef.current += 1;
        setNodeDetails(null);
        setDetailsError(null);
        setDetailsLoading(false);
      }
    },
    [],
  );

  const handleToggleNodeExpand = useCallback((nodeId: string) => {
    setExpandedNodes((prev) => {
      if (prev.includes(nodeId)) {
        setActiveMethod((current) => (current?.nodeId === nodeId ? null : current));
        return prev.filter((id) => id !== nodeId);
      }
      return [...prev, nodeId];
    });
  }, []);

  const handleSelectMethod = useCallback((nodeId: string, methodName: string) => {
    setSelectedNodeId(nodeId);
    setSelectedEdgeId(null);
    setDiagnosticsOpen(false);
    setInspectorHidden(false);
    setActiveMethod((prev) =>
      prev && prev.nodeId === nodeId && prev.methodName === methodName
        ? null
        : { nodeId, methodName },
    );
  }, []);

  const triggerViewportAction = useCallback((type: ViewportActionType) => {
    setViewportAction({ type, nonce: ++viewportNonceRef.current });
  }, []);

  const focusAndSelectNode = useCallback(
    (nodeId: string, clusterId: string) => {
      if (!expandedClustersRef.current.includes(clusterId)) {
        const nextExpanded = [...expandedClustersRef.current, clusterId];
        void loadGraphForClusters(nextExpanded);
      }
      setSelectedEdgeId(null);
      setSelectedNodeId(nodeId);
      setDiagnosticsOpen(false);
      setInspectorHidden(false);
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

  const handleFocusWatchNode = useCallback(
    (nodeId: string) => {
      const visible = graphViewRef.current?.nodes.find((node) => node.id === nodeId);
      if (visible) {
        focusAndSelectNode(nodeId, visible.parent_cluster_id);
        return;
      }
      void searchNodes(nodeId, 5)
        .then((results) => {
          const match = results.find((item) => item.id === nodeId);
          if (match) {
            focusAndSelectNode(match.id, match.parent_cluster_id);
          }
        })
        .catch(() => {
          // Ignore lookup failures if the node was subsequently removed.
        });
    },
    [focusAndSelectNode],
  );

  const handleCopyContext = useCallback(async (nodeId: string) => {
    const markdown = await getContextMarkdown([nodeId]);
    await writeText(markdown);
  }, []);

  const contextTargetIds = useMemo(
    () =>
      resolveContextTargetIds({
        selectedNodeId,
        multiSelectedNodeIds,
        focus: focusCanvasState,
      }),
    [focusCanvasState, multiSelectedNodeIds, selectedNodeId],
  );

  const handleCopyFocusedContext = useCallback(async () => {
    if (contextCopyTimerRef.current !== null) {
      window.clearTimeout(contextCopyTimerRef.current);
      contextCopyTimerRef.current = null;
    }
    setContextExportFeedback({
      status: 'copying',
      count: contextTargetIds.length,
      error: null,
    });
    const result = await exportContextMarkdown(contextTargetIds, {
      getContextMarkdown: (ids) => getContextMarkdown(ids),
      writeText,
      formatError,
    });
    setContextExportFeedback(result);
    if (result.status === 'error' && result.error) {
      setError(result.error);
    } else if (result.status === 'copied') {
      contextCopyTimerRef.current = window.setTimeout(() => {
        setContextExportFeedback(IDLE_CONTEXT_EXPORT_FEEDBACK);
        contextCopyTimerRef.current = null;
      }, 2500);
    }
  }, [contextTargetIds]);

  const fetchDiagnosticsList = useCallback(async () => {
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
  }, []);

  const handleOpenDiagnostics = useCallback(async () => {
    if (!projectSummary) {
      return;
    }
    if (panelOpen && activePanelTab === 'diagnostics' && diagnosticsOpenRef.current) {
      setDiagnosticsOpen(false);
      setPanelOpen(false);
      return;
    }
    setActivePanelTab('diagnostics');
    setPanelOpen(true);
    setDiagnosticsOpen(true);
    await fetchDiagnosticsList();
  }, [activePanelTab, fetchDiagnosticsList, panelOpen, projectSummary]);

  const handleSelectSidebarView = useCallback((view: SidebarView) => {
    setActiveSidebarView((prevView) => {
      if (prevView === view) {
        setSidebarOpen((prevOpen) => !prevOpen);
        return prevView;
      }
      setSidebarOpen(true);
      return view;
    });
  }, []);

  const handleTogglePanel = useCallback(() => {
    const next = !panelOpenRef.current;
    panelOpenRef.current = next;
    setPanelOpen(next);
    if (!next) {
      setDiagnosticsOpen(false);
    } else if (activePanelTabRef.current === 'diagnostics') {
      setDiagnosticsOpen(true);
      if (hasProjectRef.current) {
        void fetchDiagnosticsList();
      }
    }
  }, [fetchDiagnosticsList]);

  const handleTogglePanelTab = useCallback(
    (tab: BottomPanelTab) => {
      if (panelOpen && activePanelTab === tab) {
        setPanelOpen(false);
        if (tab === 'diagnostics') {
          setDiagnosticsOpen(false);
        }
        return;
      }
      setActivePanelTab(tab);
      setPanelOpen(true);
      if (tab === 'diagnostics') {
        setDiagnosticsOpen(true);
        if (projectSummary) {
          void fetchDiagnosticsList();
        }
      }
    },
    [activePanelTab, fetchDiagnosticsList, panelOpen, projectSummary],
  );

  // Global cross-platform keyboard shortcuts.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const key = event.key.toLowerCase();
      const mod = event.metaKey || event.ctrlKey;

      if (matchesShortcut(event, SHORTCUTS.commandPalette)) {
        event.preventDefault();
        setCommandPaletteOpen((prev) => !prev);
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.toggleSidebar)) {
        event.preventDefault();
        setSidebarOpen((prev) => !prev);
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.togglePanel)) {
        event.preventDefault();
        handleTogglePanel();
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.viewExplorer)) {
        event.preventDefault();
        setActiveSidebarView('explorer');
        setSidebarOpen(true);
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.viewDiff)) {
        event.preventDefault();
        setActiveSidebarView('diff');
        setSidebarOpen(true);
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.viewDiagnostics)) {
        if (!hasProjectRef.current) {
          return;
        }
        event.preventDefault();
        setActivePanelTab('diagnostics');
        setPanelOpen(true);
        setDiagnosticsOpen(true);
        void fetchDiagnosticsList();
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.findPath)) {
        if (multiSelectedNodeIdsRef.current.size !== 2) {
          return;
        }
        event.preventDefault();
        void handleFindPathBetweenSelected();
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.search)) {
        if (!hasProjectRef.current) {
          return;
        }
        event.preventDefault();
        setSearchOpen((prev) => !prev);
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.settings)) {
        event.preventDefault();
        setSettingsOpen((prev) => !prev);
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.openProject)) {
        event.preventDefault();
        void handleOpenFolder();
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.rescan) || event.key === 'F5') {
        if (!hasProjectRef.current) {
          return;
        }
        event.preventDefault();
        handleRefresh();
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.fitView)) {
        const input = filterInputRef.current;
        if (!input || input.disabled) {
          return;
        }
        event.preventDefault();
        input.focus();
        input.select();
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.resetLayout)) {
        if (!hasProjectRef.current) {
          return;
        }
        event.preventDefault();
        handleResetLayout();
        return;
      }

      if (matchesShortcut(event, SHORTCUTS.toggleDiff)) {
        event.preventDefault();
        setInspectorHidden((prev) => !prev);
        return;
      }

      if (
        !isEditableTarget(event.target) &&
        !searchOpenRef.current &&
        !settingsOpenRef.current &&
        !commandPaletteOpenRef.current &&
        hasProjectRef.current
      ) {
        if (matchesShortcut(event, SHORTCUTS.navBack)) {
          event.preventDefault();
          handleNavBack();
          return;
        }
        if (matchesShortcut(event, SHORTCUTS.navForward)) {
          event.preventDefault();
          handleNavForward();
          return;
        }
        if (matchesShortcut(event, SHORTCUTS.togglePin)) {
          event.preventDefault();
          handlePinBreadcrumb();
          return;
        }
        if (event.altKey && !mod && key === 'c' && event.shiftKey) {
          event.preventDefault();
          handleClearBreadcrumbs();
          return;
        }
      }

      if (
        !mod &&
        !event.altKey &&
        !isEditableTarget(event.target) &&
        !searchOpenRef.current &&
        !settingsOpenRef.current &&
        !commandPaletteOpenRef.current
      ) {
        if (key === 'f' && hasProjectRef.current && (selectedNodeIdRef.current || focusCanvasStateRef.current.active)) {
          event.preventDefault();
          handleToggleIsolateFocus();
          return;
        }
        if (
          (event.key === 'Delete' || event.key === 'Backspace' || key === 'x') &&
          focusCanvasStateRef.current.active &&
          canPruneNode(focusCanvasStateRef.current, selectedNodeIdRef.current)
        ) {
          event.preventDefault();
          handlePruneSelected();
          return;
        }
      }

      if (mod && key === '0') {
        if (!hasProjectRef.current) {
          return;
        }
        event.preventDefault();
        triggerViewportAction('fit');
        return;
      }

      if (mod && (event.key === '+' || event.key === '=')) {
        if (!hasProjectRef.current) {
          return;
        }
        event.preventDefault();
        triggerViewportAction('zoom-in');
        return;
      }

      if (mod && (event.key === '-' || event.key === '_')) {
        if (!hasProjectRef.current) {
          return;
        }
        event.preventDefault();
        triggerViewportAction('zoom-out');
        return;
      }

      if (event.key === 'Escape') {
        if (commandPaletteOpenRef.current) {
          event.preventDefault();
          setCommandPaletteOpen(false);
          return;
        }
        if (settingsOpenRef.current) {
          event.preventDefault();
          setSettingsOpen(false);
          return;
        }
        if (searchOpenRef.current) {
          event.preventDefault();
          setSearchOpen(false);
          return;
        }
        if (diagnosticsOpenRef.current) {
          event.preventDefault();
          setDiagnosticsOpen(false);
          setPanelOpen(false);
          return;
        }
        const active = document.activeElement;
        if (active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement) {
          active.blur();
          return;
        }
        setRecentMenuOpen(false);
        setSelectedNodeId(null);
        setSelectedEdgeId(null);
        setInspectorHidden(false);
        detailsRequestIdRef.current += 1;
        setNodeDetails(null);
        setDetailsError(null);
        setDetailsLoading(false);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    fetchDiagnosticsList,
    handleClearBreadcrumbs,
    handleFindPathBetweenSelected,
    handleNavBack,
    handleNavForward,
    handleOpenFolder,
    handlePinBreadcrumb,
    handlePruneSelected,
    handleRefresh,
    handleResetLayout,
    handleToggleIsolateFocus,
    handleTogglePanel,
    triggerViewportAction,
  ]);

  // Keep native File -> Open Recent submenu synchronized with frontend preferences.
  useEffect(() => {
    void syncRecentProjectsMenu(recentProjects).catch(() => {
      // Ignore menu sync errors outside a Tauri runtime (e.g. unit tests).
    });
  }, [recentProjects]);

  // Keep native window title aligned with the active project.
  useEffect(() => {
    const title = projectSummary
      ? `${getPathBasename(projectSummary.project_root)} — ArchSeam`
      : 'ArchSeam';
    void Promise.resolve()
      .then(() => getCurrentWindow().setTitle(title))
      .catch(() => {
        // Ignore window title errors outside a Tauri runtime (e.g. unit tests).
      });
  }, [projectSummary]);

  // Handle native menu bar events emitted from Rust.
  useEffect(() => {
    let unlistenAction: (() => void) | null = null;
    let unlistenRecent: (() => void) | null = null;
    let disposed = false;

    void listen<MenuAction>(MENU_ACTION_EVENT, (event) => {
      switch (event.payload) {
        case 'open-folder':
          void handleOpenFolder();
          break;
        case 'search-nodes':
          if (hasProjectRef.current) {
            setSearchOpen(true);
          }
          break;
        case 'refresh':
          handleRefresh();
          break;
        case 'expand-all':
          handleExpandAll();
          break;
        case 'collapse-all':
          handleCollapseAll();
          break;
        case 'toggle-diff':
          if (hasProjectRef.current) {
            handleToggleDiff();
          }
          break;
        case 'zoom-in':
          if (hasProjectRef.current) {
            triggerViewportAction('zoom-in');
          }
          break;
        case 'zoom-out':
          if (hasProjectRef.current) {
            triggerViewportAction('zoom-out');
          }
          break;
        case 'fit-to-screen':
          if (hasProjectRef.current) {
            triggerViewportAction('fit');
          }
          break;
      }
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlistenAction = fn;
        }
      })
      .catch(() => {
        // Ignore listener registration errors outside a Tauri runtime.
      });

    void listen<string>(MENU_OPEN_RECENT_EVENT, (event) => {
      if (event.payload) {
        void openProjectByPath(event.payload);
      }
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlistenRecent = fn;
        }
      })
      .catch(() => {
        // Ignore listener registration errors outside a Tauri runtime.
      });

    return () => {
      disposed = true;
      unlistenAction?.();
      unlistenRecent?.();
    };
  }, [
    handleCollapseAll,
    handleExpandAll,
    handleOpenFolder,
    handleRefresh,
    handleToggleDiff,
    openProjectByPath,
    triggerViewportAction,
  ]);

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

  const expandedNodeIdSet = useMemo(() => new Set(expandedNodes), [expandedNodes]);

  const availableGraphView = useMemo(() => {
    if (!graphView) {
      return null;
    }
    return diffEnabled && diffOverlay
      ? filterViewByDiffIsolation(graphView, diffOverlay, diffIsolationMode)
      : graphView;
  }, [diffEnabled, diffIsolationMode, diffOverlay, graphView]);

  const displayedGraphView = useMemo(() => {
    if (!availableGraphView) {
      return null;
    }
    return computeFocusWorkingSet(availableGraphView, focusCanvasState);
  }, [availableGraphView, focusCanvasState]);

  const availableEdgeKinds = useMemo(
    () => (displayedGraphView ? collectEdgeKinds(displayedGraphView.edges) : []),
    [displayedGraphView],
  );
  const hiddenEdgeKindSet = useMemo(() => new Set(hiddenEdgeKinds), [hiddenEdgeKinds]);
  const edgeFilter = useMemo<EdgeFilterState>(
    () => ({
      hiddenEdgeKinds: hiddenEdgeKindSet,
      showInferred: showInferredEdges,
    }),
    [hiddenEdgeKindSet, showInferredEdges],
  );

  const handleToggleEdgeKind = useCallback((kind: string) => {
    setHiddenEdgeKinds((prev) =>
      prev.includes(kind) ? prev.filter((item) => item !== kind) : [...prev, kind],
    );
  }, []);

  const handleToggleInferredEdges = useCallback(() => {
    setShowInferredEdges((prev) => !prev);
  }, []);

  const handleResetEdgeFilters = useCallback(() => {
    setHiddenEdgeKinds([]);
    setShowInferredEdges(true);
  }, []);

  useEffect(() => {
    if (!displayedGraphView) {
      setBaseLayoutElements({ nodes: [], edges: [] });
      return;
    }
    let cancelled = false;
    void layoutClusteredGraph(displayedGraphView, {
      expandedNodeIds: expandedNodeIdSet,
      diffOverlay: diffEnabled ? diffOverlay : null,
    })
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
  }, [diffEnabled, diffOverlay, displayedGraphView, expandedNodeIdSet]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;

    void listen<WatchUpdatePayload>(WATCH_UPDATED_EVENT, (event) => {
      const { activity, ...summary } = event.payload;
      setProjectSummary(summary);
      if (activity && activity.changes.length > 0) {
        const now = Date.now();
        setWatchNowMs(now);
        setWatchActivities((prev) => recordWatchActivity(prev, activity));
        setPulsingNodes((prev) => recordPulsingNodes(prev, activity, now));
      }
      void loadGraphForClusters(expandedClustersRef.current);
      if (diffEnabledRef.current) {
        void fetchDiffOverlay();
      }
      const currentImpact = impactHighlightRef.current;
      if (currentImpact) {
        void fetchImpactHighlight(
          currentImpact.targetId,
          currentImpact.targetLabel,
          impactDepthRef.current,
        );
      }
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // Ignore listener registration errors outside a Tauri runtime (e.g. unit tests).
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [fetchDiffOverlay, fetchImpactHighlight, loadGraphForClusters]);

  const recentlyModifiedNodeIds = useMemo(
    () => getActivePulsingNodeIds(pulsingNodes, watchNowMs, prefersReducedMotion),
    [prefersReducedMotion, pulsingNodes, watchNowMs],
  );

  const hiddenNeighborsByNode = useMemo(() => {
    if (!focusCanvasState.active || !availableGraphView || !displayedGraphView) {
      return null;
    }
    return computeHiddenNeighborsByNode(availableGraphView, displayedGraphView, edgeFilter);
  }, [availableGraphView, displayedGraphView, edgeFilter, focusCanvasState.active]);

  const layoutElements = useMemo(() => {
    const decorated = applyVisualDecorations(baseLayoutElements, {
      onToggleCluster: handleToggleCluster,
      onFocusCluster: handleFocusCluster,
      filterQuery,
      edgeFilter,
      diffOverlay: diffEnabled ? diffOverlay : null,
      impactHighlight,
      selectedNodeId,
      selectedNodeIds: multiSelectedNodeIds,
      selectedEdgeId,
      expandedNodeIds: expandedNodeIdSet,
      activeMethod,
      onToggleNodeExpand: handleToggleNodeExpand,
      onSelectMethod: handleSelectMethod,
      pinnedNodeIds: focusCanvasState.pinnedNodeIds,
      recentlyModifiedNodeIds,
      hiddenNeighborsByNode,
    });
    const decoratedWithStructural = applyStructuralDiffDecorations(
      decorated,
      diffEnabled ? structuralDiff : null,
    );
    return {
      ...decoratedWithStructural,
      nodes: applyPositionOverrides(decoratedWithStructural.nodes, positionOverrides),
    };
  }, [
      activeMethod,
      baseLayoutElements,
      diffEnabled,
      diffOverlay,
      edgeFilter,
      expandedNodeIdSet,
      filterQuery,
      focusCanvasState.pinnedNodeIds,
      handleFocusCluster,
      handleSelectMethod,
      handleToggleCluster,
      handleToggleNodeExpand,
      hiddenNeighborsByNode,
      impactHighlight,
      positionOverrides,
      recentlyModifiedNodeIds,
      multiSelectedNodeIds,
      selectedEdgeId,
      selectedNodeId,
      structuralDiff,
    ]);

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
  const isSelectedPinned = Boolean(
    selectedNodeId && focusCanvasState.pinnedNodeIds.has(selectedNodeId),
  );
  const canPruneSelected = canPruneNode(focusCanvasState, selectedNodeId);
  const focusAnchorLabel = useMemo(() => {
    const anchorId = focusCanvasState.anchorNodeId;
    if (!anchorId || !graphView) {
      return anchorId;
    }
    return (
      graphView.nodes.find((node) => node.id === anchorId)?.label ??
      graphView.clusters.find((cluster) => cluster.id === anchorId)?.label ??
      anchorId
    );
  }, [focusCanvasState.anchorNodeId, graphView]);

  const currentNavKey = useMemo(
    () => buildNavigationKey(selectedNodeId, serializeFocusState(focusCanvasState)),
    [focusCanvasState, selectedNodeId],
  );
  const breadcrumbs = useMemo(
    () => toPinnedBreadcrumbItems(pinnedBreadcrumbs, currentNavKey),
    [currentNavKey, pinnedBreadcrumbs],
  );
  const isCurrentPinned = useMemo(
    () => pinnedBreadcrumbs.some((entry) => entry.key === currentNavKey),
    [currentNavKey, pinnedBreadcrumbs],
  );
  const canNavBack = useMemo(
    () => findPrevPinnedStop(pinnedBreadcrumbs, currentNavKey) !== null,
    [currentNavKey, pinnedBreadcrumbs],
  );
  const canNavForward = useMemo(
    () => findNextPinnedStop(pinnedBreadcrumbs, currentNavKey) !== null,
    [currentNavKey, pinnedBreadcrumbs],
  );

  const commandPaletteItems = useMemo<CommandPaletteItem[]>(
    () => [
      {
        id: SHORTCUTS.openProject.id,
        label: SHORTCUTS.openProject.label,
        category: SHORTCUTS.openProject.category,
        shortcut: formatShortcut(SHORTCUTS.openProject),
        disabled: loading,
        disabledReason: loading ? 'Scan in progress' : undefined,
        onSelect: () => void handleOpenFolder(),
      },
      {
        id: SHORTCUTS.rescan.id,
        label: SHORTCUTS.rescan.label,
        category: SHORTCUTS.rescan.category,
        shortcut: formatShortcut(SHORTCUTS.rescan),
        disabled: !hasProject || loading,
        disabledReason: !hasProject ? 'Open a project first' : loading ? 'Scan in progress' : undefined,
        onSelect: handleRefresh,
      },
      {
        id: 'project.forceRescan',
        label: 'Force Full Rescan',
        category: 'Project',
        disabled: !hasProject || loading,
        disabledReason: !hasProject ? 'Open a project first' : loading ? 'Scan in progress' : undefined,
        onSelect: handleForceRescan,
      },
      {
        id: 'project.toggleWatch',
        label: watchEnabled ? 'Stop Watching Files' : 'Watch Files for Changes',
        category: 'Project',
        disabled: !hasProject || watchBusy,
        disabledReason: !hasProject ? 'Open a project first' : undefined,
        onSelect: () => void handleToggleWatch(),
      },
      {
        id: SHORTCUTS.search.id,
        label: SHORTCUTS.search.label,
        category: SHORTCUTS.search.category,
        shortcut: formatShortcut(SHORTCUTS.search),
        disabled: !hasProject,
        disabledReason: !hasProject ? 'Open a project first' : undefined,
        onSelect: () => setSearchOpen(true),
      },
      {
        id: 'graph.expandAll',
        label: 'Expand All Clusters',
        category: 'Graph',
        disabled: !hasClusters || loading,
        disabledReason: !hasClusters ? 'No clusters loaded' : undefined,
        onSelect: handleExpandAll,
      },
      {
        id: 'graph.collapseAll',
        label: 'Collapse All Clusters',
        category: 'Graph',
        disabled: !hasClusters || expandedClusters.length === 0 || loading,
        disabledReason: expandedClusters.length === 0 ? 'All clusters collapsed' : undefined,
        onSelect: handleCollapseAll,
      },
      {
        id: 'graph.isolateFocus',
        label: focusCanvasState.active ? 'Exit Focus Canvas' : 'Isolate Selected Node in Focus Canvas',
        category: 'Graph',
        shortcut: 'F',
        disabled: !hasProject || (!selectedNodeId && !focusCanvasState.active),
        disabledReason: !hasProject ? 'Open a project first' : 'Select a node first',
        onSelect: handleToggleIsolateFocus,
      },
      {
        id: 'graph.togglePinNode',
        label: isSelectedPinned ? 'Unpin Selected Node' : 'Pin Selected Node',
        category: 'Graph',
        disabled: !hasProject || !selectedNodeId,
        disabledReason: !hasProject ? 'Open a project first' : 'Select a node first',
        onSelect: handleTogglePinSelected,
      },
      {
        id: SHORTCUTS.findPath.id,
        label: SHORTCUTS.findPath.label,
        category: SHORTCUTS.findPath.category,
        shortcut: formatShortcut(SHORTCUTS.findPath),
        disabled: multiSelectedNodeIds.size !== 2 || flowLoading,
        disabledReason: multiSelectedNodeIds.size !== 2 ? 'Select exactly 2 nodes' : 'Searching…',
        onSelect: () => void handleFindPathBetweenSelected(),
      },
      {
        id: SHORTCUTS.resetLayout.id,
        label: SHORTCUTS.resetLayout.label,
        category: SHORTCUTS.resetLayout.category,
        shortcut: formatShortcut(SHORTCUTS.resetLayout),
        disabled: !hasProject || !hasPositionOverrides,
        disabledReason: !hasProject
          ? 'Open a project first'
          : !hasPositionOverrides
            ? 'No custom node positions saved'
            : undefined,
        onSelect: handleResetLayout,
      },
      {
        id: SHORTCUTS.viewDiff.id,
        label: diffEnabled ? 'Disable Git Diff Overlay' : 'Enable Git Diff Overlay',
        category: SHORTCUTS.viewDiff.category,
        shortcut: formatShortcut(SHORTCUTS.viewDiff),
        disabled: !hasProject || loading || diffLoading,
        disabledReason: !hasProject ? 'Open a project first' : undefined,
        onSelect: handleToggleDiff,
      },
      {
        id: SHORTCUTS.toggleSidebar.id,
        label: SHORTCUTS.toggleSidebar.label,
        category: SHORTCUTS.toggleSidebar.category,
        shortcut: formatShortcut(SHORTCUTS.toggleSidebar),
        onSelect: () => setSidebarOpen((prev) => !prev),
      },
      {
        id: SHORTCUTS.togglePanel.id,
        label: SHORTCUTS.togglePanel.label,
        category: SHORTCUTS.togglePanel.category,
        shortcut: formatShortcut(SHORTCUTS.togglePanel),
        onSelect: handleTogglePanel,
      },
      {
        id: SHORTCUTS.viewExplorer.id,
        label: SHORTCUTS.viewExplorer.label,
        category: SHORTCUTS.viewExplorer.category,
        shortcut: formatShortcut(SHORTCUTS.viewExplorer),
        onSelect: () => {
          setActiveSidebarView('explorer');
          setSidebarOpen(true);
        },
      },
      {
        id: SHORTCUTS.viewDiagnostics.id,
        label: SHORTCUTS.viewDiagnostics.label,
        category: SHORTCUTS.viewDiagnostics.category,
        shortcut: formatShortcut(SHORTCUTS.viewDiagnostics),
        disabled: !hasProject,
        disabledReason: !hasProject ? 'Open a project first' : undefined,
        onSelect: () => void handleTogglePanelTab('diagnostics'),
      },
      {
        id: SHORTCUTS.toggleDiff.id,
        label: SHORTCUTS.toggleDiff.label,
        category: SHORTCUTS.toggleDiff.category,
        shortcut: formatShortcut(SHORTCUTS.toggleDiff),
        onSelect: () => setInspectorHidden((prev) => !prev),
      },
      {
        id: SHORTCUTS.settings.id,
        label: SHORTCUTS.settings.label,
        category: SHORTCUTS.settings.category,
        shortcut: formatShortcut(SHORTCUTS.settings),
        onSelect: () => setSettingsOpen(true),
      },
    ],
    [
      diffEnabled,
      diffLoading,
      expandedClusters.length,
      flowLoading,
      focusCanvasState.active,
      handleCollapseAll,
      handleExpandAll,
      handleFindPathBetweenSelected,
      handleForceRescan,
      handleOpenFolder,
      handleRefresh,
      handleResetLayout,
      handleToggleDiff,
      handleToggleIsolateFocus,
      handleTogglePanelTab,
      handleTogglePinSelected,
      handleToggleWatch,
      hasClusters,
      hasPositionOverrides,
      hasProject,
      isSelectedPinned,
      loading,
      multiSelectedNodeIds.size,
      selectedNodeId,
      watchBusy,
      watchEnabled,
    ],
  );

  return (
    <div className="arch-app">
      <header className="arch-toolbar">
        {hasProject && projectBasename && (
          <h1 className="sr-only">{`${projectBasename} — ArchSeam`}</h1>
        )}
        <div className="arch-toolbar-group">
          <button
            type="button"
            className="arch-icon-btn arch-icon-btn--primary"
            aria-label="Open Folder"
            onClick={() => void handleOpenFolder()}
            disabled={loading}
            title={`Open Folder (${formatShortcut(SHORTCUTS.openProject)})`}
          >
            <IconFolderOpen />
          </button>
          {recentProjects.length > 0 && (
            <div className="arch-recent-anchor" ref={recentAnchorRef}>
              <button
                type="button"
                className="arch-btn"
                aria-expanded={recentMenuOpen}
                aria-haspopup="true"
                onClick={() => setRecentMenuOpen((prev) => !prev)}
                disabled={loading}
                title="Open a recently viewed project"
              >
                Recent
              </button>
              {recentMenuOpen && (
                <ul className="arch-recent-menu" aria-label="Recent projects">
                  {recentProjects.map((projectPath) => (
                    <li key={projectPath} className="arch-recent-menu-row">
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
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
          <WorktreeSwitcher
            worktrees={worktrees}
            disabled={!hasProject || loading}
            onSelectWorktree={(path) => void handleSwitchWorktree(path)}
          />
          <button
            type="button"
            className="arch-icon-btn"
            aria-label="Refresh project graph"
            onClick={handleRefresh}
            disabled={!hasProject || loading}
            title={`Refresh project graph (${formatShortcut(SHORTCUTS.rescan)})`}
          >
            <IconRefresh />
          </button>
          <button
            type="button"
            className={watchEnabled ? 'arch-icon-btn arch-icon-btn--active' : 'arch-icon-btn'}
            aria-label={watchEnabled ? 'Stop watching files' : 'Watch files'}
            aria-pressed={watchEnabled}
            onClick={() => void handleToggleWatch()}
            disabled={!hasProject || watchBusy}
            title={watchEnabled ? 'Watching source files for edits' : 'Watch source files and incrementally rescan'}
          >
            <IconActivity />
          </button>
          <button
            type="button"
            className={diffEnabled ? 'arch-icon-btn arch-icon-btn--active' : 'arch-icon-btn'}
            aria-label="Toggle Git diff overlay"
            aria-pressed={diffEnabled}
            onClick={handleToggleDiff}
            disabled={!hasProject || loading || diffLoading}
            title={`Toggle Git diff overlay (${formatShortcut(SHORTCUTS.viewDiff)})`}
          >
            <IconGitDiff />
          </button>
          <button
            type="button"
            className={showPrReview || activePrReview ? 'arch-btn arch-btn--active' : 'arch-btn'}
            aria-label="PR Review"
            aria-pressed={showPrReview || activePrReview !== null}
            onClick={() => {
              const nextOpen = !(showPrReview && sidebarOpen && activeSidebarView === 'diff');
              setShowPrReview(nextOpen);
              if (nextOpen) {
                setActiveSidebarView('diff');
                setSidebarOpen(true);
              }
            }}
            disabled={!hasProject}
            title="Review an open GitHub pull request"
          >
            {activePrReview ? `PR #${activePrReview.pr.number}` : 'PR Review'}
          </button>
          {diffEnabled && diffOverlay && (
            <span
              className="arch-diff-summary"
              title={
                diffOverlay.diff_mode === 'uncommitted'
                  ? `Uncommitted changes vs HEAD: ${diffOverlay.summary.changed_files} changed files`
                  : diffOverlay.merge_base
                    ? `Merge-base ${diffOverlay.merge_base.slice(0, 7)} (${diffOverlay.base_ref}): ${diffOverlay.summary.changed_files} changed files`
                    : `Diff against ${diffOverlay.base_ref}: ${diffOverlay.summary.changed_files} changed files`
              }
            >
              <span className="arch-pill arch-pill--diff-added">
                {`+${diffOverlay.summary.added_nodes}`}
                <span className="sr-only"> added</span>
              </span>
              <span className="arch-pill arch-pill--diff-modified">
                {`~${diffOverlay.summary.modified_nodes}`}
                <span className="sr-only"> modified</span>
              </span>
              <span className="arch-pill arch-pill--diff-impacted">
                {`!${diffOverlay.summary.impacted_nodes}`}
                <span className="sr-only"> impacted</span>
              </span>
            </span>
          )}
        </div>

        <div className="arch-toolbar-group">
          <button
            ref={searchTriggerRef}
            type="button"
            className="arch-icon-btn"
            aria-label="Search nodes"
            onClick={() => setSearchOpen(true)}
            disabled={!hasProject}
            title={`Search all nodes (${formatShortcut(SHORTCUTS.search)})`}
          >
            <IconSearch />
          </button>
          <button
            type="button"
            className="arch-icon-btn"
            aria-label="Expand all clusters"
            onClick={handleExpandAll}
            disabled={!hasClusters || loading}
            title="Expand all clusters (up to safety limit)"
          >
            <IconExpandAll />
          </button>
          <button
            type="button"
            className="arch-icon-btn"
            aria-label="Collapse all clusters"
            onClick={handleCollapseAll}
            disabled={!hasClusters || expandedClusters.length === 0 || loading}
            title="Collapse all expanded clusters"
          >
            <IconCollapseAll />
          </button>
          <button
            type="button"
            className={
              focusCanvasState.active && focusCanvasState.anchorNodeId === selectedNodeId
                ? 'arch-icon-btn arch-icon-btn--active'
                : 'arch-icon-btn'
            }
            aria-label="Isolate selected node in Focus Canvas"
            aria-pressed={focusCanvasState.active && focusCanvasState.anchorNodeId === selectedNodeId}
            onClick={handleToggleIsolateFocus}
            disabled={!hasProject || (!selectedNodeId && !focusCanvasState.active)}
            title="Toggle Isolate Focus Canvas on the selected node (F)"
          >
            <IconFitView />
          </button>
          <button
            type="button"
            className={isSelectedPinned ? 'arch-icon-btn arch-icon-btn--active' : 'arch-icon-btn'}
            aria-label={isSelectedPinned ? 'Unpin selected node' : 'Pin selected node'}
            aria-pressed={isSelectedPinned}
            onClick={handleTogglePinSelected}
            disabled={!hasProject || !selectedNodeId}
            title={
              isSelectedPinned
                ? 'Unpin the selected node from Focus Canvas'
                : 'Pin the selected node so it stays visible in Focus Canvas'
            }
          >
            <IconPin />
          </button>
          {focusCanvasState.active && (
            <button
              type="button"
              className="arch-icon-btn"
              aria-label="Prune selected node from Focus Canvas"
              onClick={handlePruneSelected}
              disabled={!canPruneSelected}
              title={
                !selectedNodeId
                  ? 'Select a node to hide from Focus Canvas'
                  : isSelectedPinned
                    ? 'Unpin this node before hiding it'
                    : selectedNodeId === focusCanvasState.anchorNodeId
                      ? 'The focused anchor node cannot be hidden'
                      : 'Hide selected node from Focus Canvas (Del or X)'
              }
            >
              <IconClose />
            </button>
          )}
          {multiSelectedNodeIds.size === 2 && (
            <button
              type="button"
              className="arch-icon-btn arch-icon-btn--active"
              aria-label="Find Path"
              onClick={() => void handleFindPathBetweenSelected()}
              disabled={flowLoading}
              title={`Find Path (${formatShortcut(SHORTCUTS.findPath)})`}
            >
              <IconPath />
            </button>
          )}
          {!focusCanvasState.active && multiSelectedNodeIds.size > 1 && (
            <button
              type="button"
              className="arch-icon-btn arch-icon-btn--active"
              aria-label={formatContextCopyLabel(
                contextExportFeedback,
                contextTargetIds.length,
                'selection',
              )}
              onClick={() => void handleCopyFocusedContext()}
              disabled={contextExportFeedback.status === 'copying'}
              title="Copy Markdown AI context packet for all selected nodes"
            >
              <IconCopy />
            </button>
          )}
          <input
            ref={filterInputRef}
            type="search"
            className="arch-filter-input"
            aria-label="Filter visible clusters and entities"
            placeholder="Filter visible nodes…"
            title={`Filter visible nodes (${formatShortcut(SHORTCUTS.fitView)})`}
            spellCheck={false}
            autoComplete="off"
            value={filterQuery}
            onChange={(event) => setFilterQuery(event.target.value)}
            disabled={!hasClusters}
          />
          <span className="arch-toolbar-sep" aria-hidden="true" />
          <button
            type="button"
            className={sidebarOpen ? 'arch-icon-btn arch-icon-btn--active' : 'arch-icon-btn'}
            aria-label="Toggle sidebar"
            aria-pressed={sidebarOpen}
            onClick={() => setSidebarOpen((prev) => !prev)}
            title={`Toggle Sidebar (${formatShortcut(SHORTCUTS.toggleSidebar)})`}
          >
            <IconSidebar />
          </button>
          <button
            type="button"
            className={panelOpen ? 'arch-icon-btn arch-icon-btn--active' : 'arch-icon-btn'}
            aria-label="Toggle bottom panel"
            aria-pressed={panelOpen}
            onClick={handleTogglePanel}
            title={`Toggle Bottom Panel (${formatShortcut(SHORTCUTS.togglePanel)})`}
          >
            <IconPanel />
          </button>
          <button
            type="button"
            className="arch-icon-btn"
            aria-label="Command Palette"
            onClick={() => setCommandPaletteOpen(true)}
            title={`Command Palette (${formatShortcut(SHORTCUTS.commandPalette)})`}
          >
            <IconCommand />
          </button>
          <button
            ref={settingsTriggerRef}
            type="button"
            className="arch-icon-btn"
            aria-label="Settings"
            onClick={() => setSettingsOpen(true)}
            title={`Settings (${formatShortcut(SHORTCUTS.settings)})`}
          >
            <IconSettings />
          </button>
        </div>
      </header>

      <div className="arch-shell">
        <ActivityBar
          activeView={activeSidebarView}
          sidebarOpen={sidebarOpen}
          panelOpen={panelOpen}
          activePanelTab={activePanelTab}
          diagnosticCount={projectSummary?.diagnostic_count ?? 0}
          hasProject={hasProject}
          onSelectView={handleSelectSidebarView}
          onTogglePanelTab={handleTogglePanelTab}
          onOpenSettings={() => setSettingsOpen(true)}
          onOpenCommandPalette={() => setCommandPaletteOpen(true)}
        />

        {sidebarOpen && (
          <>
          <aside
            className="arch-sidebar"
            aria-label="Sidebar"
            style={{ width: panelSizes.sidebarWidth, flexBasis: panelSizes.sidebarWidth }}
          >
            <div className="arch-sidebar-header">
              <span>
                {activeSidebarView === 'explorer'
                  ? 'Explorer'
                  : activeSidebarView === 'diff'
                    ? 'Git Diff'
                    : 'Saved Views'}
              </span>
              <button
                type="button"
                className="arch-icon-btn arch-icon-btn--subtle"
                aria-label="Close sidebar"
                title={`Close Sidebar (${formatShortcut(SHORTCUTS.toggleSidebar)})`}
                onClick={() => setSidebarOpen(false)}
              >
                <IconClose size={14} />
              </button>
            </div>
            <div className="arch-sidebar-body">
              {activeSidebarView === 'explorer' && (
                <>
                  <div className="arch-sidebar-section">
                    <h3 className="arch-sidebar-section-title">Project</h3>
                    <div className="arch-sidebar-row">
                      <button
                        type="button"
                        className="arch-btn"
                        onClick={handleForceRescan}
                        disabled={!hasProject || loading}
                        title="Bypass cache and run a full project rescan"
                      >
                        Force Rescan
                      </button>
                      <button
                        type="button"
                        className="arch-btn"
                        onClick={() => triggerViewportAction('fit')}
                        disabled={!hasClusters}
                      >
                        Fit View
                      </button>
                      <button
                        type="button"
                        className="arch-btn"
                        onClick={handleResetLayout}
                        disabled={!hasProject || !hasPositionOverrides}
                        title={`Reset Layout (${formatShortcut(SHORTCUTS.resetLayout)})`}
                      >
                        Reset Layout
                      </button>
                    </div>
                  </div>
                  <div className="arch-sidebar-section">
                    <h3 className="arch-sidebar-section-title">Clusters</h3>
                    {graphView && graphView.clusters.length > 0 ? (
                      <ul className="arch-sidebar-list">
                        {graphView.clusters.map((cluster) => {
                          const isExpanded = expandedClusters.includes(cluster.id);
                          return (
                            <li key={cluster.id}>
                              <button
                                type="button"
                                className={
                                  isExpanded
                                    ? 'arch-sidebar-item-btn arch-sidebar-item-btn--active'
                                    : 'arch-sidebar-item-btn'
                                }
                                onClick={() => handleToggleCluster(cluster.id)}
                              >
                                <span>{cluster.label}</span>
                                <span>{cluster.node_count}</span>
                              </button>
                            </li>
                          );
                        })}
                      </ul>
                    ) : (
                      <p className="arch-sidebar-empty">No clusters loaded.</p>
                    )}
                  </div>
                </>
              )}

              {activeSidebarView === 'diff' && (
                <>
                  <div className="arch-sidebar-section">
                    <h3 className="arch-sidebar-section-title">Mode</h3>
                    <div className="arch-segmented" role="group" aria-label="Diff panel mode">
                      <button
                        type="button"
                        className={
                          !showPrReview
                            ? 'arch-segmented-btn arch-segmented-btn--active'
                            : 'arch-segmented-btn'
                        }
                        aria-pressed={!showPrReview}
                        onClick={() => setShowPrReview(false)}
                      >
                        Local Diff
                      </button>
                      <button
                        type="button"
                        className={
                          showPrReview
                            ? 'arch-segmented-btn arch-segmented-btn--active'
                            : 'arch-segmented-btn'
                        }
                        aria-pressed={showPrReview}
                        onClick={() => setShowPrReview(true)}
                      >
                        PR Review
                      </button>
                    </div>
                  </div>
                  {showPrReview ? (
                    <PrReviewPanel
                      projectLoaded={hasProject}
                      activePrReview={activePrReview}
                      onLoadPrReview={handleLoadPrReview}
                      onExitPrReview={handleExitPrReview}
                      onSelectNode={handleFocusWatchNode}
                    />
                  ) : (
                    <>
                  <div className="arch-sidebar-section">
                    <h3 className="arch-sidebar-section-title">Overlay</h3>
                    <button
                      type="button"
                      className={diffEnabled ? 'arch-btn arch-btn--active' : 'arch-btn'}
                      aria-pressed={diffEnabled}
                      onClick={handleToggleDiff}
                      disabled={!hasProject || loading || diffLoading}
                    >
                      {diffEnabled ? 'Diff Overlay Active' : 'Enable Diff Overlay'}
                    </button>
                  </div>
                  {diffEnabled && (
                    <>
                      <div className="arch-sidebar-section">
                        <h3 className="arch-sidebar-section-title">Comparison Mode</h3>
                        <div className="arch-segmented" role="group" aria-label="Git diff comparison mode">
                          <button
                            type="button"
                            className={
                              diffMode === 'merge_base'
                                ? 'arch-segmented-btn arch-segmented-btn--active'
                                : 'arch-segmented-btn'
                            }
                            aria-pressed={diffMode === 'merge_base'}
                            onClick={() => handleDiffModeChange('merge_base')}
                            disabled={!hasProject || diffLoading}
                          >
                            Branch vs base
                          </button>
                          <button
                            type="button"
                            className={
                              diffMode === 'uncommitted'
                                ? 'arch-segmented-btn arch-segmented-btn--active'
                                : 'arch-segmented-btn'
                            }
                            aria-pressed={diffMode === 'uncommitted'}
                            onClick={() => handleDiffModeChange('uncommitted')}
                            disabled={!hasProject || diffLoading}
                          >
                            Uncommitted only
                          </button>
                        </div>
                      </div>
                      {diffMode === 'merge_base' && (
                        <div className="arch-sidebar-section">
                          <h3 className="arch-sidebar-section-title">Base Ref</h3>
                          <div className="arch-sidebar-row">
                            <input
                              type="text"
                              className="arch-ref-input"
                              aria-label="Base Git ref for diff overlay"
                              placeholder="main"
                              spellCheck={false}
                              autoComplete="off"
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
                          </div>
                        </div>
                      )}
                      <div className="arch-sidebar-section">
                        <h3 className="arch-sidebar-section-title">Isolation</h3>
                        <div className="arch-segmented" role="group" aria-label="Diff isolation filter">
                          <button
                            type="button"
                            className={
                              diffIsolationMode === 'all'
                                ? 'arch-segmented-btn arch-segmented-btn--active'
                                : 'arch-segmented-btn'
                            }
                            aria-pressed={diffIsolationMode === 'all'}
                            onClick={() => setDiffIsolationMode('all')}
                          >
                            All
                          </button>
                          <button
                            type="button"
                            className={
                              diffIsolationMode === 'changed_only'
                                ? 'arch-segmented-btn arch-segmented-btn--active'
                                : 'arch-segmented-btn'
                            }
                            aria-pressed={diffIsolationMode === 'changed_only'}
                            onClick={() => setDiffIsolationMode('changed_only')}
                          >
                            Changed Only
                          </button>
                          <button
                            type="button"
                            className={
                              diffIsolationMode === 'changed_and_impacted'
                                ? 'arch-segmented-btn arch-segmented-btn--active'
                                : 'arch-segmented-btn'
                            }
                            aria-pressed={diffIsolationMode === 'changed_and_impacted'}
                            onClick={() => setDiffIsolationMode('changed_and_impacted')}
                          >
                            Changed + Blast Radius
                          </button>
                        </div>
                      </div>
                    </>
                  )}
                    </>
                  )}
                </>
              )}

              {activeSidebarView === 'views' && (
                <div className="arch-sidebar-section">
                  <h3 className="arch-sidebar-section-title">Saved Views</h3>
                  {savedViews.length > 0 ? (
                    <ul className="arch-sidebar-list">
                      {savedViews.map((view) => (
                        <li key={view.id}>
                          <button
                            type="button"
                            className="arch-sidebar-item-btn"
                            onClick={() => handleOpenSavedView(view)}
                          >
                            <span>{view.name}</span>
                          </button>
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <p className="arch-sidebar-empty">No saved views yet.</p>
                  )}
                </div>
              )}
            </div>
          </aside>
          <ResizeHandle
            orientation="vertical"
            label="Resize sidebar"
            value={panelSizes.sidebarWidth}
            min={PANEL_SIZE_BOUNDS.sidebarWidth.min}
            max={PANEL_SIZE_BOUNDS.sidebarWidth.max}
            defaultValue={PANEL_SIZE_BOUNDS.sidebarWidth.default}
            onChange={(next) => updatePanelSize('sidebarWidth', next)}
            onReset={() => resetPanelSize('sidebarWidth')}
            onCollapse={() => setSidebarOpen(false)}
          />
          </>
        )}

        <div className="arch-main-column">
          <NavigationBar
            breadcrumbs={breadcrumbs}
            canBack={canNavBack}
            canForward={canNavForward}
            savedViews={savedViews}
            hasProject={hasProject}
            canPinBreadcrumb={hasProject}
            isCurrentPinned={isCurrentPinned}
            onBack={handleNavBack}
            onForward={handleNavForward}
            onJumpBreadcrumb={handleJumpBreadcrumb}
            onPinBreadcrumb={handlePinBreadcrumb}
            onClearBreadcrumbs={handleClearBreadcrumbs}
            onSaveView={handleSaveView}
            onOpenSavedView={handleOpenSavedView}
            onRenameSavedView={handleRenameSavedView}
            onDeleteSavedView={handleDeleteSavedView}
          />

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

          {graphView && (
            <LargeGraphPrompt
              open={largeGraphPromptOpen}
              totalNodeCount={graphView.total_node_count}
              revealedNodeCount={graphView.nodes.length}
              remainingClusterCount={graphView.clusters.filter(
                (cluster) => !expandedClusters.includes(cluster.id),
              ).length}
              batchSize={PROGRESSIVE_REVEAL_BATCH_SIZE}
              busy={loading}
              onRevealBatch={handleRevealNextBatch}
              onExpandAll={handleExpandAllAnyway}
              onDismiss={() => setLargeGraphPromptOpen(false)}
            />
          )}

          {diffEnabled && (
            <StructuralDiffAlerts
              data={structuralDiff}
              loading={structuralDiffLoading}
              error={structuralDiffError}
              onFocusNode={handleFocusWatchNode}
            />
          )}

      {flowBanner && (
        <div
          className={
            flowBanner.kind === 'empty'
              ? 'arch-banner arch-banner--mode'
              : 'arch-banner arch-banner--focus'
          }
          role="status"
          aria-live="polite"
        >
          <div className="arch-banner-mode-group">
            <span className="arch-badge arch-badge--focus">
              {flowBanner.kind === 'trace'
                ? 'Flow Trace'
                : flowBanner.kind === 'path'
                  ? 'Path Finder'
                  : 'No Path'}
            </span>
            <span className="arch-banner-text">
              {flowBanner.message}
              {flowBanner.truncated ? ' (capped)' : ''}
            </span>
          </div>
          <button
            type="button"
            className="arch-btn"
            onClick={() => setFlowBanner(null)}
          >
            Dismiss
          </button>
        </div>
      )}

      {focusCanvasState.active && (
        <div className="arch-banner arch-banner--focus" role="status" aria-live="polite">
          <div className="arch-banner-mode-group">
            <span className="arch-badge arch-badge--focus">Focus Canvas</span>
            <span className="arch-banner-text">
              <strong>{focusAnchorLabel}</strong>
              {displayedGraphView
                ? ` — ${displayedGraphView.nodes.length} nodes shown`
                : ''}
              {focusCanvasState.pinnedNodeIds.size > 0
                ? `, ${focusCanvasState.pinnedNodeIds.size} pinned`
                : ''}
              {focusCanvasState.prunedNodeIds.size > 0
                ? `, ${focusCanvasState.prunedNodeIds.size} hidden`
                : ''}
            </span>
          </div>
          <div className="arch-toolbar-group">
            <button
              type="button"
              className={
                contextExportFeedback.status === 'copied'
                  ? 'arch-btn arch-btn--active'
                  : 'arch-btn'
              }
              onClick={() => void handleCopyFocusedContext()}
              disabled={
                contextTargetIds.length === 0 || contextExportFeedback.status === 'copying'
              }
              title="Copy Markdown AI context packet for the focused, pinned, or selected nodes (Shift/Ctrl/Cmd+Click to multi-select)"
            >
              {formatContextCopyLabel(
                contextExportFeedback,
                contextTargetIds.length,
                'focused',
              )}
            </button>
            {focusCanvasState.prunedNodeIds.size > 0 && (
              <button
                type="button"
                className="arch-btn"
                onClick={handleRestorePruned}
              >
                {`Restore Hidden (${focusCanvasState.prunedNodeIds.size})`}
              </button>
            )}
            <button
              type="button"
              className="arch-btn"
              onClick={handleExitFocusCanvas}
            >
              Return to Full Map
            </button>
          </div>
        </div>
      )}

      {focusedDomain && (
        <div className="arch-banner arch-banner--mode" role="status" aria-live="polite">
          <div className="arch-banner-mode-group">
            <span className="arch-badge arch-badge--kind-domain">Feature Focus</span>
            <span className="arch-banner-text">
              <strong>{focusedDomain}</strong>
              {graphView ? ` (${graphView.total_node_count} nodes)` : ''}
            </span>
            <select
              className="arch-editor-select arch-banner-select"
              aria-label="Feature focus traversal depth"
              value={focusDepth}
              onChange={(event) => {
                const next = Number.parseInt(event.target.value, 10);
                if (Number.isFinite(next)) {
                  handleFocusDepthChange(next);
                }
              }}
            >
              {[1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map((depth) => (
                <option key={depth} value={depth}>
                  {`${depth} ${depth === 1 ? 'hop' : 'hops'}`}
                </option>
              ))}
            </select>
          </div>
          <button
            type="button"
            className="arch-btn"
            onClick={handleClearFocus}
            disabled={loading}
          >
            Return to Full Graph
          </button>
        </div>
      )}

      {impactHighlight && (
        <div className="arch-banner arch-banner--impact" role="status" aria-live="polite">
          <div className="arch-banner-mode-group">
            <span className="arch-badge arch-badge--impact">Impact Mode</span>
            <span className="arch-banner-text">
              <strong>{impactHighlight.targetLabel}</strong>
              {` — ${impactHighlight.impactedCount} reverse ${impactHighlight.impactedCount === 1 ? 'dependent' : 'dependents'} (≤ ${impactHighlight.maxDepth} ${impactHighlight.maxDepth === 1 ? 'hop' : 'hops'})`}
            </span>
            <select
              className="arch-editor-select arch-banner-select"
              aria-label="Active impact traversal depth"
              value={impactDepth}
              onChange={(event) => {
                const next = Number.parseInt(event.target.value, 10);
                if (Number.isFinite(next)) {
                  handleImpactDepthChange(next);
                }
              }}
            >
              {[1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map((depth) => (
                <option key={depth} value={depth}>
                  {`${depth} ${depth === 1 ? 'hop' : 'hops'}`}
                </option>
              ))}
            </select>
          </div>
          <button
            type="button"
            className="arch-btn"
            onClick={handleClearImpact}
          >
            Exit Impact Mode
          </button>
        </div>
      )}

      {hasClusters && availableEdgeKinds.length > 0 && (
        <EdgeFilterBar
          kinds={availableEdgeKinds}
          hiddenKinds={hiddenEdgeKindSet}
          showInferred={showInferredEdges}
          onToggleKind={handleToggleEdgeKind}
          onToggleInferred={handleToggleInferredEdges}
          onReset={handleResetEdgeFilters}
        />
      )}

      <main
        className="arch-main"
        style={{ '--arch-inspector-width': `${panelSizes.inspectorWidth}px` } as CSSProperties}
      >
        {loading && (
          <div className="arch-loading-pill" role="status" aria-live="polite">
            Scanning architecture graph…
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
              ArchSeam scanned this folder but did not detect any architectural clusters.
            </p>
          </section>
        )}

        {hasClusters && (
          <div
            className={loading ? 'arch-canvas-host arch-canvas--loading' : 'arch-canvas-host'}
            aria-busy={loading}
          >
            <Canvas
              nodes={layoutElements.nodes}
              edges={layoutElements.edges}
              colorMode={resolvedColorScheme}
              focusTarget={focusTarget}
              viewportAction={viewportAction}
              onSelectEntity={handleSelectEntity}
              onSelectEdge={setSelectedEdgeId}
              onExpandNeighbors={handleExpandFocusNeighbors}
              onNodePositionChange={handleNodePositionChange}
            />
          </div>
        )}

        {selectedNodeId && !inspectorHidden && (
          <>
          <ResizeHandle
            orientation="vertical"
            invertDelta
            label="Resize inspector"
            value={panelSizes.inspectorWidth}
            min={PANEL_SIZE_BOUNDS.inspectorWidth.min}
            max={PANEL_SIZE_BOUNDS.inspectorWidth.max}
            defaultValue={PANEL_SIZE_BOUNDS.inspectorWidth.default}
            onChange={(next) => updatePanelSize('inspectorWidth', next)}
            onReset={() => resetPanelSize('inspectorWidth')}
            onCollapse={() => setInspectorHidden(true)}
          />
          <NodeInspector
            details={nodeDetails}
            loading={detailsLoading}
            error={detailsError}
            diffStatus={selectedDiffStatus}
            diffActive={diffEnabled}
            diffBaseRef={diffOverlay?.base_ref ?? baseRef}
            diffMode={diffMode}
            editorCommand={editorCommand}
            impactActive={impactHighlight?.targetId === selectedNodeId}
            impactDepth={impactDepth}
            impactLoading={impactLoading}
            activeMethodName={
              activeMethod && activeMethod.nodeId === selectedNodeId
                ? activeMethod.methodName
                : null
            }
            onSelectMethod={handleSelectMethod}
            onImpactDepthChange={handleImpactDepthChange}
            onTriggerImpact={(nodeId, label, depth) => void fetchImpactHighlight(nodeId, label, depth)}
            onClearImpact={handleClearImpact}
            flowLoading={flowLoading}
            onTraceFlow={(nodeId, label, depth) => void handleTraceDownstreamFlow(nodeId, label, depth)}
            onClose={() => handleSelectEntity(null)}
            onSelectNeighbor={handleSelectNeighbor}
            onCopyContext={handleCopyContext}
          />
          </>
        )}
      </main>

          {panelOpen && (
            <>
            <ResizeHandle
              orientation="horizontal"
              invertDelta
              label="Resize bottom panel"
              value={effectiveBottomPanelHeight}
              min={PANEL_SIZE_BOUNDS.bottomPanelHeight.min}
              max={maxBottomHeight}
              defaultValue={PANEL_SIZE_BOUNDS.bottomPanelHeight.default}
              onChange={(next) => updatePanelSize('bottomPanelHeight', next)}
              onReset={() => resetPanelSize('bottomPanelHeight')}
              onCollapse={() => setPanelOpen(false)}
            />
            <section
              className="arch-bottom-panel"
              aria-label="Bottom panel"
              style={{
                height: effectiveBottomPanelHeight,
                flexBasis: effectiveBottomPanelHeight,
              }}
            >
              <div className="arch-bottom-panel-header">
                <div className="arch-bottom-panel-tabs" role="tablist" aria-label="Panel tabs">
                  <button
                    type="button"
                    role="tab"
                    aria-selected={activePanelTab === 'diagnostics'}
                    className={
                      activePanelTab === 'diagnostics'
                        ? 'arch-bottom-panel-tab arch-bottom-panel-tab--active'
                        : 'arch-bottom-panel-tab'
                    }
                    onClick={() => {
                      setActivePanelTab('diagnostics');
                      setDiagnosticsOpen(true);
                      if (projectSummary) {
                        void fetchDiagnosticsList();
                      }
                    }}
                  >
                    {`Diagnostics (${projectSummary?.diagnostic_count ?? 0})`}
                  </button>
                  <button
                    type="button"
                    role="tab"
                    aria-selected={activePanelTab === 'removed'}
                    className={
                      activePanelTab === 'removed'
                        ? 'arch-bottom-panel-tab arch-bottom-panel-tab--active'
                        : 'arch-bottom-panel-tab'
                    }
                    onClick={() => setActivePanelTab('removed')}
                  >
                    {`Removed (${diffEnabled && diffOverlay ? diffOverlay.removed_files.length : 0})`}
                  </button>
                  <button
                    type="button"
                    role="tab"
                    aria-selected={activePanelTab === 'watch'}
                    className={
                      activePanelTab === 'watch'
                        ? 'arch-bottom-panel-tab arch-bottom-panel-tab--active'
                        : 'arch-bottom-panel-tab'
                    }
                    onClick={() => setActivePanelTab('watch')}
                  >
                    {`Watch (${watchActivities.length})`}
                  </button>
                </div>
                <button
                  type="button"
                  className="arch-icon-btn arch-icon-btn--subtle"
                  aria-label="Close bottom panel"
                  title={`Close Bottom Panel (${formatShortcut(SHORTCUTS.togglePanel)})`}
                  onClick={() => {
                    setPanelOpen(false);
                    setDiagnosticsOpen(false);
                  }}
                >
                  <IconClose size={14} />
                </button>
              </div>
              <div className="arch-bottom-panel-body">
                {activePanelTab === 'diagnostics' && (
                  <DiagnosticsDrawer
                    open
                    diagnostics={diagnostics}
                    loading={diagnosticsLoading}
                    error={diagnosticsError}
                    onClose={() => {
                      setDiagnosticsOpen(false);
                      setPanelOpen(false);
                    }}
                  />
                )}
                {activePanelTab === 'removed' && (
                  diffEnabled && diffOverlay && diffOverlay.removed_files.length > 0 ? (
                    <RemovedFilesBar
                      baseRef={diffOverlay.base_ref}
                      removedFiles={diffOverlay.removed_files}
                    />
                  ) : (
                    <p className="arch-sidebar-empty" style={{ padding: '12px' }}>
                      No removed files in active Git diff.
                    </p>
                  )
                )}
                {activePanelTab === 'watch' && (
                  watchEnabled && watchActivities.length > 0 ? (
                    <WatchActivityStrip
                      active={watchEnabled}
                      entries={watchActivities}
                      nowMs={watchNowMs}
                      onFocusNode={handleFocusWatchNode}
                    />
                  ) : (
                    <p className="arch-sidebar-empty" style={{ padding: '12px' }}>
                      {watchEnabled ? 'Watching for file changes…' : 'Enable Watch mode to stream activity.'}
                    </p>
                  )
                )}
              </div>
            </section>
            </>
          )}
        </div>
      </div>

      <SearchModal
        open={searchOpen}
        onClose={() => setSearchOpen(false)}
        onSelect={handleSelectSearchResult}
        triggerRef={searchTriggerRef}
      />

      <SettingsModal
        open={settingsOpen}
        editorCommand={editorCommand}
        onEditorCommandChange={handleEditorCommandChange}
        themePalette={themePalette}
        onThemePaletteChange={handleThemePaletteChange}
        colorScheme={colorScheme}
        onColorSchemeChange={handleColorSchemeChange}
        onClose={() => setSettingsOpen(false)}
        triggerRef={settingsTriggerRef}
      />

      <CommandPalette
        open={commandPaletteOpen}
        commands={commandPaletteItems}
        onClose={() => setCommandPaletteOpen(false)}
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
