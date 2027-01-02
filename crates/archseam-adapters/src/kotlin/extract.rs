use archseam_core::{DiagnosticSeverity, ScanDiagnostic, Symbol, SymbolKind, SymbolVisibility};
use tree_sitter::{Node as TsNode, Parser};

use super::ADAPTER_NAME;
use crate::ScanError;

/// Kind of top-level Kotlin type declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KotlinTypeKind {
    Class,
    DataClass,
    SealedClass,
    EnumClass,
    Interface,
    Object,
}

impl KotlinTypeKind {
    pub(crate) fn as_symbol_kind(self) -> SymbolKind {
        match self {
            KotlinTypeKind::Interface => SymbolKind::Interface,
            KotlinTypeKind::EnumClass => SymbolKind::Enum,
            KotlinTypeKind::Class
            | KotlinTypeKind::DataClass
            | KotlinTypeKind::SealedClass
            | KotlinTypeKind::Object => SymbolKind::Class,
        }
    }
}

/// Summary of a Kotlin type declaration extracted from a source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KotlinTypeInfo {
    pub(crate) name: String,
    pub(crate) kind: KotlinTypeKind,
    pub(crate) line: u32,
}

/// Import directive extracted from a Kotlin source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KotlinImport {
    pub(crate) target: String,
    pub(crate) is_wildcard: bool,
    pub(crate) line: u32,
}

/// Supertype or delegated interface entry extracted from a type declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KotlinSupertype {
    pub(crate) name: String,
    pub(crate) is_constructor_call: bool,
    pub(crate) line: u32,
}

/// Output produced by parsing a Kotlin source file with tree-sitter.
pub(crate) struct ExtractedKotlin {
    pub(crate) package: Option<String>,
    pub(crate) primary_type: Option<KotlinTypeInfo>,
    pub(crate) has_composable: bool,
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) imports: Vec<KotlinImport>,
    pub(crate) supertypes: Vec<KotlinSupertype>,
    pub(crate) diagnostics: Vec<ScanDiagnostic>,
}

/// Parses Kotlin source text and extracts package, imports, declarations, supertypes, and symbols.
pub(crate) fn extract_kotlin(path: &str, source: &str) -> Result<ExtractedKotlin, ScanError> {
    let mut parser = Parser::new();
    let language = tree_sitter_kotlin_ng::LANGUAGE.into();
    parser
        .set_language(&language)
        .map_err(|err| ScanError::Parse {
            adapter: ADAPTER_NAME.to_string(),
            path: path.to_string(),
            message: format!("failed to load tree-sitter Kotlin grammar: {err}"),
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
            Some(line) => format!("syntax error near line {line}"),
            None => "syntax error while parsing Kotlin".to_string(),
        };
        diagnostics.push(ScanDiagnostic {
            severity: DiagnosticSeverity::Warning,
            adapter: ADAPTER_NAME.to_string(),
            path: Some(path.to_string()),
            message,
        });
    }

    let bytes = source.as_bytes();
    let mut package = None;
    let mut primary_type = None;
    let mut has_composable = false;
    let mut symbols = Vec::new();
    let mut imports = Vec::new();
    let mut supertypes = Vec::new();

    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        match child.kind() {
            "package_header" => {
                if package.is_none() {
                    package = extract_package(child, bytes);
                }
            }
            "import" => {
                if let Some(import_entry) = extract_import(child, bytes) {
                    imports.push(import_entry);
                }
            }
            "class_declaration" => {
                extract_class_like(
                    child,
                    bytes,
                    false,
                    &mut primary_type,
                    &mut has_composable,
                    &mut symbols,
                    &mut supertypes,
                );
            }
            "object_declaration" => {
                extract_object(
                    child,
                    bytes,
                    false,
                    &mut primary_type,
                    &mut has_composable,
                    &mut symbols,
                    &mut supertypes,
                );
            }
            "function_declaration" => {
                extract_function(
                    child,
                    bytes,
                    SymbolKind::Function,
                    &mut has_composable,
                    &mut symbols,
                );
            }
            _ => {}
        }
    }

    Ok(ExtractedKotlin {
        package,
        primary_type,
        has_composable,
        symbols,
        imports,
        supertypes,
        diagnostics,
    })
}

