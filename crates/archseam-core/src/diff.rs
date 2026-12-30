use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cluster::{cluster_assignment, ClusterKind};
use crate::{ArchGraph, Edge, ImpactHit, Node, RuntimeSignals};

/// Options controlling architecture diff computation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffOptions {
    pub include_impact: bool,
    pub max_depth: usize,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            include_impact: false,
            max_depth: 5,
        }
    }
}

/// Added/removed/modified counter triple used in summary breakdowns.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffCounts {
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
}

/// Single runtime signal or namespaced extension field change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignalChange {
    pub field: String,
    pub before: Value,
    pub after: Value,
}

/// Semantic change to a node existing in both `base` and `head`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeChange {
    pub id: String,
    pub before: Node,
    pub after: Node,
    pub changed_fields: Vec<String>,
    #[serde(default)]
    pub signal_changes: Vec<SignalChange>,
}

/// Semantic change to an edge existing in both `base` and `head`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeChange {
    pub before: Edge,
    pub after: Edge,
    pub changed_fields: Vec<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDiff {
    pub added: Vec<Node>,
    pub removed: Vec<Node>,
    pub modified: Vec<NodeChange>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeDiff {
    pub added: Vec<Edge>,
    pub removed: Vec<Edge>,
    pub modified: Vec<EdgeChange>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffSummary {
    pub added_nodes: usize,
    pub removed_nodes: usize,
    pub modified_nodes: usize,
    pub added_edges: usize,
    pub removed_edges: usize,
    pub modified_edges: usize,
    pub by_layer: BTreeMap<String, DiffCounts>,
    pub by_domain: BTreeMap<String, DiffCounts>,
    pub by_edge_kind: BTreeMap<String, DiffCounts>,
}

/// Optional method-aware reverse dependents for removed (on `base`) and modified (on `head`) nodes.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffImpact {
    pub removed_on_base: Vec<ImpactHit>,
    pub modified_on_head: Vec<ImpactHit>,
}

/// Canonical architecture diff between a `base` and `head` `ArchGraph`.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphDiff {
    pub nodes: NodeDiff,
    pub edges: EdgeDiff,
    pub summary: DiffSummary,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impact: Option<DiffImpact>,
}

/// Severity classification for a structural architecture review alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertSeverity {
    Warning,
    Critical,
}

/// Category of structural regression detected between base and head graphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructuralAlertKind {
    LostSignal,
    NewCycle,
    CrossDomainEdge,
}

/// Actionable review alert derived from a semantic `GraphDiff` and both endpoint graphs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuralAlert {
    pub id: String,
    pub kind: StructuralAlertKind,
    pub severity: AlertSeverity,
    pub title: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub node_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edge_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal_field: Option<String>,
}

fn lost_signal_meta(field: &str) -> Option<(&'static str, AlertSeverity)> {
    match field {
        "uses_row_lock" => Some(("row lock", AlertSeverity::Critical)),
        "uses_after_commit" => Some(("after-commit dispatch", AlertSeverity::Critical)),
        "uses_transaction" => Some(("transaction", AlertSeverity::Critical)),
        "has_lifecycle_hook" => Some(("lifecycle hook", AlertSeverity::Warning)),
        _ => None,
    }
}

/// Finds all strongly connected components with at least two nodes using iterative-safe Tarjan DFS.
fn find_cycle_sccs(graph: &ArchGraph) -> Vec<BTreeSet<String>> {
    struct TarjanState<'a> {
        graph: &'a ArchGraph,
        next_index: usize,
        indices: HashMap<&'a str, usize>,
        lowlink: HashMap<&'a str, usize>,
        on_stack: BTreeSet<&'a str>,
        stack: Vec<&'a str>,
        sccs: Vec<BTreeSet<String>>,
    }

    impl<'a> TarjanState<'a> {
        fn strongconnect(&mut self, start: &'a str) {
            let mut call_stack: Vec<(&'a str, Vec<&'a str>, usize)> = Vec::new();
            let push_node = |state: &mut Self,
                             call_stack: &mut Vec<(&'a str, Vec<&'a str>, usize)>,
                             v: &'a str| {
                let idx = state.next_index;
                state.next_index += 1;
                state.indices.insert(v, idx);
                state.lowlink.insert(v, idx);
                state.stack.push(v);
                state.on_stack.insert(v);

                let mut neighbors: Vec<&'a str> = state
                    .graph
                    .outgoing_edges(v)
                    .into_iter()
                    .map(|e| e.to.as_str())
                    .filter(|to| state.graph.node(to).is_some())
                    .collect();
                neighbors.sort_unstable();
                neighbors.dedup();
                call_stack.push((v, neighbors, 0));
            };

            push_node(self, &mut call_stack, start);

            while let Some((v, neighbors, next_neighbor_idx)) = call_stack.last_mut() {
                let v = *v;
                if *next_neighbor_idx < neighbors.len() {
                    let w = neighbors[*next_neighbor_idx];
                    *next_neighbor_idx += 1;
                    if !self.indices.contains_key(w) {
                        push_node(self, &mut call_stack, w);
                    } else if self.on_stack.contains(w) {
                        let w_idx = self.indices[w];
                        let v_low = self.lowlink.get_mut(v).expect("v lowlink exists");
                        if w_idx < *v_low {
                            *v_low = w_idx;
                        }
                    }
                } else {
                    let v_low = self.lowlink[v];
                    let v_idx = self.indices[v];
                    if v_low == v_idx {
                        let mut component = BTreeSet::new();
                        while let Some(w) = self.stack.pop() {
                            self.on_stack.remove(w);
                            component.insert(w.to_string());
                            if w == v {
                                break;
                            }
                        }
                        if component.len() >= 2 {
                            self.sccs.push(component);
                        }
                    }
                    call_stack.pop();
                    if let Some((parent, _, _)) = call_stack.last() {
                        let parent = *parent;
                        let parent_low =
                            self.lowlink.get_mut(parent).expect("parent lowlink exists");
                        if v_low < *parent_low {
                            *parent_low = v_low;
                        }
                    }
                }
            }
        }
    }

    let mut node_ids: Vec<&str> = graph.nodes().map(|n| n.id.as_str()).collect();
    node_ids.sort_unstable();

    let mut state = TarjanState {
        graph,
        next_index: 0,
        indices: HashMap::with_capacity(node_ids.len()),
        lowlink: HashMap::with_capacity(node_ids.len()),
        on_stack: BTreeSet::new(),
        stack: Vec::new(),
        sccs: Vec::new(),
    };

    for id in node_ids {
        if !state.indices.contains_key(id) {
            state.strongconnect(id);
        }
    }

    state.sccs.sort();
    state.sccs
}

