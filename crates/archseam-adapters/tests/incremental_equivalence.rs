use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use archseam_adapters::{
    scan_workspace, DiagnosticSeverity, ScanDiagnostic, WorkspaceScanOptions, WorkspaceScanResult,
};
use archseam_core::{ArchGraph, EdgeKind};
use serde_json::Value;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct TempWorkspace {
    root: PathBuf,
    repo: PathBuf,
}

impl TempWorkspace {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock drift")
            .as_nanos();
        let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "archseam-inc-eq-{prefix}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        let repo = root.join("repo");
        fs::create_dir_all(&repo).expect("create temp repo dir");
        Self { root, repo }
    }

    fn db_path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn write(&self, rel: &str, content: &str) {
        let target = self.repo.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::write(target, content).expect("write fixture file");
    }

    fn rename(&self, from_rel: &str, to_rel: &str) {
        let from = self.repo.join(from_rel);
        let to = self.repo.join(to_rel);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::rename(from, to).expect("rename fixture file");
    }

    fn remove(&self, rel: &str) {
        fs::remove_file(self.repo.join(rel)).expect("remove fixture file");
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn scan(repo: &Path, cache_path: PathBuf, no_scan: bool, force_full: bool) -> WorkspaceScanResult {
    scan_workspace(
        repo,
        &WorkspaceScanOptions {
            no_scan,
            force_full,
            cache_path: Some(cache_path),
        },
    )
    .expect("scan_workspace succeeds")
}

fn canonical_nodes(graph: &ArchGraph) -> Value {
    let mut nodes: Vec<_> = graph.nodes().cloned().collect();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));
    serde_json::to_value(nodes).expect("serialize canonical nodes")
}

fn canonical_edges(graph: &ArchGraph) -> Value {
    let mut edges = graph.edges().to_vec();
    edges.sort_by(|a, b| {
        (
            a.from.as_str(),
            a.to.as_str(),
            a.kind.as_str(),
            a.from_method.as_deref(),
            a.label.as_deref(),
            a.file.as_deref(),
            a.line,
        )
            .cmp(&(
                b.from.as_str(),
                b.to.as_str(),
                b.kind.as_str(),
                b.from_method.as_deref(),
                b.label.as_deref(),
                b.file.as_deref(),
                b.line,
            ))
    });
    serde_json::to_value(edges).expect("serialize canonical edges")
}

fn severity_rank(severity: DiagnosticSeverity) -> &'static str {
    match severity {
        DiagnosticSeverity::Warning => "warning",
        DiagnosticSeverity::Error => "error",
    }
}

fn canonical_diagnostics(diagnostics: &[ScanDiagnostic]) -> Value {
    let mut diags = diagnostics.to_vec();
    diags.sort_by(|a, b| {
        (
            a.adapter.as_str(),
            a.path.as_deref(),
            severity_rank(a.severity),
            a.message.as_str(),
        )
            .cmp(&(
                b.adapter.as_str(),
                b.path.as_deref(),
                severity_rank(b.severity),
                b.message.as_str(),
            ))
    });
    serde_json::to_value(diags).expect("serialize canonical diagnostics")
}

fn assert_scan_equivalent(incremental: &WorkspaceScanResult, fresh: &WorkspaceScanResult) {
    assert_eq!(
        canonical_nodes(&incremental.graph),
        canonical_nodes(&fresh.graph),
        "canonical nodes mismatch between incremental and fresh full scan"
    );
    assert_eq!(
        canonical_edges(&incremental.graph),
        canonical_edges(&fresh.graph),
        "canonical edges mismatch between incremental and fresh full scan"
    );
    assert_eq!(
        canonical_diagnostics(&incremental.diagnostics),
        canonical_diagnostics(&fresh.diagnostics),
        "canonical diagnostics mismatch between incremental and fresh full scan"
    );
}

