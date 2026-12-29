use std::collections::BTreeMap;

use archseam_core::{Confidence, Edge, EdgeKind, Layer, LinkRef, Node, RuntimeSignals};
use serde_json::{json, Value};
use tree_sitter::Node as TsNode;

use crate::laravel::php::{
    call_arguments, extract_namespace_and_imports, parse_php, resolve_fqcn, strip_class_const,
    unquote_php_string,
};
use crate::{FileFacts, FileInput, ScanError};

const ADAPTER_NAME: &str = "laravel";
const ROUTE_FACADE_FQCN: &str = "Illuminate\\Support\\Facades\\Route";

const HTTP_VERBS: &[&str] = &["get", "post", "put", "patch", "delete", "options", "any"];

#[derive(Debug, Clone, Default)]
struct RouteGroupContext {
    prefix: Vec<String>,
    domain: Option<String>,
    middleware: Vec<String>,
    controller: Option<String>,
    scope_bindings: bool,
    name_prefix: Vec<String>,
}

struct ChainCall<'a> {
    method: String,
    args: Vec<TsNode<'a>>,
    line: u32,
}

struct RouteExtractState<'a> {
    file: &'a FileInput,
    source: &'a [u8],
    namespace: Option<String>,
    imports: BTreeMap<String, String>,
    group_stack: Vec<RouteGroupContext>,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    link_refs: Vec<LinkRef>,
}

/// Extracts route nodes, route-to-controller action edges, and `Route::view` page-render refs
/// from a Laravel route definition file using static Tree-sitter analysis.
pub(crate) fn extract_routes(file: &FileInput) -> Result<FileFacts, ScanError> {
    let (tree, diagnostics) = parse_php(&file.path, &file.content)?;
    let source = file.content.as_bytes();
    let root = tree.root_node();
    let (namespace, imports) = extract_namespace_and_imports(root, source);

    let mut state = RouteExtractState {
        file,
        source,
        namespace,
        imports,
        group_stack: vec![RouteGroupContext::default()],
        nodes: Vec::new(),
        edges: Vec::new(),
        link_refs: Vec::new(),
    };

    visit_node(&mut state, root);

    Ok(FileFacts {
        adapter: ADAPTER_NAME.to_string(),
        path: file.path.clone(),
        content_hash: file.content_hash.clone(),
        nodes: state.nodes,
        edges: state.edges,
        link_refs: state.link_refs,
        diagnostics,
        symbols: Vec::new(),
    })
}

fn visit_node(state: &mut RouteExtractState<'_>, node: TsNode<'_>) {
    match node.kind() {
        "member_call_expression" | "nullsafe_member_call_expression" | "scoped_call_expression" => {
            if let Some((root_scope, calls)) = flatten_route_chain(node, state.source) {
                if is_route_facade(
                    root_scope,
                    state.source,
                    state.namespace.as_deref(),
                    &state.imports,
                ) {
                    handle_route_chain(state, &calls);
                    return;
                }
            }
            visit_children(state, node);
        }
        _ => visit_children(state, node),
    }
}

fn visit_children(state: &mut RouteExtractState<'_>, node: TsNode<'_>) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit_node(state, child);
    }
}

fn flatten_route_chain<'a>(
    node: TsNode<'a>,
    source: &[u8],
) -> Option<(TsNode<'a>, Vec<ChainCall<'a>>)> {
    let mut calls = Vec::new();
    let mut current = node;

    loop {
        match current.kind() {
            "member_call_expression" | "nullsafe_member_call_expression" => {
                let name_node = current.child_by_field_name("name")?;
                let method = node_text(name_node, source).trim().to_string();
                let args = call_arguments(current);
                let line = current.start_position().row as u32 + 1;
                calls.push(ChainCall { method, args, line });
                current = current.child_by_field_name("object")?;
            }
            "scoped_call_expression" => {
                let name_node = current.child_by_field_name("name")?;
                let method = node_text(name_node, source).trim().to_string();
                let args = call_arguments(current);
                let line = current.start_position().row as u32 + 1;
                calls.push(ChainCall { method, args, line });
                let scope = current.child_by_field_name("scope")?;
                calls.reverse();
                return Some((scope, calls));
            }
            _ => return None,
        }
    }
}

