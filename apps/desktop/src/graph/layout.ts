import ELK, { type ElkExtendedEdge, type ElkNode } from 'elkjs/lib/elk.bundled.js';
import { MarkerType, type Edge, type Node } from '@xyflow/react';
import type {
  ClusterSummary,
  ClusteredEdge,
  ClusteredGraphView,
  ClusteredNode,
  DeletedNodeInfo,
  DiffBadgeCounts,
  GitDiffOverlay,
  NodeDiffSpans,
  RuntimeSignals,
} from '../api/tauri';
import {
  computeNodeDegrees,
  matchesEdgeFilter,
  type EdgeFilterState,
} from './filters';
import type { NodeHiddenNeighbors } from './focus';
import {
  getImpactRole,
  getMinImpactDepth,
  type ImpactHighlightMap,
  type ImpactRole,
} from './impact';
import {
  buildNeighborHighlight,
  getNeighborEdgeDirection,
  getNeighborNodeRole,
  hasActiveNeighborInCluster,
  type NeighborHighlightMap,
  type NeighborRole,
} from './neighbors';
import {
  computeExpandedEntityHeight,
  edgeMatchesMethod,
  getExpandableSymbols,
  resolveEdgeSourceHandle,
  type ActiveMethodSelection,
} from './symbols';

export const COLLAPSED_CLUSTER_WIDTH = 240;
export const COLLAPSED_CLUSTER_HEIGHT = 96;
export const ENTITY_NODE_WIDTH = 210;
export const ENTITY_NODE_HEIGHT = 68;
export const ENTITY_NODE_MIN_WIDTH = 200;
export const ENTITY_NODE_MAX_WIDTH = 340;
export const COLLAPSED_CLUSTER_MIN_WIDTH = 220;
export const COLLAPSED_CLUSTER_MAX_WIDTH = 360;

const CHAR_WIDTH_PX = 7.5;
const ENTITY_HORIZONTAL_PADDING = 44;
const CLUSTER_HORIZONTAL_PADDING = 112;

export function computeEntityNodeWidth(label: string): number {
  const estimated = Math.ceil(label.length * CHAR_WIDTH_PX + ENTITY_HORIZONTAL_PADDING);
  return Math.max(ENTITY_NODE_MIN_WIDTH, Math.min(ENTITY_NODE_MAX_WIDTH, estimated));
}

export function computeClusterNodeWidth(label: string, hasFocus = false): number {
  const focusAllowance = hasFocus ? 48 : 0;
  const estimated = Math.ceil(
    label.length * CHAR_WIDTH_PX + CLUSTER_HORIZONTAL_PADDING + focusAllowance,
  );
  return Math.max(COLLAPSED_CLUSTER_MIN_WIDTH, Math.min(COLLAPSED_CLUSTER_MAX_WIDTH, estimated));
}

const ROOT_LAYOUT_OPTIONS: Record<string, string> = {
  'elk.algorithm': 'layered',
  'elk.direction': 'RIGHT',
  'elk.hierarchyHandling': 'INCLUDE_CHILDREN',
  'elk.spacing.nodeNode': '36',
  'elk.layered.spacing.nodeNodeBetweenLayers': '64',
};

const EXPANDED_CLUSTER_LAYOUT_OPTIONS: Record<string, string> = {
  'elk.padding': '[top=74,left=24,bottom=24,right=24]',
};

const EMPTY_DIFF_COUNTS: DiffBadgeCounts = {
  added: 0,
  modified: 0,
  impacted: 0,
};

const DIFF_EDGE_COLORS = {
  added: '#22c55e',
  modified: '#f59e0b',
  impacted: '#38bdf8',
  deleted: '#ef4444',
} as const;

const IMPACT_EDGE_COLORS = {
  'depth-1': '#f97316',
  'depth-2plus': '#38bdf8',
} as const;

const NEIGHBOR_EDGE_COLORS = {
  incoming: '#38bdf8',
  outgoing: '#f59e0b',
  both: '#a78bfa',
} as const;

const elk = new ELK();

