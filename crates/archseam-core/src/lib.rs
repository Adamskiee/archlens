use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub mod cluster;
pub use cluster::{
    cluster_assignment, ClusterKind, ClusterSummary, ClusteredEdge, ClusteredGraphView,
    ClusteredNode, SignalCounts,
};
pub mod diff;
pub use diff::{
    AlertSeverity, DiffCounts, DiffImpact, DiffOptions, DiffSummary, EdgeChange, EdgeDiff,
    GraphDiff, NodeChange, NodeDiff, SignalChange, StructuralAlert, StructuralAlertKind,
};
pub mod facts;
pub use facts::{DiagnosticSeverity, FileFacts, LinkRef, ScanDiagnostic};
pub mod flow;
pub use flow::{
    FlowHit, FlowOptions, FlowTrace, GraphPath, PathOptions, PathSearchResult,
    DEFAULT_FLOW_MAX_DEPTH, DEFAULT_MAX_PATHS, DEFAULT_PATH_MAX_DEPTH,
};
pub mod git_diff;
pub use git_diff::{
    collect_git_changed_files, collect_git_changed_files_with_mode,
    compute_git_diff_overlay_for_repo, compute_git_diff_overlay_for_repo_with_mode,
    map_lines_to_node_diff_spans, normalize_posix_rel_path, parse_diff_hunk_lines,
    parse_git_diff_u0_changed_lines, parse_git_name_status_z, resolve_default_base_ref,
    resolve_merge_base, validate_git_ref, DeletedNodeInfo, DiffMode, FileChangeStatus,
    GitDiffError, GitDiffOverlay, GitDiffOverlaySummary, NodeDiffSpans,
};
pub mod pr_review;
pub use pr_review::{
    build_pr_alert_counts, parse_pr_list_json, parse_pr_view_json, render_pr_review_markdown,
    validate_pr_number, DiffBadgeCounts, PrAlertCounts, PrReviewError, PrReviewResult,
    PullRequestSummary,
};
pub mod store;
pub use store::{default_cache_path, GraphStore, IncrementalUpdate, StoreError};

/// Default traversal depth for impact, feature, and context queries.
pub const DEFAULT_MAX_DEPTH: usize = 2;

/// Default maximum returned hits or nodes for bounded queries.
pub const DEFAULT_MAX_NODES: usize = 100;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    #[default]
    Detected,
    Inferred,
}

/// Kind of structured symbol extracted from a source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Class,
    Interface,
    Trait,
    Enum,
    Method,
    Property,
    Function,
    Export,
}

/// Visibility modifier for an extracted symbol.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolVisibility {
    #[default]
    Public,
    Protected,
    Private,
}

/// Structured symbol metadata attached to a [`Node`] and [`FileFacts`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    #[serde(default)]
    pub visibility: SymbolVisibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    pub line: u32,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub enum Layer {
    Route,
    Controller,
    Action,
    Service,
    Model,
    Event,
    Listener,
    Job,
    Policy,
    Middleware,
    Migration,
    Table,
    Request,
    Resource,
    Notification,
    Mail,
    Rule,
    Cast,
    Observer,
    Provider,
    Command,
    Repository,
    Dto,
    Enum,
    Trait,
    Seeder,
    Factory,
    Component,
    Page,
    Api,
    Hook,
    Store,
    Util,
    Type,
    Schema,
    Context,
    Layout,
    Config,
    Test,
    #[default]
    Other,
    Custom(String),
}

impl Layer {
    pub fn as_str(&self) -> &str {
        match self {
            Layer::Route => "route",
            Layer::Controller => "controller",
            Layer::Action => "action",
            Layer::Service => "service",
            Layer::Model => "model",
            Layer::Event => "event",
            Layer::Listener => "listener",
            Layer::Job => "job",
            Layer::Policy => "policy",
            Layer::Middleware => "middleware",
            Layer::Migration => "migration",
            Layer::Table => "table",
            Layer::Request => "request",
            Layer::Resource => "resource",
            Layer::Notification => "notification",
            Layer::Mail => "mail",
            Layer::Rule => "rule",
            Layer::Cast => "cast",
            Layer::Observer => "observer",
            Layer::Provider => "provider",
            Layer::Command => "command",
            Layer::Repository => "repository",
            Layer::Dto => "dto",
            Layer::Enum => "enum",
            Layer::Trait => "trait",
            Layer::Seeder => "seeder",
            Layer::Factory => "factory",
            Layer::Component => "component",
            Layer::Page => "page",
            Layer::Api => "api",
            Layer::Hook => "hook",
            Layer::Store => "store",
            Layer::Util => "util",
            Layer::Type => "type",
            Layer::Schema => "schema",
            Layer::Context => "context",
            Layer::Layout => "layout",
            Layer::Config => "config",
            Layer::Test => "test",
            Layer::Other => "other",
            Layer::Custom(s) => s.as_str(),
        }
    }

