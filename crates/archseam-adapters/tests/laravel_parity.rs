//! Parity tests comparing the static Tree-sitter [`LaravelAdapter`] against the
//! committed golden output produced by `reference/php-laravel` (`LaravelScanner`)
//! over the shared fixture repository at `tests/fixtures/laravel_parity/`.
//!
//! The golden snapshot (`tests/fixtures/laravel_parity.php-reference.json`) is
//! verified in CI by `reference/php-laravel/tests/LaravelParityTest.php` so the
//! Rust and PHP CI jobs both enforce parity without requiring cross-runtime tool
//! installation in a single job.
//!
//! ## Intentional Differences Documented and Verified Here
//!
//! 1. **Domain-qualified route IDs**: PHP emits `route:<METHOD> <domain><uri>`
//!    (no space), whereas Rust emits `route:<METHOD> <domain> <uri>` (space).
//! 2. **Route middleware representation**: PHP emits `middleware:*` nodes and
//!    `route_middleware` edges. Rust keeps middleware lists in
//!    `signals.extensions.laravel.middleware` on the route node.
//! 3. **Policy authorization edges**: PHP resolves `authorizes_policy` edges
//!    directly to the policy class node (`class:App\Policies\OrderPolicy`). Rust
//!    emits `authorizes` edges alongside `policy_for` edges registered via
//!    `Gate::policy(...)`.
//! 4. **Event listener edge kind**: PHP emits `listens_to_event`; Rust emits the
//!    framework-agnostic `handles_event` (`EdgeKind::HandlesEvent`).
//! 5. **Runtime signal key names**: PHP uses Laravel-specific names
//!    (`uses_lock_for_update`, `has_booted`, `route_key_name`,
//!    `enforces_scope_bindings`); Rust maps them onto unified cross-framework
//!    fields (`uses_row_lock`, `has_lifecycle_hook`) and `extensions.laravel`
//!    (`route_key`, `scope_bindings`).
//! 6. **Route source locations**: PHP reads controller routes from the runtime
//!    `Router`, leaving `file`/`line` null. Rust reads `routes/web.php`
//!    statically, recording exact file and line locations.
//! 7. **Model-to-table and Eloquent relation edges**: PHP emits `model_table`
//!    and `eloquent_relation` edges. Rust stores explicit `$table` in
//!    `signals.extensions.laravel.table` without emitting those edge kinds yet.
//! 8. **Stub table nodes for unresolved FK targets**: PHP synthesizes stub
//!    `table:*` nodes (`file: null`, `line: null`) for foreign key targets and
//!    model-inferred tables that lack a `Schema::create` / `Schema::table`
//!    migration. Rust emits only tables explicitly declared in migrations while
//!    still preserving the `foreign_key` edges targeting them.
//! 9. **Listener `handle()` event edge deduplication**: PHP emits both a
//!    `type_hint` edge (`detected`) and a `listens_to_event` edge (`inferred`)
//!    for `Listener::handle(Event $event)`. Rust promotes that parameter to a
//!    single `handles_event` edge without duplicating it as `type_hint`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use archseam_adapters::{run_pipeline, LaravelAdapter};
use archseam_core::{ArchGraph, Confidence, EdgeKind, Layer};
use serde_json::Value;

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/laravel_parity")
}

fn load_php_snapshot() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/laravel_parity.php-reference.json");
    let raw = fs::read_to_string(&path).expect("read PHP reference golden snapshot");
    serde_json::from_str(&raw).expect("parse PHP reference golden snapshot JSON")
}

fn run_rust_adapter() -> ArchGraph {
    let root = fixture_root();
    let output = run_pipeline(&root, &[&LaravelAdapter], &[]).expect("Rust LaravelAdapter scan");
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics on parity fixture: {:?}",
        output.diagnostics
    );
    output.graph
}

fn php_nodes_by_id(snapshot: &Value) -> BTreeMap<&str, &Value> {
    snapshot["nodes"]
        .as_array()
        .expect("snapshot nodes array")
        .iter()
        .map(|node| (node["id"].as_str().expect("node id"), node))
        .collect()
}

fn php_edges(snapshot: &Value) -> &[Value] {
    snapshot["edges"].as_array().expect("snapshot edges array")
}

/// Normalizes a PHP domain route ID (`route:GET admin.example.com/dashboard`)
/// into the Rust canonical form (`route:GET admin.example.com /dashboard`).
fn normalize_route_id(id: &str) -> String {
    let Some(rest) = id.strip_prefix("route:") else {
        return id.to_string();
    };
    let Some((method, target)) = rest.split_once(' ') else {
        return id.to_string();
    };
    if target.starts_with('/') || target.contains(' ') {
        return id.to_string();
    }
    if let Some((domain, uri)) = target.split_once('/') {
        return format!("route:{method} {domain} /{uri}");
    }
    id.to_string()
}

