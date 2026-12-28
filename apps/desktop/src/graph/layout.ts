import ELK, { type ElkExtendedEdge, type ElkNode } from 'elkjs/lib/elk.bundled.js';
import type { Edge, Node } from '@xyflow/react';
import type {
  ClusterSummary,
  ClusteredEdge,
  ClusteredGraphView,
  ClusteredNode,
  DiffBadgeCounts,
  GitDiffOverlay,
} from '../api/tauri';

export const COLLAPSED_CLUSTER_WIDTH = 240;
export const COLLAPSED_CLUSTER_HEIGHT = 96;
export const ENTITY_NODE_WIDTH = 210;
export const ENTITY_NODE_HEIGHT = 68;

const ROOT_LAYOUT_OPTIONS: Record<string, string> = {
  'elk.algorithm': 'layered',
  'elk.direction': 'RIGHT',
  'elk.hierarchyHandling': 'INCLUDE_CHILDREN',
  'elk.spacing.nodeNode': '36',
  'elk.layered.spacing.nodeNodeBetweenLayers': '64',
};

const EXPANDED_CLUSTER_LAYOUT_OPTIONS: Record<string, string> = {
  'elk.padding': '[top=56,left=24,bottom=24,right=24]',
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
} as const;

const elk = new ELK();

export type DiffStatus = 'added' | 'modified' | 'impacted';

export interface ClusterNodeData extends Record<string, unknown> {
  summary: ClusterSummary;
  onToggleCluster?: (id: string) => void;
  dimmed: boolean;
  diffCounts?: DiffBadgeCounts;
}

export interface EntityNodeData extends Record<string, unknown> {
  node: ClusteredNode;
  dimmed: boolean;
  diffStatus?: DiffStatus | null;
  selected?: boolean;
}

export interface LayoutClusteredGraphOptions {
  onToggleCluster?: (id: string) => void;
  filterQuery?: string;
  diffOverlay?: GitDiffOverlay | null;
  selectedNodeId?: string | null;
}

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

function resolveDiffStatus(
  id: string,
  addedIds: Set<string>,
  modifiedIds: Set<string>,
  impactedIds: Set<string>,
  clusterCounts: Record<string, DiffBadgeCounts> | null,
): DiffStatus | null {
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
  clusterCounts: Record<string, DiffBadgeCounts> | null,
): Edge {
  const fromStatus = resolveDiffStatus(edge.from, addedIds, modifiedIds, impactedIds, clusterCounts);
  const toStatus = resolveDiffStatus(edge.to, addedIds, modifiedIds, impactedIds, clusterCounts);
  const diffStatus = combineEdgeDiffStatus(fromStatus, toStatus);

  const style: Record<string, string | number> = {};
  if (edge.confidence === 'inferred') {
    style.strokeDasharray = '6 4';
  }
  if (diffStatus) {
    style.stroke = DIFF_EDGE_COLORS[diffStatus];
    style.strokeWidth = 2;
  }

  return {
    id: edge.id,
    source: edge.from,
    target: edge.to,
    label: edge.weight > 1 ? String(edge.weight) : undefined,
    className: diffStatus ? `arch-edge--diff-${diffStatus}` : undefined,
    style: Object.keys(style).length > 0 ? style : undefined,
    data: { edge, diffStatus },
  };
}