#[test]
fn incremental_scan_matches_fresh_full_scan_across_edit_rename_and_delete() {
    let ws = TempWorkspace::new("edit-rename-delete");

    ws.write("artisan", "<?php // artisan stub\n");
    ws.write(
        "app/Models/Order.php",
        r#"<?php
namespace App\Models;

use Illuminate\Database\Eloquent\Model;

class Order extends Model
{
    protected $fillable = ['total'];
}
"#,
    );
    ws.write(
        "app/Services/BillingService.php",
        r#"<?php
namespace App\Services;

use App\Models\Order;

class BillingService
{
    public function charge(Order $order): void
    {
    }
}
"#,
    );
    ws.write(
        "app/Http/Controllers/OrderController.php",
        r#"<?php
namespace App\Http\Controllers;

use App\Models\Order;
use App\Services\BillingService;
use Inertia\Inertia;

class OrderController
{
    public function index(Order $order, BillingService $billing)
    {
        $billing->charge($order);
        return Inertia::render('Orders/Index');
    }
}
"#,
    );
    ws.write(
        "routes/web.php",
        r#"<?php
use App\Http\Controllers\OrderController;
use Illuminate\Support\Facades\Route;

Route::get('/orders', [OrderController::class, 'index']);
"#,
    );
    ws.write(
        "resources/js/Components/OrderCard.tsx",
        "export const OrderCard = ({ id }: { id: number }) => <article>{id}</article>;\n",
    );
    ws.write(
        "resources/js/Components/LegacyBadge.tsx",
        "export const LegacyBadge = () => <span>legacy</span>;\n",
    );
    ws.write(
        "resources/js/Pages/Orders/Index.tsx",
        r#"import { OrderCard } from '../../Components/OrderCard';
import { LegacyBadge } from '../../Components/LegacyBadge';

export default function Index() {
    return (
        <div>
            <OrderCard id={1} />
            <LegacyBadge />
        </div>
    );
}
"#,
    );

    let incremental_db = ws.db_path("incremental.db");
    let fresh_db = ws.db_path("fresh.db");

    // 1. Initial full scan into incremental.db
    let initial = scan(&ws.repo, incremental_db.clone(), false, false);
    assert!(!initial.from_cache);
    assert!(initial.updated_files > 0);
    assert_eq!(initial.reused_files, 0);

    // 2. No-change rescan into incremental.db
    let no_change = scan(&ws.repo, incremental_db.clone(), false, false);
    assert!(!no_change.from_cache);
    assert_eq!(no_change.updated_files, 0);
    assert_eq!(no_change.removed_files, 0);
    assert!(no_change.reused_files > 0);
    assert_eq!(no_change.reused_files, initial.updated_files);

    // 3. Mutate repo: edit controller, rename page, delete unused component
    ws.write(
        "app/Http/Controllers/OrderController.php",
        r#"<?php
namespace App\Http\Controllers;

use App\Models\Order;
use Inertia\Inertia;

class OrderController
{
    public function index(Order $order)
    {
        return Inertia::render('Orders/Show');
    }
}
"#,
    );
    ws.rename(
        "resources/js/Pages/Orders/Index.tsx",
        "resources/js/Pages/Orders/Show.tsx",
    );
    ws.remove("resources/js/Components/LegacyBadge.tsx");

    // 4. Incremental rescan after mutations
    let incremental = scan(&ws.repo, incremental_db.clone(), false, false);
    assert!(!incremental.from_cache);
    assert!(
        incremental.removed_files >= 2,
        "expected >= 2 removed files, got {}",
        incremental.removed_files
    );
    assert!(
        incremental.updated_files >= 2,
        "expected >= 2 updated files, got {}",
        incremental.updated_files
    );

    // 5. Fresh full scan into fresh.db
    let fresh = scan(&ws.repo, fresh_db, false, true);
    assert!(!fresh.from_cache);
    assert_eq!(fresh.reused_files, 0);
    assert_eq!(fresh.removed_files, 0);

    // 6. Canonical equality of nodes, edges, and diagnostics
    assert_scan_equivalent(&incremental, &fresh);

    // Sanity-check the mutated graph semantics as well
    assert!(incremental
        .graph
        .node("page:resources/js/Pages/Orders/Index.tsx")
        .is_none());
    assert!(incremental
        .graph
        .node("component:resources/js/Components/LegacyBadge.tsx")
        .is_none());
    assert!(incremental
        .graph
        .node("page:resources/js/Pages/Orders/Show.tsx")
        .is_some());

    let renders_show = incremental.graph.edges().iter().any(|edge| {
        edge.from == "class:App\\Http\\Controllers\\OrderController"
            && edge.to == "page:resources/js/Pages/Orders/Show.tsx"
            && edge.kind == EdgeKind::Custom("renders_page".to_string())
    });
    assert!(renders_show, "expected renders_page edge to Orders/Show");

    let still_links_billing = incremental.graph.edges().iter().any(|edge| {
        edge.from == "class:App\\Http\\Controllers\\OrderController"
            && edge.to == "class:App\\Services\\BillingService"
    });
    assert!(
        !still_links_billing,
        "expected OrderController -> BillingService edges to be removed"
    );
}

#[test]
fn incremental_scan_and_no_scan_reload_match_full_scan_with_diagnostics() {
    let ws = TempWorkspace::new("diagnostics-and-reload");

    ws.write("artisan", "<?php // artisan stub\n");
    ws.write(
        "app/Http/Controllers/OrderController.php",
        r#"<?php
namespace App\Http\Controllers;

use Inertia\Inertia;

class OrderController
{
    public function missing()
    {
        return Inertia::render('Orders/Missing');
    }
}
"#,
    );
    ws.write(
        "app/Models/Broken.php",
        "<?php\nnamespace App\\Models;\nclass Broken {\n    public function (\n}\n",
    );
    ws.write(
        "resources/js/Pages/Orders/Index.tsx",
        "export default function Index() { return <div />; }\n",
    );

    let incremental_db = ws.db_path("incremental.db");
    let fresh_db = ws.db_path("fresh.db");

    let initial = scan(&ws.repo, incremental_db.clone(), false, false);
    assert!(!initial.diagnostics.is_empty());

    // Fix Broken.php, delete Index.tsx, and keep unresolved Inertia render warning
    ws.write(
        "app/Models/Broken.php",
        "<?php\nnamespace App\\Models;\nclass Broken {}\n",
    );
    ws.remove("resources/js/Pages/Orders/Index.tsx");

    let incremental = scan(&ws.repo, incremental_db.clone(), false, false);
    assert_eq!(incremental.updated_files, 1);
    assert_eq!(incremental.removed_files, 1);
    assert_eq!(incremental.reused_files, 1);

    let fresh = scan(&ws.repo, fresh_db, false, true);
    assert_scan_equivalent(&incremental, &fresh);

    let reloaded = scan(&ws.repo, incremental_db, true, false);
    assert!(reloaded.from_cache);
    assert_scan_equivalent(&reloaded, &fresh);
}