export type DiffStatus = 'added' | 'modified' | 'impacted' | 'deleted';

export interface ClusterNodeData extends Record<string, unknown> {
  summary: ClusterSummary;
  onToggleCluster?: (id: string) => void;
  onFocusCluster?: (cluster: ClusterSummary) => void;
  dimmed: boolean;
  diffCounts?: DiffBadgeCounts;
  impactDepth?: number | null;
  neighborRole?: NeighborRole | null;
}

export interface EntityNodeData extends Record<string, unknown> {
  node: ClusteredNode;
  dimmed: boolean;
  diffStatus?: DiffStatus | null;
  diffSpans?: NodeDiffSpans | null;
  impactRole?: ImpactRole | null;
  impactDepth?: number | null;
  neighborRole?: NeighborRole | null;
  selected?: boolean;
  pinned?: boolean;
  isRecentlyModified?: boolean;
  fanIn?: number;
  fanOut?: number;
  symbolsExpanded?: boolean;
  activeMethodName?: string | null;
  hiddenNeighbors?: NodeHiddenNeighbors | null;
  onToggleExpand?: (nodeId: string) => void;
  onSelectMethod?: (nodeId: string, methodName: string) => void;
}

export interface GraphLayoutResult {
  nodes: Node[];
  edges: Edge[];
}

export interface VisualDecorationOptions {
  onToggleCluster?: (id: string) => void;
  onFocusCluster?: (cluster: ClusterSummary) => void;
  filterQuery?: string;
  edgeFilter?: EdgeFilterState | null;
  diffOverlay?: GitDiffOverlay | null;
  impactHighlight?: ImpactHighlightMap | null;
  selectedNodeId?: string | null;
  selectedNodeIds?: ReadonlySet<string> | null;
  selectedEdgeId?: string | null;
  pinnedNodeIds?: ReadonlySet<string> | null;
  recentlyModifiedNodeIds?: ReadonlySet<string> | null;
  hiddenNeighborsByNode?: ReadonlyMap<string, NodeHiddenNeighbors> | null;
  expandedNodeIds?: ReadonlySet<string>;
  activeMethod?: ActiveMethodSelection | null;
  onToggleNodeExpand?: (nodeId: string) => void;
  onSelectMethod?: (nodeId: string, methodName: string) => void;
}

export type LayoutClusteredGraphOptions = VisualDecorationOptions;

function matchesEntityQuery(node: ClusteredNode, normalizedQuery: string): boolean {
  if (!normalizedQuery) {
    return true;
  }
  return (
    node.label.toLowerCase().includes(normalizedQuery) ||
    node.id.toLowerCase().includes(normalizedQuery) ||
    node.layer.toLowerCase().includes(normalizedQuery) ||
    (node.file?.toLowerCase().includes(normalizedQuery) ?? false)
  );
}

function matchesClusterQuery(
  cluster: ClusterSummary,
  children: ClusteredNode[],
  normalizedQuery: string,
): boolean {
  if (!normalizedQuery) {
    return true;
  }
  if (
    cluster.label.toLowerCase().includes(normalizedQuery) ||
    cluster.id.toLowerCase().includes(normalizedQuery)
  ) {
    return true;
  }
  return children.some((child) => matchesEntityQuery(child, normalizedQuery));
}

function emptyRuntimeSignals(): RuntimeSignals {
  return {
    has_lifecycle_hook: false,
    uses_transaction: false,
    uses_row_lock: false,
    uses_after_commit: false,
    extensions: {},
  };
}

function makeSyntheticDeletedNode(info: DeletedNodeInfo): ClusteredNode {
  return {
    id: info.id,
    label: info.label,
    layer: 'deleted',
    parent_cluster_id: '',
    domain: info.domain ?? null,
    file: info.file,
    line: null,
    signals: emptyRuntimeSignals(),
  };
}

