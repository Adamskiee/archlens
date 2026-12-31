use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::{ArchGraph, Confidence, EdgeKind, Layer, Node, RuntimeSignals, Symbol};

/// Classification of a top-level graph cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClusterKind {
    Domain,
    Layer,
}

/// Aggregated counts of runtime signals across nodes in a cluster.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalCounts {
    pub lifecycle_hook: usize,
    pub transaction: usize,
    pub row_lock: usize,
    pub after_commit: usize,
}

/// Summary metadata for a domain or layer cluster in a clustered graph view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterSummary {
    pub id: String,
    pub label: String,
    pub kind: ClusterKind,
    pub expanded: bool,
    pub node_count: usize,
    pub layer_counts: BTreeMap<String, usize>,
    pub signal_counts: SignalCounts,
}

/// Node belonging to an expanded cluster in a clustered graph view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClusteredNode {
    pub id: String,
    pub label: String,
    pub layer: Layer,
    pub parent_cluster_id: String,
    pub domain: Option<String>,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub signals: RuntimeSignals,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbols: Vec<Symbol>,
}

/// Aggregated edge between two visible entities (nodes or collapsed clusters).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusteredEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub weight: usize,
    pub kinds: Vec<EdgeKind>,
    pub confidence: Confidence,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from_methods: Vec<String>,
}

/// Progressive-disclosure view of an `ArchGraph` grouped into domain and layer clusters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClusteredGraphView {
    pub clusters: Vec<ClusterSummary>,
    pub nodes: Vec<ClusteredNode>,
    pub edges: Vec<ClusteredEdge>,
    pub total_node_count: usize,
    pub total_edge_count: usize,
}

struct ClusterAccumulator {
    label: String,
    kind: ClusterKind,
    node_count: usize,
    layer_counts: BTreeMap<String, usize>,
    signal_counts: SignalCounts,
}

struct EdgeAccumulator {
    weight: usize,
    kinds: BTreeMap<String, EdgeKind>,
    confidence: Confidence,
    from_methods: BTreeSet<String>,
}

