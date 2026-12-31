import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Background,
  BackgroundVariant,
  Controls,
  MiniMap,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
  type Edge,
  type Node,
  type NodeChange,
  type NodeTypes,
} from '@xyflow/react';
import '@xyflow/react/dist/style.css';
import type { ClusteredEdge } from '../api/tauri';
import { GraphLegend } from '../components/GraphLegend';
import { ClusterNode } from './ClusterNode';
import { EntityNode } from './EntityNode';
import {
  computeAnchoredViewport,
  getNodeAbsolutePosition,
  type ViewportState,
} from './focus';
import type { DiffStatus } from './layout';
import { NeighborExpandContext, type ExpandNeighborsHandler } from './NeighborPicker';
import type { EdgeStructuralFlags } from './structuralDiff';

const nodeTypes: NodeTypes = {
  cluster: ClusterNode,
  entity: EntityNode,
};

const MAX_FOCUS_RETRIES = 30;

export interface FocusTarget {
  nodeId: string;
  nonce: number;
}

export type ViewportActionType = 'fit' | 'zoom-in' | 'zoom-out';

export interface ViewportAction {
  type: ViewportActionType;
  nonce: number;
}

export interface CanvasProps {
  nodes: Node[];
  edges: Edge[];
  colorMode?: 'light' | 'dark';
  focusTarget?: FocusTarget | null;
  viewportAction?: ViewportAction | null;
  onSelectEntity?: (nodeId: string | null, options?: { additive?: boolean }) => void;
  onSelectEdge?: (edgeId: string | null) => void;
  onExpandNeighbors?: ExpandNeighborsHandler;
  onNodePositionChange?: (nodeId: string, position: { x: number; y: number }) => void;
}

interface PendingAnchor {
  nodeId: string;
  absPosition: { x: number; y: number };
  viewport: ViewportState;
  signature: string;
}

interface EdgeTooltipState {
  id: string;
  kinds: string[];
  confidence: string;
  weight: number;
  diffStatus?: DiffStatus | null;
  structuralFlags?: EdgeStructuralFlags | null;
}

function getEdgeTooltip(edge: Edge): EdgeTooltipState | null {
  const data = edge.data as
    | {
        edge?: ClusteredEdge;
        diffStatus?: DiffStatus | null;
        structuralFlags?: EdgeStructuralFlags | null;
      }
    | undefined;
  if (!data?.edge) {
    return null;
  }
  return {
    id: data.edge.id,
    kinds: data.edge.kinds,
    confidence: data.edge.confidence,
    weight: data.edge.weight,
    diffStatus: data.diffStatus ?? null,
    structuralFlags: data.structuralFlags ?? null,
  };
}

function useMediaQuery(query: string): boolean {
  const [matches, setMatches] = useState<boolean>(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return false;
    }
    return window.matchMedia(query).matches;
  });

  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return;
    }
    const media = window.matchMedia(query);
    setMatches(media.matches);
    const handler = (event: MediaQueryListEvent) => setMatches(event.matches);
    media.addEventListener('change', handler);
    return () => media.removeEventListener('change', handler);
  }, [query]);

  return matches;
}

