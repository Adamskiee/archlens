use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

static NEXT_FIXTURE_ID: AtomicU64 = AtomicU64::new(0);

struct TempFixture {
    root: PathBuf,
    repo: PathBuf,
    cache_home: PathBuf,
}

impl TempFixture {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock drift")
            .as_nanos();
        let seq = NEXT_FIXTURE_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "archlens-cli-smoke-{prefix}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        let repo = root.join("repo");
        let cache_home = root.join("cache");
        fs::create_dir_all(&repo).expect("create repo dir");
        fs::create_dir_all(&cache_home).expect("create cache dir");

        let fixture = Self {
            root,
            repo,
            cache_home,
        };
        fixture.populate_laravel_ts_app();
        fixture
    }

    fn write(&self, rel: &str, content: &str) {
        let target = self.repo.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::write(target, content).expect("write fixture file");
    }

    fn populate_laravel_ts_app(&self) {
        self.write("artisan", "<?php // artisan stub\n");
        self.write(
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
        self.write(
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
        self.write(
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
        self.write(
            "routes/web.php",
            r#"<?php
use App\Http\Controllers\OrderController;
use Illuminate\Support\Facades\Route;

Route::get('/orders', [OrderController::class, 'index']);
"#,
        );
        self.write(
            "resources/js/Components/OrderCard.tsx",
            "export const OrderCard = ({ id }: { id: number }) => <article>{id}</article>;\n",
        );
        self.write(
            "resources/js/Pages/Orders/Index.tsx",
            r#"import { OrderCard } from '../../Components/OrderCard';

export default function Index() {
    return <OrderCard id={1} />;
}
"#,
        );
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_archlens"))
            .args(args)
            .env("XDG_CACHE_HOME", &self.cache_home)
            .env("LOCALAPPDATA", &self.cache_home)
            .output()
            .expect("spawn archlens binary")
    }
}

impl Drop for TempFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn stdout_str(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("utf8 stdout")
}

fn stderr_str(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("utf8 stderr")
}

#[test]
fn version_flag_succeeds() {
    let expected = format!("archlens {}", env!("CARGO_PKG_VERSION"));
    for args in [vec!["version"], vec!["--version"], vec!["-V"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_archlens"))
            .args(&args)
            .output()
            .expect("spawn archlens binary");
        assert!(
            output.status.success(),
            "expected success for {:?}, stderr: {}",
            args,
            stderr_str(&output)
        );
        assert_eq!(stdout_str(&output).trim(), expected);
        assert!(stderr_str(&output).is_empty());
    }
}

#[test]
fn scan_summary_and_json_are_deterministic() {
    let fixture = TempFixture::new("scan-deterministic");
    let project = fixture.repo.to_str().expect("utf8 path");

    let summary_first = fixture.run(&["--project", project, "scan"]);
    assert!(
        summary_first.status.success(),
        "stderr: {}",
        stderr_str(&summary_first)
    );
    let summary_second = fixture.run(&["scan", "--project", project, "--format", "summary"]);
    assert!(
        summary_second.status.success(),
        "stderr: {}",
        stderr_str(&summary_second)
    );
    assert_eq!(stdout_str(&summary_first), stdout_str(&summary_second));
    assert!(stdout_str(&summary_first).contains("ArchLens scan summary"));
    assert!(stdout_str(&summary_first).contains("Total:"));

    let json_first = fixture.run(&["--project", project, "scan", "--format", "json"]);
    assert!(
        json_first.status.success(),
        "stderr: {}",
        stderr_str(&json_first)
    );
    let json_full = fixture.run(&["scan", "--full", "--format", "json", "--project", project]);
    assert!(
        json_full.status.success(),
        "stderr: {}",
        stderr_str(&json_full)
    );
    assert_eq!(stdout_str(&json_first), stdout_str(&json_full));

    let parsed: Value = serde_json::from_str(&stdout_str(&json_first)).expect("valid JSON stdout");
    let nodes = parsed["nodes"].as_array().expect("nodes array");
    let edges = parsed["edges"].as_array().expect("edges array");
    assert!(
        nodes
            .iter()
            .any(|node| node["id"] == "class:App\\Models\\Order"),
        "expected Order model node"
    );
    assert!(
        nodes
            .iter()
            .any(|node| node["id"] == "page:resources/js/Pages/Orders/Index.tsx"),
        "expected Inertia page node"
    );
    assert!(
        edges.iter().any(|edge| {
            edge["from"] == "class:App\\Http\\Controllers\\OrderController"
                && edge["to"] == "page:resources/js/Pages/Orders/Index.tsx"
                && edge["kind"] == "renders_page"
        }),
        "expected cross-adapter renders_page edge"
    );
}

#[test]
fn impact_feature_and_context_outputs() {
    let fixture = TempFixture::new("queries");
    let project = fixture.repo.to_str().expect("utf8 path");

    // Seed diagnostics via an unresolved Inertia page reference to ensure stdout stays clean.
    fixture.write(
        "app/Http/Controllers/MissingPageController.php",
        r#"<?php
namespace App\Http\Controllers;

use Inertia\Inertia;

class MissingPageController
{
    public function show()
    {
        return Inertia::render('Orders/DoesNotExist');
    }
}
"#,
    );

    let impact_text = fixture.run(&[
        "--project",
        project,
        "--depth",
        "3",
        "impact",
        "Models/Order",
    ]);
    assert!(
        impact_text.status.success(),
        "stderr: {}",
        stderr_str(&impact_text)
    );
    let impact_out = stdout_str(&impact_text);
    assert!(impact_out.contains("Target: Order"));
    assert!(impact_out.contains("BillingService"));
    assert!(impact_out.contains("OrderController"));
    assert!(impact_out.contains("GET /orders"));
    assert!(stderr_str(&impact_text).contains("[warning]"));

    let impact_json = fixture.run(&[
        "impact",
        "Models/Order",
        "--project",
        project,
        "--depth",
        "3",
        "--format",
        "json",
    ]);
    assert!(
        impact_json.status.success(),
        "stderr: {}",
        stderr_str(&impact_json)
    );
    let parsed_impact: Value =
        serde_json::from_str(&stdout_str(&impact_json)).expect("valid impact JSON");
    assert_eq!(parsed_impact["query"], "Models/Order");
    assert_eq!(parsed_impact["total_hits"].as_u64(), Some(3));
    assert!(stderr_str(&impact_json).contains("[warning]"));

    let feature_text = fixture.run(&["feature", "Orders", "--project", project, "--depth", "2"]);
    assert!(
        feature_text.status.success(),
        "stderr: {}",
        stderr_str(&feature_text)
    );
    let feature_out = stdout_str(&feature_text);
    assert!(feature_out.contains("Feature: Orders"));
    assert!(feature_out.contains("Index.tsx") || feature_out.contains("Orders/Index"));

    let feature_json = fixture.run(&[
        "--project",
        project,
        "feature",
        "Orders",
        "--format",
        "json",
        "--depth",
        "2",
    ]);
    assert!(
        feature_json.status.success(),
        "stderr: {}",
        stderr_str(&feature_json)
    );
    let parsed_feature: Value =
        serde_json::from_str(&stdout_str(&feature_json)).expect("valid feature JSON");
    assert_eq!(parsed_feature["feature"], "Orders");
    assert!(!parsed_feature["nodes"]
        .as_array()
        .expect("nodes array")
        .is_empty());

    let context_out = fixture.run(&[
        "--project",
        project,
        "--depth",
        "3",
        "context",
        "Models/Order",
        "--max-nodes",
        "1",
    ]);
    assert!(
        context_out.status.success(),
        "stderr: {}",
        stderr_str(&context_out)
    );
    let markdown = stdout_str(&context_out);
    assert!(markdown.contains("# Architecture Context Packet"));
    assert!(markdown.contains("## Target: `Order`"));
    assert!(markdown.contains("## Reverse Dependents"));
    assert!(markdown.contains("truncated 2 additional hit(s) (max_nodes=1)"));
}

#[test]
fn no_scan_fails_without_cache_and_succeeds_after_scan() {
    let fixture = TempFixture::new("no-scan");
    let project = fixture.repo.to_str().expect("utf8 path");

    let missing_cache = fixture.run(&["--project", project, "--no-scan", "impact", "Order"]);
    assert!(!missing_cache.status.success());
    assert_eq!(missing_cache.status.code(), Some(1));
    assert!(stdout_str(&missing_cache).is_empty());
    assert!(stderr_str(&missing_cache).contains("no cached graph found"));

    let scan = fixture.run(&["--project", project, "scan"]);
    assert!(scan.status.success(), "stderr: {}", stderr_str(&scan));

    let cached_impact = fixture.run(&["impact", "Order", "--no-scan", "--project", project]);
    assert!(
        cached_impact.status.success(),
        "stderr: {}",
        stderr_str(&cached_impact)
    );
    assert!(stdout_str(&cached_impact).contains("Target: Order"));

    let cached_scan = fixture.run(&["scan", "--no-scan", "--project", project]);
    assert!(
        cached_scan.status.success(),
        "stderr: {}",
        stderr_str(&cached_scan)
    );
    assert!(stderr_str(&cached_scan).contains("mode=cached"));
}

#[test]
fn unmatched_query_exits_nonzero() {
    let fixture = TempFixture::new("unmatched");
    let project = fixture.repo.to_str().expect("utf8 path");

    for args in [
        vec!["--project", project, "impact", "NonExistentSymbol"],
        vec!["--project", project, "feature", "NonExistentFeature"],
        vec!["--project", project, "context", "NonExistentSymbol"],
    ] {
        let output = fixture.run(&args);
        assert!(
            !output.status.success(),
            "expected non-zero exit for {:?}",
            args
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(stdout_str(&output).is_empty());
        assert!(stderr_str(&output).contains("Error:"));
    }
}

fn git_exec(repo: &std::path::Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn diff_formats_and_error_cleanup_on_real_git_repo() {
    let fixture = TempFixture::new("diff");
    let project = fixture.repo.to_str().expect("utf8 path");

    // Initialize repo with a base commit containing Order, BillingService, OrderController, route, and pages.
    git_exec(&fixture.repo, &["init", "-b", "main"]);
    git_exec(&fixture.repo, &["config", "user.email", "test@example.com"]);
    git_exec(&fixture.repo, &["config", "user.name", "Test User"]);
    git_exec(&fixture.repo, &["add", "."]);
    git_exec(&fixture.repo, &["commit", "-m", "base"]);

    // Reject option-like / invalid refs with non-zero exit code.
    let invalid_ref = fixture.run(&[
        "--project",
        project,
        "diff",
        "--base",
        "--invalid",
        "--format",
        "json",
    ]);
    assert!(!invalid_ref.status.success());
    assert_eq!(invalid_ref.status.code(), Some(1));
    assert!(stdout_str(&invalid_ref).is_empty());
    assert!(stderr_str(&invalid_ref).contains("invalid git ref"));

    // Modify BillingService (add a transaction signal -> modified node), add RefundService (added node),
    // and remove OrderCard component + its page import (removed node & edges).
    fixture.write(
        "app/Services/BillingService.php",
        r#"<?php
namespace App\Services;

use App\Models\Order;
use Illuminate\Support\Facades\DB;

class BillingService
{
    public function charge(Order $order): void
    {
        DB::transaction(function () use ($order) {
        });
    }
}
"#,
    );
    fixture.write(
        "app/Services/RefundService.php",
        r#"<?php
namespace App\Services;

use App\Models\Order;

class RefundService
{
    public function refund(Order $order): void
    {
    }
}
"#,
    );
    fs::remove_file(fixture.repo.join("resources/js/Components/OrderCard.tsx"))
        .expect("remove OrderCard.tsx");
    fixture.write(
        "resources/js/Pages/Orders/Index.tsx",
        "export default function Index() { return <div />; }\n",
    );

    let text_out = fixture.run(&["--project", project, "diff", "--base", "main", "--impact"]);
    assert!(
        text_out.status.success(),
        "stderr: {}",
        stderr_str(&text_out)
    );
    let text = stdout_str(&text_out);
    assert!(text.contains("Architecture Diff:"));
    assert!(text.contains("+ [service] class:App\\Services\\RefundService"));
    assert!(text.contains("- [component] component:resources/js/Components/OrderCard.tsx"));
    assert!(text.contains("~ [service] class:App\\Services\\BillingService"));
    assert!(text.contains("Impact:"));

    let md_out = fixture.run(&[
        "--project",
        project,
        "diff",
        "--base",
        "main",
        "--format",
        "markdown",
        "--impact",
    ]);
    assert!(md_out.status.success(), "stderr: {}", stderr_str(&md_out));
    let md = stdout_str(&md_out);
    assert!(md.contains("# Architecture Diff"));
    assert!(md.contains("## Added Nodes"));
    assert!(md.contains("## Removed Nodes"));
    assert!(md.contains("## Modified Nodes"));
    assert!(md.contains("## Impact"));

    let json_out = fixture.run(&[
        "--project",
        project,
        "diff",
        "--base",
        "main",
        "--format",
        "json",
        "--impact",
    ]);
    assert!(
        json_out.status.success(),
        "stderr: {}",
        stderr_str(&json_out)
    );
    let parsed: Value = serde_json::from_str(&stdout_str(&json_out)).expect("valid diff JSON");
    assert!(parsed["summary"]["added_nodes"].as_u64().unwrap() >= 1);
    assert!(parsed["summary"]["removed_nodes"].as_u64().unwrap() >= 1);
    assert!(parsed["summary"]["modified_nodes"].as_u64().unwrap() >= 1);
    assert!(parsed["summary"]["added_edges"].as_u64().unwrap() >= 1);
    assert!(parsed["summary"]["removed_edges"].as_u64().unwrap() >= 1);
    assert!(parsed["impact"].is_object());

    // Confirm no temporary worktrees were left behind.
    let worktrees = git_exec(&fixture.repo, &["worktree", "list", "--porcelain"]);
    assert_eq!(
        worktrees.matches("worktree ").count(),
        1,
        "expected only main worktree, got:\n{worktrees}"
    );

    // Trigger an error on a nonexistent commit and verify no worktree leaks.
    let bad_commit = fixture.run(&["--project", project, "diff", "--base", "does-not-exist"]);
    assert!(!bad_commit.status.success());
    let worktrees_after_err = git_exec(&fixture.repo, &["worktree", "list", "--porcelain"]);
    assert_eq!(
        worktrees_after_err.matches("worktree ").count(),
        1,
        "expected only main worktree after error, got:\n{worktrees_after_err}"
    );
}
