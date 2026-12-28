use std::collections::BTreeMap;

use archlens_core::{DiagnosticSeverity, LinkRef, ScanDiagnostic};
use serde_json::Value;
use tree_sitter::{Node as TsNode, Parser};

use super::ADAPTER_NAME;
use crate::ScanError;

/// Tree-sitter TypeScript grammar dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TsDialect {
    TypeScript,
    Tsx,
}

/// Parses a TypeScript/TSX/JS/JSX source slice and extracts import and frontend route references.
///
/// Line numbers in emitted `LinkRef` metadata and syntax warning diagnostics are 1-based and
/// shifted by `line_offset` so embedded `.vue` `<script>` blocks report original file lines.
pub(crate) fn extract_script(
    path: &str,
    source: &str,
    from_node_id: &str,
    dialect: TsDialect,
    line_offset: u32,
) -> Result<(Vec<LinkRef>, Vec<ScanDiagnostic>), ScanError> {
    let mut parser = Parser::new();
    let language = match dialect {
        TsDialect::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        TsDialect::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
    };
    parser
        .set_language(&language)
        .map_err(|err| ScanError::Parse {
            adapter: ADAPTER_NAME.to_string(),
            path: path.to_string(),
            message: format!("failed to load tree-sitter grammar: {err}"),
        })?;

    let tree = parser.parse(source, None).ok_or_else(|| ScanError::Parse {
        adapter: ADAPTER_NAME.to_string(),
        path: path.to_string(),
        message: "tree-sitter failed to produce a parse tree".to_string(),
    })?;

    let mut diagnostics = Vec::new();
    let root = tree.root_node();
    if root.has_error() {
        let message = match first_error_line(root) {
            Some(line) => format!("syntax error near line {}", line + line_offset),
            None => "syntax error while parsing TypeScript".to_string(),
        };
        diagnostics.push(ScanDiagnostic {
            severity: DiagnosticSeverity::Warning,
            adapter: ADAPTER_NAME.to_string(),
            path: Some(path.to_string()),
            message,
        });
    }

    let mut link_refs = Vec::new();
    let bytes = source.as_bytes();
    let mut stack = vec![root];

    while let Some(node) = stack.pop() {
        match node.kind() {
            "import_statement" | "export_statement" => {
                if let Some(source_node) = node.child_by_field_name("source") {
                    if let Some(target) = extract_string_literal(source_node, bytes) {
                        let line = node_line(node, line_offset);
                        link_refs.push(make_import_ref(from_node_id, target, line));
                    }
                }
            }
            "call_expression" => {
                extract_call_ref(node, bytes, from_node_id, line_offset, &mut link_refs);
            }
            _ => {}
        }

        let mut cursor = node.walk();
        let children: Vec<TsNode<'_>> = node.children(&mut cursor).collect();
        for child in children.into_iter().rev() {
            stack.push(child);
        }
    }

    Ok((link_refs, diagnostics))
}

fn extract_call_ref(
    node: TsNode<'_>,
    source: &[u8],
    from_node_id: &str,
    line_offset: u32,
    link_refs: &mut Vec<LinkRef>,
) {
    let Some(function) = node.child_by_field_name("function") else {
        return;
    };
    let Some(arguments) = node.child_by_field_name("arguments") else {
        return;
    };
    let mut cursor = arguments.walk();
    let Some(first_arg) = arguments
        .named_children(&mut cursor)
        .find(|child| child.kind() != "comment")
    else {
        return;
    };
    let Some(target) = extract_string_literal(first_arg, source) else {
        return;
    };

    let line = node_line(node, line_offset);

    if function.kind() == "import" {
        link_refs.push(make_import_ref(from_node_id, target, line));
        return;
    }

    if function.kind() == "identifier" {
        if node_text(function, source) == Some("route") {
            link_refs.push(make_route_ref(from_node_id, target, line, "route"));
        }
        return;
    }

    if function.kind() == "member_expression" {
        let Some(object) = function.child_by_field_name("object") else {
            return;
        };
        let Some(property) = function.child_by_field_name("property") else {
            return;
        };
        let obj_text = node_text(object, source);
        let prop_text = node_text(property, source);
        if matches!(obj_text, Some("router" | "Inertia")) && prop_text == Some("visit") {
            link_refs.push(make_route_ref(from_node_id, target, line, "visit"));
        }
    }
}

fn make_import_ref(from_node_id: &str, target: String, line: u32) -> LinkRef {
    let mut metadata = BTreeMap::new();
    metadata.insert("line".to_string(), Value::from(line));
    LinkRef {
        from_node_id: from_node_id.to_string(),
        kind: "ts_import".to_string(),
        target,
        metadata,
    }
}

fn make_route_ref(from_node_id: &str, target: String, line: u32, call: &str) -> LinkRef {
    let mut metadata = BTreeMap::new();
    metadata.insert("line".to_string(), Value::from(line));
    metadata.insert("call".to_string(), Value::String(call.to_string()));
    LinkRef {
        from_node_id: from_node_id.to_string(),
        kind: "frontend_route_ref".to_string(),
        target,
        metadata,
    }
}

fn node_line(node: TsNode<'_>, line_offset: u32) -> u32 {
    node.start_position().row as u32 + 1 + line_offset
}

fn node_text<'a>(node: TsNode<'_>, source: &'a [u8]) -> Option<&'a str> {
    node.utf8_text(source).ok()
}