    pub fn from_raw(raw: String) -> Self {
        match raw.as_str() {
            "route" => Layer::Route,
            "controller" => Layer::Controller,
            "action" => Layer::Action,
            "service" => Layer::Service,
            "model" => Layer::Model,
            "event" => Layer::Event,
            "listener" => Layer::Listener,
            "job" => Layer::Job,
            "policy" => Layer::Policy,
            "middleware" => Layer::Middleware,
            "migration" => Layer::Migration,
            "table" => Layer::Table,
            "request" => Layer::Request,
            "resource" => Layer::Resource,
            "notification" => Layer::Notification,
            "mail" => Layer::Mail,
            "rule" => Layer::Rule,
            "cast" => Layer::Cast,
            "observer" => Layer::Observer,
            "provider" => Layer::Provider,
            "command" => Layer::Command,
            "repository" => Layer::Repository,
            "dto" => Layer::Dto,
            "enum" => Layer::Enum,
            "trait" => Layer::Trait,
            "seeder" => Layer::Seeder,
            "factory" => Layer::Factory,
            "component" => Layer::Component,
            "page" => Layer::Page,
            "api" => Layer::Api,
            "hook" => Layer::Hook,
            "store" => Layer::Store,
            "util" => Layer::Util,
            "type" => Layer::Type,
            "schema" => Layer::Schema,
            "context" => Layer::Context,
            "layout" => Layer::Layout,
            "config" => Layer::Config,
            "test" => Layer::Test,
            "other" => Layer::Other,
            _ => Layer::Custom(raw),
        }
    }
}

impl AsRef<str> for Layer {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Layer {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Layer {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Layer::from_raw(raw))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EdgeKind {
    RouteAction,
    TypeHint,
    DispatchesEvent,
    HandlesEvent,
    DispatchesJob,
    Reads,
    Writes,
    Calls,
    Imports,
    Extends,
    Implements,
    Custom(String),
}

impl EdgeKind {
    pub fn as_str(&self) -> &str {
        match self {
            EdgeKind::RouteAction => "route_action",
            EdgeKind::TypeHint => "type_hint",
            EdgeKind::DispatchesEvent => "dispatches_event",
            EdgeKind::HandlesEvent => "handles_event",
            EdgeKind::DispatchesJob => "dispatches_job",
            EdgeKind::Reads => "reads",
            EdgeKind::Writes => "writes",
            EdgeKind::Calls => "calls",
            EdgeKind::Imports => "imports",
            EdgeKind::Extends => "extends",
            EdgeKind::Implements => "implements",
            EdgeKind::Custom(s) => s.as_str(),
        }
    }

    pub fn from_raw(raw: String) -> Self {
        match raw.as_str() {
            "route_action" => EdgeKind::RouteAction,
            "type_hint" => EdgeKind::TypeHint,
            "dispatches_event" => EdgeKind::DispatchesEvent,
            "handles_event" => EdgeKind::HandlesEvent,
            "dispatches_job" => EdgeKind::DispatchesJob,
            "reads" => EdgeKind::Reads,
            "writes" => EdgeKind::Writes,
            "calls" => EdgeKind::Calls,
            "imports" => EdgeKind::Imports,
            "extends" => EdgeKind::Extends,
            "implements" => EdgeKind::Implements,
            _ => EdgeKind::Custom(raw),
        }
    }
}

impl AsRef<str> for EdgeKind {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for EdgeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for EdgeKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for EdgeKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(EdgeKind::from_raw(raw))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RuntimeSignals {
    #[serde(default)]
    pub has_lifecycle_hook: bool,
    #[serde(default)]
    pub uses_transaction: bool,
    #[serde(default)]
    pub uses_row_lock: bool,
    #[serde(default)]
    pub uses_after_commit: bool,
    #[serde(default)]
    pub extensions: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
}

impl RuntimeSignals {
    pub fn summaries(&self) -> Vec<String> {
        let mut out = Vec::new();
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
        for (ns, entries) in &self.extensions {
            for (key, value) in entries {
                out.push(format!("{ns}.{key}={value}"));
            }
        }
        out
    }

