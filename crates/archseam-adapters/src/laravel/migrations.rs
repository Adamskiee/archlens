use std::collections::{BTreeMap, BTreeSet};

use archseam_core::{Confidence, Edge, EdgeKind, Layer, Node, RuntimeSignals};
use tree_sitter::Node as TsNode;

use crate::laravel::php::{
    call_arguments, extract_namespace_and_imports, parse_php, resolve_fqcn, strip_class_const,
    unquote_php_string,
};
use crate::{FileFacts, FileInput, ScanError};

const ADAPTER_NAME: &str = "laravel";
const SCHEMA_FACADE_FQCN: &str = "Illuminate\\Support\\Facades\\Schema";

struct ChainCall<'a> {
    method: String,
    args: Vec<TsNode<'a>>,
    line: u32,
}

struct MigrationExtractState<'a> {
    file: &'a FileInput,
    source: &'a [u8],
    namespace: Option<String>,
    imports: BTreeMap<String, String>,
    /// Active `(table_name, closure_node_id)` stack so nested `Schema::*` closures never leak.
    table_stack: Vec<(String, usize)>,
    seen_tables: BTreeSet<String>,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
}

/// Extracts database table nodes and foreign key edges from a Laravel migration file.
pub(crate) fn extract_migrations(file: &FileInput) -> Result<FileFacts, ScanError> {
    let (tree, diagnostics) = parse_php(&file.path, &file.content)?;
    let source = file.content.as_bytes();
    let root = tree.root_node();
    let (namespace, imports) = extract_namespace_and_imports(root, source);

    let mut state = MigrationExtractState {
        file,
        source,
        namespace,
        imports,
        table_stack: Vec::new(),
        seen_tables: BTreeSet::new(),
        nodes: Vec::new(),
        edges: Vec::new(),
    };

    visit_node(&mut state, root);

    Ok(FileFacts {
        adapter: ADAPTER_NAME.to_string(),
        path: file.path.clone(),
        content_hash: file.content_hash.clone(),
        nodes: state.nodes,
        edges: state.edges,
        link_refs: Vec::new(),
        diagnostics,
        symbols: Vec::new(),
    })
}

fn visit_node(state: &mut MigrationExtractState<'_>, node: TsNode<'_>) {
    match node.kind() {
        "scoped_call_expression" => {
            if handle_schema_call(state, node) {
                return;
            }
            visit_children(state, node);
        }
        "member_call_expression" | "nullsafe_member_call_expression" => {
            if !state.table_stack.is_empty() {
                let calls = flatten_member_chain(node, state.source);
                handle_blueprint_chain(state, &calls);
                // Recurse only into argument subtrees so nested `Schema::*` calls are still visited.
                for call in &calls {
                    for arg in &call.args {
                        visit_node(state, *arg);
                    }
                }
                return;
            }
            visit_children(state, node);
        }
        _ => visit_children(state, node),
    }
}

fn visit_children(state: &mut MigrationExtractState<'_>, node: TsNode<'_>) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit_node(state, child);
    }
}

fn handle_schema_call(state: &mut MigrationExtractState<'_>, node: TsNode<'_>) -> bool {
    let Some(scope) = node.child_by_field_name("scope") else {
        return false;
    };
    if !is_schema_facade(
        scope,
        state.source,
        state.namespace.as_deref(),
        &state.imports,
    ) {
        return false;
    }

    let Some(name_node) = node.child_by_field_name("name") else {
        return false;
    };
    let method = node_text(name_node, state.source).trim();
    if !matches!(method, "create" | "table") {
        return false;
    }

    let args = call_arguments(node);
    let Some(table_name) = args
        .first()
        .and_then(|arg| unquote_php_string(node_text(*arg, state.source)))
        .filter(|name| !name.is_empty())
    else {
        return false;
    };

    let line = node.start_position().row as u32 + 1;
    let node_id = format!("table:{table_name}");
    if state.seen_tables.insert(node_id.clone()) {
        state.nodes.push(Node {
            id: node_id,
            label: table_name.clone(),
            layer: Layer::Table,
            domain: None,
            file: Some(state.file.path.clone()),
            line: Some(line),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
    }

    if let Some(closure) = find_closure_arg(&args) {
        let closure_id = closure.id();
        state.table_stack.push((table_name, closure_id));
        if let Some(body) = closure.child_by_field_name("body") {
            visit_node(state, body);
        }
        if state
            .table_stack
            .last()
            .is_some_and(|(_, id)| *id == closure_id)
        {
            state.table_stack.pop();
        }
    }

    true
}

fn is_schema_facade(
    scope: TsNode<'_>,
    source: &[u8],
    namespace: Option<&str>,
    imports: &BTreeMap<String, String>,
) -> bool {
    if !matches!(scope.kind(), "name" | "qualified_name") {
        return false;
    }
    let raw = node_text(scope, source).trim();
    resolve_fqcn(raw, namespace, imports) == SCHEMA_FACADE_FQCN
}

fn find_closure_arg<'a>(args: &[TsNode<'a>]) -> Option<TsNode<'a>> {
    args.iter()
        .copied()
        .find(|arg| matches!(arg.kind(), "anonymous_function" | "arrow_function"))
}