function CanvasInner({
  nodes,
  edges,
  colorMode: colorModeProp,
  focusTarget,
  viewportAction,
  onSelectEntity,
  onSelectEdge,
  onExpandNeighbors,
  onNodePositionChange,
}: CanvasProps) {
  const { fitView, getViewport, setCenter, setViewport, getZoom, zoomIn, zoomOut } = useReactFlow();
  const prefersLight = useMediaQuery('(prefers-color-scheme: light)');
  const reducedMotion = useMediaQuery('(prefers-reduced-motion: reduce)');
  const colorMode = colorModeProp ?? (prefersLight ? 'light' : 'dark');
  const isLight = colorMode === 'light';
  const [hoveredEdge, setHoveredEdge] = useState<EdgeTooltipState | null>(null);
  const [liveDragPositions, setLiveDragPositions] = useState<Record<string, { x: number; y: number }>>({});
  const pendingFocusRef = useRef<FocusTarget | null>(null);
  const pendingAnchorRef = useRef<PendingAnchor | null>(null);
  const nodesRef = useRef(nodes);

  const renderedNodes = useMemo(() => {
    if (Object.keys(liveDragPositions).length === 0) {
      return nodes;
    }
    return nodes.map((node) => {
      const dragPos = liveDragPositions[node.id];
      if (!dragPos) {
        return node;
      }
      return { ...node, position: dragPos };
    });
  }, [liveDragPositions, nodes]);

  const handleNodesChange = useCallback((changes: NodeChange[]) => {
    let changed = false;
    setLiveDragPositions((prev) => {
      let next = prev;
      for (const change of changes) {
        if (change.type !== 'position') {
          continue;
        }
        if (change.dragging && change.position) {
          if (next === prev) {
            next = { ...prev };
          }
          next[change.id] = change.position;
          changed = true;
        } else if (!change.dragging && change.id in next) {
          if (next === prev) {
            next = { ...prev };
          }
          delete next[change.id];
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, []);

  useEffect(() => {
    nodesRef.current = nodes;
  }, [nodes]);

  // Only re-fit viewport when the set of visible nodes changes (project load, cluster toggle, focus),
  // not when an already-visible entity node merely expands or collapses its inline symbols.
  const structureSignature = useMemo(
    () =>
      nodes
        .map((node) => node.id)
        .sort()
        .join('|'),
    [nodes],
  );
  const structureSignatureRef = useRef(structureSignature);

  useEffect(() => {
    structureSignatureRef.current = structureSignature;
  }, [structureSignature]);

  const handleExpandNeighbors = useCallback<ExpandNeighborsHandler>(
    (anchorNodeId, neighborIds) => {
      if (!onExpandNeighbors || neighborIds.length === 0) {
        return;
      }
      const absPosition = getNodeAbsolutePosition(nodesRef.current, anchorNodeId);
      if (absPosition) {
        pendingAnchorRef.current = {
          nodeId: anchorNodeId,
          absPosition,
          viewport: getViewport(),
          signature: structureSignatureRef.current,
        };
      }
      onExpandNeighbors(anchorNodeId, neighborIds);
    },
    [getViewport, onExpandNeighbors],
  );

  useEffect(() => {
    if (nodes.length === 0 || pendingFocusRef.current) {
      return;
    }
    const pendingAnchor = pendingAnchorRef.current;
    if (pendingAnchor) {
      if (pendingAnchor.signature === structureSignature) {
        return;
      }
      pendingAnchorRef.current = null;
      const nextAbs = getNodeAbsolutePosition(nodesRef.current, pendingAnchor.nodeId);
      if (nextAbs) {
        const nextViewport = computeAnchoredViewport(
          pendingAnchor.absPosition,
          nextAbs,
          pendingAnchor.viewport,
        );
        const frameId = requestAnimationFrame(() => {
          void setViewport(nextViewport, { duration: reducedMotion ? 0 : 220 });
        });
        return () => cancelAnimationFrame(frameId);
      }
    }
    const frameId = requestAnimationFrame(() => {
      if (!pendingFocusRef.current && !pendingAnchorRef.current) {
        void fitView({ padding: 0.12 });
      }
    });
    return () => cancelAnimationFrame(frameId);
  }, [fitView, nodes.length, reducedMotion, setViewport, structureSignature]);

  useEffect(() => {
    if (!focusTarget) {
      return;
    }
    pendingFocusRef.current = focusTarget;
    let cancelled = false;
    let attempts = 0;
    let frameId = 0;

    const tryFocus = () => {
      if (cancelled || pendingFocusRef.current?.nonce !== focusTarget.nonce) {
        return;
      }
      const currentNodes = nodesRef.current;
      const targetNode = currentNodes.find((item) => item.id === focusTarget.nodeId);
      if (targetNode) {
        let absX = targetNode.position.x;
        let absY = targetNode.position.y;
        if (targetNode.parentId) {
          const parent = currentNodes.find((item) => item.id === targetNode.parentId);
          if (parent) {
            absX += parent.position.x;
            absY += parent.position.y;
          }
        }
        const width = targetNode.width ?? Number(targetNode.style?.width ?? 0);
        const height = targetNode.height ?? Number(targetNode.style?.height ?? 0);
        const centerX = absX + width / 2;
        const centerY = absY + height / 2;
        const zoom = Math.max(getZoom(), 1);
        pendingFocusRef.current = null;
        void setCenter(centerX, centerY, { zoom, duration: reducedMotion ? 0 : 280 });
        return;
      }

      attempts += 1;
      if (attempts < MAX_FOCUS_RETRIES) {
        frameId = requestAnimationFrame(tryFocus);
      } else {
        pendingFocusRef.current = null;
      }
    };

    frameId = requestAnimationFrame(tryFocus);
    return () => {
      cancelled = true;
      cancelAnimationFrame(frameId);
    };
  }, [focusTarget, getZoom, reducedMotion, setCenter]);

  useEffect(() => {
    if (!viewportAction) {
      return;
    }
    if (viewportAction.type === 'fit') {
      void fitView({ padding: 0.12, duration: reducedMotion ? 0 : 200 });
    } else if (viewportAction.type === 'zoom-in') {
      void zoomIn({ duration: reducedMotion ? 0 : 150 });
    } else if (viewportAction.type === 'zoom-out') {
      void zoomOut({ duration: reducedMotion ? 0 : 150 });
    }
  }, [fitView, reducedMotion, viewportAction, zoomIn, zoomOut]);

  return (
    <NeighborExpandContext.Provider value={onExpandNeighbors ? handleExpandNeighbors : null}>
      <ReactFlow
        nodes={renderedNodes}
        edges={edges}
        nodeTypes={nodeTypes}
        nodesDraggable
        nodesConnectable={false}
        deleteKeyCode={null}
        multiSelectionKeyCode={null}
        elementsSelectable
        onNodesChange={handleNodesChange}
        onNodeDragStop={(_event, node) => {
          setLiveDragPositions((prev) => {
            if (!(node.id in prev)) {
              return prev;
            }
            const next = { ...prev };
            delete next[node.id];
            return next;
          });
          onNodePositionChange?.(node.id, {
            x: Math.round(node.position.x),
            y: Math.round(node.position.y),
          });
        }}
        onNodeClick={(event, node) => {
          if (node.type === 'entity') {
            onSelectEdge?.(null);
            const additive = event.shiftKey || event.metaKey || event.ctrlKey;
            onSelectEntity?.(node.id, additive ? { additive: true } : undefined);
          }
        }}
        onEdgeClick={(_event, edge) => {
          onSelectEdge?.(edge.id);
          setHoveredEdge(getEdgeTooltip(edge));
        }}
        onEdgeMouseEnter={(_event, edge) => {
          setHoveredEdge(getEdgeTooltip(edge));
        }}
        onEdgeMouseLeave={() => {
          setHoveredEdge(null);
        }}
        onPaneClick={() => {
          onSelectEntity?.(null);
          onSelectEdge?.(null);
          setHoveredEdge(null);
        }}
        colorMode={colorMode}
        minZoom={0.15}
        maxZoom={2}
        fitView
        fitViewOptions={{ padding: 0.12 }}
        proOptions={{ hideAttribution: true }}
      >
        <Background
          variant={BackgroundVariant.Dots}
          gap={20}
          size={1}
          color="var(--border-subtle)"
        />
        <Controls showInteractive={false} />
        <MiniMap
          pannable
          zoomable
          nodeColor={(node) =>
            node.type === 'cluster' ? 'var(--border-strong)' : 'var(--accent-primary)'
          }
          maskColor={
            isLight ? 'rgba(242, 249, 249, 0.72)' : 'rgba(8, 17, 19, 0.72)'
          }
        />
      </ReactFlow>

      {hoveredEdge && (
        <div className="arch-edge-tooltip" role="status" aria-live="polite">
          <span className="arch-pill arch-pill--layer">{hoveredEdge.kinds.join(', ')}</span>
          <span className="arch-pill arch-pill--muted">{hoveredEdge.confidence}</span>
          {hoveredEdge.weight > 1 && (
            <span className="arch-pill arch-pill--muted">{`×${hoveredEdge.weight}`}</span>
          )}
          {hoveredEdge.diffStatus && (
            <span className={`arch-pill arch-pill--diff-${hoveredEdge.diffStatus}`}>
              {hoveredEdge.diffStatus}
            </span>
          )}
          {hoveredEdge.structuralFlags?.newCycle && (
            <span className="arch-pill arch-pill--cycle">new cycle</span>
          )}
          {hoveredEdge.structuralFlags?.crossDomain && (
            <span className="arch-pill arch-pill--cross-domain">cross-domain</span>
          )}
          {hoveredEdge.structuralFlags?.added &&
            !hoveredEdge.structuralFlags.newCycle &&
            !hoveredEdge.structuralFlags.crossDomain && (
              <span className="arch-pill arch-pill--diff-added">added edge</span>
            )}
        </div>
      )}

      <GraphLegend />
    </NeighborExpandContext.Provider>
  );
}

export function Canvas({
  nodes,
  edges,
  colorMode,
  focusTarget,
  viewportAction,
  onSelectEntity,
  onSelectEdge,
  onExpandNeighbors,
  onNodePositionChange,
}: CanvasProps) {
  return (
    <div className="arch-canvas">
      <ReactFlowProvider>
        <CanvasInner
          nodes={nodes}
          edges={edges}
          colorMode={colorMode}
          focusTarget={focusTarget}
          viewportAction={viewportAction}
          onSelectEntity={onSelectEntity}
          onSelectEdge={onSelectEdge}
          onExpandNeighbors={onExpandNeighbors}
          onNodePositionChange={onNodePositionChange}
        />
      </ReactFlowProvider>
    </div>
  );
}