fn collect_cycle_edge_refs(graph: &ArchGraph, members: &BTreeSet<String>) -> Vec<String> {
    let mut refs: BTreeSet<String> = BTreeSet::new();
    for edge in graph.edges() {
        if members.contains(&edge.from) && members.contains(&edge.to) {
            refs.insert(format!("{}->{}", edge.from, edge.to));
        }
    }
    refs.into_iter().collect()
}

type EdgeSortKey<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str);

fn edge_sort_key(edge: &Edge) -> EdgeSortKey<'_> {
    (
        edge.from.as_str(),
        edge.to.as_str(),
        edge.kind.as_str(),
        edge.label.as_deref().unwrap_or(""),
        edge.from_method.as_deref().unwrap_or(""),
    )
}

fn edge_owned_key(edge: &Edge) -> (String, String, String, String, String) {
    (
        edge.from.clone(),
        edge.to.clone(),
        edge.kind.as_str().to_string(),
        edge.label.clone().unwrap_or_default(),
        edge.from_method.clone().unwrap_or_default(),
    )
}

fn diff_signals(before: &RuntimeSignals, after: &RuntimeSignals) -> Vec<SignalChange> {
    let mut changes = Vec::new();

    for (field, b, a) in [
        (
            "has_lifecycle_hook",
            before.has_lifecycle_hook,
            after.has_lifecycle_hook,
        ),
        (
            "uses_transaction",
            before.uses_transaction,
            after.uses_transaction,
        ),
        ("uses_row_lock", before.uses_row_lock, after.uses_row_lock),
        (
            "uses_after_commit",
            before.uses_after_commit,
            after.uses_after_commit,
        ),
    ] {
        if b != a {
            changes.push(SignalChange {
                field: field.to_string(),
                before: Value::Bool(b),
                after: Value::Bool(a),
            });
        }
    }

    let namespaces: BTreeSet<&String> = before
        .extensions
        .keys()
        .chain(after.extensions.keys())
        .collect();

    for ns in namespaces {
        let before_map = before.extensions.get(ns);
        let after_map = after.extensions.get(ns);

        let keys: BTreeSet<&String> = before_map
            .into_iter()
            .flat_map(|m| m.keys())
            .chain(after_map.into_iter().flat_map(|m| m.keys()))
            .collect();

        for key in keys {
            let b_val = before_map
                .and_then(|m| m.get(key))
                .cloned()
                .unwrap_or(Value::Null);
            let a_val = after_map
                .and_then(|m| m.get(key))
                .cloned()
                .unwrap_or(Value::Null);

            if b_val != a_val {
                changes.push(SignalChange {
                    field: format!("extensions.{ns}.{key}"),
                    before: b_val,
                    after: a_val,
                });
            }
        }
    }

    changes.sort_by(|a, b| a.field.cmp(&b.field));
    changes
}

fn diff_node(before: &Node, after: &Node) -> Option<NodeChange> {
    let mut changed_fields = Vec::new();
    if before.layer != after.layer {
        changed_fields.push("layer".to_string());
    }
    if before.domain != after.domain {
        changed_fields.push("domain".to_string());
    }
    if before.label != after.label {
        changed_fields.push("label".to_string());
    }
    if before.file != after.file {
        changed_fields.push("file".to_string());
    }

    let signal_changes = diff_signals(&before.signals, &after.signals);
    if !signal_changes.is_empty() {
        changed_fields.push("signals".to_string());
    }

    if changed_fields.is_empty() {
        return None;
    }

    Some(NodeChange {
        id: after.id.clone(),
        before: before.clone(),
        after: after.clone(),
        changed_fields,
        signal_changes,
    })
}

fn flatten_impact(graph: &ArchGraph, target_ids: &[&str], max_depth: usize) -> Vec<ImpactHit> {
    if target_ids.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<ImpactHit> = graph
        .impact(target_ids, max_depth)
        .into_values()
        .flatten()
        .collect();
    hits.sort_by(|a, b| {
        (
            a.node_id.as_str(),
            a.target_id.as_str(),
            edge_sort_key(&a.edge),
        )
            .cmp(&(
                b.node_id.as_str(),
                b.target_id.as_str(),
                edge_sort_key(&b.edge),
            ))
    });
    hits
}

