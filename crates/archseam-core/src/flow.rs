use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::{ArchGraph, Edge, DEFAULT_MAX_NODES};

/// Default traversal depth for downstream flow traces.
pub const DEFAULT_FLOW_MAX_DEPTH: usize = 5;

/// Default traversal depth for path searches between two nodes.
pub const DEFAULT_PATH_MAX_DEPTH: usize = 6;

/// Default maximum number of simple paths returned between two nodes.
pub const DEFAULT_MAX_PATHS: usize = 20;

/// Bounds for downstream execution flow traversal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlowOptions {
    pub max_depth: usize,
    pub max_nodes: usize,
}

impl Default for FlowOptions {
    fn default() -> Self {
        Self {
            max_depth: DEFAULT_FLOW_MAX_DEPTH,
            max_nodes: DEFAULT_MAX_NODES,
        }
    }
}

/// Bounds for simple-path search between two nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathOptions {
    pub max_depth: usize,
    pub max_paths: usize,
}

impl Default for PathOptions {
    fn default() -> Self {
        Self {
            max_depth: DEFAULT_PATH_MAX_DEPTH,
            max_paths: DEFAULT_MAX_PATHS,
        }
    }
}

/// Single edge hop discovered during downstream flow traversal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowHit {
    pub node_id: String,
    pub from_id: String,
    pub edge: Edge,
}

/// Bounded downstream flow result starting from a single entry-point node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowTrace {
    pub start_id: String,
    pub max_depth: usize,
    pub max_nodes: usize,
    pub truncated: bool,
    pub node_ids: Vec<String>,
    pub edges: Vec<Edge>,
    pub levels: BTreeMap<usize, Vec<FlowHit>>,
}

/// Ordered sequence of node IDs and edges forming a directed simple path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphPath {
    pub node_ids: Vec<String>,
    pub edges: Vec<Edge>,
}

/// Shortest path and bounded simple paths between two nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathSearchResult {
    pub from_id: String,
    pub to_id: String,
    pub max_depth: usize,
    pub max_paths: usize,
    pub truncated: bool,
    pub shortest_path: Option<GraphPath>,
    pub paths: Vec<GraphPath>,
}

impl ArchGraph {
    /// Performs a cycle-safe, bounded breadth-first downstream flow trace starting at `start_id`.
    /// Only follows outgoing edges to nodes present in the graph, stopping at `max_depth`
    /// or `max_nodes` (including `start_id`).
    pub fn trace_downstream_flow(&self, start_id: &str, options: FlowOptions) -> FlowTrace {
        let max_nodes = options.max_nodes.max(1);
        let mut trace = FlowTrace {
            start_id: start_id.to_string(),
            max_depth: options.max_depth,
            max_nodes,
            truncated: false,
            node_ids: Vec::new(),
            edges: Vec::new(),
            levels: BTreeMap::new(),
        };

        if !self.nodes.contains_key(start_id) {
            return trace;
        }

        let mut visited: HashSet<String> = HashSet::new();
        visited.insert(start_id.to_string());
        trace.node_ids.push(start_id.to_string());

        let mut frontier: Vec<String> = vec![start_id.to_string()];

        for depth in 1..=options.max_depth {
            if frontier.is_empty() {
                break;
            }

            let mut next_frontier: Vec<String> = Vec::new();
            let mut hits: Vec<FlowHit> = Vec::new();

            for current_id in &frontier {
                let mut outgoing = self.outgoing_edges(current_id);
                outgoing.sort_by(|a, b| {
                    a.to.cmp(&b.to)
                        .then_with(|| a.kind.as_str().cmp(b.kind.as_str()))
                        .then_with(|| a.from_method.cmp(&b.from_method))
                        .then_with(|| a.label.cmp(&b.label))
                });

                for edge in outgoing {
                    if !self.nodes.contains_key(&edge.to) {
                        continue;
                    }
                    if visited.contains(&edge.to) {
                        continue;
                    }
                    if trace.node_ids.len() >= max_nodes {
                        trace.truncated = true;
                        break;
                    }

                    visited.insert(edge.to.clone());
                    trace.node_ids.push(edge.to.clone());
                    trace.edges.push(edge.clone());
                    hits.push(FlowHit {
                        node_id: edge.to.clone(),
                        from_id: current_id.clone(),
                        edge: edge.clone(),
                    });
                    next_frontier.push(edge.to.clone());
                }

                if trace.truncated {
                    break;
                }
            }

            if !hits.is_empty() {
                trace.levels.insert(depth, hits);
            }

            if trace.truncated {
                break;
            }

            frontier = next_frontier;
        }

        // Collect additional edges connecting already-included flow nodes (without inflating traversal).
        let included: BTreeSet<&str> = trace.node_ids.iter().map(String::as_str).collect();
        let mut seen_edges: HashSet<(String, String, String, Option<String>, Option<String>)> =
            trace
                .edges
                .iter()
                .map(|e| {
                    (
                        e.from.clone(),
                        e.to.clone(),
                        e.kind.as_str().to_string(),
                        e.label.clone(),
                        e.from_method.clone(),
                    )
                })
                .collect();

        for edge in &self.edges {
            if included.contains(edge.from.as_str()) && included.contains(edge.to.as_str()) {
                let key = (
                    edge.from.clone(),
                    edge.to.clone(),
                    edge.kind.as_str().to_string(),
                    edge.label.clone(),
                    edge.from_method.clone(),
                );
                if seen_edges.insert(key) {
                    trace.edges.push(edge.clone());
                }
            }
        }

        trace
    }