fn extract_package(node: TsNode<'_>, bytes: &[u8]) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "qualified_identifier" || child.kind() == "identifier" {
            let text = node_text(child, bytes)?.trim();
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }
    None
}

fn extract_import(node: TsNode<'_>, bytes: &[u8]) -> Option<KotlinImport> {
    let raw = node_text(node, bytes)?;
    let trimmed = raw
        .trim()
        .strip_prefix("import")?
        .trim()
        .trim_end_matches(';')
        .trim();
    if trimmed.is_empty() {
        return None;
    }

    let without_alias = trimmed
        .split_once(" as ")
        .map(|(left, _)| left.trim())
        .unwrap_or(trimmed);
    let is_wildcard = without_alias.ends_with(".*");
    let target = without_alias
        .strip_suffix(".*")
        .unwrap_or(without_alias)
        .trim()
        .to_string();
    if target.is_empty() {
        return None;
    }

    Some(KotlinImport {
        target,
        is_wildcard,
        line: node_line(node),
    })
}

fn extract_class_like(
    node: TsNode<'_>,
    bytes: &[u8],
    is_nested: bool,
    primary_type: &mut Option<KotlinTypeInfo>,
    has_composable: &mut bool,
    symbols: &mut Vec<Symbol>,
    supertypes: &mut Vec<KotlinSupertype>,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let Some(name) = node_text(name_node, bytes) else {
        return;
    };
    let name = name.trim().to_string();
    if name.is_empty() {
        return;
    }

    let (visibility, modifiers_text, composable) = inspect_modifiers(node, bytes);
    if composable {
        *has_composable = true;
    }

    let kind = classify_type_kind(node, &modifiers_text);
    let line = node_line(node);
    if !is_nested && primary_type.is_none() {
        *primary_type = Some(KotlinTypeInfo {
            name: name.clone(),
            kind,
            line,
        });
    }

    symbols.push(Symbol {
        name,
        kind: kind.as_symbol_kind(),
        visibility,
        signature: extract_header_signature(node, bytes),
        line,
    });

    extract_supertypes(node, bytes, supertypes);
    extract_body_members(
        node,
        bytes,
        primary_type,
        has_composable,
        symbols,
        supertypes,
    );
}

fn extract_object(
    node: TsNode<'_>,
    bytes: &[u8],
    is_nested: bool,
    primary_type: &mut Option<KotlinTypeInfo>,
    has_composable: &mut bool,
    symbols: &mut Vec<Symbol>,
    supertypes: &mut Vec<KotlinSupertype>,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let Some(name) = node_text(name_node, bytes) else {
        return;
    };
    let name = name.trim().to_string();
    if name.is_empty() {
        return;
    }

    let (visibility, _, composable) = inspect_modifiers(node, bytes);
    if composable {
        *has_composable = true;
    }

    let line = node_line(node);
    if !is_nested && primary_type.is_none() {
        *primary_type = Some(KotlinTypeInfo {
            name: name.clone(),
            kind: KotlinTypeKind::Object,
            line,
        });
    }

    symbols.push(Symbol {
        name,
        kind: SymbolKind::Class,
        visibility,
        signature: extract_header_signature(node, bytes),
        line,
    });

    extract_supertypes(node, bytes, supertypes);
    extract_body_members(
        node,
        bytes,
        primary_type,
        has_composable,
        symbols,
        supertypes,
    );
}

fn extract_body_members(
    owner: TsNode<'_>,
    bytes: &[u8],
    primary_type: &mut Option<KotlinTypeInfo>,
    has_composable: &mut bool,
    symbols: &mut Vec<Symbol>,
    supertypes: &mut Vec<KotlinSupertype>,
) {
    let mut cursor = owner.walk();
    for child in owner.named_children(&mut cursor) {
        if child.kind() != "class_body" && child.kind() != "enum_class_body" {
            continue;
        }
        let mut body_cursor = child.walk();
        for member in child.named_children(&mut body_cursor) {
            match member.kind() {
                "property_declaration" => {
                    extract_property(member, bytes, symbols);
                }
                "function_declaration" => {
                    extract_function(member, bytes, SymbolKind::Method, has_composable, symbols);
                }
                "class_declaration" => {
                    extract_class_like(
                        member,
                        bytes,
                        true,
                        primary_type,
                        has_composable,
                        symbols,
                        supertypes,
                    );
                }
                "object_declaration" => {
                    extract_object(
                        member,
                        bytes,
                        true,
                        primary_type,
                        has_composable,
                        symbols,
                        supertypes,
                    );
                }
                _ => {}
            }
        }
    }
}