impl ArchGraph {
    /// Computes the semantic architecture diff from `self` (`base`) to `other` (`head`).
    /// Pure line number shifts on nodes and pure line/file shifts on edges are ignored.
    pub fn diff(&self, other: &ArchGraph, options: DiffOptions) -> GraphDiff {
        let mut nodes = NodeDiff::default();
        let mut summary = DiffSummary::default();

        let base_ids: BTreeSet<&str> = self.nodes().map(|n| n.id.as_str()).collect();
        let head_ids: BTreeSet<&str> = other.nodes().map(|n| n.id.as_str()).collect();

        for id in head_ids.difference(&base_ids) {
            let node = other.node(id).expect("id present in head");
            summary
                .by_layer
                .entry(node.layer.as_str().to_string())
                .or_default()
                .added += 1;
            let domain = node.domain.as_deref().unwrap_or("unassigned").to_string();
            summary.by_domain.entry(domain).or_default().added += 1;
            nodes.added.push(node.clone());
        }

        for id in base_ids.difference(&head_ids) {
            let node = self.node(id).expect("id present in base");
            summary
                .by_layer
                .entry(node.layer.as_str().to_string())
                .or_default()
                .removed += 1;
            let domain = node.domain.as_deref().unwrap_or("unassigned").to_string();
            summary.by_domain.entry(domain).or_default().removed += 1;
            nodes.removed.push(node.clone());
        }

        for id in base_ids.intersection(&head_ids) {
            let before = self.node(id).expect("id present in base");
            let after = other.node(id).expect("id present in head");
            if let Some(change) = diff_node(before, after) {
                summary
                    .by_layer
                    .entry(after.layer.as_str().to_string())
                    .or_default()
                    .modified += 1;
                let domain = after.domain.as_deref().unwrap_or("unassigned").to_string();
                summary.by_domain.entry(domain).or_default().modified += 1;
                nodes.modified.push(change);
            }
        }

        let base_edges: BTreeMap<_, &Edge> = self
            .edges()
            .iter()
            .map(|e| (edge_owned_key(e), e))
            .collect();
        let head_edges: BTreeMap<_, &Edge> = other
            .edges()
            .iter()
            .map(|e| (edge_owned_key(e), e))
            .collect();

        let mut edges = EdgeDiff::default();

        for (key, edge) in &head_edges {
            if !base_edges.contains_key(key) {
                summary
                    .by_edge_kind
                    .entry(edge.kind.as_str().to_string())
                    .or_default()
                    .added += 1;
                edges.added.push((*edge).clone());
            }
        }

        for (key, edge) in &base_edges {
            if !head_edges.contains_key(key) {
                summary
                    .by_edge_kind
                    .entry(edge.kind.as_str().to_string())
                    .or_default()
                    .removed += 1;
                edges.removed.push((*edge).clone());
            }
        }

        for (key, before) in &base_edges {
            if let Some(after) = head_edges.get(key) {
                if before.confidence != after.confidence {
                    summary
                        .by_edge_kind
                        .entry(after.kind.as_str().to_string())
                        .or_default()
                        .modified += 1;
                    edges.modified.push(EdgeChange {
                        before: (*before).clone(),
                        after: (*after).clone(),
                        changed_fields: vec!["confidence".to_string()],
                    });
                }
            }
        }

        summary.added_nodes = nodes.added.len();
        summary.removed_nodes = nodes.removed.len();
        summary.modified_nodes = nodes.modified.len();
        summary.added_edges = edges.added.len();
        summary.removed_edges = edges.removed.len();
        summary.modified_edges = edges.modified.len();

        let impact = if options.include_impact {
            let removed_ids: Vec<&str> = nodes.removed.iter().map(|n| n.id.as_str()).collect();
            let modified_ids: Vec<&str> = nodes.modified.iter().map(|n| n.id.as_str()).collect();
            Some(DiffImpact {
                removed_on_base: flatten_impact(self, &removed_ids, options.max_depth),
                modified_on_head: flatten_impact(other, &modified_ids, options.max_depth),
            })
        } else {
            None
        };

        GraphDiff {
            nodes,
            edges,
            summary,
            impact,
        }
    }

    /// Analyzes `diff` alongside `self` (`base`) and `head` to produce deterministic
    /// structural review alerts for lost runtime safety signals, newly introduced circular
    /// dependencies, and newly added cross-domain coupling edges.
    pub fn structural_alerts(&self, head: &ArchGraph, diff: &GraphDiff) -> Vec<StructuralAlert> {
        let mut alerts = Vec::new();

        // 1. Lost runtime safety signals (true -> false transitions on modified nodes).
        for change in &diff.nodes.modified {
            let label = if change.after.label.is_empty() {
                change.id.as_str()
            } else {
                change.after.label.as_str()
            };
            for sig in &change.signal_changes {
                if sig.before == Value::Bool(true) && sig.after == Value::Bool(false) {
                    if let Some((friendly, severity)) = lost_signal_meta(&sig.field) {
                        alerts.push(StructuralAlert {
                            id: format!("lost-signal:{}:{}", change.id, sig.field),
                            kind: StructuralAlertKind::LostSignal,
                            severity,
                            title: format!("Lost {friendly} on {label}"),
                            message: format!(
                                "Node `{}` dropped runtime signal `{}` (true -> false).",
                                change.id, sig.field
                            ),
                            node_ids: vec![change.id.clone()],
                            edge_refs: Vec::new(),
                            signal_field: Some(sig.field.clone()),
                        });
                    }
                }
            }
        }

        // 2. Newly introduced or expanded circular dependencies (multi-node SCCs).
        if !diff.edges.added.is_empty() {
            let base_sccs = find_cycle_sccs(self);
            let head_sccs = find_cycle_sccs(head);
            for scc in head_sccs {
                let already_cyclic_in_base =
                    base_sccs.iter().any(|base_scc| scc.is_subset(base_scc));
                if already_cyclic_in_base {
                    continue;
                }
                let node_ids: Vec<String> = scc.iter().cloned().collect();
                let labels: Vec<String> = node_ids
                    .iter()
                    .map(|id| {
                        head.node(id)
                            .map(|n| n.label.clone())
                            .unwrap_or_else(|| id.clone())
                    })
                    .collect();
                let edge_refs = collect_cycle_edge_refs(head, &scc);
                let id_key = node_ids.join("|");
                alerts.push(StructuralAlert {
                    id: format!("new-cycle:{id_key}"),
                    kind: StructuralAlertKind::NewCycle,
                    severity: AlertSeverity::Critical,
                    title: format!("New circular dependency ({} nodes)", node_ids.len()),
                    message: format!("Cycle introduced involving: {}.", labels.join(" <-> ")),
                    node_ids,
                    edge_refs,
                    signal_field: None,
                });
            }
        }

        // 3. Newly added cross-domain coupling edges.
        for edge in &diff.edges.added {
            let (Some(from_node), Some(to_node)) = (head.node(&edge.from), head.node(&edge.to))
            else {
                continue;
            };
            let (from_cluster, from_domain, from_kind) = cluster_assignment(from_node);
            let (to_cluster, to_domain, to_kind) = cluster_assignment(to_node);
            if from_kind == ClusterKind::Domain
                && to_kind == ClusterKind::Domain
                && from_cluster != to_cluster
            {
                let edge_ref = format!("{}->{}", edge.from, edge.to);
                alerts.push(StructuralAlert {
                    id: format!("cross-domain:{edge_ref}:{}", edge.kind.as_str()),
                    kind: StructuralAlertKind::CrossDomainEdge,
                    severity: AlertSeverity::Warning,
                    title: format!("Cross-domain edge: {from_domain} -> {to_domain}"),
                    message: format!(
                        "`{}` ({from_domain}) now has a `{}` edge to `{}` ({to_domain}).",
                        from_node.label,
                        edge.kind.as_str(),
                        to_node.label
                    ),
                    node_ids: vec![edge.from.clone(), edge.to.clone()],
                    edge_refs: vec![edge_ref],
                    signal_field: None,
                });
            }
        }

        // Sort Critical before Warning, then deterministically by kind and id.
        alerts.sort_by(|a, b| {
            b.severity
                .cmp(&a.severity)
                .then_with(|| a.kind.cmp(&b.kind))
                .then_with(|| a.id.cmp(&b.id))
        });
        alerts
    }
}

