use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use archseam_adapters::{run_pipeline, DiagnosticSeverity, LaravelAdapter};
use archseam_core::{Confidence, EdgeKind, Layer};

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
            "archseam-laravel-{prefix}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp project dir");
        fs::write(path.join("artisan"), "<?php // artisan stub\n").expect("write artisan");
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
fn method_aware_impact_filters_unrelated_routes_and_propagates_helpers() {
    let project = TempProject::new("method-impact");

    project.write(
        "app/Events/MemberRemoved.php",
        r#"<?php
namespace App\Events;

class MemberRemoved {}
"#,
    );

    project.write(
        "app/Actions/LeaveAction.php",
        r#"<?php
namespace App\Actions;

use App\Events\MemberRemoved;

class LeaveAction {
    public function execute(): void {
        MemberRemoved::dispatch();
    }
}
"#,
    );

    project.write(
        "app/Actions/JoinAction.php",
        r#"<?php
namespace App\Actions;

class JoinAction {
    public function execute(): void {}
}
"#,
    );

    project.write(
        "app/Http/Controllers/MembershipController.php",
        r#"<?php
namespace App\Http\Controllers;

use App\Actions\JoinAction;
use App\Actions\LeaveAction;

class MembershipController {
    public function __construct(
        private LeaveAction $leaveAction,
        private JoinAction $joinAction,
    ) {}

    public function leave(LeaveAction $leaveAction): void {
        $this->executeLeave($leaveAction);
    }

    private function executeLeave(LeaveAction $leaveAction): void {
        $leaveAction->execute();
    }

    public function join(JoinAction $joinAction): void {
        $joinAction->execute();
    }
}
"#,
    );

    project.write(
        "routes/web.php",
        r#"<?php
use App\Http\Controllers\MembershipController;
use Illuminate\Support\Facades\Route;

Route::post('/leave', [MembershipController::class, 'leave']);
Route::post('/join', [MembershipController::class, 'join']);
"#,
    );

    let output = run_pipeline(&project.path, &[&LaravelAdapter], &[]).expect("pipeline succeeds");
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );

    let impact = output
        .graph
        .impact(&["class:App\\Events\\MemberRemoved"], 5);
    let impacted_ids: BTreeSet<&str> = impact
        .values()
        .flatten()
        .map(|hit| hit.node_id.as_str())
        .collect();

    assert!(
        impacted_ids.contains("route:POST /leave"),
        "expected POST /leave in impact set, got: {impacted_ids:?}"
    );
    assert!(
        !impacted_ids.contains("route:POST /join"),
        "expected POST /join excluded from impact set, got: {impacted_ids:?}"
    );
}

#[test]
fn extracts_policy_events_and_runtime_signals() {
    let project = TempProject::new("signals");

    project.write(
        "app/Events/ItemUpdated.php",
        r#"<?php
namespace App\Events;

class ItemUpdated {}
"#,
    );

    project.write(
        "app/Models/Item.php",
        r#"<?php
namespace App\Models;

class Item {}
"#,
    );

    project.write(
        "app/Policies/ItemPolicy.php",
        r#"<?php
namespace App\Policies;

class ItemPolicy {}
"#,
    );

    project.write(
        "app/Services/ItemService.php",
        r#"<?php
namespace App\Services;

use App\Events\ItemUpdated;
use App\Models\Item;
use App\Policies\ItemPolicy;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;

class ItemService {
    public function updateItem(int $id): void {
        Gate::policy(Item::class, ItemPolicy::class);
        Gate::authorize('update');

        DB::transaction(function () use ($id): void {
            Item::whereKey($id)->lockForUpdate()->firstOrFail();
            DB::afterCommit(function (): void {
                ItemUpdated::dispatch();
            });
        });
    }
}
"#,
    );

    let output = run_pipeline(&project.path, &[&LaravelAdapter], &[]).expect("pipeline succeeds");
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );

    let service = output
        .graph
        .node("class:App\\Services\\ItemService")
        .expect("ItemService node");
    assert_eq!(service.layer, Layer::Service);
    assert!(service.signals.uses_transaction);
    assert!(service.signals.uses_row_lock);
    assert!(service.signals.uses_after_commit);

    let has_authorize = output.graph.edges().iter().any(|edge| {
        edge.from == "class:App\\Services\\ItemService"
            && edge.kind == EdgeKind::Custom("authorizes".to_string())
            && edge.label.as_deref() == Some("update")
    });
    assert!(has_authorize, "expected authorizes edge for 'update'");

    let has_policy_for = output.graph.edges().iter().any(|edge| {
        edge.from == "class:App\\Models\\Item"
            && edge.to == "class:App\\Policies\\ItemPolicy"
            && edge.kind == EdgeKind::Custom("policy_for".to_string())
    });
    assert!(
        has_policy_for,
        "expected policy_for edge Item -> ItemPolicy"
    );

    let has_event_dispatch = output.graph.edges().iter().any(|edge| {
        edge.from == "class:App\\Services\\ItemService"
            && edge.to == "class:App\\Events\\ItemUpdated"
            && edge.kind == EdgeKind::DispatchesEvent
    });
    assert!(has_event_dispatch, "expected DispatchesEvent edge");
}