fn extract_property(node: TsNode<'_>, bytes: &[u8], symbols: &mut Vec<Symbol>) {
    let mut prop_name = node
        .child_by_field_name("name")
        .and_then(|n| node_text(n, bytes))
        .map(|s| s.trim().to_string());

    if prop_name.is_none() {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "variable_declaration" {
                let mut var_cursor = child.walk();
                for sub in child.named_children(&mut var_cursor) {
                    if sub.kind() == "simple_identifier" || sub.kind() == "identifier" {
                        if let Some(text) = node_text(sub, bytes) {
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                prop_name = Some(trimmed.to_string());
                                break;
                            }
                        }
                    }
                }
                if prop_name.is_some() {
                    break;
                }
            }
        }
    }

    let Some(name) = prop_name.filter(|s| !s.is_empty()) else {
        return;
    };

    if symbols
        .iter()
        .any(|s| s.kind == SymbolKind::Property && s.name == name)
    {
        return;
    }

    let (visibility, _, _) = inspect_modifiers(node, bytes);
    symbols.push(Symbol {
        name,
        kind: SymbolKind::Property,
        visibility,
        signature: extract_header_signature(node, bytes),
        line: node_line(node),
    });
}

fn extract_function(
    node: TsNode<'_>,
    bytes: &[u8],
    kind: SymbolKind,
    has_composable: &mut bool,
    symbols: &mut Vec<Symbol>,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let Some(name) = node_text(name_node, bytes) else {
        return;
    };
    let name = name.trim().to_string();
    if name.is_empty() {
        return;
    }

    let (visibility, _, composable) = inspect_modifiers(node, bytes);
    if composable {
        *has_composable = true;
    }

    symbols.push(Symbol {
        name,
        kind,
        visibility,
        signature: extract_header_signature(node, bytes),
        line: node_line(node),
    });
}

fn extract_supertypes(node: TsNode<'_>, bytes: &[u8], out: &mut Vec<KotlinSupertype>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() != "delegation_specifiers" {
            continue;
        }
        let mut spec_cursor = child.walk();
        for spec in child.named_children(&mut spec_cursor) {
            if spec.kind() != "delegation_specifier" {
                continue;
            }
            if let Some(entry) = parse_delegation_specifier(spec, bytes) {
                out.push(entry);
            }
        }
    }
}