impl GraphDiff {
    pub fn is_empty(&self) -> bool {
        self.summary.added_nodes == 0
            && self.summary.removed_nodes == 0
            && self.summary.modified_nodes == 0
            && self.summary.added_edges == 0
            && self.summary.removed_edges == 0
            && self.summary.modified_edges == 0
    }

    pub fn render_text(&self) -> String {
        if self.is_empty() {
            return "No architectural changes detected.".to_string();
        }

        let mut lines = vec![
            format!(
                "Architecture Diff: +{} -{} ~{} nodes, +{} -{} ~{} edges",
                self.summary.added_nodes,
                self.summary.removed_nodes,
                self.summary.modified_nodes,
                self.summary.added_edges,
                self.summary.removed_edges,
                self.summary.modified_edges,
            ),
            String::new(),
        ];

        for node in &self.nodes.added {
            lines.push(format!("+ [{}] {}", node.layer, node.id));
        }
        for node in &self.nodes.removed {
            lines.push(format!("- [{}] {}", node.layer, node.id));
        }
        for change in &self.nodes.modified {
            lines.push(format!(
                "~ [{}] {} ({})",
                change.after.layer,
                change.id,
                change.changed_fields.join(", ")
            ));
            for sig in &change.signal_changes {
                lines.push(format!(
                    "    signal {}: {} -> {}",
                    sig.field, sig.before, sig.after
                ));
            }
        }
        for edge in &self.edges.added {
            lines.push(format!(
                "+ edge {} --{}--> {}",
                edge.from, edge.kind, edge.to
            ));
        }
        for edge in &self.edges.removed {
            lines.push(format!(
                "- edge {} --{}--> {}",
                edge.from, edge.kind, edge.to
            ));
        }
        for change in &self.edges.modified {
            lines.push(format!(
                "~ edge {} --{}--> {} ({})",
                change.after.from,
                change.after.kind,
                change.after.to,
                change.changed_fields.join(", ")
            ));
        }

        if let Some(impact) = &self.impact {
            if !impact.removed_on_base.is_empty() || !impact.modified_on_head.is_empty() {
                lines.push(String::new());
                lines.push("Impact:".to_string());
                for hit in &impact.removed_on_base {
                    lines.push(format!(
                        "  [base removed] {} -> {} ({})",
                        hit.node_id, hit.target_id, hit.edge.kind
                    ));
                }
                for hit in &impact.modified_on_head {
                    lines.push(format!(
                        "  [head modified] {} -> {} ({})",
                        hit.node_id, hit.target_id, hit.edge.kind
                    ));
                }
            }
        }

        lines.join("\n")
    }

    pub fn render_markdown(&self) -> String {
        if self.is_empty() {
            return "# Architecture Diff\n\nNo architectural changes detected.".to_string();
        }

        let mut lines = vec![
            "# Architecture Diff".to_string(),
            String::new(),
            format!(
                "- **Nodes:** +{} added, -{} removed, ~{} modified",
                self.summary.added_nodes, self.summary.removed_nodes, self.summary.modified_nodes
            ),
            format!(
                "- **Edges:** +{} added, -{} removed, ~{} modified",
                self.summary.added_edges, self.summary.removed_edges, self.summary.modified_edges
            ),
        ];

        if !self.nodes.added.is_empty() {
            lines.push(String::new());
            lines.push("## Added Nodes".to_string());
            for node in &self.nodes.added {
                lines.push(format!("- `[{}]` `{}`", node.layer, node.id));
            }
        }
        if !self.nodes.removed.is_empty() {
            lines.push(String::new());
            lines.push("## Removed Nodes".to_string());
            for node in &self.nodes.removed {
                lines.push(format!("- `[{}]` `{}`", node.layer, node.id));
            }
        }
        if !self.nodes.modified.is_empty() {
            lines.push(String::new());
            lines.push("## Modified Nodes".to_string());
            for change in &self.nodes.modified {
                lines.push(format!(
                    "- `[{}]` `{}` ({})",
                    change.after.layer,
                    change.id,
                    change.changed_fields.join(", ")
                ));
                for sig in &change.signal_changes {
                    lines.push(format!(
                        "  - `{}`: `{}` → `{}`",
                        sig.field, sig.before, sig.after
                    ));
                }
            }
        }
        if !self.edges.added.is_empty() {
            lines.push(String::new());
            lines.push("## Added Edges".to_string());
            for edge in &self.edges.added {
                lines.push(format!("- `{}` —`{}`→ `{}`", edge.from, edge.kind, edge.to));
            }
        }
        if !self.edges.removed.is_empty() {
            lines.push(String::new());
            lines.push("## Removed Edges".to_string());
            for edge in &self.edges.removed {
                lines.push(format!("- `{}` —`{}`→ `{}`", edge.from, edge.kind, edge.to));
            }
        }
        if !self.edges.modified.is_empty() {
            lines.push(String::new());
            lines.push("## Modified Edges".to_string());
            for change in &self.edges.modified {
                lines.push(format!(
                    "- `{}` —`{}`→ `{}` ({})",
                    change.after.from,
                    change.after.kind,
                    change.after.to,
                    change.changed_fields.join(", ")
                ));
            }
        }

        if let Some(impact) = &self.impact {
            if !impact.removed_on_base.is_empty() || !impact.modified_on_head.is_empty() {
                lines.push(String::new());
                lines.push("## Impact".to_string());
                for hit in &impact.removed_on_base {
                    lines.push(format!(
                        "- [base removed] `{}` → `{}` via `{}`",
                        hit.node_id, hit.target_id, hit.edge.kind
                    ));
                }
                for hit in &impact.modified_on_head {
                    lines.push(format!(
                        "- [head modified] `{}` → `{}` via `{}`",
                        hit.node_id, hit.target_id, hit.edge.kind
                    ));
                }
            }
        }

        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Confidence, EdgeKind, Layer};

