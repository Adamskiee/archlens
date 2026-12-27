use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    Detected,
    Inferred,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeSignals {
    pub fillable: Vec<String>,
    pub hidden: Vec<String>,
    pub route_key: Option<String>,
    pub has_lifecycle_hook: bool,
    pub uses_transaction: bool,
    pub uses_row_lock: bool,
    pub uses_after_commit: bool,
    pub enforces_scope_bindings: bool,
}

impl RuntimeSignals {
    pub fn summaries(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.fillable.is_empty() {
            out.push(format!("fillable=[{}]", self.fillable.join(", ")));
        }
        if !self.hidden.is_empty() {
            out.push(format!("hidden=[{}]", self.hidden.join(", ")));
        }
        if let Some(key) = &self.route_key {
            out.push(format!("routeKey={key}"));
        }
        if self.has_lifecycle_hook {
            out.push("lifecycle hook".to_string());
        }
        if self.uses_transaction {
            out.push("transaction".to_string());
        }
        if self.uses_row_lock {
            out.push("row lock".to_string());
        }
        if self.uses_after_commit {
            out.push("after-commit dispatch".to_string());
        }
        if self.enforces_scope_bindings {
            out.push("scoped bindings".to_string());
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub layer: String,
    pub domain: Option<String>,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub signals: RuntimeSignals,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub confidence: Confidence,
    pub label: Option<String>,
    pub from_method: Option<String>,
    pub file: Option<String>,
    pub line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpactHit {
    pub node_id: String,
    pub target_id: String,
    pub edge: Edge,
}

#[derive(Debug, Default, Clone)]
pub struct ArchGraph {
    nodes: BTreeMap<String, Node>,
    edges: Vec<Edge>,
}

impl ArchGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_node(&mut self, node: Node) {
        self.nodes.insert(node.id.clone(), node);
    }

    pub fn add_edge(&mut self, edge: Edge) {
        if edge.from == edge.to {
            return;
        }
        let exists = self.edges.iter().any(|e| {
            e.from == edge.from
                && e.to == edge.to
                && e.kind == edge.kind
                && e.label == edge.label
                && e.from_method == edge.from_method
        });
        if !exists {
            self.edges.push(edge);
        }
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.get(id)
    }

    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    pub fn incoming_edges(&self, node_id: &str) -> Vec<&Edge> {
        self.edges.iter().filter(|e| e.to == node_id).collect()
    }

    pub fn outgoing_edges(&self, node_id: &str) -> Vec<&Edge> {
        self.edges.iter().filter(|e| e.from == node_id).collect()
    }

    /// Method-aware reverse-dependency traversal.
    /// When traversing from a controller method into a `route_action` edge,
    /// only routes matching the reached method label are included.
    pub fn impact(&self, target_ids: &[&str], max_depth: usize) -> BTreeMap<usize, Vec<ImpactHit>> {
        let mut visited: HashSet<String> = HashSet::new();
        let mut reached_methods: HashMap<String, Option<HashSet<String>>> = HashMap::new();
        let mut frontier: Vec<String> = Vec::new();

        for id in target_ids {
            let owned = (*id).to_string();
            if self.nodes.contains_key(&owned) && visited.insert(owned.clone()) {
                reached_methods.insert(owned.clone(), None);
                frontier.push(owned);
            }
        }

        let mut levels: BTreeMap<usize, Vec<ImpactHit>> = BTreeMap::new();

        for depth in 1..=max_depth {
            if frontier.is_empty() {
                break;
            }

            let mut hits = Vec::new();
            let mut next_frontier = Vec::new();
            let mut discovered: HashSet<String> = HashSet::new();

            for current_id in &frontier {
                let current_node = self.nodes.get(current_id);
                let allowed_methods = reached_methods.get(current_id).and_then(|m| m.clone());

                for edge in self.incoming_edges(current_id) {
                    if visited.contains(&edge.from) {
                        continue;
                    }

                    if edge.kind == "route_action"
                        && current_node.map(|n| n.layer.as_str()) == Some("controller")
                    {
                        if let (Some(methods), Some(label)) = (&allowed_methods, edge.label.as_ref()) {
                            if !methods.contains(label) {
                                continue;
                            }
                        }
                    }

                    if !self.nodes.contains_key(&edge.from) {
                        continue;
                    }

                    hits.push(ImpactHit {
                        node_id: edge.from.clone(),
                        target_id: current_id.clone(),
                        edge: (*edge).clone(),
                    });

                    discovered.insert(edge.from.clone());

                    match reached_methods.get_mut(&edge.from) {
                        None => {
                            let initial = edge.from_method.as_ref().map(|m| {
                                let mut set = HashSet::new();
                                set.insert(m.clone());
                                set
                            });
                            reached_methods.insert(edge.from.clone(), initial);
                        }
                        Some(Some(existing)) => {
                            if let Some(m) = &edge.from_method {
                                existing.insert(m.clone());
                            } else {
                                reached_methods.insert(edge.from.clone(), None);
                            }
                        }
                        Some(None) => {}
                    }
                }
            }

            for dep in discovered {
                if visited.insert(dep.clone()) {
                    next_frontier.push(dep);
                }
            }

            if !hits.is_empty() {
                levels.insert(depth, hits);
            }

            frontier = next_frontier;
        }

        levels
    }

    pub fn render_context_markdown(&self, target_ids: &[&str], max_depth: usize) -> String {
        let mut lines = vec!["# Architecture Context Packet".to_string(), String::new()];

        for id in target_ids {
            if let Some(node) = self.node(id) {
                lines.push(format!("## Target: `{}` ({})", node.label, node.layer));
                if let Some(file) = &node.file {
                    match node.line {
                        Some(line) => lines.push(format!("- **File:** `{file}:{line}`")),
                        None => lines.push(format!("- **File:** `{file}`")),
                    }
                }
                let signals = node.signals.summaries();
                if !signals.is_empty() {
                    lines.push(format!("- **Runtime signals:** {}", signals.join("; ")));
                }
                lines.push(String::new());
            }
        }

        let levels = self.impact(target_ids, max_depth);
        if !levels.is_empty() {
            lines.push("## Reverse Dependents".to_string());
            for (depth, hits) in levels {
                lines.push(format!("### Depth {depth}"));
                for hit in hits {
                    if let Some(node) = self.node(&hit.node_id) {
                        let inferred = if hit.edge.confidence == Confidence::Inferred {
                            " [inferred]"
                        } else {
                            ""
                        };
                        let loc = node
                            .file
                            .as_deref()
                            .map(|f| format!(" (`{f}`)"))
                            .unwrap_or_default();
                        lines.push(format!(
                            "- [{}] `{}` via `{}`{}{}",
                            node.layer, node.label, hit.edge.kind, inferred, loc
                        ));
                    }
                }
            }
            lines.push(String::new());
        }

        lines.push("## Manual Verification Reminders".to_string());
        lines.push("- Verify dynamic hooks, closures, and DI bindings not visible to static parsing.".to_string());
        lines.push("- Search the whole repository for readers and writers of any changed column or invariant.".to_string());
        lines.push("- Confirm test-versus-production database and contract parity.".to_string());

        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_graph() -> ArchGraph {
        let mut graph = ArchGraph::new();
        graph.add_node(Node {
            id: "event:MemberRemoved".into(),
            label: "MemberRemoved".into(),
            layer: "event".into(),
            domain: Some("Groups".into()),
            file: Some("app/Events/MemberRemoved.php".into()),
            line: Some(10),
            signals: RuntimeSignals::default(),
        });
        graph.add_node(Node {
            id: "action:LeaveAction".into(),
            label: "LeaveAction".into(),
            layer: "action".into(),
            domain: Some("Groups".into()),
            file: Some("app/Actions/LeaveAction.php".into()),
            line: Some(12),
            signals: RuntimeSignals {
                uses_transaction: true,
                uses_row_lock: true,
                uses_after_commit: true,
                ..RuntimeSignals::default()
            },
        });
        graph.add_node(Node {
            id: "controller:MembershipController".into(),
            label: "MembershipController".into(),
            layer: "controller".into(),
            domain: Some("Groups".into()),
            file: Some("app/Http/Controllers/MembershipController.php".into()),
            line: Some(15),
            signals: RuntimeSignals::default(),
        });
        graph.add_node(Node {
            id: "route:POST /leave".into(),
            label: "POST /leave".into(),
            layer: "route".into(),
            domain: Some("Groups".into()),
            file: Some("routes/groups.php".into()),
            line: Some(20),
            signals: RuntimeSignals {
                enforces_scope_bindings: true,
                ..RuntimeSignals::default()
            },
        });
        graph.add_node(Node {
            id: "route:POST /join".into(),
            label: "POST /join".into(),
            layer: "route".into(),
            domain: Some("Groups".into()),
            file: Some("routes/groups.php".into()),
            line: Some(12),
            signals: RuntimeSignals::default(),
        });

        graph.add_edge(Edge {
            from: "action:LeaveAction".into(),
            to: "event:MemberRemoved".into(),
            kind: "dispatches_event".into(),
            confidence: Confidence::Detected,
            label: Some("dispatch".into()),
            from_method: Some("execute".into()),
            file: Some("app/Actions/LeaveAction.php".into()),
            line: Some(28),
        });
        graph.add_edge(Edge {
            from: "controller:MembershipController".into(),
            to: "action:LeaveAction".into(),
            kind: "type_hint".into(),
            confidence: Confidence::Detected,
            label: Some("leave".into()),
            from_method: Some("leave".into()),
            file: Some("app/Http/Controllers/MembershipController.php".into()),
            line: Some(24),
        });
        graph.add_edge(Edge {
            from: "route:POST /leave".into(),
            to: "controller:MembershipController".into(),
            kind: "route_action".into(),
            confidence: Confidence::Detected,
            label: Some("leave".into()),
            from_method: None,
            file: Some("routes/groups.php".into()),
            line: Some(20),
        });
        graph.add_edge(Edge {
            from: "route:POST /join".into(),
            to: "controller:MembershipController".into(),
            kind: "route_action".into(),
            confidence: Confidence::Detected,
            label: Some("join".into()),
            from_method: None,
            file: Some("routes/groups.php".into()),
            line: Some(12),
        });

        graph
    }

    #[test]
    fn method_aware_impact_skips_unrelated_controller_routes() {
        let graph = sample_graph();
        let levels = graph.impact(&["event:MemberRemoved"], 5);
        let depth3 = levels.get(&3).expect("expected depth 3 hits");
        let labels: Vec<&str> = depth3
            .iter()
            .filter_map(|h| graph.node(&h.node_id).map(|n| n.label.as_str()))
            .collect();

        assert_eq!(labels, vec!["POST /leave"]);
    }

    #[test]
    fn context_markdown_includes_signals_and_reminders() {
        let graph = sample_graph();
        let md = graph.render_context_markdown(&["action:LeaveAction"], 2);

        assert!(md.contains("# Architecture Context Packet"));
        assert!(md.contains("transaction; row lock; after-commit dispatch"));
        assert!(md.contains("## Manual Verification Reminders"));
    }
}