function resolveDiffStatus(
  id: string,
  addedIds: Set<string>,
  modifiedIds: Set<string>,
  impactedIds: Set<string>,
  deletedIds: Set<string>,
  clusterCounts: Record<string, DiffBadgeCounts> | null,
): DiffStatus | null {
  if (deletedIds.has(id)) {
    return 'deleted';
  }
  if (addedIds.has(id)) {
    return 'added';
  }
  if (modifiedIds.has(id)) {
    return 'modified';
  }
  if (impactedIds.has(id)) {
    return 'impacted';
  }
  const counts = clusterCounts?.[id];
  if (counts) {
    if (counts.added > 0) {
      return 'added';
    }
    if (counts.modified > 0) {
      return 'modified';
    }
    if (counts.impacted > 0) {
      return 'impacted';
    }
  }
  return null;
}

function combineEdgeDiffStatus(
  fromStatus: DiffStatus | null,
  toStatus: DiffStatus | null,
): DiffStatus | null {
  if (fromStatus === 'deleted' || toStatus === 'deleted') {
    return 'deleted';
  }
  if (fromStatus === 'added' || toStatus === 'added') {
    return 'added';
  }
  if (fromStatus === 'modified' || toStatus === 'modified') {
    return 'modified';
  }
  if (fromStatus === 'impacted' || toStatus === 'impacted') {
    return 'impacted';
  }
  return null;
}

function mapEdge(
  edge: ClusteredEdge,
  addedIds: Set<string>,
  modifiedIds: Set<string>,
  impactedIds: Set<string>,
  deletedIds: Set<string>,
  clusterCounts: Record<string, DiffBadgeCounts> | null,
  selectedEdgeId: string | null = null,
  impactHighlight: ImpactHighlightMap | null = null,
  neighborHighlight: NeighborHighlightMap | null = null,
  activeMethod: ActiveMethodSelection | null = null,
  sourceHandle?: string,
): Edge {
  const fromStatus = resolveDiffStatus(
    edge.from,
    addedIds,
    modifiedIds,
    impactedIds,
    deletedIds,
    clusterCounts,
  );
  const toStatus = resolveDiffStatus(
    edge.to,
    addedIds,
    modifiedIds,
    impactedIds,
    deletedIds,
    clusterCounts,
  );
  const diffStatus = combineEdgeDiffStatus(fromStatus, toStatus);
  const isSelected = selectedEdgeId === edge.id;
  const kindSummary = edge.kinds.join(', ');

  const fromImpactRole = getImpactRole(impactHighlight, edge.from);
  const toImpactRole = getImpactRole(impactHighlight, edge.to);
  const isImpactActive = impactHighlight !== null;
  const isImpactEdge =
    isImpactActive &&
    fromImpactRole !== 'unrelated' &&
    toImpactRole !== 'unrelated' &&
    fromImpactRole !== null &&
    toImpactRole !== null;
  const impactEdgeTone: 'depth-1' | 'depth-2plus' | null = isImpactEdge
    ? fromImpactRole === 'depth-1' || toImpactRole === 'depth-1'
      ? 'depth-1'
      : 'depth-2plus'
    : null;

  const isNeighborActive = neighborHighlight !== null;
  const neighborEdgeDir = isNeighborActive
    ? getNeighborEdgeDirection(neighborHighlight, edge.id)
    : null;
  const isMethodFilterActive = activeMethod !== null;
  const matchesActiveMethod = isMethodFilterActive
    ? edgeMatchesMethod(edge, activeMethod.nodeId, activeMethod.methodName)
    : false;

  const style: Record<string, string | number> = {};
  if (edge.confidence === 'inferred') {
    style.strokeDasharray = '6 4';
  }
  if (diffStatus) {
    style.stroke = DIFF_EDGE_COLORS[diffStatus];
    style.strokeWidth = 2;
  }
  if (impactEdgeTone) {
    style.stroke = IMPACT_EDGE_COLORS[impactEdgeTone];
    style.strokeWidth = impactEdgeTone === 'depth-1' ? 2.5 : 2;
  } else if (isImpactActive) {
    style.opacity = 0.16;
  }
  if (neighborEdgeDir && !isMethodFilterActive) {
    style.stroke = NEIGHBOR_EDGE_COLORS[neighborEdgeDir];
    style.strokeWidth = 2.5;
  } else if (isNeighborActive && !isSelected && !isMethodFilterActive) {
    style.opacity = 0.16;
  }
  if (matchesActiveMethod) {
    style.stroke = '#38bdf8';
    style.strokeWidth = 3;
    style.opacity = 1;
  } else if (isMethodFilterActive && !isSelected) {
    style.opacity = 0.16;
  }
  if (isSelected) {
    style.stroke = '#818cf8';
    style.strokeWidth = 2.5;
  }

  const label = isSelected
    ? kindSummary || (edge.weight > 1 ? String(edge.weight) : undefined)
    : edge.weight > 1
      ? String(edge.weight)
      : undefined;

  const ariaParts = [kindSummary, `${edge.confidence}`, `weight ${edge.weight}`];
  if (diffStatus) {
    ariaParts.push(`diff: ${diffStatus}`);
  }
  if (matchesActiveMethod && activeMethod) {
    ariaParts.push(`from method ${activeMethod.methodName}`);
  } else if (neighborEdgeDir === 'incoming') {
    ariaParts.push('incoming caller');
  } else if (neighborEdgeDir === 'outgoing') {
    ariaParts.push('outgoing dependency');
  } else if (neighborEdgeDir === 'both') {
    ariaParts.push('bidirectional neighbor');
  }

  const markerEnd = matchesActiveMethod
    ? { type: MarkerType.ArrowClosed, color: '#38bdf8' }
    : neighborEdgeDir && !isMethodFilterActive
      ? { type: MarkerType.ArrowClosed, color: NEIGHBOR_EDGE_COLORS[neighborEdgeDir] }
      : undefined;

  return {
    id: edge.id,
    source: edge.from,
    sourceHandle,
    target: edge.to,
    label,
    ariaLabel: ariaParts.join(', '),
    interactionWidth: 16,
    selected: isSelected,
    markerEnd,
    className: [
      diffStatus ? `arch-edge--diff-${diffStatus}` : '',
      impactEdgeTone ? `arch-edge--impact-${impactEdgeTone}` : '',
      neighborEdgeDir && !isMethodFilterActive ? `arch-edge--neighbor-${neighborEdgeDir}` : '',
      matchesActiveMethod ? 'arch-edge--method-match' : '',
      ((isNeighborActive && !neighborEdgeDir && !isMethodFilterActive) ||
        (isMethodFilterActive && !matchesActiveMethod)) &&
      !isSelected
        ? 'arch-edge--dimmed'
        : '',
      isSelected ? 'arch-edge--selected' : '',
    ]
      .filter(Boolean)
      .join(' ') || undefined,
    style: Object.keys(style).length > 0 ? style : undefined,
    data: {
      edge,
      diffStatus,
      kindSummary,
      neighborDirection: neighborEdgeDir,
      methodMatch: matchesActiveMethod,
    },
  };
}