fn extract_string_literal(node: TsNode<'_>, source: &[u8]) -> Option<String> {
    let raw = node_text(node, source)?;
    let unquoted = match node.kind() {
        "string" => raw
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .or_else(|| raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')))?,
        "template_string" => {
            let mut cursor = node.walk();
            if node
                .named_children(&mut cursor)
                .any(|child| child.kind() == "template_substitution")
            {
                return None;
            }
            raw.strip_prefix('`').and_then(|s| s.strip_suffix('`'))?
        }
        _ => return None,
    };

    if unquoted.is_empty() {
        None
    } else {
        Some(unquoted.to_string())
    }
}

fn first_error_line(root: TsNode<'_>) -> Option<u32> {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() || node.is_missing() {
            return Some(node.start_position().row as u32 + 1);
        }
        if node.has_error() {
            let mut cursor = node.walk();
            let children: Vec<TsNode<'_>> = node.children(&mut cursor).collect();
            for child in children.into_iter().rev() {
                stack.push(child);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_static_side_effect_reexport_and_dynamic_imports() {
        let source = r#"
import React from 'react';
import { Button } from './components/Button';
import '@/styles/app.css';
export { Card } from '../ui/Card';
const LazyPage = () => import('./LazyPage');
"#;
        let (refs, diags) = extract_script(
            "resources/js/pages/Home.tsx",
            source,
            "page:resources/js/pages/Home.tsx",
            TsDialect::Tsx,
            0,
        )
        .expect("extract succeeds");

        assert!(diags.is_empty());
        let imports: Vec<(&str, u64)> = refs
            .iter()
            .filter(|r| r.kind == "ts_import")
            .map(|r| {
                (
                    r.target.as_str(),
                    r.metadata.get("line").and_then(Value::as_u64).unwrap_or(0),
                )
            })
            .collect();

        assert_eq!(
            imports,
            vec![
                ("react", 2),
                ("./components/Button", 3),
                ("@/styles/app.css", 4),
                ("../ui/Card", 5),
                ("./LazyPage", 6),
            ]
        );
    }

    #[test]
    fn extracts_frontend_route_and_visit_refs_and_skips_dynamic_templates() {
        let source = r#"
import { router } from '@inertiajs/react';
const url = route('users.index');
const dynamic = route(`users.${id}`);
router.visit('/users/create');
Inertia.visit("/dashboard");
"#;
        let (refs, diags) = extract_script(
            "resources/js/pages/Users/Index.tsx",
            source,
            "page:resources/js/pages/Users/Index.tsx",
            TsDialect::Tsx,
            0,
        )
        .expect("extract succeeds");

        assert!(diags.is_empty());
        let routes: Vec<(&str, &str, u64)> = refs
            .iter()
            .filter(|r| r.kind == "frontend_route_ref")
            .map(|r| {
                (
                    r.target.as_str(),
                    r.metadata.get("call").and_then(Value::as_str).unwrap_or(""),
                    r.metadata.get("line").and_then(Value::as_u64).unwrap_or(0),
                )
            })
            .collect();

        assert_eq!(
            routes,
            vec![
                ("users.index", "route", 3),
                ("/users/create", "visit", 5),
                ("/dashboard", "visit", 6),
            ]
        );
    }

    #[test]
    fn shifts_syntax_error_diagnostic_line_by_vue_offset() {
        let source = "import { broken from './foo';\n";
        let (_refs, diags) = extract_script(
            "resources/js/pages/Broken.vue",
            source,
            "page:resources/js/pages/Broken.vue",
            TsDialect::TypeScript,
            4,
        )
        .expect("returns warning instead of aborting");

        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, DiagnosticSeverity::Warning);
        assert!(
            diags[0].message.contains("line 5"),
            "got: {}",
            diags[0].message
        );
    }

    #[test]
    fn skips_inline_comments_in_dynamic_import_and_route_calls() {
        let source = r#"
const Lazy = () => import(/* @vite-ignore */ './LazyPage');
const url = route(/* named */ 'users.show');
"#;
        let (refs, diags) = extract_script(
            "resources/js/pages/App.tsx",
            source,
            "page:resources/js/pages/App.tsx",
            TsDialect::Tsx,
            0,
        )
        .expect("extract succeeds");

        assert!(diags.is_empty());
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].kind, "ts_import");
        assert_eq!(refs[0].target, "./LazyPage");
        assert_eq!(refs[1].kind, "frontend_route_ref");
        assert_eq!(refs[1].target, "users.show");
    }

    #[test]
    fn extracts_barrel_reexports_named_star_and_type() {
        let source = r#"
export { Foo } from './foo';
export * from './bar';
export * as ns from './ns';
export type { Baz } from './baz';
"#;
        let (refs, diags) = extract_script(
            "src/components/index.ts",
            source,
            "module:src/components/index.ts",
            TsDialect::TypeScript,
            0,
        )
        .expect("extract succeeds");

        assert!(diags.is_empty());
        let imports: Vec<(&str, u64)> = refs
            .iter()
            .filter(|r| r.kind == "ts_import")
            .map(|r| {
                (
                    r.target.as_str(),
                    r.metadata.get("line").and_then(Value::as_u64).unwrap_or(0),
                )
            })
            .collect();

        assert_eq!(
            imports,
            vec![
                ("./foo", 2),
                ("./bar", 3),
                ("./ns", 4),
                ("./baz", 5),
            ]
        );
    }
}