    /// Finds a shortest directed path from `from_id` to `to_id` within `max_depth` hops.
    pub fn find_shortest_path(
        &self,
        from_id: &str,
        to_id: &str,
        max_depth: usize,
    ) -> Option<GraphPath> {
        if !self.nodes.contains_key(from_id) || !self.nodes.contains_key(to_id) {
            return None;
        }
        if from_id == to_id {
            return Some(GraphPath {
                node_ids: vec![from_id.to_string()],
                edges: Vec::new(),
            });
        }
        if max_depth == 0 {
            return None;
        }

        let mut visited: HashSet<String> = HashSet::new();
        visited.insert(from_id.to_string());

        let mut parents: BTreeMap<String, (String, Edge)> = BTreeMap::new();
        let mut queue: VecDeque<(String, usize)> = VecDeque::new();
        queue.push_back((from_id.to_string(), 0));

        while let Some((current_id, depth)) = queue.pop_front() {
            if depth >= max_depth {
                continue;
            }

            let mut outgoing = self.outgoing_edges(&current_id);
            outgoing.sort_by(|a, b| {
                a.to.cmp(&b.to)
                    .then_with(|| a.kind.as_str().cmp(b.kind.as_str()))
            });

            for edge in outgoing {
                if !self.nodes.contains_key(&edge.to) {
                    continue;
                }
                if !visited.insert(edge.to.clone()) {
                    continue;
                }

                parents.insert(edge.to.clone(), (current_id.clone(), edge.clone()));

                if edge.to == to_id {
                    let mut node_ids = vec![to_id.to_string()];
                    let mut edges = Vec::new();
                    let mut cursor = to_id;
                    while let Some((prev, e)) = parents.get(cursor) {
                        edges.push(e.clone());
                        node_ids.push(prev.clone());
                        cursor = prev.as_str();
                    }
                    node_ids.reverse();
                    edges.reverse();
                    return Some(GraphPath { node_ids, edges });
                }

                queue.push_back((edge.to.clone(), depth + 1));
            }
        }

        None
    }

    /// Finds the shortest directed path and up to `options.max_paths` simple directed paths
    /// from `from_id` to `to_id` within `options.max_depth` hops.
    pub fn find_paths(&self, from_id: &str, to_id: &str, options: PathOptions) -> PathSearchResult {
        let max_paths = options.max_paths.max(1);
        let mut result = PathSearchResult {
            from_id: from_id.to_string(),
            to_id: to_id.to_string(),
            max_depth: options.max_depth,
            max_paths,
            truncated: false,
            shortest_path: None,
            paths: Vec::new(),
        };

        if !self.nodes.contains_key(from_id) || !self.nodes.contains_key(to_id) {
            return result;
        }

        if from_id == to_id {
            let trivial = GraphPath {
                node_ids: vec![from_id.to_string()],
                edges: Vec::new(),
            };
            result.shortest_path = Some(trivial.clone());
            result.paths.push(trivial);
            return result;
        }

        result.shortest_path = self.find_shortest_path(from_id, to_id, options.max_depth);
        if result.shortest_path.is_none() {
            return result;
        }

        let mut on_stack: HashSet<String> = HashSet::new();
        on_stack.insert(from_id.to_string());
        let mut node_stack: Vec<String> = vec![from_id.to_string()];
        let mut edge_stack: Vec<Edge> = Vec::new();
        let mut truncated = false;

        self.dfs_simple_paths(
            from_id,
            to_id,
            options.max_depth,
            max_paths,
            &mut on_stack,
            &mut node_stack,
            &mut edge_stack,
            &mut result.paths,
            &mut truncated,
        );

        result.paths.sort_by(|a, b| {
            a.node_ids
                .len()
                .cmp(&b.node_ids.len())
                .then_with(|| a.node_ids.cmp(&b.node_ids))
        });
        result.truncated = truncated;
        if let Some(first) = result.paths.first() {
            if result
                .shortest_path
                .as_ref()
                .is_none_or(|sp| first.node_ids.len() < sp.node_ids.len())
            {
                result.shortest_path = Some(first.clone());
            }
        }

        result
    }