#[test]
fn extracts_model_signals_and_user_can_checks() {
    let project = TempProject::new("model-signals");

    project.write(
        "app/Models/Account.php",
        r#"<?php
namespace App\Models;

class Account {
    protected $table = 'user_accounts';
    protected $fillable = ['name', 'email'];
    protected $hidden = ['secret_token'];

    public function getRouteKeyName(): string {
        return 'slug';
    }

    protected static function booted(): void {}
}
"#,
    );

    project.write(
        "app/Http/Controllers/AccountController.php",
        r#"<?php
namespace App\Http\Controllers;

use App\Models\Account;

class AccountController {
    public function show($user, Account $account): void {
        if ($user->can('view-account')) {
            return;
        }
    }
}
"#,
    );

    let output = run_pipeline(&project.path, &[&LaravelAdapter], &[]).expect("pipeline succeeds");
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );

    let account = output
        .graph
        .node("class:App\\Models\\Account")
        .expect("Account node");
    assert_eq!(account.layer, Layer::Model);
    assert!(account.signals.has_lifecycle_hook);

    let laravel_ext = account
        .signals
        .extensions
        .get("laravel")
        .expect("laravel extension signals");
    assert_eq!(laravel_ext["table"], "user_accounts");
    assert_eq!(laravel_ext["route_key"], "slug");
    assert_eq!(
        laravel_ext["fillable"],
        serde_json::json!(["name", "email"])
    );
    assert_eq!(laravel_ext["hidden"], serde_json::json!(["secret_token"]));

    let has_can_edge = output.graph.edges().iter().any(|edge| {
        edge.from == "class:App\\Http\\Controllers\\AccountController"
            && edge.kind == EdgeKind::Custom("authorizes".to_string())
            && edge.label.as_deref() == Some("view-account")
            && edge.from_method.as_deref() == Some("show")
    });
    assert!(has_can_edge, "expected authorizes edge from $user->can");
}

#[test]
fn extracts_nested_routes_domain_resource_and_view() {
    let project = TempProject::new("routes");

    project.write(
        "routes/web.php",
        r#"<?php
use App\Http\Controllers\PhotoController;
use App\Http\Controllers\PostController;
use App\Http\Controllers\UserController;
use Illuminate\Support\Facades\Route;

Route::prefix('admin')
    ->middleware('auth')
    ->domain('admin.example.com')
    ->scopeBindings()
    ->group(function (): void {
        Route::get('/users', [UserController::class, 'index']);
    });

Route::resource('photos', PhotoController::class);
Route::apiResource('posts', PostController::class);
Route::view('/about', 'About');
"#,
    );

    let output = run_pipeline(&project.path, &[&LaravelAdapter], &[]).expect("pipeline succeeds");
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );

    let admin_route = output
        .graph
        .node("route:GET admin.example.com /admin/users")
        .expect("domain-prefixed admin route");
    assert_eq!(admin_route.layer, Layer::Route);
    let laravel_ext = admin_route
        .signals
        .extensions
        .get("laravel")
        .expect("laravel route signals");
    assert_eq!(laravel_ext["middleware"], serde_json::json!(["auth"]));
    assert_eq!(laravel_ext["scope_bindings"], serde_json::json!(true));

    // resource('photos', ...) includes create and edit.
    assert!(output.graph.node("route:GET /photos").is_some());
    assert!(output.graph.node("route:GET /photos/create").is_some());
    assert!(output.graph.node("route:POST /photos").is_some());
    assert!(output.graph.node("route:GET /photos/{photo}").is_some());
    assert!(output
        .graph
        .node("route:GET /photos/{photo}/edit")
        .is_some());
    assert!(output.graph.node("route:PUT /photos/{photo}").is_some());
    assert!(output.graph.node("route:PATCH /photos/{photo}").is_some());
    assert!(output.graph.node("route:DELETE /photos/{photo}").is_some());

    // apiResource('posts', ...) omits create and edit.
    assert!(output.graph.node("route:GET /posts").is_some());
    assert!(output.graph.node("route:GET /posts/create").is_none());
    assert!(output.graph.node("route:GET /posts/{post}/edit").is_none());
    assert!(output.graph.node("route:POST /posts").is_some());
    assert!(output.graph.node("route:DELETE /posts/{post}").is_some());

    // Route::view('/about', 'About') emits route node and page_render LinkRef.
    assert!(output.graph.node("route:GET /about").is_some());
    let has_view_ref = output.file_facts.iter().any(|fact| {
        fact.link_refs.iter().any(|link_ref| {
            link_ref.from_node_id == "route:GET /about"
                && link_ref.kind == "page_render"
                && link_ref.target == "About"
                && link_ref.metadata.get("framework").and_then(|v| v.as_str()) == Some("route_view")
        })
    });
    assert!(has_view_ref, "expected page_render LinkRef for Route::view");

    let has_route_action = output.graph.edges().iter().any(|edge| {
        edge.from == "route:GET admin.example.com /admin/users"
            && edge.to == "class:App\\Http\\Controllers\\UserController"
            && edge.kind == EdgeKind::RouteAction
            && edge.label.as_deref() == Some("index")
    });
    assert!(
        has_route_action,
        "expected RouteAction edge for admin route"
    );
}