impl ArchGraph {
    /// Aggregates nodes into domain/layer clusters and routes edges between visible
    /// expanded nodes and collapsed cluster summaries.
    pub fn clustered_view(&self, expanded_cluster_ids: &BTreeSet<String>) -> ClusteredGraphView {
        let mut cluster_buckets: BTreeMap<String, ClusterAccumulator> = BTreeMap::new();
        let mut node_to_cluster: HashMap<&str, String> = HashMap::with_capacity(self.node_count());

        for node in self.nodes() {
            let (cluster_id, cluster_label, cluster_kind) = cluster_assignment(node);
            let bucket = cluster_buckets
                .entry(cluster_id.clone())
                .or_insert_with(|| ClusterAccumulator {
                    label: cluster_label,
                    kind: cluster_kind,
                    node_count: 0,
                    layer_counts: BTreeMap::new(),
                    signal_counts: SignalCounts::default(),
                });

            bucket.node_count += 1;
            *bucket
                .layer_counts
                .entry(node.layer.as_str().to_string())
                .or_insert(0) += 1;

            if node.signals.has_lifecycle_hook {
                bucket.signal_counts.lifecycle_hook += 1;
            }
            if node.signals.uses_transaction {
                bucket.signal_counts.transaction += 1;
            }
            if node.signals.uses_row_lock {
                bucket.signal_counts.row_lock += 1;
            }
            if node.signals.uses_after_commit {
                bucket.signal_counts.after_commit += 1;
            }

            node_to_cluster.insert(node.id.as_str(), cluster_id);
        }

        let clusters: Vec<ClusterSummary> = cluster_buckets
            .into_iter()
            .map(|(id, acc)| {
                let expanded = expanded_cluster_ids.contains(&id);
                ClusterSummary {
                    id,
                    label: acc.label,
                    kind: acc.kind,
                    expanded,
                    node_count: acc.node_count,
                    layer_counts: acc.layer_counts,
                    signal_counts: acc.signal_counts,
                }
            })
            .collect();

        // `self.nodes()` iterates a BTreeMap keyed by `node.id`, so emitted nodes are sorted by `id`.
        let mut nodes = Vec::new();
        for node in self.nodes() {
            let cluster_id = &node_to_cluster[node.id.as_str()];
            if expanded_cluster_ids.contains(cluster_id) {
                nodes.push(ClusteredNode {
                    id: node.id.clone(),
                    label: node.label.clone(),
                    layer: node.layer.clone(),
                    parent_cluster_id: cluster_id.clone(),
                    domain: node.domain.clone(),
                    file: node.file.clone(),
                    line: node.line,
                    signals: node.signals.clone(),
                    symbols: node.symbols.clone(),
                });
            }
        }

        let mut edge_buckets: BTreeMap<(String, String), EdgeAccumulator> = BTreeMap::new();
        for edge in self.edges() {
            let (Some(from_cluster), Some(to_cluster)) = (
                node_to_cluster.get(edge.from.as_str()),
                node_to_cluster.get(edge.to.as_str()),
            ) else {
                continue;
            };

            let mapped_from = if expanded_cluster_ids.contains(from_cluster) {
                edge.from.as_str()
            } else {
                from_cluster.as_str()
            };
            let mapped_to = if expanded_cluster_ids.contains(to_cluster) {
                edge.to.as_str()
            } else {
                to_cluster.as_str()
            };

            if mapped_from == mapped_to {
                continue;
            }

            let acc = edge_buckets
                .entry((mapped_from.to_string(), mapped_to.to_string()))
                .or_insert_with(|| EdgeAccumulator {
                    weight: 0,
                    kinds: BTreeMap::new(),
                    confidence: Confidence::Inferred,
                    from_methods: BTreeSet::new(),
                });

            acc.weight += 1;
            acc.kinds
                .entry(edge.kind.as_str().to_string())
                .or_insert_with(|| edge.kind.clone());
            if edge.confidence == Confidence::Detected {
                acc.confidence = Confidence::Detected;
            }
            if let Some(method) = edge.from_method.as_deref() {
                let trimmed = method.trim();
                if !trimmed.is_empty() {
                    acc.from_methods.insert(trimmed.to_string());
                }
            }
        }

        let edges: Vec<ClusteredEdge> = edge_buckets
            .into_iter()
            .map(|((from, to), acc)| ClusteredEdge {
                id: format!("{from}->{to}"),
                from,
                to,
                weight: acc.weight,
                kinds: acc.kinds.into_values().collect(),
                confidence: acc.confidence,
                from_methods: acc.from_methods.into_iter().collect(),
            })
            .collect();

        ClusteredGraphView {
            clusters,
            nodes,
            edges,
            total_node_count: self.node_count(),
            total_edge_count: self.edge_count(),
        }
    }
}

/// Returns the deterministic `(cluster_id, display_label, cluster_kind)` for a node.
pub fn cluster_assignment(node: &Node) -> (String, String, ClusterKind) {
    if let Some(raw) = node.domain.as_deref() {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return (
                format!("domain:{}", trimmed.to_lowercase()),
                trimmed.to_string(),
                ClusterKind::Domain,
            );
        }
    }

    (
        format!("layer:{}", node.layer.as_str()),
        layer_display_label(&node.layer),
        ClusterKind::Layer,
    )
}