fn flatten_member_chain<'a>(node: TsNode<'a>, source: &[u8]) -> Vec<ChainCall<'a>> {
    let mut calls = Vec::new();
    let mut current = node;

    while matches!(
        current.kind(),
        "member_call_expression" | "nullsafe_member_call_expression"
    ) {
        let Some(name_node) = current.child_by_field_name("name") else {
            break;
        };
        let method = node_text(name_node, source).trim().to_string();
        let args = call_arguments(current);
        let line = current.start_position().row as u32 + 1;
        calls.push(ChainCall { method, args, line });

        let Some(object) = current.child_by_field_name("object") else {
            break;
        };
        current = object;
    }

    calls.reverse();
    calls
}

fn handle_blueprint_chain(state: &mut MigrationExtractState<'_>, calls: &[ChainCall<'_>]) {
    let Some((current_table, _)) = state.table_stack.last().cloned() else {
        return;
    };

    let Some(first) = calls.first() else {
        return;
    };

    match first.method.as_str() {
        "foreign" => {
            let Some(column) = first_string_arg(&first.args, state.source) else {
                return;
            };
            let Some(target) = calls
                .iter()
                .find(|call| call.method == "on")
                .and_then(|call| first_string_arg(&call.args, state.source))
            else {
                return;
            };
            push_fk_edge(
                state,
                &current_table,
                &target,
                column,
                Confidence::Detected,
                first.line,
            );
        }
        "foreignId" | "foreignUuid" | "foreignUlid" => {
            let Some(column) = first_string_arg(&first.args, state.source) else {
                return;
            };
            let (target, confidence) =
                resolve_constrained_target(&calls[1..], state.source, || {
                    infer_table_from_column(&column)
                });
            push_fk_edge(
                state,
                &current_table,
                &target,
                column,
                confidence,
                first.line,
            );
        }
        "foreignIdFor" => {
            let Some(model_arg) = first.args.first() else {
                return;
            };
            let Some(model_short) = extract_model_short_name(
                *model_arg,
                state.source,
                state.namespace.as_deref(),
                &state.imports,
            ) else {
                return;
            };
            let snake = to_snake_case(&model_short);
            let column = first
                .args
                .get(1)
                .and_then(|arg| unquote_php_string(node_text(*arg, state.source)))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("{snake}_id"));
            let (target, confidence) =
                resolve_constrained_target(&calls[1..], state.source, || pluralize(&snake));
            push_fk_edge(
                state,
                &current_table,
                &target,
                column,
                confidence,
                first.line,
            );
        }
        _ => {}
    }
}

fn resolve_constrained_target<F>(
    rest: &[ChainCall<'_>],
    source: &[u8],
    default_target: F,
) -> (String, Confidence)
where
    F: FnOnce() -> String,
{
    if let Some(constrained) = rest.iter().find(|call| call.method == "constrained") {
        let explicit = constrained
            .args
            .first()
            .and_then(|arg| unquote_php_string(node_text(*arg, source)))
            .filter(|s| !s.is_empty());
        let target = explicit.unwrap_or_else(default_target);
        (target, Confidence::Detected)
    } else {
        (default_target(), Confidence::Inferred)
    }
}

fn extract_model_short_name(
    arg: TsNode<'_>,
    source: &[u8],
    namespace: Option<&str>,
    imports: &BTreeMap<String, String>,
) -> Option<String> {
    let raw = node_text(arg, source);
    let class_ref = strip_class_const(raw)
        .map(str::to_string)
        .or_else(|| unquote_php_string(raw))?;
    if class_ref.is_empty() {
        return None;
    }
    let fqcn = resolve_fqcn(&class_ref, namespace, imports);
    let short = fqcn.rsplit('\\').next().unwrap_or(&fqcn);
    if short.is_empty() {
        None
    } else {
        Some(short.to_string())
    }
}

fn push_fk_edge(
    state: &mut MigrationExtractState<'_>,
    from_table: &str,
    to_table: &str,
    column: String,
    confidence: Confidence,
    line: u32,
) {
    state.edges.push(Edge {
        from: format!("table:{from_table}"),
        to: format!("table:{to_table}"),
        kind: EdgeKind::Custom("foreign_key".to_string()),
        confidence,
        label: Some(column),
        from_method: None,
        file: Some(state.file.path.clone()),
        line: Some(line),
    });
}

fn infer_table_from_column(column: &str) -> String {
    let base = column
        .strip_suffix("_id")
        .or_else(|| column.strip_suffix("_uuid"))
        .or_else(|| column.strip_suffix("_ulid"))
        .unwrap_or(column);
    pluralize(base)
}

fn to_snake_case(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 4);
    for (i, ch) in chars.iter().enumerate() {
        if ch.is_uppercase() {
            if i > 0 {
                let prev = chars[i - 1];
                let next_is_lower = chars.get(i + 1).is_some_and(|c| c.is_lowercase());
                if prev.is_lowercase()
                    || prev.is_ascii_digit()
                    || (prev.is_uppercase() && next_is_lower)
                {
                    out.push('_');
                }
            }
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        } else {
            out.push(*ch);
        }
    }
    out
}