fn layer_name(layer: &Layer) -> String {
    serde_json::to_value(layer)
        .expect("serialize Layer")
        .as_str()
        .expect("Layer string")
        .to_string()
}

#[test]
fn core_nodes_and_layers_match_php_reference() {
    let php = load_php_snapshot();
    let rust = run_rust_adapter();
    let php_nodes = php_nodes_by_id(&php);

    // Exclude PHP-only middleware nodes and stub table nodes synthesized solely from
    // FK targets / inferred model table names without a Schema::create migration.
    let php_core_nodes: BTreeMap<String, String> = php_nodes
        .iter()
        .filter(|(_, node)| {
            let layer = node["layer"].as_str();
            if layer == Some("middleware") {
                return false;
            }
            if layer == Some("table") && node["file"].is_null() {
                return false;
            }
            true
        })
        .map(|(id, node)| {
            (
                normalize_route_id(id),
                node["layer"].as_str().expect("php layer").to_string(),
            )
        })
        .collect();

    let rust_core_nodes: BTreeMap<String, String> = rust
        .nodes()
        .map(|node| (node.id.clone(), layer_name(&node.layer)))
        .collect();

    assert_eq!(
        rust_core_nodes, php_core_nodes,
        "core node IDs and layers should match after route ID normalization"
    );

    // Every PHP class node should report the exact same relative file path in Rust.
    for (id, php_node) in &php_nodes {
        if !id.starts_with("class:") {
            continue;
        }
        let rust_node = rust
            .node(id)
            .unwrap_or_else(|| panic!("missing Rust node for PHP class {id}"));
        assert_eq!(
            rust_node.file.as_deref(),
            php_node["file"].as_str(),
            "file path mismatch for {id}"
        );
    }
}

#[test]
fn route_disambiguation_matches_and_documents_id_format_difference() {
    let php = load_php_snapshot();
    let rust = run_rust_adapter();
    let php_nodes = php_nodes_by_id(&php);

    // Intentional format difference: PHP omits the space between domain and URI.
    assert!(php_nodes.contains_key("route:GET admin.example.com/dashboard"));
    assert!(php_nodes.contains_key("route:GET app.example.com/dashboard"));
    assert!(rust.node("route:GET admin.example.com/dashboard").is_none());
    assert!(rust.node("route:GET app.example.com/dashboard").is_none());

    // Rust preserves both routes distinctly with a space between domain and URI.
    let rust_admin = rust
        .node("route:GET admin.example.com /dashboard")
        .expect("Rust admin subdomain route");
    let rust_app = rust
        .node("route:GET app.example.com /dashboard")
        .expect("Rust app subdomain route");
    assert_eq!(rust_admin.layer, Layer::Route);
    assert_eq!(rust_app.layer, Layer::Route);

    // Intentional location difference: PHP router routes omit file/line; Rust keeps them.
    assert!(php_nodes["route:GET admin.example.com/dashboard"]["file"].is_null());
    assert_eq!(rust_admin.file.as_deref(), Some("routes/web.php"));
    assert!(rust_admin.line.is_some());

    // Compare normalized route_action edges across both scanners.
    let php_actions: BTreeSet<(String, String, Option<String>)> = php_edges(&php)
        .iter()
        .filter(|edge| edge["kind"].as_str() == Some("route_action"))
        .map(|edge| {
            (
                normalize_route_id(edge["from"].as_str().expect("from")),
                edge["to"].as_str().expect("to").to_string(),
                edge["label"].as_str().map(str::to_string),
            )
        })
        .collect();

    let rust_actions: BTreeSet<(String, String, Option<String>)> = rust
        .edges()
        .iter()
        .filter(|edge| edge.kind == EdgeKind::RouteAction)
        .map(|edge| (edge.from.clone(), edge.to.clone(), edge.label.clone()))
        .collect();

    assert_eq!(
        rust_actions, php_actions,
        "route_action edges must match across PHP reference and Rust adapter"
    );
}

