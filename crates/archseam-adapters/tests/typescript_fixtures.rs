use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use archseam_adapters::{
    run_pipeline, DiagnosticSeverity, InertiaPageLinker, LaravelAdapter, TypeScriptAdapter,
};
use archseam_core::{Confidence, EdgeKind, Layer};
use serde_json::json;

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
            "archseam-ts-{prefix}-{}-{nanos}",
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
fn extracts_ts_tsx_jsx_and_vue_imports_without_phantom_nodes() {
    let project = TempProject::new("imports");
    project.write("package.json", r#"{ "name": "fixture" }"#);

    project.write(
        "resources/js/pages/Users/Index.tsx",
        r#"import React from 'react';
import { Button } from '@/components/Button';
import { formatName } from '../../lib/format';
import { Missing } from './DoesNotExist';

export default function Index() {
    return <Button label={formatName('Ada')} />;
}
"#,
    );

    project.write(
        "resources/js/pages/Billing/Show.jsx",
        r#"import { formatName } from '../../lib/format';

export default function Show() {
    return <div>{formatName('Billing')}</div>;
}
"#,
    );

    project.write(
        "resources/js/components/Button/index.tsx",
        "export const Button = ({ label }: { label: string }) => <button>{label}</button>;\n",
    );

    project.write(
        "resources/js/lib/format.ts",
        "export const formatName = (name: string) => name.trim();\n",
    );

    project.write(
        "resources/js/pages/Settings/Profile.vue",
        r#"<template>
  <section>Profile</section>
</template>
<script setup lang="ts">
import { Button } from '@/components/Button';
import { formatName } from '../../lib/format';
const title = formatName('Profile');
</script>
"#,
    );

    let output = run_pipeline(&project.path, &[&TypeScriptAdapter], &[]).expect("pipeline");

    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert_eq!(output.graph.node_count(), 5);

    assert!(output
        .graph
        .node("page:resources/js/pages/Users/Index.tsx")
        .is_some());
    assert!(output
        .graph
        .node("page:resources/js/pages/Billing/Show.jsx")
        .is_some());
    assert!(output
        .graph
        .node("component:resources/js/components/Button/index.tsx")
        .is_some());
    assert!(output
        .graph
        .node("module:resources/js/lib/format.ts")
        .is_some());
    assert!(output
        .graph
        .node("page:resources/js/pages/Settings/Profile.vue")
        .is_some());

    let import_edges: Vec<_> = output
        .graph
        .edges()
        .iter()
        .filter(|edge| edge.kind == EdgeKind::Imports)
        .collect();
    assert_eq!(import_edges.len(), 5);

    // No phantom nodes for external packages (`react`) or unresolved relative imports.
    assert!(output
        .graph
        .nodes()
        .all(|node| !node.id.contains("react") && !node.id.contains("DoesNotExist")));

    // Verify Vue script block line numbers are offset to match original file lines.
    let vue_button_edge = import_edges
        .iter()
        .find(|edge| {
            edge.from == "page:resources/js/pages/Settings/Profile.vue"
                && edge.to == "component:resources/js/components/Button/index.tsx"
        })
        .expect("vue button import edge");
    assert_eq!(vue_button_edge.line, Some(5));

    let vue_format_edge = import_edges
        .iter()
        .find(|edge| {
            edge.from == "page:resources/js/pages/Settings/Profile.vue"
                && edge.to == "module:resources/js/lib/format.ts"
        })
        .expect("vue format import edge");
    assert_eq!(vue_format_edge.line, Some(6));
}

#[test]
fn extracts_frontend_route_and_visit_references() {
    let project = TempProject::new("route-refs");
    project.write("package.json", r#"{ "name": "fixture" }"#);

    project.write(
        "resources/js/pages/Users/Index.tsx",
        r#"import { router } from '@inertiajs/react';

export default function Index() {
    const url = route('users.index');
    const go = () => router.visit('/users');
    return <a href={url} onClick={go}>Users</a>;
}
"#,
    );

    let output = run_pipeline(&project.path, &[&TypeScriptAdapter], &[]).expect("pipeline");

    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    let fact = output
        .file_facts
        .iter()
        .find(|f| f.path == "resources/js/pages/Users/Index.tsx")
        .expect("users index facts");

    let route_refs: Vec<_> = fact
        .link_refs
        .iter()
        .filter(|r| r.kind == "frontend_route_ref")
        .collect();
    assert_eq!(route_refs.len(), 2);

    let named = route_refs
        .iter()
        .find(|r| r.target == "users.index")
        .expect("route() ref");
    assert_eq!(named.metadata.get("call"), Some(&json!("route")));

    let visit = route_refs
        .iter()
        .find(|r| r.target == "/users")
        .expect("router.visit() ref");
    assert_eq!(visit.metadata.get("call"), Some(&json!("visit")));
}

#[test]
fn links_laravel_page_renders_across_tsx_jsx_and_vue_pages() {
    let project = TempProject::new("inertia-link");
    project.write("artisan", "<?php // artisan stub\n");
    project.write("package.json", r#"{ "name": "fixture" }"#);

    project.write(
        "app/Http/Controllers/PageController.php",
        r#"<?php
namespace App\Http\Controllers;

use Inertia\Inertia;

class PageController {
    public function users() {
        return Inertia::render('Users/Index');
    }

    public function billing() {
        return Inertia::render('Billing/Show');
    }

    public function profile() {
        return Inertia::render('settings/profile');
    }
}
"#,
    );

    project.write(
        "resources/js/Pages/Users/Index.tsx",
        "export default function Index() { return <div />; }\n",
    );
    project.write(
        "resources/js/Pages/Billing/Show.jsx",
        "export default function Show() { return <div />; }\n",
    );
    project.write(
        "resources/js/Pages/Settings/Profile.vue",
        "<template><div /></template>\n<script setup lang=\"ts\">\nexport {};\n</script>\n",
    );

    let output = run_pipeline(
        &project.path,
        &[&LaravelAdapter, &TypeScriptAdapter],
        &[&InertiaPageLinker],
    )
    .expect("pipeline");

    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);

    let render_edges: Vec<_> = output
        .graph
        .edges()
        .iter()
        .filter(|edge| edge.kind == EdgeKind::Custom("renders_page".to_string()))
        .collect();
    assert_eq!(render_edges.len(), 3);

    let users_edge = render_edges
        .iter()
        .find(|e| e.to == "page:resources/js/Pages/Users/Index.tsx")
        .expect("users edge");
    assert_eq!(
        users_edge.from,
        "class:App\\Http\\Controllers\\PageController"
    );
    assert_eq!(users_edge.confidence, Confidence::Detected);
    assert_eq!(users_edge.from_method.as_deref(), Some("users"));
    assert_eq!(users_edge.label.as_deref(), Some("Users/Index"));

    let billing_edge = render_edges
        .iter()
        .find(|e| e.to == "page:resources/js/Pages/Billing/Show.jsx")
        .expect("billing edge");
    assert_eq!(billing_edge.confidence, Confidence::Detected);
    assert_eq!(billing_edge.from_method.as_deref(), Some("billing"));
    assert_eq!(billing_edge.label.as_deref(), Some("Billing/Show"));

    let profile_edge = render_edges
        .iter()
        .find(|e| e.to == "page:resources/js/Pages/Settings/Profile.vue")
        .expect("profile edge");
    assert_eq!(profile_edge.confidence, Confidence::Inferred);
    assert_eq!(profile_edge.from_method.as_deref(), Some("profile"));
    assert_eq!(profile_edge.label.as_deref(), Some("settings/profile"));

    // Verify backend and frontend node metadata stayed intact (linker never overwrites nodes).
    let controller = output
        .graph
        .node("class:App\\Http\\Controllers\\PageController")
        .expect("controller node");
    assert_eq!(controller.layer, Layer::Controller);
    assert_eq!(
        controller.file.as_deref(),
        Some("app/Http/Controllers/PageController.php")
    );

    let vue_page = output
        .graph
        .node("page:resources/js/Pages/Settings/Profile.vue")
        .expect("vue page node");
    assert_eq!(vue_page.layer, Layer::Page);
    assert_eq!(
        vue_page.file.as_deref(),
        Some("resources/js/Pages/Settings/Profile.vue")
    );
}

#[test]
fn warns_on_unresolved_inertia_page_and_stays_quiet_for_blade() {
    let project = TempProject::new("unresolved-pages");
    project.write("artisan", "<?php // artisan stub\n");
    project.write("package.json", r#"{ "name": "fixture" }"#);

    project.write(
        "app/Http/Controllers/MixedController.php",
        r#"<?php
namespace App\Http\Controllers;

use Inertia\Inertia;

class MixedController {
    public function missing() {
        return Inertia::render('Missing/Page');
    }

    public function welcome() {
        return view('emails.welcome');
    }
}
"#,
    );

    project.write(
        "routes/web.php",
        r#"<?php
use Illuminate\Support\Facades\Route;

Route::view('/about', 'marketing.about');
"#,
    );

    let output = run_pipeline(
        &project.path,
        &[&LaravelAdapter, &TypeScriptAdapter],
        &[&InertiaPageLinker],
    )
    .expect("pipeline");

    let linker_warnings: Vec<_> = output
        .diagnostics
        .iter()
        .filter(|d| d.adapter == "inertia-page-linker")
        .collect();
    assert_eq!(linker_warnings.len(), 1, "{:?}", linker_warnings);
    assert_eq!(linker_warnings[0].severity, DiagnosticSeverity::Warning);
    assert!(linker_warnings[0].message.contains("Missing/Page"));
    assert_eq!(
        linker_warnings[0].path.as_deref(),
        Some("app/Http/Controllers/MixedController.php")
    );
}

#[test]
fn resolves_tsconfig_paths_and_base_url_with_jsonc() {
    let project = TempProject::new("tsconfig-paths");
    project.write(
        "tsconfig.json",
        r#"{
  // Path aliases with comments and trailing commas
  "compilerOptions": {
    "baseUrl": "./src", /* base */
    "paths": {
      "@ui/*": ["components/*",],
      "@lib/*": ["lib/*",],
    },
  },
}
"#,
    );
    project.write(
        "src/app/page.tsx",
        r#"import { Button } from '@ui/Button';
import { format } from '@lib/format';
import { helper } from 'shared/helper';
export default function Page() { return <Button title={format(helper())} />; }
"#,
    );
    project.write(
        "src/components/Button.tsx",
        "export const Button = ({ title }: { title: string }) => <button>{title}</button>;\n",
    );
    project.write(
        "src/lib/format.ts",
        "export const format = (s: string) => s.trim();\n",
    );
    project.write(
        "src/shared/helper.ts",
        "export const helper = () => 'ok';\n",
    );

    let output = run_pipeline(&project.path, &[&TypeScriptAdapter], &[]).expect("pipeline");
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);

    let targets: Vec<&str> = output
        .graph
        .edges()
        .iter()
        .filter(|e| e.from == "component:src/app/page.tsx" && e.kind == EdgeKind::Imports)
        .map(|e| e.to.as_str())
        .collect();
    assert_eq!(targets.len(), 3, "got: {targets:?}");
    assert!(targets.contains(&"component:src/components/Button.tsx"));
    assert!(targets.contains(&"module:src/lib/format.ts"));
    assert!(targets.contains(&"module:src/shared/helper.ts"));
}

#[test]
fn discovers_nextjs_app_directory_and_resolves_barrel_reexports() {
    let project = TempProject::new("nextjs-barrel");
    project.write("package.json", r#"{ "name": "nextjs-fixture" }"#);
    project.write(
        "app/dashboard/page.tsx",
        r#"import { Card, type CardProps } from '../components';
export default function DashboardPage(props: CardProps) { return <Card {...props} />; }
"#,
    );
    project.write(
        "app/components/index.ts",
        r#"export { Card } from './Card';
export * from './utils';
export type { CardProps } from './types';
"#,
    );
    project.write(
        "app/components/Card.tsx",
        "export const Card = () => <div />;\n",
    );
    project.write(
        "app/components/utils.ts",
        "export const cn = (...s: string[]) => s.join(' ');\n",
    );
    project.write(
        "app/components/types.ts",
        "export interface CardProps { title: string; }\n",
    );

    let output = run_pipeline(&project.path, &[&TypeScriptAdapter], &[]).expect("pipeline");
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);

    assert!(output
        .graph
        .node("component:app/dashboard/page.tsx")
        .is_some());
    assert!(output
        .graph
        .node("module:app/components/index.ts")
        .is_some());

    let barrel_targets: Vec<&str> = output
        .graph
        .edges()
        .iter()
        .filter(|e| e.from == "module:app/components/index.ts" && e.kind == EdgeKind::Imports)
        .map(|e| e.to.as_str())
        .collect();
    assert_eq!(barrel_targets.len(), 3, "got: {barrel_targets:?}");
    assert!(barrel_targets.contains(&"component:app/components/Card.tsx"));
    assert!(barrel_targets.contains(&"module:app/components/utils.ts"));
    assert!(barrel_targets.contains(&"module:app/components/types.ts"));
}

#[test]
fn classifies_extended_typescript_layers_and_preserves_id_prefixes() {
    let project = TempProject::new("extended-ts-layers");
    project.write("package.json", r#"{ "name": "fixture" }"#);

    let fixtures = [
        (
            "src/hooks/useOrders.ts",
            "export function useOrders() { return []; }\n",
            "module:src/hooks/useOrders.ts",
            Layer::Hook,
        ),
        (
            "src/stores/cart.store.ts",
            "export const cartStore = {};\n",
            "module:src/stores/cart.store.ts",
            Layer::Store,
        ),
        (
            "src/services/orderService.ts",
            "export const fetchOrders = async () => [];\n",
            "module:src/services/orderService.ts",
            Layer::Service,
        ),
        (
            "src/api/orders.ts",
            "export const getOrders = async () => [];\n",
            "module:src/api/orders.ts",
            Layer::Api,
        ),
        (
            "src/utils/format.ts",
            "export const formatPrice = (n: number) => String(n);\n",
            "module:src/utils/format.ts",
            Layer::Util,
        ),
        (
            "src/types/order.ts",
            "export interface Order { id: string; }\n",
            "module:src/types/order.ts",
            Layer::Type,
        ),
        (
            "src/schemas/order.schema.ts",
            "export const orderSchema = {};\n",
            "module:src/schemas/order.schema.ts",
            Layer::Schema,
        ),
        (
            "src/contexts/ThemeContext.tsx",
            "export const ThemeContext = () => null;\n",
            "component:src/contexts/ThemeContext.tsx",
            Layer::Context,
        ),
        (
            "src/layouts/AppLayout.tsx",
            "export const AppLayout = () => null;\n",
            "component:src/layouts/AppLayout.tsx",
            Layer::Layout,
        ),
        (
            "src/middleware.ts",
            "export function middleware() {}\n",
            "module:src/middleware.ts",
            Layer::Middleware,
        ),
        (
            "src/vite.config.ts",
            "export default {};\n",
            "module:src/vite.config.ts",
            Layer::Config,
        ),
        (
            "src/utils/format.test.ts",
            "export const testCase = true;\n",
            "module:src/utils/format.test.ts",
            Layer::Test,
        ),
    ];

    for (path, body, _, _) in &fixtures {
        project.write(path, body);
    }

    let output = run_pipeline(&project.path, &[&TypeScriptAdapter], &[]).expect("pipeline");
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);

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
