import ELK, { type ElkExtendedEdge, type ElkNode } from 'elkjs/lib/elk.bundled.js';
import type { Edge, Node } from '@xyflow/react';
import type {
  ClusterSummary,
  ClusteredEdge,
  ClusteredGraphView,
  ClusteredNode,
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

const elk = new ELK();

export interface ClusterNodeData extends Record<string, unknown> {
  summary: ClusterSummary;
  onToggleCluster?: (id: string) => void;
  dimmed: boolean;
}

export interface EntityNodeData extends Record<string, unknown> {
  node: ClusteredNode;
  dimmed: boolean;
}

export interface LayoutClusteredGraphOptions {
  onToggleCluster?: (id: string) => void;
  filterQuery?: string;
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

function mapEdge(edge: ClusteredEdge): Edge {
  return {
    id: edge.id,
    source: edge.from,
    target: edge.to,
    label: edge.weight > 1 ? String(edge.weight) : undefined,
    style: edge.confidence === 'inferred' ? { strokeDasharray: '6 4' } : undefined,
    data: { edge },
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
        } satisfies ClusterNodeData,
      });

      for (const laidOutEntity of laidOutCluster.children ?? []) {
        const entity = entityById.get(laidOutEntity.id);
        if (!entity) {
          continue;
        }
        const entityDimmed = hasFilter && !matchesEntityQuery(entity, normalizedQuery);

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
        } satisfies ClusterNodeData,
      });
    }
  }

  const flowEdges = validEdges.map(mapEdge);
  return { nodes: flowNodes, edges: flowEdges };
}