    fn make_node(id: &str, layer: Layer, domain: &str, line: u32) -> Node {
        Node {
            id: id.to_string(),
            label: id.to_string(),
            layer,
            domain: Some(domain.to_string()),
            file: Some(format!("app/{id}.php")),
            line: Some(line),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        }
    }

    #[test]
    fn empty_diff_ignores_pure_line_and_edge_location_shifts() {
        let mut base = ArchGraph::new();
        base.add_node(make_node("a", Layer::Controller, "Users", 10));
        base.add_node(make_node("b", Layer::Action, "Users", 20));
        base.add_edge(Edge {
            from: "a".into(),
            to: "b".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("store".into()),
            file: Some("app/a.php".into()),
            line: Some(15),
        });

        let mut head = ArchGraph::new();
        head.add_node(make_node("a", Layer::Controller, "Users", 42));
        head.add_node(make_node("b", Layer::Action, "Users", 99));
        head.add_edge(Edge {
            from: "a".into(),
            to: "b".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("store".into()),
            file: Some("app/moved_a.php".into()),
            line: Some(88),
        });

        let diff = base.diff(&head, DiffOptions::default());
        assert!(diff.is_empty());
        assert_eq!(diff.render_text(), "No architectural changes detected.");
        assert!(diff
            .render_markdown()
            .contains("No architectural changes detected."));
    }