#[test]
fn extracts_anonymous_migration_and_nested_foreign_keys() {
    let project = TempProject::new("migrations");

    project.write(
        "database/migrations/2026_01_01_000000_create_orders_table.php",
        r#"<?php
use App\Models\User;
use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration {
    public function up(): void {
        Schema::create('orders', function (Blueprint $table): void {
            $table->id();
            $table->foreign('customer_id')->references('id')->on('customers');
            $table->foreignId('product_id')->constrained();
            $table->foreignUuid('tenant_uuid');
            $table->foreignIdFor(User::class);
        });
    }
};
"#,
    );

    let output = run_pipeline(&project.path, &[&LaravelAdapter], &[]).expect("pipeline succeeds");
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );

    assert!(output.graph.node("table:orders").is_some());
    assert_eq!(
        output.graph.node("table:orders").expect("orders").layer,
        Layer::Table
    );

    let fk_edges: Vec<_> = output
        .graph
        .edges()
        .iter()
        .filter(|edge| edge.kind == EdgeKind::Custom("foreign_key".to_string()))
        .collect();

    assert!(
        fk_edges.iter().any(|edge| {
            edge.from == "table:orders"
                && edge.to == "table:customers"
                && edge.label.as_deref() == Some("customer_id")
                && edge.confidence == Confidence::Detected
        }),
        "expected detected FK orders -> customers, got: {fk_edges:?}"
    );
    assert!(
        fk_edges.iter().any(|edge| {
            edge.from == "table:orders"
                && edge.to == "table:products"
                && edge.label.as_deref() == Some("product_id")
                && edge.confidence == Confidence::Detected
        }),
        "expected detected FK orders -> products, got: {fk_edges:?}"
    );
    assert!(
        fk_edges.iter().any(|edge| {
            edge.from == "table:orders"
                && edge.to == "table:tenants"
                && edge.label.as_deref() == Some("tenant_uuid")
                && edge.confidence == Confidence::Inferred
        }),
        "expected inferred FK orders -> tenants, got: {fk_edges:?}"
    );
    assert!(
        fk_edges.iter().any(|edge| {
            edge.from == "table:orders"
                && edge.to == "table:users"
                && edge.label.as_deref() == Some("user_id")
                && edge.confidence == Confidence::Inferred
        }),
        "expected inferred FK orders -> users, got: {fk_edges:?}"
    );
}