fn layer_display_label(layer: &Layer) -> String {
    match layer {
        Layer::Route => "Routes".to_string(),
        Layer::Controller => "Controllers".to_string(),
        Layer::Action => "Actions".to_string(),
        Layer::Service => "Services".to_string(),
        Layer::Model => "Models".to_string(),
        Layer::Event => "Events".to_string(),
        Layer::Listener => "Listeners".to_string(),
        Layer::Job => "Jobs".to_string(),
        Layer::Policy => "Policies".to_string(),
        Layer::Middleware => "Middleware".to_string(),
        Layer::Migration => "Migrations".to_string(),
        Layer::Table => "Tables".to_string(),
        Layer::Request => "Requests".to_string(),
        Layer::Resource => "Resources".to_string(),
        Layer::Notification => "Notifications".to_string(),
        Layer::Mail => "Mail".to_string(),
        Layer::Rule => "Rules".to_string(),
        Layer::Cast => "Casts".to_string(),
        Layer::Observer => "Observers".to_string(),
        Layer::Provider => "Providers".to_string(),
        Layer::Command => "Commands".to_string(),
        Layer::Repository => "Repositories".to_string(),
        Layer::Dto => "DTOs".to_string(),
        Layer::Enum => "Enums".to_string(),
        Layer::Trait => "Traits".to_string(),
        Layer::Seeder => "Seeders".to_string(),
        Layer::Factory => "Factories".to_string(),
        Layer::Component => "Components".to_string(),
        Layer::Page => "Pages".to_string(),
        Layer::Api => "API".to_string(),
        Layer::Hook => "Hooks".to_string(),
        Layer::Store => "Stores".to_string(),
        Layer::Util => "Utilities".to_string(),
        Layer::Type => "Types".to_string(),
        Layer::Schema => "Schemas".to_string(),
        Layer::Context => "Contexts".to_string(),
        Layer::Layout => "Layouts".to_string(),
        Layer::Config => "Config".to_string(),
        Layer::Test => "Tests".to_string(),
        Layer::Other => "Other".to_string(),
        Layer::Custom(raw) => capitalize_label(raw),
    }
}

