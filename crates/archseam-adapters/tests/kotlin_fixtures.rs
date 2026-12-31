use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use archseam_adapters::{
    run_pipeline, scan_workspace, Adapter, DiagnosticSeverity, KotlinAdapter, WorkspaceScanOptions,
};
use archseam_core::{EdgeKind, Layer, SymbolKind, SymbolVisibility};

struct TempProject {
    path: PathBuf,
}

impl TempProject {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock drift")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "archseam-kotlin-{prefix}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp project dir");
        Self { path }
    }

    fn write(&self, rel: &str, content: &str) {
        let target = self.path.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::write(target, content).expect("write fixture file");
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn supports_detects_gradle_markers_and_kotlin_sources() {
    let adapter = KotlinAdapter;

    let empty = TempProject::new("empty");
    assert!(!adapter.supports(&empty.path));

    let gradle = TempProject::new("gradle");
    gradle.write("build.gradle.kts", "plugins { kotlin(\"jvm\") }\n");
    assert!(adapter.supports(&gradle.path));

    let settings = TempProject::new("settings");
    settings.write("settings.gradle", "rootProject.name = \"demo\"\n");
    assert!(adapter.supports(&settings.path));

    let sources = TempProject::new("sources");
    sources.write("app/src/main/kotlin/Main.kt", "fun main() {}\n");
    assert!(adapter.supports(&sources.path));

    let build_only = TempProject::new("build-only");
    build_only.write("src/build/Generated.kt", "class Generated\n");
    assert!(!adapter.supports(&build_only.path));
}

#[test]
fn extracts_kotlin_types_functions_methods_and_visibility() {
    let project = TempProject::new("symbols");
    project.write("build.gradle.kts", "");

    project.write(
        "src/main/kotlin/com/example/app/orders/OrderService.kt",
        r#"package com.example.app.orders

interface OrderContract {
    fun findById(id: String): OrderDto?
}

data class OrderDto(val id: String, val total: Int)

sealed class OrderState {
    object Loading : OrderState()
}

enum class OrderStatus {
    PENDING,
    PAID,
}

class OrderService : OrderContract {
    override fun findById(id: String): OrderDto? {
        return fetch(id)
    }

    protected fun validate(order: OrderDto): Boolean = order.total > 0

    internal fun audit(id: String) {}

    private fun fetch(id: String): OrderDto? = OrderDto(id, 42)
}

fun formatOrderId(id: String): String = "ORD-$id"
"#,
    );

    let output = run_pipeline(&project.path, &[&KotlinAdapter], &[]).expect("pipeline");
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert_eq!(output.graph.node_count(), 1);

    let fact = &output.file_facts[0];
    let has_symbol = |name: &str, kind: SymbolKind, visibility: SymbolVisibility| {
        fact.symbols
            .iter()
            .any(|s| s.name == name && s.kind == kind && s.visibility == visibility && s.line > 0)
    };

    assert!(has_symbol(
        "OrderContract",
        SymbolKind::Interface,
        SymbolVisibility::Public
    ));
    assert!(has_symbol(
        "OrderDto",
        SymbolKind::Class,
        SymbolVisibility::Public
    ));
    assert!(has_symbol(
        "OrderState",
        SymbolKind::Class,
        SymbolVisibility::Public
    ));
    assert!(has_symbol(
        "Loading",
        SymbolKind::Class,
        SymbolVisibility::Public
    ));
    assert!(has_symbol(
        "OrderStatus",
        SymbolKind::Enum,
        SymbolVisibility::Public
    ));
    assert!(has_symbol(
        "OrderService",
        SymbolKind::Class,
        SymbolVisibility::Public
    ));
    assert!(has_symbol(
        "findById",
        SymbolKind::Method,
        SymbolVisibility::Public
    ));
    assert!(has_symbol(
        "validate",
        SymbolKind::Method,
        SymbolVisibility::Protected
    ));
    assert!(has_symbol(
        "audit",
        SymbolKind::Method,
        SymbolVisibility::Protected
    ));
    assert!(has_symbol(
        "fetch",
        SymbolKind::Method,
        SymbolVisibility::Private
    ));
    assert!(has_symbol(
        "formatOrderId",
        SymbolKind::Function,
        SymbolVisibility::Public
    ));
}

#[test]
fn classifies_layers_domains_and_resolves_imports_and_inheritance() {
    let project = TempProject::new("layers-edges");
    project.write("build.gradle.kts", "");

    project.write(
        "app/src/main/kotlin/com/example/orders/OrderController.kt",
        r#"package com.example.orders

import com.example.orders.OrderService

class OrderController(private val service: OrderService)
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/OrderService.kt",
        r#"package com.example.orders

import com.example.orders.OrderRepository

class OrderService(private val repo: OrderRepository)
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/OrderRepository.kt",
        r#"package com.example.orders

interface OrderRepository
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/BaseViewModel.kt",
        r#"package com.example.orders

open class BaseViewModel
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/OrderViewModel.kt",
        r#"package com.example.orders

import com.example.orders.BaseViewModel
import com.example.orders.OrderRepository

class OrderViewModel : BaseViewModel(), OrderRepository
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/OrderEntity.kt",
        r#"package com.example.orders

data class OrderEntity(val id: String)
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/OrderDto.kt",
        r#"package com.example.orders

data class OrderDto(val id: String)
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/CreateOrderUseCase.kt",
        r#"package com.example.orders

class CreateOrderUseCase
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/MainActivity.kt",
        r#"package com.example.orders

class MainActivity
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/OrderFragment.kt",
        r#"package com.example.orders

class OrderFragment
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/OrderCreatedEvent.kt",
        r#"package com.example.orders

data class OrderCreatedEvent(val id: String)
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/orders/AuthInterceptor.kt",
        r#"package com.example.orders

class AuthInterceptor
"#,
    );

    project.write(
        "app/src/main/kotlin/com/example/features/checkout/CheckoutScreen.kt",
        r#"package com.example.checkout

@Composable
fun CheckoutScreen() {}
"#,
    );

    let output = run_pipeline(&project.path, &[&KotlinAdapter], &[]).expect("pipeline");
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);

    let layer_of = |id: &str| {
        output
            .graph
            .node(id)
            .unwrap_or_else(|| panic!("missing node {id}"))
            .layer
            .clone()
    };

    assert_eq!(
        layer_of("kotlin:com.example.orders.OrderController"),
        Layer::Controller
    );
    assert_eq!(
        layer_of("kotlin:com.example.orders.OrderService"),
        Layer::Service
    );
    assert_eq!(
        layer_of("kotlin:com.example.orders.OrderEntity"),
        Layer::Model
    );
    assert_eq!(
        layer_of("kotlin:com.example.orders.OrderCreatedEvent"),
        Layer::Event
    );
    assert_eq!(
        layer_of("kotlin:com.example.orders.AuthInterceptor"),
        Layer::Middleware
    );
    assert_eq!(
        layer_of("kotlin:com.example.orders.OrderRepository"),
        Layer::Custom("repository".to_string())
    );
    assert_eq!(
        layer_of("kotlin:com.example.orders.OrderViewModel"),
        Layer::Custom("viewmodel".to_string())
    );
    assert_eq!(
        layer_of("kotlin:com.example.orders.OrderDto"),
        Layer::Custom("dto".to_string())
    );
    assert_eq!(
        layer_of("kotlin:com.example.orders.CreateOrderUseCase"),
        Layer::Custom("usecase".to_string())
    );
    assert_eq!(
        layer_of("kotlin:com.example.orders.MainActivity"),
        Layer::Custom("activity".to_string())
    );
    assert_eq!(
        layer_of("kotlin:com.example.orders.OrderFragment"),
        Layer::Custom("fragment".to_string())
    );
    assert_eq!(
        layer_of("kotlin:app/src/main/kotlin/com/example/features/checkout/CheckoutScreen.kt"),
        Layer::Custom("composable".to_string())
    );
    assert_eq!(
        output
            .graph
            .node("kotlin:app/src/main/kotlin/com/example/features/checkout/CheckoutScreen.kt")
            .expect("checkout screen")
            .domain
            .as_deref(),
        Some("Checkout")
    );
    assert_eq!(
        output
            .graph
            .node("kotlin:com.example.orders.OrderController")
            .expect("order controller")
            .domain
            .as_deref(),
        Some("Orders")
    );

    let has_edge = |from: &str, to: &str, kind: EdgeKind| {
        output
            .graph
            .edges()
            .iter()
            .any(|e| e.from == from && e.to == to && e.kind == kind)
    };

    assert!(has_edge(
        "kotlin:com.example.orders.OrderController",
        "kotlin:com.example.orders.OrderService",
        EdgeKind::Imports
    ));
    assert!(has_edge(
        "kotlin:com.example.orders.OrderService",
        "kotlin:com.example.orders.OrderRepository",
        EdgeKind::Imports
    ));
    assert!(has_edge(
        "kotlin:com.example.orders.OrderViewModel",
        "kotlin:com.example.orders.BaseViewModel",
        EdgeKind::Extends
    ));
    assert!(has_edge(
        "kotlin:com.example.orders.OrderViewModel",
        "kotlin:com.example.orders.OrderRepository",
        EdgeKind::Implements
    ));
}