    #[test]
    fn detects_added_removed_modified_nodes_edges_and_signal_deltas() {
        let mut base = ArchGraph::new();
        base.add_node(make_node("removed", Layer::Service, "Billing", 1));
        let mut shared_before = make_node("shared", Layer::Action, "Billing", 10);
        shared_before
            .signals
            .extensions
            .entry("laravel".into())
            .or_default()
            .insert("route_key".into(), Value::String("id".into()));
        base.add_node(shared_before);
        base.add_node(make_node("caller", Layer::Controller, "Billing", 5));
        base.add_edge(Edge {
            from: "caller".into(),
            to: "shared".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Inferred,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        base.add_edge(Edge {
            from: "caller".into(),
            to: "removed".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        let mut head = ArchGraph::new();
        head.add_node(make_node("added", Layer::Job, "Billing", 1));
        let mut shared_after = make_node("shared", Layer::Action, "Billing", 10);
        shared_after.signals.uses_transaction = true;
        shared_after
            .signals
            .extensions
            .entry("laravel".into())
            .or_default()
            .insert("route_key".into(), Value::String("uuid".into()));
        head.add_node(shared_after);
        head.add_node(make_node("caller", Layer::Controller, "Billing", 5));
        head.add_edge(Edge {
            from: "caller".into(),
            to: "shared".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        head.add_edge(Edge {
            from: "shared".into(),
            to: "added".into(),
            kind: EdgeKind::DispatchesJob,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        let diff = base.diff(
            &head,
            DiffOptions {
                include_impact: true,
                max_depth: 3,
            },
        );

        assert!(!diff.is_empty());
        assert_eq!(diff.summary.added_nodes, 1);
        assert_eq!(diff.summary.removed_nodes, 1);
        assert_eq!(diff.summary.modified_nodes, 1);
        assert_eq!(diff.summary.added_edges, 1);
        assert_eq!(diff.summary.removed_edges, 1);
        assert_eq!(diff.summary.modified_edges, 1);

        let change = &diff.nodes.modified[0];
        assert_eq!(change.id, "shared");
        assert_eq!(change.changed_fields, vec!["signals"]);
        assert_eq!(change.signal_changes.len(), 2);
        assert_eq!(
            change.signal_changes[0].field,
            "extensions.laravel.route_key"
        );
        assert_eq!(change.signal_changes[1].field, "uses_transaction");

        let impact = diff.impact.as_ref().expect("impact included");
        assert_eq!(impact.removed_on_base.len(), 1);
        assert_eq!(impact.removed_on_base[0].node_id, "caller");
        assert_eq!(impact.modified_on_head.len(), 1);
        assert_eq!(impact.modified_on_head[0].node_id, "caller");

        assert!(diff.render_text().contains("signal uses_transaction"));
        assert!(diff.render_markdown().contains("## Modified Nodes"));

        let json = serde_json::to_string(&diff).expect("serialize");
        let parsed: GraphDiff = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, diff);
    }

    #[test]
    fn omits_impact_from_json_when_disabled() {
        let base = ArchGraph::new();
        let mut head = ArchGraph::new();
        head.add_node(make_node("new_node", Layer::Model, "Core", 1));

        let diff = base.diff(&head, DiffOptions::default());
        let json = serde_json::to_string(&diff).expect("serialize");
        assert!(!json.contains("\"impact\""));
    }

    #[test]
    fn detects_node_metadata_field_modifications() {
        let mut base = ArchGraph::new();
        let mut head = ArchGraph::new();

        // Single-field modification: layer
        base.add_node(make_node("n_layer", Layer::Service, "Core", 1));
        head.add_node(make_node("n_layer", Layer::Action, "Core", 1));

        // Single-field modification: domain
        base.add_node(make_node("n_domain", Layer::Service, "Core", 1));
        head.add_node(make_node("n_domain", Layer::Service, "Billing", 1));

        // Single-field modification: label
        base.add_node(make_node("n_label", Layer::Service, "Core", 1));
        let mut label_after = make_node("n_label", Layer::Service, "Core", 1);
        label_after.label = "RenamedService".to_string();
        head.add_node(label_after);

        // Single-field modification: file
        base.add_node(make_node("n_file", Layer::Service, "Core", 1));
        let mut file_after = make_node("n_file", Layer::Service, "Core", 1);
        file_after.file = Some("app/Moved/n_file.php".to_string());
        head.add_node(file_after);

        // Combined modification: layer, domain, label, file, and signals
        base.add_node(make_node("n_all", Layer::Service, "Core", 1));
        let mut all_after = Node {
            id: "n_all".to_string(),
            label: "NewAll".to_string(),
            layer: Layer::Job,
            domain: None,
            file: Some("app/Jobs/NewAll.php".to_string()),
            line: Some(10),
            signals: RuntimeSignals {
                uses_after_commit: true,
                ..RuntimeSignals::default()
            },
            symbols: Vec::new(),
        };
        all_after.signals.has_lifecycle_hook = true;
        head.add_node(all_after);

        let diff = base.diff(&head, DiffOptions::default());
        assert_eq!(diff.summary.modified_nodes, 5);
        assert_eq!(diff.summary.added_nodes, 0);
        assert_eq!(diff.summary.removed_nodes, 0);

        let by_id: BTreeMap<&str, &NodeChange> = diff
            .nodes
            .modified
            .iter()
            .map(|c| (c.id.as_str(), c))
            .collect();

        assert_eq!(by_id["n_layer"].changed_fields, vec!["layer"]);
        assert_eq!(by_id["n_layer"].before.layer, Layer::Service);
        assert_eq!(by_id["n_layer"].after.layer, Layer::Action);
        assert!(by_id["n_layer"].signal_changes.is_empty());

        assert_eq!(by_id["n_domain"].changed_fields, vec!["domain"]);
        assert_eq!(by_id["n_domain"].before.domain.as_deref(), Some("Core"));
        assert_eq!(by_id["n_domain"].after.domain.as_deref(), Some("Billing"));

        assert_eq!(by_id["n_label"].changed_fields, vec!["label"]);
        assert_eq!(by_id["n_label"].before.label, "n_label");
        assert_eq!(by_id["n_label"].after.label, "RenamedService");

        assert_eq!(by_id["n_file"].changed_fields, vec!["file"]);
        assert_eq!(
            by_id["n_file"].before.file.as_deref(),
            Some("app/n_file.php")
        );
        assert_eq!(
            by_id["n_file"].after.file.as_deref(),
            Some("app/Moved/n_file.php")
        );

        assert_eq!(
            by_id["n_all"].changed_fields,
            vec!["layer", "domain", "label", "file", "signals"]
        );
        assert_eq!(by_id["n_all"].after.domain, None);
        assert_eq!(by_id["n_all"].signal_changes.len(), 2);
    }

    #[test]
    fn tracks_summary_breakdowns_by_layer_domain_and_edge_kind() {
        let mut base = ArchGraph::new();
        let mut head = ArchGraph::new();

        // Added: Action in Billing, Model with no domain ("unassigned")
        head.add_node(make_node("added_action", Layer::Action, "Billing", 1));
        let mut unassigned = make_node("added_unassigned", Layer::Model, "Ignored", 1);
        unassigned.domain = None;
        head.add_node(unassigned);

        // Removed: Service in Billing, Service in Auth
        base.add_node(make_node("removed_billing", Layer::Service, "Billing", 1));
        base.add_node(make_node("removed_auth", Layer::Service, "Auth", 1));

        // Modified: Controller in Billing (label changed), Action moved from Core -> Billing
        base.add_node(make_node("mod_ctrl", Layer::Controller, "Billing", 1));
        let mut mod_ctrl_after = make_node("mod_ctrl", Layer::Controller, "Billing", 1);
        mod_ctrl_after.label = "UpdatedController".to_string();
        head.add_node(mod_ctrl_after);

        base.add_node(make_node("mod_moved", Layer::Service, "Core", 1));
        head.add_node(make_node("mod_moved", Layer::Action, "Billing", 1));

        // Edges across multiple kinds: added, removed, modified
        head.add_edge(Edge {
            from: "mod_ctrl".into(),
            to: "added_action".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        head.add_edge(Edge {
            from: "added_action".into(),
            to: "added_unassigned".into(),
            kind: EdgeKind::Writes,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        base.add_edge(Edge {
            from: "mod_ctrl".into(),
            to: "removed_billing".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        base.add_edge(Edge {
            from: "removed_auth".into(),
            to: "removed_billing".into(),
            kind: EdgeKind::Reads,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        base.add_edge(Edge {
            from: "mod_ctrl".into(),
            to: "mod_moved".into(),
            kind: EdgeKind::DispatchesJob,
            confidence: Confidence::Inferred,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        head.add_edge(Edge {
            from: "mod_ctrl".into(),
            to: "mod_moved".into(),
            kind: EdgeKind::DispatchesJob,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        let diff = base.diff(&head, DiffOptions::default());

        assert_eq!(
            diff.summary.by_layer.get("action"),
            Some(&DiffCounts {
                added: 1,
                removed: 0,
                modified: 1,
            })
        );
        assert_eq!(
            diff.summary.by_layer.get("model"),
            Some(&DiffCounts {
                added: 1,
                removed: 0,
                modified: 0,
            })
        );
        assert_eq!(
            diff.summary.by_layer.get("service"),
            Some(&DiffCounts {
                added: 0,
                removed: 2,
                modified: 0,
            })
        );
        assert_eq!(
            diff.summary.by_layer.get("controller"),
            Some(&DiffCounts {
                added: 0,
                removed: 0,
                modified: 1,
            })
        );

        assert_eq!(
            diff.summary.by_domain.get("Billing"),
            Some(&DiffCounts {
                added: 1,
                removed: 1,
                modified: 2,
            })
        );
        assert_eq!(
            diff.summary.by_domain.get("Auth"),
            Some(&DiffCounts {
                added: 0,
                removed: 1,
                modified: 0,
            })
        );
        assert_eq!(
            diff.summary.by_domain.get("unassigned"),
            Some(&DiffCounts {
                added: 1,
                removed: 0,
                modified: 0,
            })
        );
        assert!(!diff.summary.by_domain.contains_key("Core"));

        assert_eq!(
            diff.summary.by_edge_kind.get("calls"),
            Some(&DiffCounts {
                added: 1,
                removed: 1,
                modified: 0,
            })
        );
        assert_eq!(
            diff.summary.by_edge_kind.get("writes"),
            Some(&DiffCounts {
                added: 1,
                removed: 0,
                modified: 0,
            })
        );
        assert_eq!(
            diff.summary.by_edge_kind.get("reads"),
            Some(&DiffCounts {
                added: 0,
                removed: 1,
                modified: 0,
            })
        );
        assert_eq!(
            diff.summary.by_edge_kind.get("dispatches_job"),
            Some(&DiffCounts {
                added: 0,
                removed: 0,
                modified: 1,
            })
        );
    }

    #[test]
    fn detects_all_boolean_signals_and_added_removed_extension_keys() {
        let mut before_node = make_node("worker", Layer::Job, "Billing", 10);
        before_node.signals = RuntimeSignals {
            has_lifecycle_hook: false,
            uses_transaction: false,
            uses_row_lock: true,
            uses_after_commit: false,
            extensions: BTreeMap::from([(
                "laravel".to_string(),
                BTreeMap::from([
                    ("old_key".to_string(), Value::String("legacy".to_string())),
                    ("kept_key".to_string(), Value::Bool(true)),
                ]),
            )]),
        };

        let mut after_node = make_node("worker", Layer::Job, "Billing", 10);
        after_node.signals = RuntimeSignals {
            has_lifecycle_hook: true,
            uses_transaction: false,
            uses_row_lock: false,
            uses_after_commit: true,
            extensions: BTreeMap::from([
                (
                    "laravel".to_string(),
                    BTreeMap::from([
                        ("kept_key".to_string(), Value::Bool(true)),
                        ("new_key".to_string(), serde_json::json!(42)),
                    ]),
                ),
                (
                    "custom".to_string(),
                    BTreeMap::from([("tier".to_string(), Value::String("critical".to_string()))]),
                ),
            ]),
        };

        let mut base = ArchGraph::new();
        base.add_node(before_node);
        let mut head = ArchGraph::new();
        head.add_node(after_node);

        let diff = base.diff(&head, DiffOptions::default());
        assert_eq!(diff.nodes.modified.len(), 1);
        let change = &diff.nodes.modified[0];
        assert_eq!(change.changed_fields, vec!["signals"]);

        assert_eq!(
            change.signal_changes,
            vec![
                SignalChange {
                    field: "extensions.custom.tier".to_string(),
                    before: Value::Null,
                    after: Value::String("critical".to_string()),
                },
                SignalChange {
                    field: "extensions.laravel.new_key".to_string(),
                    before: Value::Null,
                    after: serde_json::json!(42),
                },
                SignalChange {
                    field: "extensions.laravel.old_key".to_string(),
                    before: Value::String("legacy".to_string()),
                    after: Value::Null,
                },
                SignalChange {
                    field: "has_lifecycle_hook".to_string(),
                    before: Value::Bool(false),
                    after: Value::Bool(true),
                },
                SignalChange {
                    field: "uses_after_commit".to_string(),
                    before: Value::Bool(false),
                    after: Value::Bool(true),
                },
                SignalChange {
                    field: "uses_row_lock".to_string(),
                    before: Value::Bool(true),
                    after: Value::Bool(false),
                },
            ]
        );
    }

    #[test]
    fn render_text_and_markdown_include_all_sections_and_impact() {
        let mut base = ArchGraph::new();
        base.add_node(make_node("caller", Layer::Controller, "Billing", 1));
        base.add_node(make_node("old_svc", Layer::Service, "Billing", 2));
        base.add_node(make_node("core_act", Layer::Action, "Billing", 3));
        base.add_edge(Edge {
            from: "caller".into(),
            to: "old_svc".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        base.add_edge(Edge {
            from: "caller".into(),
            to: "core_act".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Inferred,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        let mut head = ArchGraph::new();
        head.add_node(make_node("caller", Layer::Controller, "Billing", 1));
        head.add_node(make_node("new_job", Layer::Job, "Billing", 2));
        let mut core_after = make_node("core_act", Layer::Action, "Billing", 3);
        core_after.label = "UpdatedCoreAction".to_string();
        core_after.signals.uses_row_lock = true;
        head.add_node(core_after);
        head.add_edge(Edge {
            from: "caller".into(),
            to: "core_act".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        head.add_edge(Edge {
            from: "core_act".into(),
            to: "new_job".into(),
            kind: EdgeKind::DispatchesJob,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        let diff = base.diff(
            &head,
            DiffOptions {
                include_impact: true,
                max_depth: 3,
            },
        );

        let text = diff.render_text();
        let expected_text = [
            "Architecture Diff: +1 -1 ~1 nodes, +1 -1 ~1 edges",
            "",
            "+ [job] new_job",
            "- [service] old_svc",
            "~ [action] core_act (label, signals)",
            "    signal uses_row_lock: false -> true",
            "+ edge core_act --dispatches_job--> new_job",
            "- edge caller --calls--> old_svc",
            "~ edge caller --calls--> core_act (confidence)",
            "",
            "Impact:",
            "  [base removed] caller -> old_svc (calls)",
            "  [head modified] caller -> core_act (calls)",
        ]
        .join("\n");
        assert_eq!(text, expected_text);

        let md = diff.render_markdown();
        let expected_md = [
            "# Architecture Diff",
            "",
            "- **Nodes:** +1 added, -1 removed, ~1 modified",
            "- **Edges:** +1 added, -1 removed, ~1 modified",
            "",
            "## Added Nodes",
            "- `[job]` `new_job`",
            "",
            "## Removed Nodes",
            "- `[service]` `old_svc`",
            "",
            "## Modified Nodes",
            "- `[action]` `core_act` (label, signals)",
            "  - `uses_row_lock`: `false` → `true`",
            "",
            "## Added Edges",
            "- `core_act` —`dispatches_job`→ `new_job`",
            "",
            "## Removed Edges",
            "- `caller` —`calls`→ `old_svc`",
            "",
            "## Modified Edges",
            "- `caller` —`calls`→ `core_act` (confidence)",
            "",
            "## Impact",
            "- [base removed] `caller` → `old_svc` via `calls`",
            "- [head modified] `caller` → `core_act` via `calls`",
        ]
        .join("\n");
        assert_eq!(md, expected_md);
    }

    #[test]
    fn structural_alerts_detect_lost_runtime_signals_and_ignore_gains() {
        let mut base = ArchGraph::new();
        let mut pay_before = make_node("action:Pay", Layer::Action, "Billing", 10);
        pay_before.signals = RuntimeSignals {
            uses_row_lock: true,
            uses_after_commit: true,
            uses_transaction: true,
            has_lifecycle_hook: true,
            ..RuntimeSignals::default()
        };
        base.add_node(pay_before);

        let mut gain_before = make_node("action:Safe", Layer::Action, "Billing", 20);
        gain_before.signals.uses_row_lock = false;
        base.add_node(gain_before);

        let mut head = ArchGraph::new();
        let mut pay_after = make_node("action:Pay", Layer::Action, "Billing", 10);
        pay_after.signals = RuntimeSignals::default();
        head.add_node(pay_after);

        let mut gain_after = make_node("action:Safe", Layer::Action, "Billing", 20);
        gain_after.signals.uses_row_lock = true;
        head.add_node(gain_after);

        let diff = base.diff(&head, DiffOptions::default());
        let alerts = base.structural_alerts(&head, &diff);

        assert_eq!(alerts.len(), 4);
        assert!(alerts
            .iter()
            .all(|a| a.kind == StructuralAlertKind::LostSignal));
        assert!(alerts.iter().all(|a| a.node_ids == vec!["action:Pay"]));

        // Critical lost signals come before Warning (`has_lifecycle_hook`).
        assert_eq!(alerts[0].severity, AlertSeverity::Critical);
        assert_eq!(alerts[1].severity, AlertSeverity::Critical);
        assert_eq!(alerts[2].severity, AlertSeverity::Critical);
        assert_eq!(alerts[3].severity, AlertSeverity::Warning);
        assert_eq!(
            alerts[3].signal_field.as_deref(),
            Some("has_lifecycle_hook")
        );

        let fields: BTreeSet<&str> = alerts
            .iter()
            .filter_map(|a| a.signal_field.as_deref())
            .collect();
        assert_eq!(
            fields,
            BTreeSet::from([
                "has_lifecycle_hook",
                "uses_after_commit",
                "uses_row_lock",
                "uses_transaction",
            ])
        );
    }

    #[test]
    fn structural_alerts_flag_new_and_expanded_cycles_but_ignore_existing_cycles() {
        let mut base = ArchGraph::new();
        for id in ["a", "b", "c", "x", "y"] {
            base.add_node(make_node(id, Layer::Service, "Core", 1));
        }
        // Pre-existing cycle x <-> y should not trigger an alert.
        base.add_edge(Edge {
            from: "x".into(),
            to: "y".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        base.add_edge(Edge {
            from: "y".into(),
            to: "x".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        // Base chain a -> b -> c (not yet cyclic).
        base.add_edge(Edge {
            from: "a".into(),
            to: "b".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        base.add_edge(Edge {
            from: "b".into(),
            to: "c".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        let mut head = base.clone();
        // Close the 3-node cycle c -> a.
        head.add_edge(Edge {
            from: "c".into(),
            to: "a".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        let diff = base.diff(&head, DiffOptions::default());
        let alerts = base.structural_alerts(&head, &diff);

        assert_eq!(alerts.len(), 1);
        let cycle = &alerts[0];
        assert_eq!(cycle.kind, StructuralAlertKind::NewCycle);
        assert_eq!(cycle.severity, AlertSeverity::Critical);
        assert_eq!(cycle.node_ids, vec!["a", "b", "c"]);
        assert_eq!(cycle.edge_refs, vec!["a->b", "b->c", "c->a"]);
    }

    #[test]
    fn structural_alerts_flag_cross_domain_edges_only_for_distinct_domains() {
        let mut base = ArchGraph::new();
        base.add_node(make_node("orders:Create", Layer::Action, "Orders", 1));
        base.add_node(make_node("orders:Order", Layer::Model, "Orders", 2));
        base.add_node(make_node("billing:Charge", Layer::Service, "Billing", 3));
        base.add_node(Node {
            id: "route:POST /orders".into(),
            label: "POST /orders".into(),
            layer: Layer::Route,
            domain: None,
            file: None,
            line: None,
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });

        let mut head = base.clone();
        // Same-domain edge: should NOT alert.
        head.add_edge(Edge {
            from: "orders:Create".into(),
            to: "orders:Order".into(),
            kind: EdgeKind::Writes,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        // Layer-to-domain edge (route has no domain): should NOT alert.
        head.add_edge(Edge {
            from: "route:POST /orders".into(),
            to: "orders:Create".into(),
            kind: EdgeKind::RouteAction,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        // Cross-domain edge Orders -> Billing: MUST alert.
        head.add_edge(Edge {
            from: "orders:Create".into(),
            to: "billing:Charge".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });

        let diff = base.diff(&head, DiffOptions::default());
        let alerts = base.structural_alerts(&head, &diff);

        assert_eq!(alerts.len(), 1);
        let alert = &alerts[0];
        assert_eq!(alert.kind, StructuralAlertKind::CrossDomainEdge);
        assert_eq!(alert.severity, AlertSeverity::Warning);
        assert_eq!(alert.node_ids, vec!["orders:Create", "billing:Charge"]);
        assert_eq!(alert.edge_refs, vec!["orders:Create->billing:Charge"]);
        assert!(alert.title.contains("Orders -> Billing"));

        // Verify serde round-trip.
        let json = serde_json::to_string(&alerts).expect("serialize alerts");
        let parsed: Vec<StructuralAlert> = serde_json::from_str(&json).expect("deserialize alerts");
        assert_eq!(parsed, alerts);
    }
}
