import { useEffect, useMemo } from 'react';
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
  type NodeTypes,
} from '@xyflow/react';
import '@xyflow/react/dist/style.css';
import { ClusterNode } from './ClusterNode';
import { EntityNode } from './EntityNode';

const nodeTypes: NodeTypes = {
  cluster: ClusterNode,
  entity: EntityNode,
};

export interface CanvasProps {
  nodes: Node[];
  edges: Edge[];
}

function CanvasInner({ nodes, edges }: CanvasProps) {
  const { fitView } = useReactFlow();

  // Only re-fit viewport when layout geometry changes, not on filter-only dimming.
  const layoutSignature = useMemo(
    () =>
      nodes
        .map((node) => `${node.id}@${node.position.x},${node.position.y}:${node.style?.width ?? ''}x${node.style?.height ?? ''}`)
        .join('|'),
    [nodes],
  );

  useEffect(() => {
    if (nodes.length === 0) {
      return;
    }
    const frameId = requestAnimationFrame(() => {
      void fitView({ padding: 0.12, duration: 220 });
    });
    return () => cancelAnimationFrame(frameId);
  }, [fitView, layoutSignature, nodes.length]);

  return (
    <ReactFlow
      nodes={nodes}
      edges={edges}
      nodeTypes={nodeTypes}
      nodesDraggable={false}
      nodesConnectable={false}
      elementsSelectable
      colorMode="dark"
      minZoom={0.15}
      maxZoom={2}
      fitView
      fitViewOptions={{ padding: 0.12 }}
      proOptions={{ hideAttribution: true }}
    >
      <Background variant={BackgroundVariant.Dots} gap={20} size={1} color="#272c38" />
      <Controls showInteractive={false} />
      <MiniMap
        pannable
        zoomable
        nodeColor={(node) => (node.type === 'cluster' ? '#334155' : '#6366f1')}
        maskColor="rgba(11, 14, 20, 0.72)"
      />
    </ReactFlow>
  );
}

export function Canvas({ nodes, edges }: CanvasProps) {
  return (
    <div className="arch-canvas">
      <ReactFlowProvider>
        <CanvasInner nodes={nodes} edges={edges} />
      </ReactFlowProvider>
    </div>
  );
}