/** Computes a compound layered ELK layout and maps it to React Flow nodes and edges. */
export async function layoutClusteredGraph(
  view: ClusteredGraphView,
  options?: LayoutClusteredGraphOptions,
): Promise<{ nodes: Node[]; edges: Edge[] }> {
  if (view.clusters.length === 0) {
    return { nodes: [], edges: [] };
  }

  const normalizedQuery = options?.filterQuery?.trim().toLowerCase() ?? '';
  const hasFilter = normalizedQuery.length > 0;
  const onToggleCluster = options?.onToggleCluster;
  const diffOverlay = options?.diffOverlay ?? null;
  const selectedNodeId = options?.selectedNodeId ?? null;

  const addedIds = new Set(diffOverlay?.added_node_ids ?? []);
  const modifiedIds = new Set(diffOverlay?.modified_node_ids ?? []);
  const impactedIds = new Set(diffOverlay?.impacted_node_ids ?? []);
  const clusterCounts = diffOverlay?.cluster_counts ?? null;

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
  const entityById = new Map<string, ClusteredNode>();
  const visibleNodeIds = new Set<string>();

  const elkChildren: ElkNode[] = view.clusters.map((cluster) => {
    clusterById.set(cluster.id, cluster);
    visibleNodeIds.add(cluster.id);

    const clusterEntities = cluster.expanded ? (nodesByCluster.get(cluster.id) ?? []) : [];
    if (cluster.expanded && clusterEntities.length > 0) {
      const childElkNodes: ElkNode[] = clusterEntities.map((entity) => {
        entityById.set(entity.id, entity);
        visibleNodeIds.add(entity.id);
        return {
          id: entity.id,
          width: ENTITY_NODE_WIDTH,
          height: ENTITY_NODE_HEIGHT,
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
      width: COLLAPSED_CLUSTER_WIDTH,
      height: COLLAPSED_CLUSTER_HEIGHT,
    };
  });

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

  for (const laidOutCluster of laidOut.children ?? []) {
    const summary = clusterById.get(laidOutCluster.id);
    if (!summary) {
      continue;
    }

    const clusterEntities = summary.expanded ? (nodesByCluster.get(summary.id) ?? []) : [];
    const clusterDimmed =
      hasFilter && !matchesClusterQuery(summary, clusterEntities, normalizedQuery);
    const diffCounts = clusterCounts?.[summary.id] ?? EMPTY_DIFF_COUNTS;

    if (summary.expanded && clusterEntities.length > 0) {
      const width = Math.max(laidOutCluster.width ?? 0, COLLAPSED_CLUSTER_WIDTH);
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
          onToggleCluster,
          dimmed: clusterDimmed,
          diffCounts,
        } satisfies ClusterNodeData,
      });

      for (const laidOutEntity of laidOutCluster.children ?? []) {
        const entity = entityById.get(laidOutEntity.id);
        if (!entity) {
          continue;
        }
        const entityDimmed = hasFilter && !matchesEntityQuery(entity, normalizedQuery);
        const diffStatus = diffOverlay
          ? resolveDiffStatus(entity.id, addedIds, modifiedIds, impactedIds, null)
          : null;

        flowNodes.push({
          id: entity.id,
          type: 'entity',
          parentId: entity.parent_cluster_id,
          extent: 'parent',
          width: ENTITY_NODE_WIDTH,
          height: ENTITY_NODE_HEIGHT,
          position: {
            x: laidOutEntity.x ?? 0,
            y: laidOutEntity.y ?? 0,
          },
          style: {
            width: ENTITY_NODE_WIDTH,
            height: ENTITY_NODE_HEIGHT,
          },
          data: {
            node: entity,
            dimmed: entityDimmed,
            diffStatus,
            selected: selectedNodeId === entity.id,
          } satisfies EntityNodeData,
        });
      }
    } else {
      flowNodes.push({
        id: summary.id,
        type: 'cluster',
        width: COLLAPSED_CLUSTER_WIDTH,
        height: COLLAPSED_CLUSTER_HEIGHT,
        position: {
          x: laidOutCluster.x ?? 0,
          y: laidOutCluster.y ?? 0,
        },
        style: {
          width: COLLAPSED_CLUSTER_WIDTH,
          height: COLLAPSED_CLUSTER_HEIGHT,
        },
        data: {
          summary,
          onToggleCluster,
          dimmed: clusterDimmed,
          diffCounts,
        } satisfies ClusterNodeData,
      });
    }
  }

  const flowEdges = validEdges.map((edge) =>
    mapEdge(edge, addedIds, modifiedIds, impactedIds, clusterCounts),
  );
  return { nodes: flowNodes, edges: flowEdges };
}