#[test]
fn core_edges_match_php_reference() {
    let php = load_php_snapshot();
    let rust = run_rust_adapter();

    // Foreign keys (from, to, column label, confidence).
    let php_fks: BTreeSet<(&str, &str, Option<&str>, &str)> = php_edges(&php)
        .iter()
        .filter(|edge| edge["kind"].as_str() == Some("foreign_key"))
        .map(|edge| {
            (
                edge["from"].as_str().expect("from"),
                edge["to"].as_str().expect("to"),
                edge["label"].as_str(),
                edge["confidence"].as_str().expect("confidence"),
            )
        })
        .collect();

    let rust_fks: BTreeSet<(&str, &str, Option<&str>, &str)> = rust
        .edges()
        .iter()
        .filter(|edge| edge.kind == EdgeKind::Custom("foreign_key".to_string()))
        .map(|edge| {
            let conf = match edge.confidence {
                Confidence::Detected => "detected",
                Confidence::Inferred => "inferred",
            };
            (
                edge.from.as_str(),
                edge.to.as_str(),
                edge.label.as_deref(),
                conf,
            )
        })
        .collect();

    assert_eq!(rust_fks, php_fks, "foreign_key edges must match");

    // Event dispatch edges.
    let php_dispatches: BTreeSet<(&str, &str)> = php_edges(&php)
        .iter()
        .filter(|edge| edge["kind"].as_str() == Some("dispatches_event"))
        .map(|edge| {
            (
                edge["from"].as_str().expect("from"),
                edge["to"].as_str().expect("to"),
            )
        })
        .collect();

    let rust_dispatches: BTreeSet<(&str, &str)> = rust
        .edges()
        .iter()
        .filter(|edge| edge.kind == EdgeKind::DispatchesEvent)
        .map(|edge| (edge.from.as_str(), edge.to.as_str()))
        .collect();

    assert_eq!(
        rust_dispatches, php_dispatches,
        "dispatches_event edges must match"
    );

    // Event listener edges: PHP uses `listens_to_event`, Rust uses `handles_event`.
    let php_listeners: BTreeSet<(&str, &str)> = php_edges(&php)
        .iter()
        .filter(|edge| edge["kind"].as_str() == Some("listens_to_event"))
        .map(|edge| {
            (
                edge["from"].as_str().expect("from"),
                edge["to"].as_str().expect("to"),
            )
        })
        .collect();

    let rust_listeners: BTreeSet<(&str, &str)> = rust
        .edges()
        .iter()
        .filter(|edge| edge.kind == EdgeKind::HandlesEvent)
        .map(|edge| (edge.from.as_str(), edge.to.as_str()))
        .collect();

    assert_eq!(
        rust_listeners, php_listeners,
        "listener-to-event edges must match across listens_to_event / HandlesEvent"
    );

    // Type-hint pairs across app classes. Exclude listener->event pairs that Rust
    // promotes directly to HandlesEvent instead of emitting a duplicate TypeHint.
    let php_type_hints: BTreeSet<(&str, &str)> = php_edges(&php)
        .iter()
        .filter(|edge| edge["kind"].as_str() == Some("type_hint"))
        .map(|edge| {
            (
                edge["from"].as_str().expect("from"),
                edge["to"].as_str().expect("to"),
            )
        })
        .filter(|pair| !php_listeners.contains(pair))
        .collect();

    let rust_type_hints: BTreeSet<(&str, &str)> = rust
        .edges()
        .iter()
        .filter(|edge| edge.kind == EdgeKind::TypeHint)
        .map(|edge| (edge.from.as_str(), edge.to.as_str()))
        .collect();

    assert!(
        php_type_hints.is_subset(&rust_type_hints),
        "Rust type_hint edges should cover all PHP reference type_hint pairs; missing: {:?}",
        php_type_hints
            .difference(&rust_type_hints)
            .collect::<Vec<_>>()
    );
}

#[test]
fn runtime_signals_match_php_reference_with_mapped_names() {
    let php = load_php_snapshot();
    let rust = run_rust_adapter();
    let php_nodes = php_nodes_by_id(&php);

    // Action concurrency/transaction signals.
    let php_action_sig = &php_nodes["class:App\\Actions\\PlaceOrderAction"]["meta"]["signals"];
    let rust_action = rust
        .node("class:App\\Actions\\PlaceOrderAction")
        .expect("Rust PlaceOrderAction");
    assert_eq!(
        rust_action.signals.uses_transaction,
        php_action_sig["uses_transaction"].as_bool().unwrap()
    );
    assert_eq!(
        rust_action.signals.uses_row_lock,
        php_action_sig["uses_lock_for_update"].as_bool().unwrap()
    );
    assert_eq!(
        rust_action.signals.uses_after_commit,
        php_action_sig["uses_after_commit"].as_bool().unwrap()
    );

    // Order model signals.
    let php_order_meta = &php_nodes["class:App\\Models\\Order"]["meta"];
    let php_order_sig = &php_order_meta["signals"];
    let rust_order = rust.node("class:App\\Models\\Order").expect("Rust Order");
    let rust_order_ext = rust_order
        .signals
        .extensions
        .get("laravel")
        .expect("Rust Order laravel extension");

    assert_eq!(
        rust_order.signals.has_lifecycle_hook,
        php_order_sig["has_booted"].as_bool().unwrap()
    );
    assert_eq!(rust_order_ext["table"], php_order_meta["table"]);
    assert_eq!(rust_order_ext["fillable"], php_order_sig["fillable"]);
    assert_eq!(rust_order_ext["hidden"], php_order_sig["hidden"]);
    assert_eq!(rust_order_ext["route_key"], php_order_sig["route_key_name"]);

    // User model signals.
    let php_user_sig = &php_nodes["class:App\\Models\\User"]["meta"]["signals"];
    let rust_user = rust.node("class:App\\Models\\User").expect("Rust User");
    let rust_user_ext = rust_user
        .signals
        .extensions
        .get("laravel")
        .expect("Rust User laravel extension");
    assert_eq!(rust_user_ext["fillable"], php_user_sig["fillable"]);
    assert_eq!(rust_user_ext["hidden"], php_user_sig["hidden"]);

    // Route middleware and scope bindings signals.
    let php_show_meta = &php_nodes["route:GET /orders/{order}"]["meta"];
    let rust_show = rust
        .node("route:GET /orders/{order}")
        .expect("Rust GET /orders/{order}");
    let rust_show_ext = rust_show
        .signals
        .extensions
        .get("laravel")
        .expect("Rust route laravel extension");
    assert_eq!(rust_show_ext["middleware"], php_show_meta["middleware"]);
    assert_eq!(
        rust_show_ext["scope_bindings"],
        php_show_meta["enforces_scope_bindings"]
    );
}