    fn merge_from(&mut self, other: RuntimeSignals) {
        self.has_lifecycle_hook |= other.has_lifecycle_hook;
        self.uses_transaction |= other.uses_transaction;
        self.uses_row_lock |= other.uses_row_lock;
        self.uses_after_commit |= other.uses_after_commit;
        for (ns, entries) in other.extensions {
            let target = self.extensions.entry(ns).or_default();
            for (key, value) in entries {
                target.insert(key, value);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub layer: Layer,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub signals: RuntimeSignals,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbols: Vec<Symbol>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    #[serde(default)]
    pub confidence: Confidence,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub from_method: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpactHit {
    pub node_id: String,
    pub target_id: String,
    pub edge: Edge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextOptions {
    pub max_depth: usize,
    pub max_nodes: usize,
}

impl Default for ContextOptions {
    fn default() -> Self {
        Self {
            max_depth: 5,
            max_nodes: 100,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct EdgeKey {
    from: String,
    to: String,
    kind: EdgeKind,
    label: Option<String>,
    from_method: Option<String>,
}

impl EdgeKey {
    fn from_edge(edge: &Edge) -> Self {
        Self {
            from: edge.from.clone(),
            to: edge.to.clone(),
            kind: edge.kind.clone(),
            label: edge.label.clone(),
            from_method: edge.from_method.clone(),
        }
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(from = "RawArchGraph")]
pub struct ArchGraph {
    #[serde(with = "nodes_as_vec")]
    nodes: BTreeMap<String, Node>,
    edges: Vec<Edge>,
    #[serde(skip)]
    edge_index: HashMap<EdgeKey, usize>,
    #[serde(skip)]
    incoming: HashMap<String, Vec<usize>>,
    #[serde(skip)]
    outgoing: HashMap<String, Vec<usize>>,
}

#[derive(Deserialize)]
struct RawArchGraph {
    #[serde(default, with = "nodes_as_vec")]
    nodes: BTreeMap<String, Node>,
    #[serde(default)]
    edges: Vec<Edge>,
}

impl From<RawArchGraph> for ArchGraph {
    fn from(raw: RawArchGraph) -> Self {
        let mut graph = ArchGraph::new();
        for node in raw.nodes.into_values() {
            graph.add_node(node);
        }
        for edge in raw.edges {
            graph.add_edge(edge);
        }
        graph
    }
}

// Serialize nodes as a sorted array to match the PHP reference scanner and
// graph UI libraries (React Flow, ELKjs) while keeping O(log n) ID lookups in memory.
mod nodes_as_vec {
    use super::*;

    pub fn serialize<S>(nodes: &BTreeMap<String, Node>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut seq = serializer.serialize_seq(Some(nodes.len()))?;
        for node in nodes.values() {
            seq.serialize_element(node)?;
        }
        seq.end()
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<BTreeMap<String, Node>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let list = Vec::<Node>::deserialize(deserializer)?;
        let mut map = BTreeMap::new();
        for node in list {
            map.insert(node.id.clone(), node);
        }
        Ok(map)
    }
}

impl ArchGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts a node, or merges metadata and runtime signals into an existing node with the same ID.
    pub fn add_node(&mut self, node: Node) {
        if let Some(existing) = self.nodes.get_mut(&node.id) {
            if existing.layer == Layer::Other {
                existing.layer = node.layer;
            }
            if !node.label.is_empty() {
                existing.label = node.label;
            }
            if node.domain.is_some() {
                existing.domain = node.domain;
            }
            if node.file.is_some() {
                existing.file = node.file;
            }
            if node.line.is_some() {
                existing.line = node.line;
            }
            existing.signals.merge_from(node.signals);
            for symbol in node.symbols {
                if !existing.symbols.contains(&symbol) {
                    existing.symbols.push(symbol);
                }
            }
            return;
        }
        self.nodes.insert(node.id.clone(), node);
    }

    /// Inserts an edge, ignoring self-loops and deduplicating by `(from, to, kind, label, from_method)`.
    /// Duplicate edges upgrade `Confidence::Inferred` to `Confidence::Detected` and fill missing `file`/`line`.
    pub fn add_edge(&mut self, edge: Edge) {
        if edge.from == edge.to {
            return;
        }
        let key = EdgeKey::from_edge(&edge);
        if let Some(&idx) = self.edge_index.get(&key) {
            let existing = &mut self.edges[idx];
            if existing.confidence == Confidence::Inferred
                && edge.confidence == Confidence::Detected
            {
                existing.confidence = Confidence::Detected;
            }
            if existing.file.is_none() {
                existing.file = edge.file;
            }
            if existing.line.is_none() {
                existing.line = edge.line;
            }
            return;
        }

        let idx = self.edges.len();
        self.outgoing
            .entry(edge.from.clone())
            .or_default()
            .push(idx);
        self.incoming.entry(edge.to.clone()).or_default().push(idx);
        self.edge_index.insert(key, idx);
        self.edges.push(edge);
    }

    /// Merges all nodes and edges from `other` into `self`.
    pub fn merge(&mut self, other: ArchGraph) {
        for node in other.nodes.into_values() {
            self.add_node(node);
        }
        for edge in other.edges {
            self.add_edge(edge);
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
        self.incoming
            .get(node_id)
            .map(|indices| indices.iter().map(|&idx| &self.edges[idx]).collect())
            .unwrap_or_default()
    }

    pub fn outgoing_edges(&self, node_id: &str) -> Vec<&Edge> {
        self.outgoing
            .get(node_id)
            .map(|indices| indices.iter().map(|&idx| &self.edges[idx]).collect())
            .unwrap_or_default()
    }

    /// Case-insensitive substring search over `id`, `label`, `domain`, and `file`.
    /// Results are returned sorted by node ID.
    pub fn find_node_ids(&self, query: &str) -> Vec<String> {
        let needle = query.to_lowercase();
        self.nodes
            .values()
            .filter(|node| {
                node.id.to_lowercase().contains(&needle)
                    || node.label.to_lowercase().contains(&needle)
                    || node
                        .domain
                        .as_deref()
                        .is_some_and(|d| d.to_lowercase().contains(&needle))
                    || node
                        .file
                        .as_deref()
                        .is_some_and(|f| f.to_lowercase().contains(&needle))
            })
            .map(|node| node.id.clone())
            .collect()
    }

    /// Returns a subgraph containing `seed_ids`, all nodes reachable within `max_depth`
    /// along incoming and outgoing edges, and all edges between included nodes.
    pub fn subgraph(&self, seed_ids: &[&str], max_depth: usize) -> ArchGraph {
        let mut included: BTreeSet<String> = BTreeSet::new();
        let mut frontier: BTreeSet<String> = BTreeSet::new();

        for id in seed_ids {
            if self.nodes.contains_key(*id) && included.insert((*id).to_string()) {
                frontier.insert((*id).to_string());
            }
        }

        for _ in 0..max_depth {
            if frontier.is_empty() {
                break;
            }
            let mut next_frontier: BTreeSet<String> = BTreeSet::new();
            for current_id in &frontier {
                for edge in self.incoming_edges(current_id) {
                    if self.nodes.contains_key(&edge.from) && included.insert(edge.from.clone()) {
                        next_frontier.insert(edge.from.clone());
                    }
                }
                for edge in self.outgoing_edges(current_id) {
                    if self.nodes.contains_key(&edge.to) && included.insert(edge.to.clone()) {
                        next_frontier.insert(edge.to.clone());
                    }
                }
            }
            frontier = next_frontier;
        }

        let mut out = ArchGraph::new();
        for id in &included {
            if let Some(node) = self.nodes.get(id) {
                out.add_node(node.clone());
            }
        }
        for edge in &self.edges {
            if included.contains(&edge.from) && included.contains(&edge.to) {
                out.add_edge(edge.clone());
            }
        }
        out
    }

    /// Selects nodes by exact case-insensitive `domain` match, falling back to
    /// `find_node_ids`, and returns the bounded neighborhood subgraph.
    pub fn feature_subgraph(&self, name: &str, max_depth: usize) -> ArchGraph {
        let needle = name.to_lowercase();
        let domain_matches: Vec<&str> = self
            .nodes
            .values()
            .filter(|node| {
                node.domain
                    .as_deref()
                    .is_some_and(|d| d.to_lowercase() == needle)
            })
            .map(|node| node.id.as_str())
            .collect();

        if !domain_matches.is_empty() {
            return self.subgraph(&domain_matches, max_depth);
        }

        let fallback = self.find_node_ids(name);
        let fallback_refs: Vec<&str> = fallback.iter().map(String::as_str).collect();
        self.subgraph(&fallback_refs, max_depth)
    }

    /// Method-aware reverse-dependency traversal.
    /// When traversing from a controller method into a `route_action` edge,
    /// only routes matching the reached method label are included.
    /// Nodes are re-queued whenever a later path widens their reached method set.
    pub fn impact(&self, target_ids: &[&str], max_depth: usize) -> BTreeMap<usize, Vec<ImpactHit>> {
        let mut reached_methods: HashMap<String, Option<BTreeSet<String>>> = HashMap::new();
        let mut frontier: BTreeSet<String> = BTreeSet::new();

        for id in target_ids {
            let owned = (*id).to_string();
            if self.nodes.contains_key(&owned) {
                reached_methods.insert(owned.clone(), None);
                frontier.insert(owned);
            }
        }

        let mut levels: BTreeMap<usize, Vec<ImpactHit>> = BTreeMap::new();

        for depth in 1..=max_depth {
            if frontier.is_empty() {
                break;
            }

            let mut hits = Vec::new();
            let mut next_frontier: BTreeSet<String> = BTreeSet::new();
            let frontier_methods: HashMap<&str, Option<BTreeSet<String>>> = frontier
                .iter()
                .map(|id| {
                    let allowed = reached_methods.get(id).and_then(|m| m.clone());
                    (id.as_str(), allowed)
                })
                .collect();

            for current_id in &frontier {
                let current_node = self.nodes.get(current_id);
                let allowed_methods = frontier_methods
                    .get(current_id.as_str())
                    .and_then(|m| m.as_ref());

                for edge in self.incoming_edges(current_id) {
                    if edge.kind == EdgeKind::RouteAction
                        && current_node.map(|n| &n.layer) == Some(&Layer::Controller)
                    {
                        if let (Some(methods), Some(label)) = (allowed_methods, edge.label.as_ref())
                        {
                            if !methods.contains(label) {
                                continue;
                            }
                        }
                    }

                    if !self.nodes.contains_key(&edge.from) {
                        continue;
                    }

                    // Only re-queue when a path discovers a new method or widens Some(set) to None,
                    // ensuring termination on cycles while preserving multi-path completeness.
                    let widened = match reached_methods.get_mut(&edge.from) {
                        None => {
                            let initial = edge.from_method.as_ref().map(|m| {
                                let mut set = BTreeSet::new();
                                set.insert(m.clone());
                                set
                            });
                            reached_methods.insert(edge.from.clone(), initial);
                            true
                        }
                        Some(Some(existing)) => match &edge.from_method {
                            Some(m) => existing.insert(m.clone()),
                            None => {
                                reached_methods.insert(edge.from.clone(), None);
                                true
                            }
                        },
                        Some(None) => false,
                    };

                    if widened {
                        hits.push(ImpactHit {
                            node_id: edge.from.clone(),
                            target_id: current_id.clone(),
                            edge: (*edge).clone(),
                        });
                        next_frontier.insert(edge.from.clone());
                    }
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
        self.render_context_markdown_with_options(
            target_ids,
            ContextOptions {
                max_depth,
                max_nodes: 100,
            },
        )
    }

    pub fn render_context_markdown_with_options(
        &self,
        target_ids: &[&str],
        options: ContextOptions,
    ) -> String {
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

        let levels = self.impact(target_ids, options.max_depth);
        if !levels.is_empty() {
            lines.push("## Reverse Dependents".to_string());
            let mut emitted = 0usize;
            let mut truncated = 0usize;

            for (depth, hits) in levels {
                if emitted < options.max_nodes {
                    lines.push(format!("### Depth {depth}"));
                }
                for hit in hits {
                    if emitted >= options.max_nodes {
                        truncated += 1;
                        continue;
                    }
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
                        emitted += 1;
                    }
                }
            }

            if truncated > 0 {
                lines.push(format!(
                    "- ... truncated {truncated} additional hit(s) (max_nodes={}).",
                    options.max_nodes
                ));
            }
            lines.push(String::new());
        }

        lines.push("## Manual Verification Reminders".to_string());
        lines.push(
            "- Verify dynamic hooks, closures, and DI bindings not visible to static parsing."
                .to_string(),
        );
        lines.push(
            "- Search the whole repository for readers and writers of any changed column or invariant."
                .to_string(),
        );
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
            layer: Layer::Event,
            domain: Some("Groups".into()),
            file: Some("app/Events/MemberRemoved.php".into()),
            line: Some(10),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "action:LeaveAction".into(),
            label: "LeaveAction".into(),
            layer: Layer::Action,
            domain: Some("Groups".into()),
            file: Some("app/Actions/LeaveAction.php".into()),
            line: Some(12),
            signals: RuntimeSignals {
                uses_transaction: true,
                uses_row_lock: true,
                uses_after_commit: true,
                ..RuntimeSignals::default()
            },
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "controller:MembershipController".into(),
            label: "MembershipController".into(),
            layer: Layer::Controller,
            domain: Some("Groups".into()),
            file: Some("app/Http/Controllers/MembershipController.php".into()),
            line: Some(15),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
        let mut route_ext = BTreeMap::new();
        route_ext.insert(
            "enforces_scope_bindings".to_string(),
            serde_json::json!(true),
        );
        let mut extensions = BTreeMap::new();
        extensions.insert("laravel".to_string(), route_ext);
        graph.add_node(Node {
            id: "route:POST /leave".into(),
            label: "POST /leave".into(),
            layer: Layer::Route,
            domain: Some("Groups".into()),
            file: Some("routes/groups.php".into()),
            line: Some(20),
            signals: RuntimeSignals {
                extensions,
                ..RuntimeSignals::default()
            },
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "route:POST /join".into(),
            label: "POST /join".into(),
            layer: Layer::Route,
            domain: Some("Groups".into()),
            file: Some("routes/groups.php".into()),
            line: Some(12),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });

        graph.add_edge(Edge {
            from: "action:LeaveAction".into(),
            to: "event:MemberRemoved".into(),
            kind: EdgeKind::DispatchesEvent,
            confidence: Confidence::Detected,
            label: Some("dispatch".into()),
            from_method: Some("execute".into()),
            file: Some("app/Actions/LeaveAction.php".into()),
            line: Some(28),
        });
        graph.add_edge(Edge {
            from: "controller:MembershipController".into(),
            to: "action:LeaveAction".into(),
            kind: EdgeKind::TypeHint,
            confidence: Confidence::Detected,
            label: Some("leave".into()),
            from_method: Some("leave".into()),
            file: Some("app/Http/Controllers/MembershipController.php".into()),
            line: Some(24),
        });
        graph.add_edge(Edge {
            from: "route:POST /leave".into(),
            to: "controller:MembershipController".into(),
            kind: EdgeKind::RouteAction,
            confidence: Confidence::Detected,
            label: Some("leave".into()),
            from_method: None,
            file: Some("routes/groups.php".into()),
            line: Some(20),
        });
        graph.add_edge(Edge {
            from: "route:POST /join".into(),
            to: "controller:MembershipController".into(),
            kind: EdgeKind::RouteAction,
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

    #[test]
    fn confidence_serializes_as_snake_case() {
        assert_eq!(
            serde_json::to_string(&Confidence::Detected).unwrap(),
            "\"detected\""
        );
        assert_eq!(
            serde_json::to_string(&Confidence::Inferred).unwrap(),
            "\"inferred\""
        );
        assert_eq!(
            serde_json::from_str::<Confidence>("\"detected\"").unwrap(),
            Confidence::Detected
        );
        assert_eq!(
            serde_json::from_str::<Confidence>("\"inferred\"").unwrap(),
            Confidence::Inferred
        );
    }

    #[test]
    fn layer_and_edge_kind_round_trip_known_and_custom() {
        assert_eq!(
            serde_json::to_string(&Layer::Controller).unwrap(),
            "\"controller\""
        );
        assert_eq!(
            serde_json::from_str::<Layer>("\"controller\"").unwrap(),
            Layer::Controller
        );
        let custom_layer = Layer::Custom("presenter".into());
        assert_eq!(
            serde_json::to_string(&custom_layer).unwrap(),
            "\"presenter\""
        );
        assert_eq!(
            serde_json::from_str::<Layer>("\"presenter\"").unwrap(),
            custom_layer
        );
        assert_eq!(custom_layer.as_ref(), "presenter");
        assert_eq!(custom_layer.to_string(), "presenter");

        assert_eq!(
            serde_json::to_string(&EdgeKind::RouteAction).unwrap(),
            "\"route_action\""
        );
        assert_eq!(
            serde_json::from_str::<EdgeKind>("\"route_action\"").unwrap(),
            EdgeKind::RouteAction
        );
        let custom_edge = EdgeKind::Custom("publishes_topic".into());
        assert_eq!(
            serde_json::to_string(&custom_edge).unwrap(),
            "\"publishes_topic\""
        );
        assert_eq!(
            serde_json::from_str::<EdgeKind>("\"publishes_topic\"").unwrap(),
            custom_edge
        );
        assert_eq!(custom_edge.as_ref(), "publishes_topic");
        assert_eq!(custom_edge.to_string(), "publishes_topic");
    }

    #[test]
    fn runtime_signals_summaries_include_core_and_sorted_extensions() {
        let mut laravel = BTreeMap::new();
        laravel.insert("route_key".into(), serde_json::json!("slug"));
        laravel.insert("fillable".into(), serde_json::json!(["name"]));

        let mut custom = BTreeMap::new();
        custom.insert("cache_ttl".into(), serde_json::json!(60));

        let mut extensions = BTreeMap::new();
        extensions.insert("laravel".into(), laravel);
        extensions.insert("app".into(), custom);

        let signals = RuntimeSignals {
            has_lifecycle_hook: true,
            uses_transaction: true,
            uses_row_lock: false,
            uses_after_commit: true,
            extensions,
        };

        assert_eq!(
            signals.summaries(),
            vec![
                "lifecycle hook",
                "transaction",
                "after-commit dispatch",
                "app.cache_ttl=60",
                "laravel.fillable=[\"name\"]",
                "laravel.route_key=\"slug\"",
            ]
        );
    }

    #[test]
    fn partial_json_deserializes_with_defaults_and_rebuilds_indexes() {
        let json = r#"{
            "nodes": [
                { "id": "a", "label": "A", "layer": "service" },
                { "id": "b", "label": "B", "layer": "model" }
            ],
            "edges": [
                { "from": "a", "to": "b", "kind": "reads" },
                { "from": "a", "to": "b", "kind": "reads", "confidence": "inferred" },
                { "from": "a", "to": "a", "kind": "calls" }
            ]
        }"#;

        let graph: ArchGraph = serde_json::from_str(json).expect("deserialize partial graph");
        assert_eq!(graph.node_count(), 2);
        assert_eq!(graph.edge_count(), 1);
        assert_eq!(graph.incoming_edges("b").len(), 1);
        assert_eq!(graph.outgoing_edges("a").len(), 1);

        let edge = &graph.edges()[0];
        assert_eq!(edge.confidence, Confidence::Detected);
        assert_eq!(edge.label, None);
        assert_eq!(edge.from_method, None);
        assert_eq!(edge.file, None);
        assert_eq!(edge.line, None);
    }

    #[test]
    fn add_edge_ignores_self_loops_and_upgrades_inferred_to_detected() {
        let mut graph = ArchGraph::new();
        graph.add_node(Node {
            id: "a".into(),
            label: "A".into(),
            layer: Layer::Service,
            domain: None,
            file: None,
            line: None,
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "b".into(),
            label: "B".into(),
            layer: Layer::Model,
            domain: None,
            file: None,
            line: None,
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });

        graph.add_edge(Edge {
            from: "a".into(),
            to: "a".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        });
        assert_eq!(graph.edge_count(), 0);

        graph.add_edge(Edge {
            from: "a".into(),
            to: "b".into(),
            kind: EdgeKind::Reads,
            confidence: Confidence::Inferred,
            label: Some("query".into()),
            from_method: Some("load".into()),
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "a".into(),
            to: "b".into(),
            kind: EdgeKind::Reads,
            confidence: Confidence::Detected,
            label: Some("query".into()),
            from_method: Some("load".into()),
            file: Some("src/a.rs".into()),
            line: Some(42),
        });

        assert_eq!(graph.edge_count(), 1);
        let edge = &graph.edges()[0];
        assert_eq!(edge.confidence, Confidence::Detected);
        assert_eq!(edge.file.as_deref(), Some("src/a.rs"));
        assert_eq!(edge.line, Some(42));
        assert_eq!(graph.incoming_edges("b").len(), 1);
        assert_eq!(graph.outgoing_edges("a").len(), 1);
    }

    #[test]
    fn add_node_and_graph_merge_combine_metadata_and_extensions() {
        let mut g1 = ArchGraph::new();
        let mut ns1 = BTreeMap::new();
        ns1.insert("k1".into(), serde_json::json!(1));
        ns1.insert("k2".into(), serde_json::json!("old"));
        let mut ext1 = BTreeMap::new();
        ext1.insert("laravel".into(), ns1);

        g1.add_node(Node {
            id: "svc:A".into(),
            label: "OldA".into(),
            layer: Layer::Other,
            domain: None,
            file: Some("a.php".into()),
            line: None,
            signals: RuntimeSignals {
                uses_transaction: true,
                extensions: ext1,
                ..RuntimeSignals::default()
            },
            symbols: Vec::new(),
        });

        let mut g2 = ArchGraph::new();
        let mut ns2 = BTreeMap::new();
        ns2.insert("k2".into(), serde_json::json!("new"));
        ns2.insert("k3".into(), serde_json::json!(true));
        let mut ext2 = BTreeMap::new();
        ext2.insert("laravel".into(), ns2);

        g2.add_node(Node {
            id: "svc:A".into(),
            label: "ServiceA".into(),
            layer: Layer::Service,
            domain: Some("Billing".into()),
            file: None,
            line: Some(15),
            signals: RuntimeSignals {
                uses_row_lock: true,
                extensions: ext2,
                ..RuntimeSignals::default()
            },
            symbols: Vec::new(),
        });

        g1.merge(g2);

        let merged = g1.node("svc:A").expect("merged node");
        assert_eq!(merged.layer, Layer::Service);
        assert_eq!(merged.label, "ServiceA");
        assert_eq!(merged.domain.as_deref(), Some("Billing"));
        assert_eq!(merged.file.as_deref(), Some("a.php"));
        assert_eq!(merged.line, Some(15));
        assert!(merged.signals.uses_transaction);
        assert!(merged.signals.uses_row_lock);
        assert!(!merged.signals.uses_after_commit);
        let laravel = merged.signals.extensions.get("laravel").unwrap();
        assert_eq!(laravel.get("k1"), Some(&serde_json::json!(1)));
        assert_eq!(laravel.get("k2"), Some(&serde_json::json!("new")));
        assert_eq!(laravel.get("k3"), Some(&serde_json::json!(true)));
    }

    #[test]
    fn impact_handles_cycles_without_infinite_loop() {
        let mut graph = ArchGraph::new();
        for id in ["a", "b", "c"] {
            graph.add_node(Node {
                id: id.into(),
                label: id.into(),
                layer: Layer::Service,
                domain: None,
                file: None,
                line: None,
                signals: RuntimeSignals::default(),
                symbols: Vec::new(),
            });
        }
        graph.add_edge(Edge {
            from: "b".into(),
            to: "a".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("m1".into()),
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "c".into(),
            to: "b".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("m2".into()),
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "b".into(),
            to: "c".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("m1".into()),
            file: None,
            line: None,
        });

        let levels = graph.impact(&["a"], 10);
        assert_eq!(levels.get(&1).map(Vec::len), Some(1));
        assert_eq!(levels.get(&2).map(Vec::len), Some(1));
        assert!(!levels.contains_key(&3));
    }

    #[test]
    fn impact_requeues_node_when_later_path_widens_reached_methods() {
        let mut graph = ArchGraph::new();
        for (id, layer) in [
            ("event:E", Layer::Event),
            ("action:Fast", Layer::Action),
            ("service:Mid", Layer::Service),
            ("action:Slow", Layer::Action),
            ("controller:C", Layer::Controller),
            ("route:leave", Layer::Route),
            ("route:join", Layer::Route),
        ] {
            graph.add_node(Node {
                id: id.into(),
                label: id.into(),
                layer,
                domain: None,
                file: None,
                line: None,
                signals: RuntimeSignals::default(),
                symbols: Vec::new(),
            });
        }

        // Fast path: Controller#leave -> Fast -> E (depth 2)
        graph.add_edge(Edge {
            from: "action:Fast".into(),
            to: "event:E".into(),
            kind: EdgeKind::DispatchesEvent,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("run".into()),
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "controller:C".into(),
            to: "action:Fast".into(),
            kind: EdgeKind::TypeHint,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("leave".into()),
            file: None,
            line: None,
        });

        // Slow path: Controller#join -> Slow -> Mid -> E (depth 3)
        graph.add_edge(Edge {
            from: "service:Mid".into(),
            to: "event:E".into(),
            kind: EdgeKind::DispatchesEvent,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("run".into()),
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "action:Slow".into(),
            to: "service:Mid".into(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("exec".into()),
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "controller:C".into(),
            to: "action:Slow".into(),
            kind: EdgeKind::TypeHint,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("join".into()),
            file: None,
            line: None,
        });

        graph.add_edge(Edge {
            from: "route:leave".into(),
            to: "controller:C".into(),
            kind: EdgeKind::RouteAction,
            confidence: Confidence::Detected,
            label: Some("leave".into()),
            from_method: None,
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "route:join".into(),
            to: "controller:C".into(),
            kind: EdgeKind::RouteAction,
            confidence: Confidence::Detected,
            label: Some("join".into()),
            from_method: None,
            file: None,
            line: None,
        });

        let levels = graph.impact(&["event:E"], 6);
        let depth3_ids: Vec<&str> = levels
            .get(&3)
            .expect("depth 3")
            .iter()
            .map(|h| h.node_id.as_str())
            .collect();
        let depth4_ids: Vec<&str> = levels
            .get(&4)
            .expect("depth 4")
            .iter()
            .map(|h| h.node_id.as_str())
            .collect();

        assert!(depth3_ids.contains(&"route:leave"));
        assert_eq!(depth4_ids, vec!["route:join"]);
    }

    #[test]
    fn find_node_ids_and_subgraphs_work() {
        let mut graph = sample_graph();
        graph.add_node(Node {
            id: "service:BillingService".into(),
            label: "BillingService".into(),
            layer: Layer::Service,
            domain: Some("Billing".into()),
            file: Some("app/Services/BillingService.php".into()),
            line: Some(1),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });

        assert_eq!(
            graph.find_node_ids("billing"),
            vec!["service:BillingService"]
        );
        assert_eq!(
            graph.find_node_ids("routes/groups.php"),
            vec!["route:POST /join", "route:POST /leave"]
        );

        let sub = graph.subgraph(&["action:LeaveAction"], 1);
        assert_eq!(sub.node_count(), 3);
        assert_eq!(sub.edge_count(), 2);

        let feature = graph.feature_subgraph("groups", 0);
        assert_eq!(feature.node_count(), 5);
        assert_eq!(feature.edge_count(), 4);

        let fallback = graph.feature_subgraph("BillingService", 0);
        assert_eq!(fallback.node_count(), 1);
    }

    #[test]
    fn render_context_markdown_with_options_truncates_with_summary() {
        let graph = sample_graph();
        let md = graph.render_context_markdown_with_options(
            &["event:MemberRemoved"],
            ContextOptions {
                max_depth: 5,
                max_nodes: 2,
            },
        );

        assert!(md.contains("truncated 1 additional hit(s) (max_nodes=2)"));
    }

    #[test]
    fn shared_default_traversal_constants_match_contract() {
        assert_eq!(DEFAULT_MAX_DEPTH, 2);
        assert_eq!(DEFAULT_MAX_NODES, 100);
    }

    #[test]
    fn arch_graph_round_trips_json_with_sorted_node_array() {
        let graph = sample_graph();
        let json = serde_json::to_string(&graph).expect("serialize graph");
        let value: serde_json::Value = serde_json::from_str(&json).expect("parse json value");

        let nodes = value["nodes"]
            .as_array()
            .expect("nodes should be a JSON array");
        assert_eq!(nodes.len(), graph.node_count());
        assert_eq!(nodes[0]["id"], "action:LeaveAction");
        assert_eq!(value["edges"][0]["confidence"], "detected");

        let restored: ArchGraph = serde_json::from_str(&json).expect("deserialize graph");
        assert_eq!(restored.node_count(), graph.node_count());
        assert_eq!(restored.edge_count(), graph.edge_count());
        assert_eq!(
            restored.node("action:LeaveAction"),
            graph.node("action:LeaveAction")
        );
        assert_eq!(restored.edges(), graph.edges());
    }

    #[test]
    fn node_and_file_facts_serialize_and_deserialize_symbols_with_defaults() {
        let symbols = vec![
            Symbol {
                name: "OrderService".into(),
                kind: SymbolKind::Class,
                visibility: SymbolVisibility::Public,
                signature: Some("class OrderService".into()),
                line: 5,
            },
            Symbol {
                name: "charge".into(),
                kind: SymbolKind::Method,
                visibility: SymbolVisibility::Protected,
                signature: Some("protected function charge(int $cents): void".into()),
                line: 9,
            },
            Symbol {
                name: "currency".into(),
                kind: SymbolKind::Property,
                visibility: SymbolVisibility::Private,
                signature: Some("private string $currency".into()),
                line: 11,
            },
            Symbol {
                name: "helper".into(),
                kind: SymbolKind::Function,
                visibility: SymbolVisibility::Private,
                signature: None,
                line: 14,
            },
        ];

        let node = Node {
            id: "service:OrderService".into(),
            label: "OrderService".into(),
            layer: Layer::Service,
            domain: Some("Billing".into()),
            file: Some("app/Services/OrderService.php".into()),
            line: Some(5),
            signals: RuntimeSignals::default(),
            symbols: symbols.clone(),
        };

        let node_json = serde_json::to_string(&node).expect("serialize node");
        let node_value: serde_json::Value = serde_json::from_str(&node_json).expect("node value");
        assert_eq!(node_value["symbols"][0]["kind"], "class");
        assert_eq!(node_value["symbols"][0]["visibility"], "public");
        assert_eq!(node_value["symbols"][1]["visibility"], "protected");
        assert_eq!(node_value["symbols"][2]["kind"], "property");
        assert_eq!(node_value["symbols"][2]["visibility"], "private");
        assert!(node_value["symbols"][3].get("signature").is_none());
        let restored_node: Node = serde_json::from_str(&node_json).expect("deserialize node");
        assert_eq!(restored_node.symbols, symbols);

        let facts = FileFacts {
            adapter: "laravel".into(),
            path: "app/Services/OrderService.php".into(),
            content_hash: "abc".into(),
            nodes: vec![node],
            edges: Vec::new(),
            link_refs: Vec::new(),
            diagnostics: Vec::new(),
            symbols: symbols.clone(),
        };
        let facts_json = serde_json::to_string(&facts).expect("serialize facts");
        let restored_facts: FileFacts =
            serde_json::from_str(&facts_json).expect("deserialize facts");
        assert_eq!(restored_facts.symbols, symbols);

        // Backwards compatibility: missing symbols, visibility, and signature default cleanly.
        let legacy_node: Node = serde_json::from_str(r#"{"id":"a","label":"A","layer":"service"}"#)
            .expect("deserialize legacy node");
        assert!(legacy_node.symbols.is_empty());

        let legacy_facts: FileFacts =
            serde_json::from_str(r#"{"adapter":"ts","path":"src/a.ts","content_hash":"h"}"#)
                .expect("deserialize legacy facts");
        assert!(legacy_facts.symbols.is_empty());

        let minimal_symbol: Symbol =
            serde_json::from_str(r#"{"name":"run","kind":"method","line":3}"#)
                .expect("deserialize minimal symbol");
        assert_eq!(minimal_symbol.visibility, SymbolVisibility::Public);
        assert_eq!(minimal_symbol.signature, None);
        assert_eq!(minimal_symbol.line, 3);
    }

    #[test]
    fn layer_new_variants_round_trip_strings() {
        let cases = [
            (Layer::Request, "request"),
            (Layer::Resource, "resource"),
            (Layer::Notification, "notification"),
            (Layer::Mail, "mail"),
            (Layer::Rule, "rule"),
            (Layer::Cast, "cast"),
            (Layer::Observer, "observer"),
            (Layer::Provider, "provider"),
            (Layer::Command, "command"),
            (Layer::Repository, "repository"),
            (Layer::Dto, "dto"),
            (Layer::Enum, "enum"),
            (Layer::Trait, "trait"),
            (Layer::Seeder, "seeder"),
            (Layer::Factory, "factory"),
            (Layer::Hook, "hook"),
            (Layer::Store, "store"),
            (Layer::Util, "util"),
            (Layer::Type, "type"),
            (Layer::Schema, "schema"),
            (Layer::Context, "context"),
            (Layer::Layout, "layout"),
            (Layer::Config, "config"),
            (Layer::Test, "test"),
        ];
        for (variant, raw) in cases {
            assert_eq!(variant.as_str(), raw);
            assert_eq!(Layer::from_raw(raw.to_string()), variant);
        }
    }
}