fn is_route_facade(
    scope: TsNode<'_>,
    source: &[u8],
    namespace: Option<&str>,
    imports: &BTreeMap<String, String>,
) -> bool {
    if !matches!(scope.kind(), "name" | "qualified_name") {
        return false;
    }
    let raw = node_text(scope, source).trim();
    resolve_fqcn(raw, namespace, imports) == ROUTE_FACADE_FQCN
}

fn handle_route_chain(state: &mut RouteExtractState<'_>, calls: &[ChainCall<'_>]) {
    let Some(last) = calls.last() else {
        return;
    };

    if last.method == "group" {
        if let Some(closure) = find_group_closure(&last.args) {
            let mut next_ctx = state.group_stack.last().cloned().unwrap_or_default();
            for call in &calls[..calls.len() - 1] {
                apply_group_modifier(&mut next_ctx, call, state);
            }
            state.group_stack.push(next_ctx);
            if let Some(body) = closure.child_by_field_name("body") {
                visit_node(state, body);
            }
            state.group_stack.pop();
        }
        return;
    }

    let mut ctx = state.group_stack.last().cloned().unwrap_or_default();
    let mut reg_index = None;

    for (idx, call) in calls.iter().enumerate() {
        let lower = call.method.to_ascii_lowercase();
        if is_registration_method(&lower) {
            reg_index = Some(idx);
        } else {
            apply_group_modifier(&mut ctx, call, state);
        }
    }

    let Some(idx) = reg_index else {
        return;
    };

    let reg = &calls[idx];
    let lower = reg.method.to_ascii_lowercase();

    if HTTP_VERBS.contains(&lower.as_str()) {
        emit_verb_route(state, &ctx, &lower, &reg.args, reg.line);
    } else if lower == "match" {
        emit_match_routes(state, &ctx, &reg.args, reg.line);
    } else if lower == "resource" {
        emit_resource_routes(state, &ctx, &reg.args, reg.line, false);
    } else if lower == "apiresource" {
        emit_resource_routes(state, &ctx, &reg.args, reg.line, true);
    } else if lower == "view" {
        emit_view_route(state, &ctx, &reg.args, reg.line);
    }
}

fn is_registration_method(lower: &str) -> bool {
    HTTP_VERBS.contains(&lower) || matches!(lower, "match" | "resource" | "apiresource" | "view")
}

fn find_group_closure<'a>(args: &[TsNode<'a>]) -> Option<TsNode<'a>> {
    args.iter()
        .copied()
        .find(|arg| matches!(arg.kind(), "anonymous_function" | "arrow_function"))
}

fn apply_group_modifier(
    ctx: &mut RouteGroupContext,
    call: &ChainCall<'_>,
    state: &RouteExtractState<'_>,
) {
    match call.method.as_str() {
        "prefix" => {
            if let Some(arg) = call.args.first() {
                if let Some(val) = unquote_php_string(node_text(*arg, state.source)) {
                    let trimmed = val.trim_matches('/');
                    if !trimmed.is_empty() {
                        ctx.prefix.push(trimmed.to_string());
                    }
                }
            }
        }
        "domain" => {
            if let Some(arg) = call.args.first() {
                if let Some(val) = unquote_php_string(node_text(*arg, state.source)) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        ctx.domain = Some(trimmed.to_string());
                    }
                }
            }
        }
        "middleware" => {
            if let Some(arg) = call.args.first() {
                let items = extract_string_or_array(*arg, state.source);
                for item in items {
                    if !item.is_empty() && !ctx.middleware.contains(&item) {
                        ctx.middleware.push(item);
                    }
                }
            }
        }
        "controller" => {
            if let Some(arg) = call.args.first() {
                if let Some(raw_class) = strip_class_const(node_text(*arg, state.source)) {
                    let fqcn = resolve_fqcn(raw_class, state.namespace.as_deref(), &state.imports);
                    ctx.controller = Some(fqcn);
                }
            }
        }
        "scopeBindings" => {
            ctx.scope_bindings = true;
        }
        "withoutScopedBindings" => {
            ctx.scope_bindings = false;
        }
        "name" => {
            if let Some(arg) = call.args.first() {
                if let Some(val) = unquote_php_string(node_text(*arg, state.source)) {
                    if !val.is_empty() {
                        ctx.name_prefix.push(val);
                    }
                }
            }
        }
        _ => {}
    }
}