fn parse_delegation_specifier(spec: TsNode<'_>, bytes: &[u8]) -> Option<KotlinSupertype> {
    let mut cursor = spec.walk();
    for child in spec.named_children(&mut cursor) {
        match child.kind() {
            "constructor_invocation" => {
                let raw = node_text(child, bytes)?;
                let name = strip_supertype_name(raw);
                if !name.is_empty() {
                    return Some(KotlinSupertype {
                        name,
                        is_constructor_call: true,
                        line: node_line(spec),
                    });
                }
            }
            "user_type" | "nullable_type" => {
                let raw = node_text(child, bytes)?;
                let name = strip_supertype_name(raw);
                if !name.is_empty() {
                    return Some(KotlinSupertype {
                        name,
                        is_constructor_call: false,
                        line: node_line(spec),
                    });
                }
            }
            "explicit_delegation" => {
                let mut del_cursor = child.walk();
                for sub in child.named_children(&mut del_cursor) {
                    if sub.kind() == "user_type" || sub.kind() == "nullable_type" {
                        let raw = node_text(sub, bytes)?;
                        let name = strip_supertype_name(raw);
                        if !name.is_empty() {
                            return Some(KotlinSupertype {
                                name,
                                is_constructor_call: false,
                                line: node_line(spec),
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn strip_supertype_name(raw: &str) -> String {
    let before_paren = raw.split('(').next().unwrap_or(raw);
    let before_generic = before_paren.split('<').next().unwrap_or(before_paren);
    before_generic
        .trim()
        .trim_end_matches('?')
        .trim()
        .to_string()
}

fn inspect_modifiers(node: TsNode<'_>, bytes: &[u8]) -> (SymbolVisibility, Vec<String>, bool) {
    let mut visibility = SymbolVisibility::Public;
    let mut class_modifiers = Vec::new();
    let mut has_composable = false;

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() != "modifiers" {
            continue;
        }
        let mut mod_cursor = child.walk();
        for modifier in child.named_children(&mut mod_cursor) {
            let Some(text) = node_text(modifier, bytes) else {
                continue;
            };
            let text = text.trim();
            match modifier.kind() {
                "visibility_modifier" => {
                    visibility = match text {
                        "private" => SymbolVisibility::Private,
                        "protected" | "internal" => SymbolVisibility::Protected,
                        _ => SymbolVisibility::Public,
                    };
                }
                "class_modifier" => {
                    class_modifiers.push(text.to_string());
                }
                "annotation" if text.contains("Composable") => {
                    has_composable = true;
                }
                _ => {}
            }
        }
    }

    (visibility, class_modifiers, has_composable)
}

fn classify_type_kind(node: TsNode<'_>, class_modifiers: &[String]) -> KotlinTypeKind {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "interface" {
            return KotlinTypeKind::Interface;
        }
    }
    if class_modifiers.iter().any(|m| m == "data") {
        KotlinTypeKind::DataClass
    } else if class_modifiers.iter().any(|m| m == "sealed") {
        KotlinTypeKind::SealedClass
    } else if class_modifiers.iter().any(|m| m == "enum") {
        KotlinTypeKind::EnumClass
    } else {
        KotlinTypeKind::Class
    }
}

fn extract_header_signature(node: TsNode<'_>, bytes: &[u8]) -> Option<String> {
    let raw = node_text(node, bytes)?;
    let header = raw
        .split('{')
        .next()
        .unwrap_or(raw)
        .split('=')
        .next()
        .unwrap_or(raw);
    let collapsed = header.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let max_len = 160;
    if collapsed.len() > max_len {
        let truncated: String = collapsed.chars().take(max_len).collect();
        Some(format!("{truncated}..."))
    } else {
        Some(collapsed)
    }
}

fn node_text<'a>(node: TsNode<'_>, bytes: &'a [u8]) -> Option<&'a str> {
    node.utf8_text(bytes).ok()
}

fn node_line(node: TsNode<'_>) -> u32 {
    node.start_position().row as u32 + 1
}

fn first_error_line(root: TsNode<'_>) -> Option<u32> {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() || node.is_missing() {
            return Some(node_line(node));
        }
        let mut cursor = node.walk();
        let children: Vec<_> = node.children(&mut cursor).collect();
        for child in children.into_iter().rev() {
            if child.has_error() {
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
    fn extracts_kotlin_class_property_and_method_symbols() {
        let source = r#"package com.example.billing

class OrderViewModel {
    private val repository: String = "orders"
    protected var retryCount: Int = 0
    val isLoading: Boolean = false

    fun loadOrders() {}
}
"#;
        let extracted = extract_kotlin("OrderViewModel.kt", source).expect("extract succeeds");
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
                    "OrderViewModel",
                    SymbolKind::Class,
                    SymbolVisibility::Public,
                    3
                ),
                (
                    "repository",
                    SymbolKind::Property,
                    SymbolVisibility::Private,
                    4
                ),
                (
                    "retryCount",
                    SymbolKind::Property,
                    SymbolVisibility::Protected,
                    5
                ),
                (
                    "isLoading",
                    SymbolKind::Property,
                    SymbolVisibility::Public,
                    6
                ),
                (
                    "loadOrders",
                    SymbolKind::Method,
                    SymbolVisibility::Public,
                    8
                ),
            ]
        );
    }
}