/** Applies filter dimming, selection highlight, impact mode, and diff overlay styling without running ELK layout. */
export function applyVisualDecorations(
  layout: GraphLayoutResult,
  options?: VisualDecorationOptions,
): GraphLayoutResult {
  if (layout.nodes.length === 0 && layout.edges.length === 0) {
    return layout;
  }

  const normalizedQuery = options?.filterQuery?.trim().toLowerCase() ?? '';
  const hasFilter = normalizedQuery.length > 0;
  const edgeFilter = options?.edgeFilter ?? null;
  const onToggleCluster = options?.onToggleCluster;
  const onFocusCluster = options?.onFocusCluster;
  const diffOverlay = options?.diffOverlay ?? null;
  const impactHighlight = options?.impactHighlight ?? null;
  const selectedNodeId = options?.selectedNodeId ?? null;
  const selectedNodeIds = options?.selectedNodeIds ?? null;
  const selectedEdgeId = options?.selectedEdgeId ?? null;
  const pinnedNodeIds = options?.pinnedNodeIds ?? null;
  const recentlyModifiedNodeIds = options?.recentlyModifiedNodeIds ?? null;
  const hiddenNeighborsByNode = options?.hiddenNeighborsByNode ?? null;
  const expandedNodeIds = options?.expandedNodeIds ?? null;
  const activeMethod = options?.activeMethod ?? null;
  const onToggleNodeExpand = options?.onToggleNodeExpand;
  const onSelectMethod = options?.onSelectMethod;

  const activeEdges = edgeFilter
    ? layout.edges.filter((flowEdge) => {
        const edge = (flowEdge.data as { edge?: ClusteredEdge } | undefined)?.edge;
        return edge ? matchesEdgeFilter(edge, edgeFilter) : true;
      })
    : layout.edges;
  const nodeDegrees = computeNodeDegrees(
    activeEdges.flatMap((flowEdge) => {
      const edge = (flowEdge.data as { edge?: ClusteredEdge } | undefined)?.edge;
      return edge ? [edge] : [];
    }),
  );

  // Impact Mode takes visual precedence over 1-hop neighbor highlighting when active.
  const neighborHighlight =
    impactHighlight === null && selectedNodeId
      ? buildNeighborHighlight(selectedNodeId, layout.nodes, activeEdges)
      : null;

  const addedIds = new Set(diffOverlay?.added_node_ids ?? []);
  const modifiedIds = new Set(diffOverlay?.modified_node_ids ?? []);
  const impactedIds = new Set(diffOverlay?.impacted_node_ids ?? []);
  const deletedIds = new Set(diffOverlay?.deleted_node_ids ?? []);
  const nodeDiffSpans = diffOverlay?.node_diff_spans ?? null;
  const clusterCounts = diffOverlay?.cluster_counts ?? null;

  const entitiesByCluster = new Map<string, ClusteredNode[]>();
  const entityById = new Map<string, ClusteredNode>();
  const entityExpandedById = new Map<string, boolean>();
  for (const flowNode of layout.nodes) {
    if (flowNode.type !== 'entity') {
      continue;
    }
    const entityData = flowNode.data as EntityNodeData;
    const entity = entityData.node;
    entityById.set(entity.id, entity);
    entityExpandedById.set(
      entity.id,
      expandedNodeIds ? expandedNodeIds.has(entity.id) : Boolean(entityData.symbolsExpanded),
    );
    if (!flowNode.parentId) {
      continue;
    }
    const existing = entitiesByCluster.get(flowNode.parentId);
    if (existing) {
      existing.push(entity);
    } else {
      entitiesByCluster.set(flowNode.parentId, [entity]);
    }
  }

  const decoratedNodes: Node[] = layout.nodes.map((flowNode) => {
    if (flowNode.type === 'cluster') {
      const data = flowNode.data as ClusterNodeData;
      const clusterEntities = data.summary.expanded
        ? (entitiesByCluster.get(data.summary.id) ?? [])
        : [];
      const impactDepth = impactHighlight
        ? getMinImpactDepth(
            impactHighlight,
            clusterEntities.map((entity) => entity.id),
          )
        : null;
      const neighborRole = neighborHighlight
        ? getNeighborNodeRole(neighborHighlight, data.summary.id)
        : null;
      const clusterHasSelected =
        selectedNodeIds !== null &&
        data.summary.expanded &&
        clusterEntities.some((entity) => selectedNodeIds.has(entity.id));
      const clusterHasNeighbor =
        clusterHasSelected ||
        (neighborHighlight !== null &&
          (neighborRole !== null && neighborRole !== 'unrelated'
            ? true
            : data.summary.expanded &&
              hasActiveNeighborInCluster(
                neighborHighlight,
                clusterEntities.map((entity) => entity.id),
              )));
      const dimmedByFilter =
        hasFilter && !matchesClusterQuery(data.summary, clusterEntities, normalizedQuery);
      const dimmedByImpact = impactHighlight !== null && impactDepth === null;
      const dimmedByNeighbor = neighborHighlight !== null && !clusterHasNeighbor;
      const diffCounts = clusterCounts?.[data.summary.id] ?? EMPTY_DIFF_COUNTS;

      return {
        ...flowNode,
        data: {
          ...data,
          onToggleCluster,
          onFocusCluster,
          dimmed: dimmedByFilter || dimmedByImpact || dimmedByNeighbor,
          diffCounts,
          impactDepth,
          neighborRole,
        } satisfies ClusterNodeData,
      };
    }

    if (flowNode.type === 'entity') {
      const data = flowNode.data as EntityNodeData;
      const impactRole = getImpactRole(impactHighlight, data.node.id);
      const impactDepth = impactHighlight
        ? (impactHighlight.depthsByNodeId[data.node.id] ?? null)
        : null;
      const neighborRole = getNeighborNodeRole(neighborHighlight, data.node.id);
      const isSelected =
        selectedNodeId === data.node.id ||
        Boolean(selectedNodeIds?.has(data.node.id));
      const dimmedByFilter = hasFilter && !matchesEntityQuery(data.node, normalizedQuery);
      const dimmedByImpact = impactRole === 'unrelated';
      const dimmedByNeighbor = !isSelected && neighborRole === 'unrelated';
      const diffStatus =
        data.diffStatus === 'deleted'
          ? 'deleted'
          : diffOverlay
            ? resolveDiffStatus(
                data.node.id,
                addedIds,
                modifiedIds,
                impactedIds,
                deletedIds,
                null,
              )
            : null;
      const diffSpans =
        diffOverlay && nodeDiffSpans ? (nodeDiffSpans[data.node.id] ?? null) : null;
      const degree = nodeDegrees.get(data.node.id);

      return {
        ...flowNode,
        selected: isSelected,
        data: {
          ...data,
          dimmed: dimmedByFilter || dimmedByImpact || dimmedByNeighbor,
          diffStatus,
          diffSpans,
          impactRole,
          impactDepth,
          neighborRole: isSelected && neighborHighlight ? 'selected' : neighborRole,
          selected: isSelected,
          pinned: Boolean(pinnedNodeIds?.has(data.node.id)),
          isRecentlyModified: Boolean(recentlyModifiedNodeIds?.has(data.node.id)),
          fanIn: degree?.fanIn ?? 0,
          fanOut: degree?.fanOut ?? 0,
          symbolsExpanded: expandedNodeIds ? expandedNodeIds.has(data.node.id) : data.symbolsExpanded,
          activeMethodName:
            activeMethod && activeMethod.nodeId === data.node.id
              ? activeMethod.methodName
              : null,
          hiddenNeighbors: hiddenNeighborsByNode?.get(data.node.id) ?? null,
          onToggleExpand: onToggleNodeExpand ?? data.onToggleExpand,
          onSelectMethod: onSelectMethod ?? data.onSelectMethod,
        } satisfies EntityNodeData,
      };
    }

    return flowNode;
  });

  const decoratedEdges: Edge[] = layout.edges.map((flowEdge) => {
    const edgeData = flowEdge.data as { edge?: ClusteredEdge } | undefined;
    if (!edgeData?.edge) {
      return flowEdge;
    }
    const isVisible = !edgeFilter || matchesEdgeFilter(edgeData.edge, edgeFilter);
    const sourceNode = entityById.get(edgeData.edge.from);
    const isSourceExpanded = entityExpandedById.get(edgeData.edge.from) ?? false;
    const sourceHandle = resolveEdgeSourceHandle(
      edgeData.edge,
      sourceNode,
      isSourceExpanded,
      activeMethod,
    );
    const mapped = mapEdge(
      edgeData.edge,
      addedIds,
      modifiedIds,
      impactedIds,
      deletedIds,
      clusterCounts,
      selectedEdgeId,
      impactHighlight,
      neighborHighlight,
      activeMethod,
      sourceHandle,
    );
    return { ...mapped, hidden: !isVisible };
  });

  return { nodes: decoratedNodes, edges: decoratedEdges };
}