#[test]
fn intentional_differences_are_explicitly_verified() {
    let php = load_php_snapshot();
    let rust = run_rust_adapter();
    let php_nodes = php_nodes_by_id(&php);

    // 1. PHP emits middleware nodes and route_middleware edges; Rust stores them in route signals.
    assert!(php_nodes.contains_key("middleware:auth"));
    assert!(php_edges(&php)
        .iter()
        .any(|edge| edge["kind"].as_str() == Some("route_middleware")));
    assert!(!rust.nodes().any(|node| node.layer == Layer::Middleware));

    // 2. PHP emits `authorizes_policy` to the policy class; Rust emits `authorizes` + `policy_for`.
    assert!(php_edges(&php).iter().any(|edge| {
        edge["kind"].as_str() == Some("authorizes_policy")
            && edge["to"].as_str() == Some("class:App\\Policies\\OrderPolicy")
    }));
    assert!(rust.edges().iter().any(|edge| {
        edge.kind == EdgeKind::Custom("authorizes".to_string())
            && edge.from == "class:App\\Actions\\PlaceOrderAction"
            && edge.label.as_deref() == Some("update")
    }));
    assert!(rust.edges().iter().any(|edge| {
        edge.kind == EdgeKind::Custom("policy_for".to_string())
            && edge.from == "class:App\\Models\\Order"
            && edge.to == "class:App\\Policies\\OrderPolicy"
    }));

    // 3. PHP emits `model_table` and `eloquent_relation`; Rust does not yet emit those edge kinds.
    assert!(php_edges(&php)
        .iter()
        .any(|edge| edge["kind"].as_str() == Some("model_table")));
    assert!(php_edges(&php)
        .iter()
        .any(|edge| edge["kind"].as_str() == Some("eloquent_relation")));
    assert!(!rust
        .edges()
        .iter()
        .any(|edge| edge.kind == EdgeKind::Custom("model_table".to_string())));
    assert!(!rust
        .edges()
        .iter()
        .any(|edge| edge.kind == EdgeKind::Custom("eloquent_relation".to_string())));

    // 4. PHP synthesizes stub table nodes (file: null) for FK targets without Schema::create.
    assert!(php_nodes["table:accounts"]["file"].is_null());
    assert!(php_nodes["table:users"]["file"].is_null());
    assert!(rust.node("table:accounts").is_none());
    assert!(rust.node("table:users").is_none());
    assert!(rust.node("table:customer_orders").is_some());

    // 5. PHP emits both type_hint and listens_to_event on Listener::handle(Event);
    //    Rust promotes it to a single HandlesEvent edge.
    let listener_event = (
        "class:App\\Listeners\\SendOrderReceipt",
        "class:App\\Events\\OrderPlaced",
    );
    assert!(php_edges(&php).iter().any(|edge| {
        edge["kind"].as_str() == Some("type_hint")
            && edge["from"].as_str() == Some(listener_event.0)
            && edge["to"].as_str() == Some(listener_event.1)
    }));
    assert!(rust.edges().iter().any(|edge| {
        edge.kind == EdgeKind::HandlesEvent
            && edge.from == listener_event.0
            && edge.to == listener_event.1
    }));
    assert!(!rust.edges().iter().any(|edge| {
        edge.kind == EdgeKind::TypeHint
            && edge.from == listener_event.0
            && edge.to == listener_event.1
    }));
}