fn emit_verb_route(
    state: &mut RouteExtractState<'_>,
    ctx: &RouteGroupContext,
    method: &str,
    args: &[TsNode<'_>],
    line: u32,
) {
    let Some(uri_raw) = args
        .first()
        .and_then(|a| unquote_php_string(node_text(*a, state.source)))
    else {
        return;
    };

    let full_uri = join_uri(&ctx.prefix, &uri_raw);
    let node_id = push_route_node(state, ctx, method, &full_uri, line);

    if let Some(action_arg) = args.get(1) {
        if let Some((controller_fqcn, action_method)) =
            resolve_controller_action(*action_arg, ctx, state)
        {
            push_route_action_edge(state, node_id, controller_fqcn, action_method, line);
        }
    }
}

fn emit_match_routes(
    state: &mut RouteExtractState<'_>,
    ctx: &RouteGroupContext,
    args: &[TsNode<'_>],
    line: u32,
) {
    let Some(methods_arg) = args.first() else {
        return;
    };
    let methods = extract_string_or_array(*methods_arg, state.source);
    let Some(uri_raw) = args
        .get(1)
        .and_then(|a| unquote_php_string(node_text(*a, state.source)))
    else {
        return;
    };

    let full_uri = join_uri(&ctx.prefix, &uri_raw);
    let resolved_action = args
        .get(2)
        .and_then(|action_arg| resolve_controller_action(*action_arg, ctx, state));

    for method in methods {
        if method.trim().is_empty() {
            continue;
        }
        let node_id = push_route_node(state, ctx, &method, &full_uri, line);
        if let Some((ref controller_fqcn, ref action_method)) = resolved_action {
            push_route_action_edge(
                state,
                node_id,
                controller_fqcn.clone(),
                action_method.clone(),
                line,
            );
        }
    }
}

fn emit_resource_routes(
    state: &mut RouteExtractState<'_>,
    ctx: &RouteGroupContext,
    args: &[TsNode<'_>],
    line: u32,
    api_only: bool,
) {
    let Some(resource_raw) = args
        .first()
        .and_then(|a| unquote_php_string(node_text(*a, state.source)))
    else {
        return;
    };
    let Some(controller_arg) = args.get(1) else {
        return;
    };
    let Some(controller_raw) = strip_class_const(node_text(*controller_arg, state.source)) else {
        return;
    };
    let controller_fqcn = resolve_fqcn(controller_raw, state.namespace.as_deref(), &state.imports);

    let trimmed = resource_raw.trim_matches('/');
    let param = singularize(trimmed.rsplit('/').next().unwrap_or(trimmed));
    let base_uri = join_uri(&ctx.prefix, trimmed);
    let item_uri = if base_uri == "/" {
        format!("/{{{param}}}")
    } else {
        format!("{base_uri}/{{{param}}}")
    };

    let mut entries: Vec<(&str, String, &str)> = vec![("GET", base_uri.clone(), "index")];
    if !api_only {
        let create_uri = if base_uri == "/" {
            "/create".to_string()
        } else {
            format!("{base_uri}/create")
        };
        entries.push(("GET", create_uri, "create"));
    }
    entries.push(("POST", base_uri, "store"));
    entries.push(("GET", item_uri.clone(), "show"));
    if !api_only {
        entries.push(("GET", format!("{item_uri}/edit"), "edit"));
    }
    entries.push(("PUT", item_uri.clone(), "update"));
    entries.push(("PATCH", item_uri.clone(), "update"));
    entries.push(("DELETE", item_uri, "destroy"));

    for (method, uri, action) in entries {
        let node_id = push_route_node(state, ctx, method, &uri, line);
        push_route_action_edge(
            state,
            node_id,
            controller_fqcn.clone(),
            action.to_string(),
            line,
        );
    }
}

fn emit_view_route(
    state: &mut RouteExtractState<'_>,
    ctx: &RouteGroupContext,
    args: &[TsNode<'_>],
    line: u32,
) {
    let Some(uri_raw) = args
        .first()
        .and_then(|a| unquote_php_string(node_text(*a, state.source)))
    else {
        return;
    };
    let full_uri = join_uri(&ctx.prefix, &uri_raw);
    let node_id = push_route_node(state, ctx, "GET", &full_uri, line);

    if let Some(target) = args
        .get(1)
        .and_then(|a| unquote_php_string(node_text(*a, state.source)))
    {
        let mut metadata = BTreeMap::new();
        metadata.insert("framework".to_string(), json!("route_view"));
        metadata.insert("line".to_string(), json!(line));
        state.link_refs.push(LinkRef {
            from_node_id: node_id,
            kind: "page_render".to_string(),
            target,
            metadata,
        });
    }
}

fn push_route_node(
    state: &mut RouteExtractState<'_>,
    ctx: &RouteGroupContext,
    method: &str,
    uri: &str,
    line: u32,
) -> String {
    let id = route_id(method, ctx.domain.as_deref(), uri);
    let label = id.strip_prefix("route:").unwrap_or(&id).to_string();
    let mut signals = RuntimeSignals::default();

    if !ctx.middleware.is_empty() || ctx.scope_bindings {
        let ext = signals.extensions.entry("laravel".to_string()).or_default();
        if !ctx.middleware.is_empty() {
            ext.insert(
                "middleware".to_string(),
                Value::Array(ctx.middleware.iter().cloned().map(Value::String).collect()),
            );
        }
        if ctx.scope_bindings {
            ext.insert("scope_bindings".to_string(), Value::Bool(true));
        }
    }

    state.nodes.push(Node {
        id: id.clone(),
        label,
        layer: Layer::Route,
        domain: None,
        file: Some(state.file.path.clone()),
        line: Some(line),
        signals,
        symbols: Vec::new(),
    });

    id
}

fn push_route_action_edge(
    state: &mut RouteExtractState<'_>,
    route_node_id: String,
    controller_fqcn: String,
    action_method: String,
    line: u32,
) {
    state.edges.push(Edge {
        from: route_node_id,
        to: format!("class:{controller_fqcn}"),
        kind: EdgeKind::RouteAction,
        confidence: Confidence::Detected,
        label: Some(action_method),
        from_method: None,
        file: Some(state.file.path.clone()),
        line: Some(line),
    });
}

fn resolve_controller_action(
    action_node: TsNode<'_>,
    ctx: &RouteGroupContext,
    state: &RouteExtractState<'_>,
) -> Option<(String, String)> {
    let raw_text = node_text(action_node, state.source);

    // [UserController::class, 'store']
    if action_node.kind() == "array_creation_expression" {
        let elements = array_elements(action_node);
        let controller_raw = elements
            .first()
            .and_then(|e| strip_class_const(node_text(*e, state.source)))?;
        let action_method = elements
            .get(1)
            .and_then(|e| unquote_php_string(node_text(*e, state.source)))?;
        let fqcn = resolve_fqcn(controller_raw, state.namespace.as_deref(), &state.imports);
        return Some((fqcn, action_method));
    }

    // Invokable controller: UserController::class
    if let Some(controller_raw) = strip_class_const(raw_text) {
        let fqcn = resolve_fqcn(controller_raw, state.namespace.as_deref(), &state.imports);
        return Some((fqcn, "__invoke".to_string()));
    }

    // String action: 'App\Http\Controllers\UserController@store' or 'store' with group controller
    if let Some(action_str) = unquote_php_string(raw_text) {
        if let Some((controller_part, method_part)) = action_str.split_once('@') {
            if !controller_part.is_empty() && !method_part.is_empty() {
                let fqcn =
                    resolve_fqcn(controller_part, state.namespace.as_deref(), &state.imports);
                return Some((fqcn, method_part.to_string()));
            }
        } else if let Some(ref controller_fqcn) = ctx.controller {
            if !action_str.is_empty() {
                return Some((controller_fqcn.clone(), action_str));
            }
        }
    }

    None
}

fn join_uri(prefix: &[String], uri: &str) -> String {
    let mut segments = Vec::new();
    for part in prefix {
        for seg in part.split('/') {
            if !seg.is_empty() {
                segments.push(seg);
            }
        }
    }
    for seg in uri.split('/') {
        if !seg.is_empty() {
            segments.push(seg);
        }
    }
    if segments.is_empty() {
        "/".to_string()
    } else {
        format!("/{}", segments.join("/"))
    }
}

fn route_id(method: &str, domain: Option<&str>, uri: &str) -> String {
    match domain {
        Some(d) => format!("route:{} {d} {uri}", method.to_uppercase()),
        None => format!("route:{} {uri}", method.to_uppercase()),
    }
}

fn singularize(segment: &str) -> String {
    if segment.len() > 1 && segment.ends_with('s') {
        segment[..segment.len() - 1].to_string()
    } else {
        segment.to_string()
    }
}

fn array_elements<'a>(array_node: TsNode<'a>) -> Vec<TsNode<'a>> {
    let mut out = Vec::new();
    let mut cursor = array_node.walk();
    for child in array_node.children(&mut cursor) {
        if child.kind() == "array_element_initializer" {
            let mut inner = child.walk();
            if let Some(val) = child.named_children(&mut inner).last() {
                out.push(val);
            }
        }
    }
    out
}

fn extract_string_or_array(node: TsNode<'_>, source: &[u8]) -> Vec<String> {
    if node.kind() == "array_creation_expression" {
        array_elements(node)
            .into_iter()
            .filter_map(|elem| unquote_php_string(node_text(elem, source)))
            .collect()
    } else if let Some(single) = unquote_php_string(node_text(node, source)) {
        vec![single]
    } else {
        Vec::new()
    }
}

fn node_text<'a>(node: TsNode<'_>, source: &'a [u8]) -> &'a str {
    node.utf8_text(source).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(content: &str) -> FileInput {
        FileInput {
            path: "routes/web.php".to_string(),
            content: content.to_string(),
            content_hash: "test-hash".to_string(),
        }
    }

    #[test]
    fn extracts_nested_groups_domain_middleware_and_scope_bindings() {
        let src = r#"<?php
use App\Http\Controllers\Admin\UserController;
use Illuminate\Support\Facades\Route;

Route::prefix('admin')
    ->middleware(['auth', 'verified'])
    ->domain('admin.example.com')
    ->scopeBindings()
    ->group(function () {
        Route::prefix('v1')
            ->name('v1.')
            ->controller(UserController::class)
            ->group(function () {
                Route::get('users', 'index');
                Route::post('users/{user}', [UserController::class, 'update']);
            });

        Route::withoutScopedBindings()->group(fn () => Route::delete('users/{user}', [UserController::class, 'destroy']));
    });
"#;
        let facts = extract_routes(&file(src)).expect("extract routes");
        assert!(facts.diagnostics.is_empty());

        let get_users = facts
            .nodes
            .iter()
            .find(|n| n.id == "route:GET admin.example.com /admin/v1/users")
            .expect("GET users route");
        assert_eq!(get_users.layer, Layer::Route);
        assert_eq!(get_users.file.as_deref(), Some("routes/web.php"));
        assert_eq!(get_users.line, Some(14));
        let ext = get_users
            .signals
            .extensions
            .get("laravel")
            .expect("laravel extension");
        assert_eq!(ext.get("middleware"), Some(&json!(["auth", "verified"])));
        assert_eq!(ext.get("scope_bindings"), Some(&json!(true)));

        let get_edge = facts
            .edges
            .iter()
            .find(|e| e.from == "route:GET admin.example.com /admin/v1/users")
            .expect("GET edge");
        assert_eq!(
            get_edge.to,
            "class:App\\Http\\Controllers\\Admin\\UserController"
        );
        assert_eq!(get_edge.kind, EdgeKind::RouteAction);
        assert_eq!(get_edge.label.as_deref(), Some("index"));

        let delete_users = facts
            .nodes
            .iter()
            .find(|n| n.id == "route:DELETE admin.example.com /admin/users/{user}")
            .expect("DELETE users route");
        let del_ext = delete_users
            .signals
            .extensions
            .get("laravel")
            .expect("laravel extension on delete");
        assert_eq!(del_ext.get("scope_bindings"), None);
        assert_eq!(
            del_ext.get("middleware"),
            Some(&json!(["auth", "verified"]))
        );
    }

    #[test]
    fn extracts_resource_and_api_resource_routes() {
        let src = r#"<?php
use App\Http\Controllers\PhotoController;
use App\Http\Controllers\CommentController;
use Illuminate\Support\Facades\Route;

Route::resource('photos', PhotoController::class);
Route::apiResource('comments', CommentController::class);
"#;
        let facts = extract_routes(&file(src)).expect("extract routes");
        let photo_ids: Vec<&str> = facts
            .nodes
            .iter()
            .filter(|n| n.id.contains("/photos"))
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(
            photo_ids,
            vec![
                "route:GET /photos",
                "route:GET /photos/create",
                "route:POST /photos",
                "route:GET /photos/{photo}",
                "route:GET /photos/{photo}/edit",
                "route:PUT /photos/{photo}",
                "route:PATCH /photos/{photo}",
                "route:DELETE /photos/{photo}",
            ]
        );

        let comment_ids: Vec<&str> = facts
            .nodes
            .iter()
            .filter(|n| n.id.contains("/comments"))
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(
            comment_ids,
            vec![
                "route:GET /comments",
                "route:POST /comments",
                "route:GET /comments/{comment}",
                "route:PUT /comments/{comment}",
                "route:PATCH /comments/{comment}",
                "route:DELETE /comments/{comment}",
            ]
        );

        let store_edge = facts
            .edges
            .iter()
            .find(|e| e.from == "route:POST /photos")
            .expect("store edge");
        assert_eq!(
            store_edge.to,
            "class:App\\Http\\Controllers\\PhotoController"
        );
        assert_eq!(store_edge.label.as_deref(), Some("store"));
    }

    #[test]
    fn extracts_route_view_as_page_render_link_ref() {
        let src = r#"<?php
use Illuminate\Support\Facades\Route;

Route::view('/about', 'About');
"#;
        let facts = extract_routes(&file(src)).expect("extract routes");
        assert_eq!(facts.nodes.len(), 1);
        assert_eq!(facts.nodes[0].id, "route:GET /about");
        assert_eq!(facts.link_refs.len(), 1);
        assert_eq!(facts.link_refs[0].from_node_id, "route:GET /about");
        assert_eq!(facts.link_refs[0].kind, "page_render");
        assert_eq!(facts.link_refs[0].target, "About");
        assert_eq!(
            facts.link_refs[0].metadata.get("framework"),
            Some(&json!("route_view"))
        );
        assert_eq!(facts.link_refs[0].metadata.get("line"), Some(&json!(4)));
    }

    #[test]
    fn shadowing_route_import_is_not_treated_as_laravel_facade() {
        let src = r#"<?php
use App\Models\Route;

Route::get('/shadowed', 'IndexController@index');
"#;
        let facts = extract_routes(&file(src)).expect("extract routes");
        assert!(facts.nodes.is_empty());
        assert!(facts.edges.is_empty());
    }

    #[test]
    fn extracts_match_invokable_and_string_controller_actions() {
        let src = r#"<?php
use App\Http\Controllers\ContactController;
use App\Http\Controllers\UserController;
use Illuminate\Support\Facades\Route;

Route::match(['get', 'post'], '/contact', [ContactController::class, 'submit']);
Route::get('/profile', UserController::class);
Route::get('/legacy', 'App\Http\Controllers\LegacyController@show');
"#;
        let facts = extract_routes(&file(src)).expect("extract routes");
        assert!(facts.diagnostics.is_empty());

        let route_ids: Vec<&str> = facts.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(
            route_ids,
            vec![
                "route:GET /contact",
                "route:POST /contact",
                "route:GET /profile",
                "route:GET /legacy",
            ]
        );

        let get_contact = facts
            .edges
            .iter()
            .find(|e| e.from == "route:GET /contact")
            .expect("GET contact edge");
        assert_eq!(
            get_contact.to,
            "class:App\\Http\\Controllers\\ContactController"
        );
        assert_eq!(get_contact.label.as_deref(), Some("submit"));

        let post_contact = facts
            .edges
            .iter()
            .find(|e| e.from == "route:POST /contact")
            .expect("POST contact edge");
        assert_eq!(
            post_contact.to,
            "class:App\\Http\\Controllers\\ContactController"
        );
        assert_eq!(post_contact.label.as_deref(), Some("submit"));

        let profile = facts
            .edges
            .iter()
            .find(|e| e.from == "route:GET /profile")
            .expect("profile edge");
        assert_eq!(profile.to, "class:App\\Http\\Controllers\\UserController");
        assert_eq!(profile.label.as_deref(), Some("__invoke"));

        let legacy = facts
            .edges
            .iter()
            .find(|e| e.from == "route:GET /legacy")
            .expect("legacy edge");
        assert_eq!(legacy.to, "class:App\\Http\\Controllers\\LegacyController");
        assert_eq!(legacy.label.as_deref(), Some("show"));
    }
}