/** Computes a compound layered ELK layout and maps it to React Flow nodes and edges. */
export async function layoutClusteredGraph(
  view: ClusteredGraphView,
  options?: LayoutClusteredGraphOptions,
): Promise<GraphLayoutResult> {
  const deletedInfos = options?.diffOverlay?.deleted_nodes ?? [];
  if (view.clusters.length === 0 && deletedInfos.length === 0) {
    return { nodes: [], edges: [] };
  }

  const nodesByCluster = new Map<string, ClusteredNode[]>();
  for (const node of view.nodes) {
    const existing = nodesByCluster.get(node.parent_cluster_id);
    if (existing) {
      existing.push(node);
    } else {
      nodesByCluster.set(node.parent_cluster_id, [node]);
    }
  }

  const clusterById = new Map<string, ClusterSummary>();
  const clusterWidthById = new Map<string, number>();
  const entityById = new Map<string, ClusteredNode>();
  const entityWidthById = new Map<string, number>();
  const entityHeightById = new Map<string, number>();
  const visibleNodeIds = new Set<string>();
  const expandedNodeIds = options?.expandedNodeIds ?? null;

  const elkChildren: ElkNode[] = view.clusters.map((cluster) => {
    clusterById.set(cluster.id, cluster);
    visibleNodeIds.add(cluster.id);
    const clusterWidth = computeClusterNodeWidth(cluster.label, cluster.kind === 'domain');
    clusterWidthById.set(cluster.id, clusterWidth);

    const clusterEntities = cluster.expanded ? (nodesByCluster.get(cluster.id) ?? []) : [];
    if (cluster.expanded && clusterEntities.length > 0) {
      const childElkNodes: ElkNode[] = clusterEntities.map((entity) => {
        const expandableCount = getExpandableSymbols(entity.symbols).length;
        const width = computeEntityNodeWidth(entity.label);
        const height =
          expandedNodeIds?.has(entity.id) && expandableCount > 0
            ? computeExpandedEntityHeight(ENTITY_NODE_HEIGHT, expandableCount)
            : ENTITY_NODE_HEIGHT;
        entityById.set(entity.id, entity);
        entityWidthById.set(entity.id, width);
        entityHeightById.set(entity.id, height);
        visibleNodeIds.add(entity.id);
        return {
          id: entity.id,
          width,
          height,
        };
      });

      return {
        id: cluster.id,
        layoutOptions: EXPANDED_CLUSTER_LAYOUT_OPTIONS,
        children: childElkNodes,
      };
    }

    return {
      id: cluster.id,
      width: clusterWidth,
      height: COLLAPSED_CLUSTER_HEIGHT,
    };
  });

  const syntheticDeletedNodes: ClusteredNode[] = [];
  for (const deletedInfo of deletedInfos) {
    if (visibleNodeIds.has(deletedInfo.id)) {
      continue;
    }
    const synthetic = makeSyntheticDeletedNode(deletedInfo);
    const width = computeEntityNodeWidth(synthetic.label);
    syntheticDeletedNodes.push(synthetic);
    entityById.set(synthetic.id, synthetic);
    entityWidthById.set(synthetic.id, width);
    entityHeightById.set(synthetic.id, ENTITY_NODE_HEIGHT);
    visibleNodeIds.add(synthetic.id);
    elkChildren.push({
      id: synthetic.id,
      width,
      height: ENTITY_NODE_HEIGHT,
    });
  }

  const validEdges = view.edges.filter(
    (edge) => visibleNodeIds.has(edge.from) && visibleNodeIds.has(edge.to),
  );

  const elkEdges: ElkExtendedEdge[] = validEdges.map((edge) => ({
    id: edge.id,
    sources: [edge.from],
    targets: [edge.to],
  }));

  const elkGraph: ElkNode = {
    id: 'root',
    layoutOptions: ROOT_LAYOUT_OPTIONS,
    children: elkChildren,
    edges: elkEdges,
  };

  const laidOut = await elk.layout(elkGraph);
  const flowNodes: Node[] = [];

  for (const laidOutTopLevel of laidOut.children ?? []) {
    const summary = clusterById.get(laidOutTopLevel.id);
    if (!summary) {
      const deletedEntity = entityById.get(laidOutTopLevel.id);
      if (deletedEntity) {
        const entityWidth =
          entityWidthById.get(deletedEntity.id) ?? computeEntityNodeWidth(deletedEntity.label);
        const entityHeight = entityHeightById.get(deletedEntity.id) ?? ENTITY_NODE_HEIGHT;
        flowNodes.push({
          id: deletedEntity.id,
          type: 'entity',
          width: entityWidth,
          height: entityHeight,
          position: {
            x: laidOutTopLevel.x ?? 0,
            y: laidOutTopLevel.y ?? 0,
          },
          style: {
            width: entityWidth,
            height: entityHeight,
          },
          data: {
            node: deletedEntity,
            dimmed: false,
            diffStatus: 'deleted',
            diffSpans: null,
            selected: false,
            symbolsExpanded: false,
          } satisfies EntityNodeData,
        });
      }
      continue;
    }

    const laidOutCluster = laidOutTopLevel;

    const clusterEntities = summary.expanded ? (nodesByCluster.get(summary.id) ?? []) : [];
    const minClusterWidth =
      clusterWidthById.get(summary.id) ??
      computeClusterNodeWidth(summary.label, summary.kind === 'domain');

    if (summary.expanded && clusterEntities.length > 0) {
      const width = Math.max(laidOutCluster.width ?? 0, minClusterWidth);
      const height = Math.max(laidOutCluster.height ?? 0, COLLAPSED_CLUSTER_HEIGHT);

      flowNodes.push({
        id: summary.id,
        type: 'cluster',
        width,
        height,
        position: {
          x: laidOutCluster.x ?? 0,
          y: laidOutCluster.y ?? 0,
        },
        style: { width, height },
        data: {
          summary,
          dimmed: false,
          diffCounts: EMPTY_DIFF_COUNTS,
        } satisfies ClusterNodeData,
      });

      for (const laidOutEntity of laidOutCluster.children ?? []) {
        const entity = entityById.get(laidOutEntity.id);
        if (!entity) {
          continue;
        }

        const entityWidth = entityWidthById.get(entity.id) ?? computeEntityNodeWidth(entity.label);
        const entityHeight = entityHeightById.get(entity.id) ?? ENTITY_NODE_HEIGHT;
        flowNodes.push({
          id: entity.id,
          type: 'entity',
          parentId: entity.parent_cluster_id,
          extent: 'parent',
          width: entityWidth,
          height: entityHeight,
          position: {
            x: laidOutEntity.x ?? 0,
            y: laidOutEntity.y ?? 0,
          },
          style: {
            width: entityWidth,
            height: entityHeight,
          },
          data: {
            node: entity,
            dimmed: false,
            diffStatus: null,
            selected: false,
            symbolsExpanded: Boolean(expandedNodeIds?.has(entity.id)),
          } satisfies EntityNodeData,
        });
      }
    } else {
      flowNodes.push({
        id: summary.id,
        type: 'cluster',
        width: minClusterWidth,
        height: COLLAPSED_CLUSTER_HEIGHT,
        position: {
          x: laidOutCluster.x ?? 0,
          y: laidOutCluster.y ?? 0,
        },
        style: {
          width: minClusterWidth,
          height: COLLAPSED_CLUSTER_HEIGHT,
        },
        data: {
          summary,
          dimmed: false,
          diffCounts: EMPTY_DIFF_COUNTS,
        } satisfies ClusterNodeData,
      });
    }
  }

  const emptyIds = new Set<string>();
  const flowEdges = validEdges.map((edge) => {
    const sourceNode = entityById.get(edge.from);
    const isSourceExpanded = Boolean(expandedNodeIds?.has(edge.from));
    const sourceHandle = resolveEdgeSourceHandle(
      edge,
      sourceNode,
      isSourceExpanded,
      options?.activeMethod,
    );
    return mapEdge(
      edge,
      emptyIds,
      emptyIds,
      emptyIds,
      emptyIds,
      null,
      null,
      null,
      null,
      null,
      sourceHandle,
    );
  });
  const baseLayout: GraphLayoutResult = { nodes: flowNodes, edges: flowEdges };
  return options ? applyVisualDecorations(baseLayout, options) : baseLayout;
}