fn capitalize_label(raw: &str) -> String {
    let trimmed = raw.trim();
    let mut chars = trimmed.chars();
    match chars.next() {
        None => "Other".to_string(),
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Edge;

    fn make_node(id: &str, label: &str, layer: Layer, domain: Option<&str>) -> Node {
        Node {
            id: id.to_string(),
            label: label.to_string(),
            layer,
            domain: domain.map(str::to_string),
            file: None,
            line: None,
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        }
    }

    fn make_edge(from: &str, to: &str, kind: EdgeKind, confidence: Confidence) -> Edge {
        Edge {
            from: from.to_string(),
            to: to.to_string(),
            kind,
            confidence,
            label: None,
            from_method: None,
            file: None,
            line: None,
        }
    }

    #[test]
    fn domain_grouping_vs_layer_fallback_for_none_and_blank_whitespace() {
        let mut graph = ArchGraph::new();

        let mut billing_action = make_node(
            "action:CreateInvoice",
            "CreateInvoice",
            Layer::Action,
            Some("  Billing  "),
        );
        billing_action.signals.uses_transaction = true;
        billing_action.signals.uses_row_lock = true;
        graph.add_node(billing_action);

        let mut billing_model =
            make_node("model:Invoice", "Invoice", Layer::Model, Some("Billing"));
        billing_model.signals.has_lifecycle_hook = true;
        billing_model.signals.uses_after_commit = true;
        graph.add_node(billing_model);

        graph.add_node(make_node(
            "controller:HealthController",
            "HealthController",
            Layer::Controller,
            None,
        ));
        graph.add_node(make_node(
            "service:BlankDomainService",
            "BlankDomainService",
            Layer::Service,
            Some("   \t  "),
        ));
        graph.add_node(make_node(
            "custom:WebhookHandler",
            "WebhookHandler",
            Layer::Custom("webhook".to_string()),
            None,
        ));

        let view = graph.clustered_view(&BTreeSet::new());
        assert_eq!(view.total_node_count, 5);
        assert_eq!(view.total_edge_count, 0);
        assert_eq!(view.clusters.len(), 4);

        let by_id: BTreeMap<&str, &ClusterSummary> =
            view.clusters.iter().map(|c| (c.id.as_str(), c)).collect();

        let billing = by_id["domain:billing"];
        assert_eq!(billing.label, "Billing");
        assert_eq!(billing.kind, ClusterKind::Domain);
        assert!(!billing.expanded);
        assert_eq!(billing.node_count, 2);
        assert_eq!(billing.layer_counts.get("action"), Some(&1));
        assert_eq!(billing.layer_counts.get("model"), Some(&1));
        assert_eq!(
            billing.signal_counts,
            SignalCounts {
                lifecycle_hook: 1,
                transaction: 1,
                row_lock: 1,
                after_commit: 1,
            }
        );

        let controller_cluster = by_id["layer:controller"];
        assert_eq!(controller_cluster.label, "Controllers");
        assert_eq!(controller_cluster.kind, ClusterKind::Layer);
        assert_eq!(controller_cluster.node_count, 1);

        let service_cluster = by_id["layer:service"];
        assert_eq!(service_cluster.label, "Services");
        assert_eq!(service_cluster.kind, ClusterKind::Layer);
        assert_eq!(service_cluster.node_count, 1);

        let custom_cluster = by_id["layer:webhook"];
        assert_eq!(custom_cluster.label, "Webhook");
        assert_eq!(custom_cluster.kind, ClusterKind::Layer);
        assert_eq!(custom_cluster.node_count, 1);
    }

    #[test]
    fn zero_id_collision_between_domain_route_and_untagged_layer_route() {
        let mut graph = ArchGraph::new();
        graph.add_node(make_node(
            "service:RoutePlanner",
            "RoutePlanner",
            Layer::Service,
            Some("Route"),
        ));
        graph.add_node(make_node(
            "route:GET /health",
            "GET /health",
            Layer::Route,
            None,
        ));

        let view = graph.clustered_view(&BTreeSet::new());
        assert_eq!(view.clusters.len(), 2);
        assert_eq!(view.clusters[0].id, "domain:route");
        assert_eq!(view.clusters[0].label, "Route");
        assert_eq!(view.clusters[0].kind, ClusterKind::Domain);
        assert_eq!(view.clusters[1].id, "layer:route");
        assert_eq!(view.clusters[1].label, "Routes");
        assert_eq!(view.clusters[1].kind, ClusterKind::Layer);
    }

    #[test]
    fn collapsed_clusters_omit_member_nodes_and_internal_edges() {
        let mut graph = ArchGraph::new();
        graph.add_node(make_node(
            "action:Pay",
            "Pay",
            Layer::Action,
            Some("Payments"),
        ));
        graph.add_node(make_node(
            "model:Payment",
            "Payment",
            Layer::Model,
            Some("Payments"),
        ));
        graph.add_edge(make_edge(
            "action:Pay",
            "model:Payment",
            EdgeKind::Writes,
            Confidence::Detected,
        ));

        let view = graph.clustered_view(&BTreeSet::new());
        assert!(view.nodes.is_empty());
        assert!(view.edges.is_empty());
        assert_eq!(view.clusters.len(), 1);
        assert_eq!(view.clusters[0].node_count, 2);
        assert_eq!(view.total_node_count, 2);
        assert_eq!(view.total_edge_count, 1);
    }

    #[test]
    fn cross_cluster_parallel_edges_aggregate_weight_kinds_and_confidence() {
        let mut graph = ArchGraph::new();
        graph.add_node(make_node(
            "controller:OrderController",
            "OrderController",
            Layer::Controller,
            Some("Orders"),
        ));
        graph.add_node(make_node(
            "action:PlaceOrder",
            "PlaceOrder",
            Layer::Action,
            Some("Orders"),
        ));
        graph.add_node(make_node(
            "service:ChargeCard",
            "ChargeCard",
            Layer::Service,
            Some("Payments"),
        ));
        graph.add_node(make_node(
            "model:Payment",
            "Payment",
            Layer::Model,
            Some("Payments"),
        ));

        // Multiple parallel cross-cluster edges from Orders -> Payments
        graph.add_edge(make_edge(
            "controller:OrderController",
            "service:ChargeCard",
            EdgeKind::TypeHint,
            Confidence::Inferred,
        ));
        graph.add_edge(make_edge(
            "action:PlaceOrder",
            "service:ChargeCard",
            EdgeKind::Calls,
            Confidence::Inferred,
        ));
        graph.add_edge(make_edge(
            "action:PlaceOrder",
            "model:Payment",
            EdgeKind::Writes,
            Confidence::Detected,
        ));
        graph.add_edge(make_edge(
            "controller:OrderController",
            "model:Payment",
            EdgeKind::Calls,
            Confidence::Inferred,
        ));

        // Separate reverse edge with only Inferred confidence to confirm non-promotion
        graph.add_edge(make_edge(
            "service:ChargeCard",
            "action:PlaceOrder",
            EdgeKind::DispatchesEvent,
            Confidence::Inferred,
        ));

        let view = graph.clustered_view(&BTreeSet::new());
        assert_eq!(view.edges.len(), 2);

        let orders_to_payments = &view.edges[0];
        assert_eq!(orders_to_payments.id, "domain:orders->domain:payments");
        assert_eq!(orders_to_payments.from, "domain:orders");
        assert_eq!(orders_to_payments.to, "domain:payments");
        assert_eq!(orders_to_payments.weight, 4);
        assert_eq!(
            orders_to_payments.kinds,
            vec![EdgeKind::Calls, EdgeKind::TypeHint, EdgeKind::Writes]
        );
        assert_eq!(orders_to_payments.confidence, Confidence::Detected);

        let payments_to_orders = &view.edges[1];
        assert_eq!(payments_to_orders.id, "domain:payments->domain:orders");
        assert_eq!(payments_to_orders.weight, 1);
        assert_eq!(payments_to_orders.kinds, vec![EdgeKind::DispatchesEvent]);
        assert_eq!(payments_to_orders.confidence, Confidence::Inferred);
    }

    #[test]
    fn mixed_expanded_and_collapsed_routes_edges_between_member_node_and_cluster() {
        let mut graph = ArchGraph::new();
        graph.add_node(make_node(
            "controller:CheckoutController",
            "CheckoutController",
            Layer::Controller,
            Some("Checkout"),
        ));
        graph.add_node(make_node(
            "action:ProcessCheckout",
            "ProcessCheckout",
            Layer::Action,
            Some("Checkout"),
        ));
        graph.add_node(make_node(
            "service:TaxCalculator",
            "TaxCalculator",
            Layer::Service,
            Some("Billing"),
        ));
        graph.add_node(make_node(
            "model:TaxRate",
            "TaxRate",
            Layer::Model,
            Some("Billing"),
        ));

        // Internal edge inside expanded Checkout cluster
        graph.add_edge(make_edge(
            "controller:CheckoutController",
            "action:ProcessCheckout",
            EdgeKind::Calls,
            Confidence::Detected,
        ));
        // Edges from expanded Checkout node to collapsed Billing cluster
        graph.add_edge(make_edge(
            "action:ProcessCheckout",
            "service:TaxCalculator",
            EdgeKind::Calls,
            Confidence::Inferred,
        ));
        graph.add_edge(make_edge(
            "action:ProcessCheckout",
            "model:TaxRate",
            EdgeKind::Reads,
            Confidence::Detected,
        ));
        // Edge from collapsed Billing cluster to expanded Checkout node
        graph.add_edge(make_edge(
            "service:TaxCalculator",
            "controller:CheckoutController",
            EdgeKind::DispatchesEvent,
            Confidence::Inferred,
        ));

        let expanded = BTreeSet::from(["domain:checkout".to_string()]);
        let view = graph.clustered_view(&expanded);

        assert_eq!(view.clusters.len(), 2);
        assert!(!view.clusters[0].expanded); // domain:billing
        assert!(view.clusters[1].expanded); // domain:checkout

        assert_eq!(view.nodes.len(), 2);
        assert_eq!(view.nodes[0].id, "action:ProcessCheckout");
        assert_eq!(view.nodes[0].parent_cluster_id, "domain:checkout");
        assert_eq!(view.nodes[1].id, "controller:CheckoutController");
        assert_eq!(view.nodes[1].parent_cluster_id, "domain:checkout");

        assert_eq!(view.edges.len(), 3);

        assert_eq!(
            view.edges[0],
            ClusteredEdge {
                id: "action:ProcessCheckout->domain:billing".to_string(),
                from: "action:ProcessCheckout".to_string(),
                to: "domain:billing".to_string(),
                weight: 2,
                kinds: vec![EdgeKind::Calls, EdgeKind::Reads],
                confidence: Confidence::Detected,
                from_methods: Vec::new(),
            }
        );
        assert_eq!(
            view.edges[1],
            ClusteredEdge {
                id: "controller:CheckoutController->action:ProcessCheckout".to_string(),
                from: "controller:CheckoutController".to_string(),
                to: "action:ProcessCheckout".to_string(),
                weight: 1,
                kinds: vec![EdgeKind::Calls],
                confidence: Confidence::Detected,
                from_methods: Vec::new(),
            }
        );
        assert_eq!(
            view.edges[2],
            ClusteredEdge {
                id: "domain:billing->controller:CheckoutController".to_string(),
                from: "domain:billing".to_string(),
                to: "controller:CheckoutController".to_string(),
                weight: 1,
                kinds: vec![EdgeKind::DispatchesEvent],
                confidence: Confidence::Inferred,
                from_methods: Vec::new(),
            }
        );
    }

    #[test]
    fn clustered_view_preserves_node_symbols_and_aggregates_from_methods() {
        use crate::{SymbolKind, SymbolVisibility};

        let mut graph = ArchGraph::new();
        let mut service = make_node(
            "service:BillingService",
            "BillingService",
            Layer::Service,
            Some("Billing"),
        );
        service.symbols = vec![
            Symbol {
                name: "charge".to_string(),
                kind: SymbolKind::Method,
                visibility: SymbolVisibility::Public,
                signature: Some("charge(int $cents): bool".to_string()),
                line: 12,
            },
            Symbol {
                name: "refund".to_string(),
                kind: SymbolKind::Method,
                visibility: SymbolVisibility::Public,
                signature: None,
                line: 28,
            },
        ];
        graph.add_node(service);
        graph.add_node(make_node(
            "model:Invoice",
            "Invoice",
            Layer::Model,
            Some("Billing"),
        ));

        graph.add_edge(Edge {
            from: "service:BillingService".to_string(),
            to: "model:Invoice".to_string(),
            kind: EdgeKind::Writes,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("refund".to_string()),
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "service:BillingService".to_string(),
            to: "model:Invoice".to_string(),
            kind: EdgeKind::Calls,
            confidence: Confidence::Detected,
            label: None,
            from_method: Some("charge".to_string()),
            file: None,
            line: None,
        });
        graph.add_edge(Edge {
            from: "service:BillingService".to_string(),
            to: "model:Invoice".to_string(),
            kind: EdgeKind::Reads,
            confidence: Confidence::Inferred,
            label: None,
            from_method: Some("charge".to_string()),
            file: None,
            line: None,
        });

        let expanded = BTreeSet::from(["domain:billing".to_string()]);
        let view = graph.clustered_view(&expanded);

        let service_node = view
            .nodes
            .iter()
            .find(|n| n.id == "service:BillingService")
            .expect("service node present");
        assert_eq!(service_node.symbols.len(), 2);
        assert_eq!(service_node.symbols[0].name, "charge");

        assert_eq!(view.edges.len(), 1);
        assert_eq!(
            view.edges[0].from_methods,
            vec!["charge".to_string(), "refund".to_string()]
        );
    }

    #[test]
    fn deterministic_output_ordering_across_repeated_calls_and_insertion_orders() {
        let nodes = vec![
            make_node("service:Z", "Z", Layer::Service, Some("Zulu")),
            make_node("action:A", "A", Layer::Action, Some("Alpha")),
            make_node("model:M", "M", Layer::Model, Some("Alpha")),
            make_node("route:R", "R", Layer::Route, None),
        ];
        let edges = vec![
            make_edge(
                "service:Z",
                "action:A",
                EdgeKind::Calls,
                Confidence::Inferred,
            ),
            make_edge(
                "action:A",
                "model:M",
                EdgeKind::Writes,
                Confidence::Detected,
            ),
            make_edge(
                "route:R",
                "action:A",
                EdgeKind::RouteAction,
                Confidence::Detected,
            ),
            make_edge(
                "service:Z",
                "model:M",
                EdgeKind::Reads,
                Confidence::Detected,
            ),
        ];

        let mut forward = ArchGraph::new();
        for node in nodes.iter().cloned() {
            forward.add_node(node);
        }
        for edge in edges.iter().cloned() {
            forward.add_edge(edge);
        }

        let mut reversed = ArchGraph::new();
        for node in nodes.into_iter().rev() {
            reversed.add_node(node);
        }
        for edge in edges.into_iter().rev() {
            reversed.add_edge(edge);
        }

        let expanded = BTreeSet::from(["domain:alpha".to_string()]);
        let first = forward.clustered_view(&expanded);
        let second = forward.clustered_view(&expanded);
        let from_reversed = reversed.clustered_view(&expanded);

        assert_eq!(first, second);
        assert_eq!(first, from_reversed);
    }
}
