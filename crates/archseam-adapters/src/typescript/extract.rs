use std::collections::BTreeMap;

use archseam_core::{
    DiagnosticSeverity, LinkRef, ScanDiagnostic, Symbol, SymbolKind, SymbolVisibility,
};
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

/// Output produced by parsing a TypeScript/TSX/JS/JSX source slice.
pub(crate) struct ExtractedScript {
    pub(crate) link_refs: Vec<LinkRef>,
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) diagnostics: Vec<ScanDiagnostic>,
}

/// Parses a TypeScript/TSX/JS/JSX source slice and extracts imports, route references, and symbols.
///
/// Line numbers in emitted metadata, symbols, and syntax warning diagnostics are 1-based and
/// shifted by `line_offset` so embedded `.vue` `<script>` blocks report original file lines.
pub(crate) fn extract_script(
    path: &str,
    source: &str,
    from_node_id: &str,
    dialect: TsDialect,
    line_offset: u32,
) -> Result<ExtractedScript, ScanError> {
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
    let mut symbols = Vec::new();
    let bytes = source.as_bytes();
    let mut stack = vec![root];

    while let Some(node) = stack.pop() {
        match node.kind() {
            "import_statement" => {
                if let Some(source_node) = node.child_by_field_name("source") {
                    if let Some(target) = extract_string_literal(source_node, bytes) {
                        let line = node_line(node, line_offset);
                        link_refs.push(make_import_ref(from_node_id, target, line));
                    }
                }
            }
            "export_statement" => {
                if let Some(source_node) = node.child_by_field_name("source") {
                    if let Some(target) = extract_string_literal(source_node, bytes) {
                        let line = node_line(node, line_offset);
                        link_refs.push(make_import_ref(from_node_id, target, line));
                    }
                }
                extract_export_symbols(node, bytes, line_offset, &mut symbols);
            }
            "class_declaration" | "abstract_class_declaration" => {
                if let Some(name_node) = node.child_by_field_name("name") {
                    if let Some(name) = node_text(name_node, bytes) {
                        symbols.push(Symbol {
                            name: name.to_string(),
                            kind: SymbolKind::Class,
                            visibility: SymbolVisibility::Public,
                            signature: extract_header_signature(node, bytes),
                            line: node_line(node, line_offset),
                        });
                    }
                }
            }
            "interface_declaration" => {
                if let Some(name_node) = node.child_by_field_name("name") {
                    if let Some(name) = node_text(name_node, bytes) {
                        symbols.push(Symbol {
                            name: name.to_string(),
                            kind: SymbolKind::Interface,
                            visibility: SymbolVisibility::Public,
                            signature: extract_header_signature(node, bytes),
                            line: node_line(node, line_offset),
                        });
                    }
                }
            }
            "enum_declaration" => {
                if let Some(name_node) = node.child_by_field_name("name") {
                    if let Some(name) = node_text(name_node, bytes) {
                        symbols.push(Symbol {
                            name: name.to_string(),
                            kind: SymbolKind::Enum,
                            visibility: SymbolVisibility::Public,
                            signature: extract_header_signature(node, bytes),
                            line: node_line(node, line_offset),
                        });
                    }
                }
            }
            "method_definition" => {
                if let Some(name_node) = node.child_by_field_name("name") {
                    if let Some(name) = node_text(name_node, bytes) {
                        symbols.push(Symbol {
                            name: name.to_string(),
                            kind: SymbolKind::Method,
                            visibility: extract_ts_visibility(node, bytes),
                            signature: extract_header_signature(node, bytes),
                            line: node_line(node, line_offset),
                        });
                    }
                }
            }
            "public_field_definition" | "property_definition" => {
                if let Some(name_node) = node.child_by_field_name("name") {
                    if let Some(name) = node_text(name_node, bytes) {
                        let name = name.trim();
                        if !name.is_empty()
                            && !symbols
                                .iter()
                                .any(|s| s.kind == SymbolKind::Property && s.name == name)
                        {
                            symbols.push(Symbol {
                                name: name.to_string(),
                                kind: SymbolKind::Property,
                                visibility: extract_ts_visibility(node, bytes),
                                signature: extract_header_signature(node, bytes),
                                line: node_line(node, line_offset),
                            });
                        }
                    }
                }
            }
            "function_declaration" | "generator_function_declaration" => {
                if let Some(name_node) = node.child_by_field_name("name") {
                    if let Some(name) = node_text(name_node, bytes) {
                        symbols.push(Symbol {
                            name: name.to_string(),
                            kind: SymbolKind::Function,
                            visibility: SymbolVisibility::Public,
                            signature: extract_header_signature(node, bytes),
                            line: node_line(node, line_offset),
                        });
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

    Ok(ExtractedScript {
        link_refs,
        symbols,
        diagnostics,
    })
}

fn extract_export_symbols(
    node: TsNode<'_>,
    source: &[u8],
    line_offset: u32,
    symbols: &mut Vec<Symbol>,
) {
    let line = node_line(node, line_offset);

    if let Some(decl) = node.child_by_field_name("declaration") {
        match decl.kind() {
            "lexical_declaration" | "variable_declaration" => {
                let mut cursor = decl.walk();
                for child in decl.named_children(&mut cursor) {
                    if child.kind() == "variable_declarator" {
                        if let Some(name_node) = child.child_by_field_name("name") {
                            if let Some(name) = node_text(name_node, source) {
                                symbols.push(Symbol {
                                    name: name.to_string(),
                                    kind: SymbolKind::Export,
                                    visibility: SymbolVisibility::Public,
                                    signature: extract_header_signature(node, source),
                                    line,
                                });
                            }
                        }
                    }
                }
            }
            "type_alias_declaration" => {
                if let Some(name_node) = decl.child_by_field_name("name") {
                    if let Some(name) = node_text(name_node, source) {
                        symbols.push(Symbol {
                            name: name.to_string(),
                            kind: SymbolKind::Export,
                            visibility: SymbolVisibility::Public,
                            signature: extract_header_signature(node, source),
                            line,
                        });
                    }
                }
            }
            _ => {}
        }
        return;
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "export_clause" {
            let mut inner = child.walk();
            for spec in child.named_children(&mut inner) {
                if spec.kind() == "export_specifier" {
                    let exported = spec
                        .child_by_field_name("alias")
                        .or_else(|| spec.child_by_field_name("name"));
                    if let Some(name_node) = exported {
                        if let Some(name) = node_text(name_node, source) {
                            symbols.push(Symbol {
                                name: name.to_string(),
                                kind: SymbolKind::Export,
                                visibility: SymbolVisibility::Public,
                                signature: None,
                                line,
                            });
                        }
                    }
                }
            }
        }
    }
}

fn extract_ts_visibility(node: TsNode<'_>, source: &[u8]) -> SymbolVisibility {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "accessibility_modifier" {
            return match node_text(child, source).map(str::trim) {
                Some("private") => SymbolVisibility::Private,
                Some("protected") => SymbolVisibility::Protected,
                _ => SymbolVisibility::Public,
            };
        }
    }
    SymbolVisibility::Public
}

fn extract_header_signature(node: TsNode<'_>, source: &[u8]) -> Option<String> {
    let raw = node_text(node, source)?;
    let end = raw.find(['{', ';']).unwrap_or(raw.len());
    let collapsed: String = raw[..end].split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    if collapsed.chars().count() > 200 {
        Some(collapsed.chars().take(200).collect())
    } else {
        Some(collapsed)
    }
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
        let extracted = extract_script(
            "resources/js/pages/Home.tsx",
            source,
            "page:resources/js/pages/Home.tsx",
            TsDialect::Tsx,
            0,
        )
        .expect("extract succeeds");
        let (refs, diags) = (extracted.link_refs, extracted.diagnostics);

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
        let extracted = extract_script(
            "resources/js/pages/Users/Index.tsx",
            source,
            "page:resources/js/pages/Users/Index.tsx",
            TsDialect::Tsx,
            0,
        )
        .expect("extract succeeds");
        let (refs, diags) = (extracted.link_refs, extracted.diagnostics);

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
        let extracted = extract_script(
            "resources/js/pages/Broken.vue",
            source,
            "page:resources/js/pages/Broken.vue",
            TsDialect::TypeScript,
            4,
        )
        .expect("returns warning instead of aborting");
        let (_refs, diags) = (extracted.link_refs, extracted.diagnostics);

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
        let extracted = extract_script(
            "resources/js/pages/App.tsx",
            source,
            "page:resources/js/pages/App.tsx",
            TsDialect::Tsx,
            0,
        )
        .expect("extract succeeds");
        let (refs, diags) = (extracted.link_refs, extracted.diagnostics);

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
        let extracted = extract_script(
            "src/components/index.ts",
            source,
            "module:src/components/index.ts",
            TsDialect::TypeScript,
            0,
        )
        .expect("extract succeeds");
        let (refs, diags) = (extracted.link_refs, extracted.diagnostics);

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
            vec![("./foo", 2), ("./bar", 3), ("./ns", 4), ("./baz", 5),]
        );
    }

    #[test]
    fn extracts_classes_properties_methods_functions_and_exports_with_line_offsets() {
        let source = r#"export class OrderClient {
  private readonly baseUrl: string = '/api';
  public fetchOrders(page: number): Promise<void> {
    return Promise.resolve();
  }
  protected retry() {}
  private signHeader() {}
}

export function formatTotal(cents: number): string {
  return `$${cents}`;
}

export const API_VERSION = 'v2';
export { helper as publicHelper } from './helper';
"#;
        let extracted = extract_script(
            "src/client.ts",
            source,
            "module:src/client.ts",
            TsDialect::TypeScript,
            10,
        )
        .expect("extract succeeds");

        assert!(extracted.diagnostics.is_empty());
        let summary: Vec<(&str, SymbolKind, SymbolVisibility, u32)> = extracted
            .symbols
            .iter()
            .map(|s| (s.name.as_str(), s.kind, s.visibility, s.line))
            .collect();

        assert_eq!(
            summary,
            vec![
                (
                    "OrderClient",
                    SymbolKind::Class,
                    SymbolVisibility::Public,
                    11
                ),
                (
                    "baseUrl",
                    SymbolKind::Property,
                    SymbolVisibility::Private,
                    12
                ),
                (
                    "fetchOrders",
                    SymbolKind::Method,
                    SymbolVisibility::Public,
                    13
                ),
                ("retry", SymbolKind::Method, SymbolVisibility::Protected, 16),
                (
                    "signHeader",
                    SymbolKind::Method,
                    SymbolVisibility::Private,
                    17
                ),
                (
                    "formatTotal",
                    SymbolKind::Function,
                    SymbolVisibility::Public,
                    20
                ),
                (
                    "API_VERSION",
                    SymbolKind::Export,
                    SymbolVisibility::Public,
                    24
                ),
                (
                    "publicHelper",
                    SymbolKind::Export,
                    SymbolVisibility::Public,
                    25
                ),
            ]
        );
    }
}