fn pluralize(word: &str) -> String {
    if word.is_empty() {
        return String::new();
    }
    if let Some(stem) = word.strip_suffix('y') {
        let prev_is_vowel = stem
            .chars()
            .last()
            .is_some_and(|c| matches!(c.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'));
        if !prev_is_vowel {
            return format!("{stem}ies");
        }
    }
    if word.ends_with('s')
        || word.ends_with('x')
        || word.ends_with('z')
        || word.ends_with("ch")
        || word.ends_with("sh")
    {
        return format!("{word}es");
    }
    format!("{word}s")
}

fn first_string_arg(args: &[TsNode<'_>], source: &[u8]) -> Option<String> {
    args.first()
        .and_then(|arg| unquote_php_string(node_text(*arg, source)))
        .filter(|s| !s.is_empty())
}

fn node_text<'a>(node: TsNode<'_>, source: &'a [u8]) -> &'a str {
    node.utf8_text(source).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_input(path: &str, content: &str) -> FileInput {
        FileInput {
            path: path.to_string(),
            content: content.to_string(),
            content_hash: "test-hash".to_string(),
        }
    }

    #[test]
    fn extracts_anonymous_migration_tables_and_all_fk_forms() {
        let source = r#"<?php

use App\Models\Category;
use App\Models\OrderItem;
use App\Models\User;
use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('orders', function (Blueprint $table) {
            $table->id();
            $table->foreign('customer_id')->references('id')->on('customers');
            $table->foreignId('team_id')->constrained();
            $table->foreignId('account_id')->constrained('accounts');
            $table->foreignId('workspace_id');
            $table->foreignUuid('tenant_uuid')->constrained();
            $table->foreignUuid('region_uuid');
            $table->foreignUlid('batch_ulid')->constrained();
            $table->foreignUlid('job_ulid');
            $table->foreignIdFor(User::class)->constrained();
            $table->foreignIdFor(OrderItem::class);
            $table->foreignIdFor(Category::class, 'primary_category_id')->constrained('categories');
        });
    }
};
"#;

        let facts = extract_migrations(&file_input(
            "database/migrations/2026_01_01_000000_create_orders_table.php",
            source,
        ))
        .expect("migration extraction should succeed");

        assert!(facts.diagnostics.is_empty());
        assert_eq!(facts.nodes.len(), 1);
        assert_eq!(facts.nodes[0].id, "table:orders");
        assert_eq!(facts.nodes[0].label, "orders");
        assert_eq!(facts.nodes[0].layer, Layer::Table);
        assert_eq!(
            facts.nodes[0].file.as_deref(),
            Some("database/migrations/2026_01_01_000000_create_orders_table.php")
        );
        assert_eq!(facts.nodes[0].line, Some(14));

        let summary: Vec<(&str, &str, Option<&str>, Confidence)> = facts
            .edges
            .iter()
            .map(|e| {
                (
                    e.from.as_str(),
                    e.to.as_str(),
                    e.label.as_deref(),
                    e.confidence,
                )
            })
            .collect();

        assert_eq!(
            summary,
            vec![
                (
                    "table:orders",
                    "table:customers",
                    Some("customer_id"),
                    Confidence::Detected
                ),
                (
                    "table:orders",
                    "table:teams",
                    Some("team_id"),
                    Confidence::Detected
                ),
                (
                    "table:orders",
                    "table:accounts",
                    Some("account_id"),
                    Confidence::Detected
                ),
                (
                    "table:orders",
                    "table:workspaces",
                    Some("workspace_id"),
                    Confidence::Inferred
                ),
                (
                    "table:orders",
                    "table:tenants",
                    Some("tenant_uuid"),
                    Confidence::Detected
                ),
                (
                    "table:orders",
                    "table:regions",
                    Some("region_uuid"),
                    Confidence::Inferred
                ),
                (
                    "table:orders",
                    "table:batches",
                    Some("batch_ulid"),
                    Confidence::Detected
                ),
                (
                    "table:orders",
                    "table:jobs",
                    Some("job_ulid"),
                    Confidence::Inferred
                ),
                (
                    "table:orders",
                    "table:users",
                    Some("user_id"),
                    Confidence::Detected
                ),
                (
                    "table:orders",
                    "table:order_items",
                    Some("order_item_id"),
                    Confidence::Inferred
                ),
                (
                    "table:orders",
                    "table:categories",
                    Some("primary_category_id"),
                    Confidence::Detected
                ),
            ]
        );

        assert!(facts
            .edges
            .iter()
            .all(|e| e.kind == EdgeKind::Custom("foreign_key".to_string())));
    }

    #[test]
    fn handles_nested_schema_create_and_table_closures_with_stack() {
        let source = r#"<?php

use Illuminate\Support\Facades\Schema;
use Illuminate\Database\Schema\Blueprint;

Schema::create('orders', function (Blueprint $table) {
    $table->foreignId('user_id')->constrained();
    Schema::table('order_items', function (Blueprint $nested) {
        $nested->foreign('product_id')->references('id')->on('products');
    });
    $table->foreignId('billing_address_id')->constrained('addresses');
});
"#;

        let facts = extract_migrations(&file_input(
            "database/migrations/2026_01_02_000000_nested.php",
            source,
        ))
        .expect("nested migration extraction should succeed");

        let table_ids: Vec<&str> = facts.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(table_ids, vec!["table:orders", "table:order_items"]);

        let fks: Vec<(&str, &str, Option<&str>)> = facts
            .edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str(), e.label.as_deref()))
            .collect();

        assert_eq!(
            fks,
            vec![
                ("table:orders", "table:users", Some("user_id")),
                ("table:order_items", "table:products", Some("product_id")),
                (
                    "table:orders",
                    "table:addresses",
                    Some("billing_address_id")
                ),
            ]
        );
    }

    #[test]
    fn deduplicates_table_node_when_create_and_table_reference_same_name() {
        let source = r#"<?php

use Illuminate\Support\Facades\Schema;
use Illuminate\Database\Schema\Blueprint;

Schema::create('invoices', function (Blueprint $table) {
    $table->id();
});

Schema::table('invoices', function (Blueprint $table) {
    $table->foreignId('order_id')->constrained();
});
"#;

        let facts = extract_migrations(&file_input(
            "database/migrations/2026_01_03_000000_invoices.php",
            source,
        ))
        .expect("migration extraction should succeed");

        assert_eq!(facts.nodes.len(), 1);
        assert_eq!(facts.nodes[0].id, "table:invoices");
        assert_eq!(facts.edges.len(), 1);
        assert_eq!(facts.edges[0].from, "table:invoices");
        assert_eq!(facts.edges[0].to, "table:orders");
    }

    #[test]
    fn handles_helper_snake_case_and_pluralization() {
        assert_eq!(to_snake_case("OrderItem"), "order_item");
        assert_eq!(to_snake_case("APIKey"), "api_key");
        assert_eq!(to_snake_case("User"), "user");
        assert_eq!(pluralize("category"), "categories");
        assert_eq!(pluralize("status"), "statuses");
        assert_eq!(pluralize("batch"), "batches");
        assert_eq!(pluralize("order_item"), "order_items");
        assert_eq!(pluralize("day"), "days");
    }

    #[test]
    fn shadowing_schema_import_is_not_treated_as_laravel_facade() {
        let source = r#"<?php
use App\Models\Schema;
use Illuminate\Database\Schema\Blueprint;

Schema::create('shadowed', function (Blueprint $table) {
    $table->id();
});
"#;
        let facts = extract_migrations(&file_input(
            "database/migrations/2026_01_04_000000_shadowed.php",
            source,
        ))
        .expect("shadowed migration extraction should succeed");
        assert!(facts.nodes.is_empty());
        assert!(facts.edges.is_empty());
    }

    #[test]
    fn extracts_foreign_keys_with_inline_comments_in_arguments() {
        let source = r#"<?php
use App\Models\User;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

Schema::create('comments', function (Blueprint $table) {
    $table->foreignId(/* col */ 'user_id')->constrained();
    $table->foreignIdFor(/* model */ User::class, /* custom */ 'author_id')->constrained('users');
});
"#;
        let facts = extract_migrations(&file_input(
            "database/migrations/2026_01_05_000000_comments.php",
            source,
        ))
        .expect("commented migration extraction should succeed");

        assert_eq!(facts.nodes.len(), 1);
        assert_eq!(facts.nodes[0].id, "table:comments");

        let fks: Vec<(&str, &str, Option<&str>)> = facts
            .edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str(), e.label.as_deref()))
            .collect();
        assert_eq!(
            fks,
            vec![
                ("table:comments", "table:users", Some("user_id")),
                ("table:comments", "table:users", Some("author_id")),
            ]
        );
    }
}