    #[allow(clippy::too_many_arguments)]
    fn dfs_simple_paths(
        &self,
        current_id: &str,
        target_id: &str,
        remaining_depth: usize,
        max_paths: usize,
        on_stack: &mut HashSet<String>,
        node_stack: &mut Vec<String>,
        edge_stack: &mut Vec<Edge>,
        out: &mut Vec<GraphPath>,
        truncated: &mut bool,
    ) {
        if remaining_depth == 0 || *truncated {
            return;
        }

        let mut outgoing = self.outgoing_edges(current_id);
        outgoing.sort_by(|a, b| {
            a.to.cmp(&b.to)
                .then_with(|| a.kind.as_str().cmp(b.kind.as_str()))
                .then_with(|| a.from_method.cmp(&b.from_method))
                .then_with(|| a.label.cmp(&b.label))
        });

        // Deduplicate parallel edges to the same target during simple-path enumeration
        // so one node pair with multiple edge kinds does not exhaust `max_paths`.
        let mut seen_targets: HashSet<&str> = HashSet::new();

        for edge in outgoing {
            if !self.nodes.contains_key(&edge.to) {
                continue;
            }
            if !seen_targets.insert(edge.to.as_str()) {
                continue;
            }
            if on_stack.contains(&edge.to) {
                continue;
            }

            if edge.to == target_id {
                if out.len() >= max_paths {
                    *truncated = true;
                    return;
                }
                let mut node_ids = node_stack.clone();
                node_ids.push(target_id.to_string());
                let mut edges = edge_stack.clone();
                edges.push(edge.clone());
                out.push(GraphPath { node_ids, edges });
                continue;
            }

            if remaining_depth > 1 {
                on_stack.insert(edge.to.clone());
                node_stack.push(edge.to.clone());
                edge_stack.push(edge.clone());

                self.dfs_simple_paths(
                    &edge.to,
                    target_id,
                    remaining_depth - 1,
                    max_paths,
                    on_stack,
                    node_stack,
                    edge_stack,
                    out,
                    truncated,
                );

                edge_stack.pop();
                node_stack.pop();
                on_stack.remove(&edge.to);

                if *truncated {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Confidence, EdgeKind, Layer, Node, RuntimeSignals};

    fn make_node(id: &str, layer: Layer) -> Node {
        Node {
            id: id.to_string(),
            label: id.to_string(),
            layer,
            domain: None,
            file: None,
            line: None,
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        }
    }

    fn make_edge(from: &str, to: &str, kind: EdgeKind) -> Edge {
        Edge {
            from: from.to_string(),
            to: to.to_string(),
            kind,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        }
    }

    #[test]
    fn trace_downstream_flow_follows_multi_hop_chain_and_respects_depth() {
        let mut graph = ArchGraph::new();
        for (id, layer) in [
            ("route", Layer::Route),
            ("ctrl", Layer::Controller),
            ("svc", Layer::Service),
            ("model", Layer::Model),
        ] {
            graph.add_node(make_node(id, layer));
        }
        graph.add_edge(make_edge("route", "ctrl", EdgeKind::RouteAction));
        graph.add_edge(make_edge("ctrl", "svc", EdgeKind::Calls));
        graph.add_edge(make_edge("svc", "model", EdgeKind::Writes));

        let full = graph.trace_downstream_flow(
            "route",
            FlowOptions {
                max_depth: 5,
                max_nodes: 20,
            },
        );
        assert_eq!(full.node_ids, vec!["route", "ctrl", "svc", "model"]);
        assert_eq!(full.levels.len(), 3);
        assert!(!full.truncated);

        let bounded = graph.trace_downstream_flow(
            "route",
            FlowOptions {
                max_depth: 2,
                max_nodes: 20,
            },
        );
        assert_eq!(bounded.node_ids, vec!["route", "ctrl", "svc"]);
        assert_eq!(bounded.levels.len(), 2);
        assert!(!bounded.truncated);
    }

    #[test]
    fn trace_downstream_flow_handles_cycles_and_missing_start() {
        let mut graph = ArchGraph::new();
        for id in ["a", "b", "c"] {
            graph.add_node(make_node(id, Layer::Service));
        }
        graph.add_edge(make_edge("a", "b", EdgeKind::Calls));
        graph.add_edge(make_edge("b", "c", EdgeKind::Calls));
        graph.add_edge(make_edge("c", "a", EdgeKind::Calls));

        let trace = graph.trace_downstream_flow(
            "a",
            FlowOptions {
                max_depth: 10,
                max_nodes: 50,
            },
        );
        assert_eq!(trace.node_ids, vec!["a", "b", "c"]);
        assert!(!trace.truncated);
        assert_eq!(trace.levels.len(), 2);
        // Back-edge c -> a is included in edges between visited nodes.
        assert_eq!(trace.edges.len(), 3);

        let missing = graph.trace_downstream_flow("missing", FlowOptions::default());
        assert!(missing.node_ids.is_empty());
        assert!(missing.edges.is_empty());
        assert!(missing.levels.is_empty());
    }

    #[test]
    fn trace_downstream_flow_truncates_at_max_nodes() {
        let mut graph = ArchGraph::new();
        graph.add_node(make_node("root", Layer::Route));
        for i in 0..5 {
            let id = format!("n{i}");
            graph.add_node(make_node(&id, Layer::Service));
            graph.add_edge(make_edge("root", &id, EdgeKind::Calls));
        }

        let trace = graph.trace_downstream_flow(
            "root",
            FlowOptions {
                max_depth: 3,
                max_nodes: 3,
            },
        );
        assert_eq!(trace.node_ids.len(), 3);
        assert!(trace.truncated);
    }

    #[test]
    fn find_paths_returns_shortest_and_all_simple_paths_for_diamond() {
        let mut graph = ArchGraph::new();
        for id in ["a", "b", "c", "d"] {
            graph.add_node(make_node(id, Layer::Service));
        }
        graph.add_edge(make_edge("a", "b", EdgeKind::Calls));
        graph.add_edge(make_edge("b", "d", EdgeKind::Calls));
        graph.add_edge(make_edge("a", "c", EdgeKind::Calls));
        graph.add_edge(make_edge("c", "b", EdgeKind::Calls));
        graph.add_edge(make_edge("c", "d", EdgeKind::Calls));

        let result = graph.find_paths(
            "a",
            "d",
            PathOptions {
                max_depth: 5,
                max_paths: 10,
            },
        );
        assert!(!result.truncated);
        assert_eq!(result.paths.len(), 3);
        assert_eq!(
            result.shortest_path.as_ref().map(|p| p.node_ids.as_slice()),
            Some(["a".to_string(), "b".to_string(), "d".to_string()].as_slice())
        );
        assert_eq!(result.paths[0].node_ids, vec!["a", "b", "d"]);
        assert_eq!(result.paths[1].node_ids, vec!["a", "c", "d"]);
        assert_eq!(result.paths[2].node_ids, vec!["a", "c", "b", "d"]);
    }

    #[test]
    fn find_paths_handles_cycles_unreachable_same_node_and_path_cap() {
        let mut graph = ArchGraph::new();
        for id in ["a", "b", "c", "isolated"] {
            graph.add_node(make_node(id, Layer::Service));
        }
        graph.add_edge(make_edge("a", "b", EdgeKind::Calls));
        graph.add_edge(make_edge("b", "a", EdgeKind::Calls));
        graph.add_edge(make_edge("b", "c", EdgeKind::Calls));

        let cyclic = graph.find_paths("a", "c", PathOptions::default());
        assert_eq!(cyclic.paths.len(), 1);
        assert_eq!(cyclic.paths[0].node_ids, vec!["a", "b", "c"]);

        let unreachable = graph.find_paths("a", "isolated", PathOptions::default());
        assert!(unreachable.shortest_path.is_none());
        assert!(unreachable.paths.is_empty());

        let same = graph.find_paths("a", "a", PathOptions::default());
        assert_eq!(same.paths.len(), 1);
        assert_eq!(same.paths[0].node_ids, vec!["a"]);

        // Cap check with multiple parallel branches.
        let mut fan = ArchGraph::new();
        fan.add_node(make_node("start", Layer::Route));
        fan.add_node(make_node("end", Layer::Model));
        for i in 0..4 {
            let mid = format!("m{i}");
            fan.add_node(make_node(&mid, Layer::Service));
            fan.add_edge(make_edge("start", &mid, EdgeKind::Calls));
            fan.add_edge(make_edge(&mid, "end", EdgeKind::Writes));
        }
        let capped = fan.find_paths(
            "start",
            "end",
            PathOptions {
                max_depth: 4,
                max_paths: 2,
            },
        );
        assert_eq!(capped.paths.len(), 2);
        assert!(capped.truncated);
    }
}