#[test]
fn reports_warning_diagnostic_on_kotlin_syntax_error() {
    let project = TempProject::new("syntax-error");
    project.write("build.gradle.kts", "");
    project.write(
        "src/main/kotlin/Broken.kt",
        "package demo\nclass Broken {\n  fun oops(\n",
    );

    let output = run_pipeline(&project.path, &[&KotlinAdapter], &[]).expect("pipeline");
    assert_eq!(output.diagnostics.len(), 1);
    assert_eq!(output.diagnostics[0].severity, DiagnosticSeverity::Warning);
    assert_eq!(output.diagnostics[0].adapter, "kotlin");
    assert!(output.diagnostics[0].message.contains("syntax error"));
}

#[test]
fn incremental_scan_matches_full_scan_for_kotlin_workspace() {
    let project = TempProject::new("incremental");
    project.write("build.gradle.kts", "");
    project.write(
        "src/main/kotlin/com/example/orders/OrderRepository.kt",
        "package com.example.orders\ninterface OrderRepository\n",
    );
    project.write(
        "src/main/kotlin/com/example/orders/OrderService.kt",
        r#"package com.example.orders
import com.example.orders.OrderRepository
class OrderService : OrderRepository
"#,
    );

    let cache = project.path.join("graph.db");
    let first = scan_workspace(
        &project.path,
        &WorkspaceScanOptions {
            no_scan: false,
            force_full: false,
            cache_path: Some(cache.clone()),
        },
    )
    .expect("initial scan");
    assert_eq!(first.updated_files, 2);
    assert_eq!(first.reused_files, 0);

    let second = scan_workspace(
        &project.path,
        &WorkspaceScanOptions {
            no_scan: false,
            force_full: false,
            cache_path: Some(cache.clone()),
        },
    )
    .expect("incremental no-op scan");
    assert_eq!(second.updated_files, 0);
    assert_eq!(second.reused_files, 2);
    assert_eq!(second.graph.node_count(), first.graph.node_count());
    assert_eq!(second.graph.edge_count(), first.graph.edge_count());

    project.write(
        "src/main/kotlin/com/example/orders/OrderController.kt",
        r#"package com.example.orders
import com.example.orders.OrderService
class OrderController(val service: OrderService)
"#,
    );

    let incremental = scan_workspace(
        &project.path,
        &WorkspaceScanOptions {
            no_scan: false,
            force_full: false,
            cache_path: Some(cache),
        },
    )
    .expect("incremental add scan");
    assert_eq!(incremental.updated_files, 1);
    assert_eq!(incremental.reused_files, 2);

    let full = scan_workspace(
        &project.path,
        &WorkspaceScanOptions {
            no_scan: false,
            force_full: true,
            cache_path: Some(project.path.join("full.db")),
        },
    )
    .expect("full scan");

    assert_eq!(incremental.graph.node_count(), full.graph.node_count());
    assert_eq!(incremental.graph.edge_count(), full.graph.edge_count());
}