#[test]
fn malformed_php_emits_diagnostic_warning_without_aborting_scan() {
    let project = TempProject::new("malformed");

    project.write(
        "app/Broken.php",
        r#"<?php
namespace App;

class Broken {
    public function oops( {
        return ;;;
"#,
    );

    project.write(
        "app/Healthy.php",
        r#"<?php
namespace App;

class Healthy {}
"#,
    );

    let output = run_pipeline(&project.path, &[&LaravelAdapter], &[]).expect("pipeline succeeds");

    assert!(
        output.graph.node("class:App\\Healthy").is_some(),
        "valid sibling file should still populate the graph"
    );
    assert!(
        output.diagnostics.iter().any(|diag| {
            diag.severity == DiagnosticSeverity::Warning
                && diag.adapter == "laravel"
                && diag.path.as_deref() == Some("app/Broken.php")
        }),
        "expected Warning diagnostic for app/Broken.php, got: {:?}",
        output.diagnostics
    );
}

#[test]
fn classifies_extended_laravel_layers() {
    let project = TempProject::new("extended-layers");

    let fixtures = [
        (
            "app/Http/Requests/StoreOrderRequest.php",
            "namespace App\\Http\\Requests;\nclass StoreOrderRequest {}",
            "class:App\\Http\\Requests\\StoreOrderRequest",
            Layer::Request,
        ),
        (
            "app/Http/Resources/OrderResource.php",
            "namespace App\\Http\\Resources;\nclass OrderResource {}",
            "class:App\\Http\\Resources\\OrderResource",
            Layer::Resource,
        ),
        (
            "app/Notifications/OrderShippedNotification.php",
            "namespace App\\Notifications;\nclass OrderShippedNotification {}",
            "class:App\\Notifications\\OrderShippedNotification",
            Layer::Notification,
        ),
        (
            "app/Mail/InvoiceMail.php",
            "namespace App\\Mail;\nclass InvoiceMail {}",
            "class:App\\Mail\\InvoiceMail",
            Layer::Mail,
        ),
        (
            "app/Rules/PositiveAmountRule.php",
            "namespace App\\Rules;\nclass PositiveAmountRule {}",
            "class:App\\Rules\\PositiveAmountRule",
            Layer::Rule,
        ),
        (
            "app/Casts/MoneyCast.php",
            "namespace App\\Casts;\nclass MoneyCast {}",
            "class:App\\Casts\\MoneyCast",
            Layer::Cast,
        ),
        (
            "app/Observers/OrderObserver.php",
            "namespace App\\Observers;\nclass OrderObserver {}",
            "class:App\\Observers\\OrderObserver",
            Layer::Observer,
        ),
        (
            "app/Providers/AppServiceProvider.php",
            "namespace App\\Providers;\nclass AppServiceProvider {}",
            "class:App\\Providers\\AppServiceProvider",
            Layer::Provider,
        ),
        (
            "app/Console/Commands/PruneOrdersCommand.php",
            "namespace App\\Console\\Commands;\nclass PruneOrdersCommand {}",
            "class:App\\Console\\Commands\\PruneOrdersCommand",
            Layer::Command,
        ),
        (
            "app/Repositories/OrderRepository.php",
            "namespace App\\Repositories;\nclass OrderRepository {}",
            "class:App\\Repositories\\OrderRepository",
            Layer::Repository,
        ),
        (
            "app/DTOs/OrderData.php",
            "namespace App\\DTOs;\nclass OrderData {}",
            "class:App\\DTOs\\OrderData",
            Layer::Dto,
        ),
        (
            "app/Enums/OrderStatus.php",
            "namespace App\\Enums;\nenum OrderStatus: string { case Pending = 'pending'; }",
            "class:App\\Enums\\OrderStatus",
            Layer::Enum,
        ),
        (
            "app/Traits/HasSlug.php",
            "namespace App\\Traits;\ntrait HasSlug {}",
            "class:App\\Traits\\HasSlug",
            Layer::Trait,
        ),
        (
            "database/seeders/OrderSeeder.php",
            "namespace Database\\Seeders;\nclass OrderSeeder {}",
            "class:Database\\Seeders\\OrderSeeder",
            Layer::Seeder,
        ),
        (
            "database/factories/OrderFactory.php",
            "namespace Database\\Factories;\nclass OrderFactory {}",
            "class:Database\\Factories\\OrderFactory",
            Layer::Factory,
        ),
    ];

    for (path, body, _, _) in &fixtures {
        project.write(path, &format!("<?php\n{body}\n"));
    }

    let output = run_pipeline(&project.path, &[&LaravelAdapter], &[]).expect("pipeline succeeds");
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        output.diagnostics
    );

    for (path, _, node_id, expected_layer) in &fixtures {
        let node = output
            .graph
            .node(node_id)
            .unwrap_or_else(|| panic!("missing node {node_id} for {path}"));
        assert_eq!(
            &node.layer, expected_layer,
            "unexpected layer for {node_id} ({path})"
        );
    }
}
