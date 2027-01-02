use std::collections::{BTreeMap, BTreeSet, VecDeque};

use archseam_core::{
    Confidence, DiagnosticSeverity, Edge, EdgeKind, Layer, LinkRef, Node, RuntimeSignals,
    ScanDiagnostic, Symbol, SymbolKind, SymbolVisibility,
};
use serde_json::Value;
use tree_sitter::{Node as TsNode, Parser, Tree};

use crate::{FileFacts, FileInput, ScanError};

const ADAPTER_NAME: &str = "laravel";

const FACADE_ALIASES: &[(&str, &str)] = &[
    ("DB", "Illuminate\\Support\\Facades\\DB"),
    ("Gate", "Illuminate\\Support\\Facades\\Gate"),
    ("Event", "Illuminate\\Support\\Facades\\Event"),
    ("View", "Illuminate\\Support\\Facades\\View"),
    ("Redirect", "Illuminate\\Support\\Facades\\Redirect"),
    ("URL", "Illuminate\\Support\\Facades\\URL"),
    ("Schema", "Illuminate\\Support\\Facades\\Schema"),
    ("Route", "Illuminate\\Support\\Facades\\Route"),
    ("Inertia", "Inertia\\Inertia"),
];

const LIFECYCLE_HOOKS: &[&str] = &[
    "boot",
    "booted",
    "creating",
    "created",
    "updating",
    "updated",
    "saving",
    "saved",
    "deleting",
    "deleted",
    "restoring",
    "restored",
];

const GATE_AUTH_METHODS: &[&str] = &["authorize", "allows", "denies", "any", "none", "check"];
const USER_AUTH_METHODS: &[&str] = &["can", "cannot", "cant"];

const ELOQUENT_READ_METHODS: &[&str] = &[
    "find",
    "findOrFail",
    "where",
    "whereKey",
    "get",
    "first",
    "firstOrFail",
    "all",
];

const ELOQUENT_WRITE_METHODS: &[&str] = &[
    "create",
    "update",
    "updateOrCreate",
    "firstOrCreate",
    "upsert",
    "delete",
    "destroy",
];

const NON_CLASS_TYPES: &[&str] = &[
    "int", "integer", "float", "double", "string", "bool", "boolean", "array", "object",
    "callable", "iterable", "mixed", "void", "never", "null", "true", "false", "resource", "self",
    "static", "parent",
];

struct ClassContext {
    id: String,
    label: String,
    layer: Layer,
    domain: Option<String>,
    line: u32,
    signals: RuntimeSignals,
    symbols: Vec<Symbol>,
    pending_edges: Vec<Edge>,
    callers_by_callee: BTreeMap<String, BTreeSet<String>>,
}

struct ExtractState<'a> {
    file: &'a FileInput,
    source: &'a [u8],
    namespace: Option<String>,
    imports: BTreeMap<String, String>,
    class_stack: Vec<ClassContext>,
    current_method: Option<String>,
    anonymous_class_depth: usize,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    link_refs: Vec<LinkRef>,
    symbols: Vec<Symbol>,
}

/// Parses PHP source code with `tree-sitter-php` and records syntax errors as warning diagnostics.
pub(crate) fn parse_php(
    path: &str,
    source: &str,
) -> Result<(Tree, Vec<ScanDiagnostic>), ScanError> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_php::LANGUAGE_PHP.into())
        .map_err(|err| ScanError::Parse {
            adapter: ADAPTER_NAME.to_string(),
            path: path.to_string(),
            message: format!("failed to load PHP grammar: {err}"),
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
            Some(line) => format!("syntax error detected near line {line}"),
            None => "syntax error detected in PHP file".to_string(),
        };
        diagnostics.push(ScanDiagnostic {
            severity: DiagnosticSeverity::Warning,
            adapter: ADAPTER_NAME.to_string(),
            path: Some(path.to_string()),
            message,
        });
    }

    Ok((tree, diagnostics))
}

/// Extracts class nodes, runtime signals, dependency edges, and page-render references from a PHP file.
pub(crate) fn extract_php(file: &FileInput) -> Result<FileFacts, ScanError> {
    let (tree, diagnostics) = parse_php(&file.path, &file.content)?;
    let source = file.content.as_bytes();
    let root = tree.root_node();
    let (namespace, imports) = extract_namespace_and_imports(root, source);

    let mut state = ExtractState {
        file,
        source,
        namespace,
        imports,
        class_stack: Vec::new(),
        current_method: None,
        anonymous_class_depth: 0,
        nodes: Vec::new(),
        edges: Vec::new(),
        link_refs: Vec::new(),
        symbols: Vec::new(),
    };

    visit_node(&mut state, root);

    while let Some(ctx) = state.class_stack.pop() {
        finalize_class(
            ctx,
            &state.file.path,
            &mut state.nodes,
            &mut state.edges,
            &mut state.symbols,
        );
    }

    Ok(FileFacts {
        adapter: ADAPTER_NAME.to_string(),
        path: file.path.clone(),
        content_hash: file.content_hash.clone(),
        nodes: state.nodes,
        edges: state.edges,
        link_refs: state.link_refs,
        diagnostics,
        symbols: state.symbols,
    })
}

/// Returns the 1-based line number of the first `ERROR` or missing node in `node`.
pub(crate) fn first_error_line(node: TsNode<'_>) -> Option<u32> {
    if node.is_error() || node.is_missing() {
        return Some(node.start_position().row as u32 + 1);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.has_error() || child.is_error() || child.is_missing() {
            if let Some(line) = first_error_line(child) {
                return Some(line);
            }
        }
    }
    None
}

/// Removes surrounding single or double quotes from a PHP string literal.
pub(crate) fn unquote_php_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 2 {
        return None;
    }
    let quote = trimmed.as_bytes()[0];
    if (quote != b'\'' && quote != b'"') || trimmed.as_bytes()[trimmed.len() - 1] != quote {
        return None;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                if quote == b'\'' {
                    match next {
                        '\'' | '\\' => out.push(next),
                        other => {
                            out.push('\\');
                            out.push(other);
                        }
                    }
                } else {
                    match next {
                        '"' | '\\' | '$' => out.push(next),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        other => {
                            out.push('\\');
                            out.push(other);
                        }
                    }
                }
            } else {
                out.push('\\');
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

/// Strips a trailing `::class` suffix from a PHP class constant access expression.
pub(crate) fn strip_class_const(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let (prefix, suffix) = trimmed.rsplit_once("::")?;
    if !suffix.trim().eq_ignore_ascii_case("class") {
        return None;
    }
    let class_name = prefix.trim();
    if class_name.is_empty() {
        None
    } else {
        Some(class_name)
    }
}

/// Extracts the file namespace and class `use` import map (alias or short name -> FQCN).
pub(crate) fn extract_namespace_and_imports(
    root: TsNode<'_>,
    source: &[u8],
) -> (Option<String>, BTreeMap<String, String>) {
    let mut namespace = None;
    let mut imports = BTreeMap::new();
    collect_namespace_and_imports(root, source, &mut namespace, &mut imports);
    (namespace, imports)
}

fn collect_namespace_and_imports(
    node: TsNode<'_>,
    source: &[u8],
    namespace: &mut Option<String>,
    imports: &mut BTreeMap<String, String>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "namespace_definition" => {
                if let Some(name_node) = child.child_by_field_name("name") {
                    let ns = node_text(name_node, source)
                        .trim()
                        .trim_start_matches('\\')
                        .to_string();
                    if !ns.is_empty() {
                        *namespace = Some(ns);
                    }
                }
                if let Some(body) = child.child_by_field_name("body") {
                    collect_namespace_and_imports(body, source, namespace, imports);
                }
            }
            "namespace_use_declaration" => {
                if child.child_by_field_name("type").is_some() {
                    continue;
                }
                let mut group_prefix = String::new();
                let mut use_cursor = child.walk();
                for sub in child.children(&mut use_cursor) {
                    if sub.kind() == "namespace_name" {
                        group_prefix = node_text(sub, source).trim().trim_matches('\\').to_string();
                    }
                }
                if let Some(group) = child.child_by_field_name("body") {
                    let mut group_cursor = group.walk();
                    for clause in group.children(&mut group_cursor) {
                        if clause.kind() == "namespace_use_clause" {
                            record_use_clause(clause, source, &group_prefix, imports);
                        }
                    }
                } else {
                    let mut clause_cursor = child.walk();
                    for clause in child.children(&mut clause_cursor) {
                        if clause.kind() == "namespace_use_clause" {
                            record_use_clause(clause, source, "", imports);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn record_use_clause(
    clause: TsNode<'_>,
    source: &[u8],
    prefix: &str,
    imports: &mut BTreeMap<String, String>,
) {
    if clause.child_by_field_name("type").is_some() {
        return;
    }

    let mut raw_name = None;
    let mut cursor = clause.walk();
    for child in clause.children(&mut cursor) {
        if matches!(child.kind(), "qualified_name" | "name") {
            raw_name = Some(
                node_text(child, source)
                    .trim()
                    .trim_start_matches('\\')
                    .to_string(),
            );
            break;
        }
    }

    let Some(raw_name) = raw_name else {
        return;
    };

    let fqcn = if prefix.is_empty() {
        if !raw_name.contains('\\') {
            FACADE_ALIASES
                .iter()
                .find(|(alias, _)| *alias == raw_name)
                .map(|(_, target)| (*target).to_string())
                .unwrap_or(raw_name)
        } else {
            raw_name
        }
    } else {
        format!("{prefix}\\{raw_name}")
    };

    let alias = clause
        .child_by_field_name("alias")
        .map(|node| node_text(node, source).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| short_name(&fqcn).to_string());

    imports.insert(alias, fqcn);
}

/// Resolves a declared PHP class, interface, trait, or enum name using only the active namespace.
fn resolve_declared_fqcn(name: &str, namespace: Option<&str>) -> String {
    let trimmed = name.trim().trim_start_matches('\\');
    match namespace.map(str::trim).filter(|ns| !ns.is_empty()) {
        Some(ns) => format!("{ns}\\{trimmed}"),
        None => trimmed.to_string(),
    }
}

/// Resolves a PHP class reference to its normalized FQCN without a leading backslash.
pub(crate) fn resolve_fqcn(
    raw: &str,
    namespace: Option<&str>,
    imports: &BTreeMap<String, String>,
) -> String {
    let trimmed = raw.trim();
    if let Some(absolute) = trimmed.strip_prefix('\\') {
        let absolute = absolute.trim();
        if !absolute.contains('\\') {
            if let Some((_, fqcn)) = FACADE_ALIASES.iter().find(|(alias, _)| *alias == absolute) {
                return (*fqcn).to_string();
            }
        }
        return absolute.to_string();
    }

    let (first_seg, rest) = match trimmed.split_once('\\') {
        Some((head, tail)) => (head, Some(tail)),
        None => (trimmed, None),
    };

    if let Some(imported) = imports.get(first_seg) {
        return match rest {
            Some(tail) => format!("{imported}\\{tail}"),
            None => imported.clone(),
        };
    }

    if rest.is_none() {
        if let Some((_, fqcn)) = FACADE_ALIASES.iter().find(|(alias, _)| *alias == first_seg) {
            return (*fqcn).to_string();
        }
    }

    if let Some(ns) = namespace.filter(|ns| !ns.is_empty()) {
        return format!("{ns}\\{trimmed}");
    }

    trimmed.to_string()
}

fn visit_node(state: &mut ExtractState<'_>, node: TsNode<'_>) {
    match node.kind() {
        "namespace_definition" => {
            let prev_ns = state.namespace.clone();
            if let Some(name_node) = node.child_by_field_name("name") {
                let ns = node_text(name_node, state.source)
                    .trim()
                    .trim_start_matches('\\')
                    .to_string();
                if !ns.is_empty() {
                    state.namespace = Some(ns);
                }
            }
            if let Some(body) = node.child_by_field_name("body") {
                let mut cursor = body.walk();
                for child in body.children(&mut cursor) {
                    visit_node(state, child);
                }
            } else {
                visit_children(state, node);
            }
            state.namespace = prev_ns;
        }
        "anonymous_class" | "anonymous_class_creation_expression" => {
            state.anonymous_class_depth += 1;
            visit_children(state, node);
            state.anonymous_class_depth -= 1;
        }
        "class_declaration"
        | "interface_declaration"
        | "trait_declaration"
        | "enum_declaration" => {
            if state.anonymous_class_depth > 0 {
                visit_children(state, node);
                return;
            }
            let Some(name_node) = node.child_by_field_name("name") else {
                visit_children(state, node);
                return;
            };
            let label = node_text(name_node, state.source).trim().to_string();
            let fqcn = resolve_declared_fqcn(&label, state.namespace.as_deref());
            let layer = classify_layer(&fqcn, &label);
            let domain = domain_from_fqcn(&fqcn);
            let line = node.start_position().row as u32 + 1;
            let symbol_kind = match node.kind() {
                "interface_declaration" => SymbolKind::Interface,
                "trait_declaration" => SymbolKind::Trait,
                "enum_declaration" => SymbolKind::Enum,
                _ => SymbolKind::Class,
            };
            let class_symbol = Symbol {
                name: label.clone(),
                kind: symbol_kind,
                visibility: SymbolVisibility::Public,
                signature: extract_header_signature(node, state.source),
                line,
            };

            let mut ctx = ClassContext {
                id: format!("class:{fqcn}"),
                label,
                layer,
                domain,
                line,
                signals: RuntimeSignals::default(),
                symbols: vec![class_symbol],
                pending_edges: Vec::new(),
                callers_by_callee: BTreeMap::new(),
            };

            extract_inheritance(state, node, &mut ctx);
            state.class_stack.push(ctx);

            if let Some(body) = node.child_by_field_name("body") {
                visit_children(state, body);
            }

            if let Some(finished) = state.class_stack.pop() {
                finalize_class(
                    finished,
                    &state.file.path,
                    &mut state.nodes,
                    &mut state.edges,
                    &mut state.symbols,
                );
            }
        }
        "method_declaration" => {
            if state.anonymous_class_depth > 0 {
                return;
            }
            let prev_method = state.current_method.take();
            let method_name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, state.source).trim().to_string());

            if let Some(ref name) = method_name {
                if LIFECYCLE_HOOKS.iter().any(|hook| hook == name) {
                    if let Some(ctx) = state.class_stack.last_mut() {
                        ctx.signals.has_lifecycle_hook = true;
                    }
                }
                let method_symbol = Symbol {
                    name: name.clone(),
                    kind: SymbolKind::Method,
                    visibility: extract_php_visibility(node, state.source),
                    signature: extract_header_signature(node, state.source),
                    line: node.start_position().row as u32 + 1,
                };
                if let Some(ctx) = state.class_stack.last_mut() {
                    ctx.symbols.push(method_symbol);
                } else {
                    state.symbols.push(method_symbol);
                }
            }

            state.current_method = method_name.clone();
            extract_method_signature(state, node, method_name.as_deref());

            if let Some(body) = node.child_by_field_name("body") {
                if method_name.as_deref() == Some("getRouteKeyName") {
                    extract_route_key(state, body);
                }
                visit_children(state, body);
            }

            state.current_method = prev_method;
        }
        "property_declaration" => {
            if state.anonymous_class_depth == 0 {
                extract_property(state, node);
            }
            visit_children(state, node);
        }
        "object_creation_expression" => {
            extract_object_creation(state, node);
            visit_children(state, node);
        }
        "binary_expression" => {
            extract_instanceof(state, node);
            visit_children(state, node);
        }
        "scoped_call_expression" => {
            extract_scoped_call(state, node);
            visit_children(state, node);
        }
        "member_call_expression" | "nullsafe_member_call_expression" => {
            extract_member_call(state, node);
            visit_children(state, node);
        }
        "function_call_expression" => {
            extract_function_call(state, node);
            visit_children(state, node);
        }
        _ => visit_children(state, node),
    }
}

fn visit_children(state: &mut ExtractState<'_>, node: TsNode<'_>) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit_node(state, child);
    }
}

fn extract_inheritance(state: &ExtractState<'_>, class_node: TsNode<'_>, ctx: &mut ClassContext) {
    let mut cursor = class_node.walk();
    for child in class_node.children(&mut cursor) {
        match child.kind() {
            "base_clause" => {
                let mut inner = child.walk();
                for type_node in child.children(&mut inner) {
                    if let Some(fqcn) = resolve_type_node(
                        type_node,
                        state.source,
                        state.namespace.as_deref(),
                        &state.imports,
                    ) {
                        ctx.pending_edges.push(Edge {
                            from: ctx.id.clone(),
                            to: format!("class:{fqcn}"),
                            kind: EdgeKind::Extends,
                            confidence: Confidence::Detected,
                            label: None,
                            from_method: None,
                            file: Some(state.file.path.clone()),
                            line: Some(type_node.start_position().row as u32 + 1),
                        });
                    }
                }
            }
            "class_interface_clause" => {
                let mut inner = child.walk();
                for type_node in child.children(&mut inner) {
                    if let Some(fqcn) = resolve_type_node(
                        type_node,
                        state.source,
                        state.namespace.as_deref(),
                        &state.imports,
                    ) {
                        ctx.pending_edges.push(Edge {
                            from: ctx.id.clone(),
                            to: format!("class:{fqcn}"),
                            kind: EdgeKind::Implements,
                            confidence: Confidence::Detected,
                            label: None,
                            from_method: None,
                            file: Some(state.file.path.clone()),
                            line: Some(type_node.start_position().row as u32 + 1),
                        });
                    }
                }
            }
            _ => {}
        }
    }
}

fn extract_method_signature(
    state: &mut ExtractState<'_>,
    method_node: TsNode<'_>,
    method_name: Option<&str>,
) {
    if state.class_stack.is_empty() {
        return;
    }

    let is_listener = state
        .class_stack
        .last()
        .is_some_and(|ctx| ctx.layer == Layer::Listener);

    if let Some(params) = method_node.child_by_field_name("parameters") {
        let mut cursor = params.walk();
        for param in params.children(&mut cursor) {
            if !matches!(
                param.kind(),
                "simple_parameter" | "property_promotion_parameter"
            ) {
                continue;
            }
            let Some(type_node) = param.child_by_field_name("type") else {
                continue;
            };
            let mut types = Vec::new();
            collect_type_names(type_node, state.source, &mut types);
            let line = param.start_position().row as u32 + 1;
            for raw_type in types {
                if NON_CLASS_TYPES
                    .iter()
                    .any(|kw| kw.eq_ignore_ascii_case(&raw_type))
                {
                    continue;
                }
                let fqcn = resolve_fqcn(&raw_type, state.namespace.as_deref(), &state.imports);
                if let Some(ctx) = state.class_stack.last_mut() {
                    let kind = if method_name == Some("handle")
                        && (is_listener || classify_layer(&fqcn, short_name(&fqcn)) == Layer::Event)
                    {
                        EdgeKind::HandlesEvent
                    } else {
                        EdgeKind::TypeHint
                    };
                    ctx.pending_edges.push(Edge {
                        from: ctx.id.clone(),
                        to: format!("class:{fqcn}"),
                        kind,
                        confidence: Confidence::Detected,
                        label: None,
                        from_method: method_name.map(str::to_string),
                        file: Some(state.file.path.clone()),
                        line: Some(line),
                    });
                }
            }
        }
    }

    if let Some(return_type) = method_node.child_by_field_name("return_type") {
        let mut types = Vec::new();
        collect_type_names(return_type, state.source, &mut types);
        let line = return_type.start_position().row as u32 + 1;
        for raw_type in types {
            if NON_CLASS_TYPES
                .iter()
                .any(|kw| kw.eq_ignore_ascii_case(&raw_type))
            {
                continue;
            }
            let fqcn = resolve_fqcn(&raw_type, state.namespace.as_deref(), &state.imports);
            if let Some(ctx) = state.class_stack.last_mut() {
                ctx.pending_edges.push(Edge {
                    from: ctx.id.clone(),
                    to: format!("class:{fqcn}"),
                    kind: EdgeKind::TypeHint,
                    confidence: Confidence::Detected,
                    label: None,
                    from_method: method_name.map(str::to_string),
                    file: Some(state.file.path.clone()),
                    line: Some(line),
                });
            }
        }
    }
}

fn extract_property(state: &mut ExtractState<'_>, prop_node: TsNode<'_>) {
    let Some(ctx) = state.class_stack.last_mut() else {
        return;
    };

    let visibility = extract_php_visibility(prop_node, state.source);
    let signature = extract_header_signature(prop_node, state.source);

    let mut cursor = prop_node.walk();
    for child in prop_node.children(&mut cursor) {
        if child.kind() != "property_element" {
            continue;
        }
        let Some(name_node) = child.child_by_field_name("name") else {
            continue;
        };
        let prop_name = node_text(name_node, state.source).trim();
        let symbol_name = prop_name.trim_start_matches('$');
        if !symbol_name.is_empty()
            && !ctx
                .symbols
                .iter()
                .any(|s| s.kind == SymbolKind::Property && s.name == symbol_name)
        {
            ctx.symbols.push(Symbol {
                name: symbol_name.to_string(),
                kind: SymbolKind::Property,
                visibility,
                signature: signature.clone(),
                line: child.start_position().row as u32 + 1,
            });
        }

        let Some(default_value) = child.child_by_field_name("default_value") else {
            continue;
        };

        match prop_name {
            "$fillable" => {
                let items = extract_string_array_literals(default_value, state.source);
                if !items.is_empty() {
                    laravel_ext_mut(&mut ctx.signals).insert(
                        "fillable".to_string(),
                        Value::Array(items.into_iter().map(Value::String).collect()),
                    );
                }
            }
            "$hidden" => {
                let items = extract_string_array_literals(default_value, state.source);
                if !items.is_empty() {
                    laravel_ext_mut(&mut ctx.signals).insert(
                        "hidden".to_string(),
                        Value::Array(items.into_iter().map(Value::String).collect()),
                    );
                }
            }
            "$table" => {
                if let Some(table_name) = unquote_php_string(node_text(default_value, state.source))
                {
                    laravel_ext_mut(&mut ctx.signals)
                        .insert("table".to_string(), Value::String(table_name));
                }
            }
            "$afterCommit"
                if node_text(default_value, state.source)
                    .trim()
                    .eq_ignore_ascii_case("true") =>
            {
                ctx.signals.uses_after_commit = true;
            }
            _ => {}
        }
    }
}

fn extract_route_key(state: &mut ExtractState<'_>, body: TsNode<'_>) {
    if let Some(key) = find_returned_string(body, state.source) {
        if let Some(ctx) = state.class_stack.last_mut() {
            laravel_ext_mut(&mut ctx.signals).insert("route_key".to_string(), Value::String(key));
        }
    }
}

fn find_returned_string(node: TsNode<'_>, source: &[u8]) -> Option<String> {
    if node.kind() == "return_statement" {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if let Some(val) = unquote_php_string(node_text(child, source)) {
                return Some(val);
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if let Some(found) = find_returned_string(child, source) {
            return Some(found);
        }
    }
    None
}

fn extract_object_creation(state: &mut ExtractState<'_>, node: TsNode<'_>) {
    if state.anonymous_class_depth > 0 {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "anonymous_class" {
            return;
        }
        if matches!(child.kind(), "name" | "qualified_name") {
            let raw = node_text(child, state.source);
            if NON_CLASS_TYPES
                .iter()
                .any(|kw| kw.eq_ignore_ascii_case(raw.trim()))
            {
                return;
            }
            let fqcn = resolve_fqcn(raw, state.namespace.as_deref(), &state.imports);
            push_current_class_edge(
                state,
                format!("class:{fqcn}"),
                EdgeKind::TypeHint,
                None,
                node.start_position().row as u32 + 1,
            );
            return;
        }
    }
}

fn extract_instanceof(state: &mut ExtractState<'_>, node: TsNode<'_>) {
    if state.anonymous_class_depth > 0 {
        return;
    }
    let Some(op) = node.child_by_field_name("operator") else {
        return;
    };
    if node_text(op, state.source).trim() != "instanceof" {
        return;
    }
    let Some(right) = node.child_by_field_name("right") else {
        return;
    };
    if matches!(right.kind(), "name" | "qualified_name") {
        let raw = node_text(right, state.source);
        let fqcn = resolve_fqcn(raw, state.namespace.as_deref(), &state.imports);
        push_current_class_edge(
            state,
            format!("class:{fqcn}"),
            EdgeKind::TypeHint,
            None,
            node.start_position().row as u32 + 1,
        );
    }
}

fn extract_scoped_call(state: &mut ExtractState<'_>, node: TsNode<'_>) {
    if state.anonymous_class_depth > 0 {
        return;
    }
    let Some(scope_node) = node.child_by_field_name("scope") else {
        return;
    };
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let scope_raw = node_text(scope_node, state.source).trim();
    let method_raw = node_text(name_node, state.source).trim();
    let line = node.start_position().row as u32 + 1;
    let args = call_arguments(node);

    // Intra-class helper calls via self:: or static::
    if matches!(scope_raw, "self" | "static") {
        record_helper_call(state, method_raw);
        return;
    }

    if !matches!(scope_node.kind(), "name" | "qualified_name") {
        return;
    }

    let scope_fqcn = resolve_fqcn(scope_raw, state.namespace.as_deref(), &state.imports);
    let scope_short = short_name(&scope_fqcn);

    // DB facade runtime signals
    if scope_fqcn == "Illuminate\\Support\\Facades\\DB" {
        if let Some(ctx) = state.class_stack.last_mut() {
            match method_raw {
                "transaction" | "beginTransaction" => ctx.signals.uses_transaction = true,
                "afterCommit" => ctx.signals.uses_after_commit = true,
                _ => {}
            }
        }
        return;
    }

    // Gate::policy and Gate authorization checks
    if scope_fqcn == "Illuminate\\Support\\Facades\\Gate" {
        if method_raw == "policy" && args.len() >= 2 {
            let model_raw = args
                .first()
                .and_then(|a| strip_class_const(node_text(*a, state.source)));
            let policy_raw = args
                .get(1)
                .and_then(|a| strip_class_const(node_text(*a, state.source)));
            if let (Some(m), Some(p)) = (model_raw, policy_raw) {
                let model_fqcn = resolve_fqcn(m, state.namespace.as_deref(), &state.imports);
                let policy_fqcn = resolve_fqcn(p, state.namespace.as_deref(), &state.imports);
                state.edges.push(Edge {
                    from: format!("class:{model_fqcn}"),
                    to: format!("class:{policy_fqcn}"),
                    kind: EdgeKind::Custom("policy_for".to_string()),
                    confidence: Confidence::Detected,
                    label: None,
                    from_method: None,
                    file: Some(state.file.path.clone()),
                    line: Some(line),
                });
            }
        } else if GATE_AUTH_METHODS.contains(&method_raw) {
            let ability = args
                .first()
                .and_then(|a| unquote_php_string(node_text(*a, state.source)));
            let target = args
                .get(1)
                .and_then(|a| strip_class_const(node_text(*a, state.source)))
                .map(|c| resolve_fqcn(c, state.namespace.as_deref(), &state.imports))
                .map(|fqcn| format!("class:{fqcn}"))
                .unwrap_or_else(|| format!("class:{scope_fqcn}"));
            push_current_class_edge(
                state,
                target,
                EdgeKind::Custom("authorizes".to_string()),
                ability,
                line,
            );
        }
        return;
    }

    // Event::dispatch(new Evt)
    if scope_fqcn == "Illuminate\\Support\\Facades\\Event" && method_raw == "dispatch" {
        if let Some(first_arg) = args.first() {
            if let Some(target_fqcn) = extract_new_class_fqcn(
                *first_arg,
                state.source,
                state.namespace.as_deref(),
                &state.imports,
            ) {
                push_current_class_edge(
                    state,
                    format!("class:{target_fqcn}"),
                    EdgeKind::DispatchesEvent,
                    None,
                    line,
                );
            }
        }
        return;
    }

    // Inertia::render('Target', ...)
    if scope_fqcn == "Inertia\\Inertia" && method_raw == "render" {
        if let Some(target) = args
            .first()
            .and_then(|a| unquote_php_string(node_text(*a, state.source)))
        {
            push_page_render(state, target, "inertia", line);
        }
        return;
    }

    // View::make('Target', ...)
    if scope_fqcn == "Illuminate\\Support\\Facades\\View" && method_raw == "make" {
        if let Some(target) = args
            .first()
            .and_then(|a| unquote_php_string(node_text(*a, state.source)))
        {
            push_page_render(state, target, "blade", line);
        }
        return;
    }

    // Evt::dispatch(...) or Job::dispatch(...)
    if method_raw == "dispatch" {
        let target_layer = classify_layer(&scope_fqcn, scope_short);
        let kind = match target_layer {
            Layer::Job => EdgeKind::DispatchesJob,
            _ => EdgeKind::DispatchesEvent,
        };
        push_current_class_edge(state, format!("class:{scope_fqcn}"), kind, None, line);
        return;
    }

    // Static Eloquent reads / writes on imported or model-namespaced classes
    if is_known_model_ref(scope_raw, &scope_fqcn, &state.imports) {
        if ELOQUENT_WRITE_METHODS.contains(&method_raw) {
            push_current_class_edge(
                state,
                format!("class:{scope_fqcn}"),
                EdgeKind::Writes,
                Some(method_raw.to_string()),
                line,
            );
        } else if ELOQUENT_READ_METHODS.contains(&method_raw) {
            push_current_class_edge(
                state,
                format!("class:{scope_fqcn}"),
                EdgeKind::Reads,
                Some(method_raw.to_string()),
                line,
            );
        }
    }
}

fn extract_member_call(state: &mut ExtractState<'_>, node: TsNode<'_>) {
    if state.anonymous_class_depth > 0 {
        return;
    }
    let Some(object_node) = node.child_by_field_name("object") else {
        return;
    };
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    let object_raw = node_text(object_node, state.source).trim();
    let method_raw = node_text(name_node, state.source).trim();
    let line = node.start_position().row as u32 + 1;

    if object_raw == "$this" {
        record_helper_call(state, method_raw);
    }

    match method_raw {
        "lockForUpdate" | "sharedLock" => {
            if let Some(ctx) = state.class_stack.last_mut() {
                ctx.signals.uses_row_lock = true;
            }
        }
        "afterCommit" => {
            if let Some(ctx) = state.class_stack.last_mut() {
                ctx.signals.uses_after_commit = true;
            }
        }
        m if USER_AUTH_METHODS.contains(&m) => {
            let args = call_arguments(node);
            let ability = args
                .first()
                .and_then(|a| unquote_php_string(node_text(*a, state.source)));
            if ability.is_some() {
                let target = args
                    .get(1)
                    .and_then(|a| strip_class_const(node_text(*a, state.source)))
                    .map(|c| resolve_fqcn(c, state.namespace.as_deref(), &state.imports))
                    .map(|fqcn| format!("class:{fqcn}"))
                    .unwrap_or_else(|| "class:Illuminate\\Support\\Facades\\Gate".to_string());
                push_current_class_edge(
                    state,
                    target,
                    EdgeKind::Custom("authorizes".to_string()),
                    ability,
                    line,
                );
            }
        }
        _ => {}
    }
}

fn extract_function_call(state: &mut ExtractState<'_>, node: TsNode<'_>) {
    if state.anonymous_class_depth > 0 {
        return;
    }
    let Some(func_node) = node.child_by_field_name("function") else {
        return;
    };
    if !matches!(func_node.kind(), "name" | "qualified_name") {
        return;
    }
    let func_name = node_text(func_node, state.source)
        .trim()
        .trim_start_matches('\\');
    let args = call_arguments(node);
    let line = node.start_position().row as u32 + 1;

    match func_name {
        "event" => {
            if let Some(first_arg) = args.first() {
                if let Some(fqcn) = extract_new_class_fqcn(
                    *first_arg,
                    state.source,
                    state.namespace.as_deref(),
                    &state.imports,
                ) {
                    push_current_class_edge(
                        state,
                        format!("class:{fqcn}"),
                        EdgeKind::DispatchesEvent,
                        None,
                        line,
                    );
                }
            }
        }
        "dispatch" => {
            if let Some(first_arg) = args.first() {
                if let Some(fqcn) = extract_new_class_fqcn(
                    *first_arg,
                    state.source,
                    state.namespace.as_deref(),
                    &state.imports,
                ) {
                    push_current_class_edge(
                        state,
                        format!("class:{fqcn}"),
                        EdgeKind::DispatchesJob,
                        None,
                        line,
                    );
                }
            }
        }
        "inertia" => {
            if let Some(target) = args
                .first()
                .and_then(|a| unquote_php_string(node_text(*a, state.source)))
            {
                push_page_render(state, target, "inertia", line);
            }
        }
        "view" => {
            if let Some(target) = args
                .first()
                .and_then(|a| unquote_php_string(node_text(*a, state.source)))
            {
                push_page_render(state, target, "blade", line);
            }
        }
        _ => {}
    }
}

fn push_current_class_edge(
    state: &mut ExtractState<'_>,
    to: String,
    kind: EdgeKind,
    label: Option<String>,
    line: u32,
) {
    let Some(ctx) = state.class_stack.last_mut() else {
        return;
    };
    ctx.pending_edges.push(Edge {
        from: ctx.id.clone(),
        to,
        kind,
        confidence: Confidence::Detected,
        label,
        from_method: state.current_method.clone(),
        file: Some(state.file.path.clone()),
        line: Some(line),
    });
}

fn push_page_render(state: &mut ExtractState<'_>, target: String, framework: &str, line: u32) {
    let Some(ctx) = state.class_stack.last() else {
        return;
    };
    let mut metadata = BTreeMap::new();
    metadata.insert(
        "framework".to_string(),
        Value::String(framework.to_string()),
    );
    metadata.insert("line".to_string(), Value::Number(line.into()));
    if let Some(ref method) = state.current_method {
        metadata.insert("from_method".to_string(), Value::String(method.clone()));
    }
    state.link_refs.push(LinkRef {
        from_node_id: ctx.id.clone(),
        kind: "page_render".to_string(),
        target,
        metadata,
    });
}

fn record_helper_call(state: &mut ExtractState<'_>, callee: &str) {
    let Some(ref caller) = state.current_method else {
        return;
    };
    if callee.is_empty() || callee == caller || callee.starts_with('$') {
        return;
    }
    if let Some(ctx) = state.class_stack.last_mut() {
        ctx.callers_by_callee
            .entry(callee.to_string())
            .or_default()
            .insert(caller.clone());
    }
}

fn finalize_class(
    ctx: ClassContext,
    file_path: &str,
    nodes: &mut Vec<Node>,
    edges: &mut Vec<Edge>,
    file_symbols: &mut Vec<Symbol>,
) {
    file_symbols.extend(ctx.symbols.iter().cloned());
    nodes.push(Node {
        id: ctx.id.clone(),
        label: ctx.label,
        layer: ctx.layer,
        domain: ctx.domain,
        file: Some(file_path.to_string()),
        line: Some(ctx.line),
        signals: ctx.signals,
        symbols: ctx.symbols,
    });

    let mut seen = BTreeSet::new();
    for edge in ctx.pending_edges {
        if edge.from == edge.to {
            continue;
        }
        let Some(ref origin_method) = edge.from_method else {
            let key = edge_dedup_key(&edge);
            if seen.insert(key) {
                edges.push(edge);
            }
            continue;
        };

        let mut queue = VecDeque::new();
        let mut visited = BTreeSet::new();
        visited.insert(origin_method.clone());
        queue.push_back(origin_method.clone());

        while let Some(method) = queue.pop_front() {
            let mut propagated = edge.clone();
            propagated.from_method = Some(method.clone());
            let key = edge_dedup_key(&propagated);
            if seen.insert(key) {
                edges.push(propagated);
            }
            if let Some(callers) = ctx.callers_by_callee.get(&method) {
                for caller in callers {
                    if visited.insert(caller.clone()) {
                        queue.push_back(caller.clone());
                    }
                }
            }
        }
    }
}

fn edge_dedup_key(edge: &Edge) -> (String, String, String, Option<String>, Option<String>) {
    (
        edge.from.clone(),
        edge.to.clone(),
        edge.kind.as_str().to_string(),
        edge.label.clone(),
        edge.from_method.clone(),
    )
}

/// Returns `true` if `node` or any descendant declares a class, interface, trait, or enum.
pub(crate) fn has_type_declaration(node: TsNode<'_>) -> bool {
    match node.kind() {
        "class_declaration"
        | "interface_declaration"
        | "trait_declaration"
        | "enum_declaration" => true,
        _ => {
            let mut cursor = node.walk();
            let found = node.children(&mut cursor).any(has_type_declaration);
            found
        }
    }
}

/// Extracts the expression node for each argument of a PHP call node,
/// skipping named-argument labels, comments, and pass-by-reference modifiers.
pub(crate) fn call_arguments<'a>(call_node: TsNode<'a>) -> Vec<TsNode<'a>> {
    let Some(args_node) = call_node.child_by_field_name("arguments") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut cursor = args_node.walk();
    for arg in args_node.children(&mut cursor) {
        if arg.kind() == "argument" {
            let named_arg_label = arg.child_by_field_name("name").map(|n| n.id());
            let mut inner = arg.walk();
            let expr = arg.children(&mut inner).find(|c| {
                c.is_named()
                    && !matches!(c.kind(), "comment" | "reference_modifier")
                    && Some(c.id()) != named_arg_label
            });
            if let Some(expr) = expr {
                out.push(expr);
            }
        }
    }
    out
}

fn extract_new_class_fqcn(
    node: TsNode<'_>,
    source: &[u8],
    namespace: Option<&str>,
    imports: &BTreeMap<String, String>,
) -> Option<String> {
    if node.kind() != "object_creation_expression" {
        return None;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "anonymous_class" {
            return None;
        }
        if matches!(child.kind(), "name" | "qualified_name") {
            let raw = node_text(child, source);
            return Some(resolve_fqcn(raw, namespace, imports));
        }
    }
    None
}

fn extract_string_array_literals(node: TsNode<'_>, source: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    if node.kind() != "array_creation_expression" {
        return out;
    }
    let mut cursor = node.walk();
    for elem in node.children(&mut cursor) {
        if elem.kind() != "array_element_initializer" {
            continue;
        }
        let mut elem_cursor = elem.walk();
        for child in elem.children(&mut elem_cursor) {
            if let Some(val) = unquote_php_string(node_text(child, source)) {
                out.push(val);
            }
        }
    }
    out
}

fn resolve_type_node(
    node: TsNode<'_>,
    source: &[u8],
    namespace: Option<&str>,
    imports: &BTreeMap<String, String>,
) -> Option<String> {
    if matches!(node.kind(), "name" | "qualified_name") {
        let raw = node_text(node, source);
        if NON_CLASS_TYPES
            .iter()
            .any(|kw| kw.eq_ignore_ascii_case(raw.trim()))
        {
            return None;
        }
        Some(resolve_fqcn(raw, namespace, imports))
    } else {
        None
    }
}

fn collect_type_names(node: TsNode<'_>, source: &[u8], out: &mut Vec<String>) {
    match node.kind() {
        "name" | "qualified_name" => out.push(node_text(node, source).trim().to_string()),
        "named_type"
        | "optional_type"
        | "union_type"
        | "intersection_type"
        | "disjunctive_normal_form_type" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect_type_names(child, source, out);
            }
        }
        _ => {}
    }
}

fn classify_layer(fqcn: &str, short: &str) -> Layer {
    let segments: Vec<&str> = fqcn.split('\\').collect();
    if segments.contains(&"Controllers") || short.ends_with("Controller") {
        Layer::Controller
    } else if segments.contains(&"Requests") || short.ends_with("Request") {
        Layer::Request
    } else if segments.contains(&"Resources")
        || short.ends_with("Resource")
        || short.ends_with("Collection")
    {
        Layer::Resource
    } else if segments.contains(&"Notifications") || short.ends_with("Notification") {
        Layer::Notification
    } else if segments.contains(&"Mail") || short.ends_with("Mail") || short.ends_with("Mailable") {
        Layer::Mail
    } else if segments.contains(&"Rules") || short.ends_with("Rule") {
        Layer::Rule
    } else if segments.contains(&"Casts") || short.ends_with("Cast") {
        Layer::Cast
    } else if segments.contains(&"Observers") || short.ends_with("Observer") {
        Layer::Observer
    } else if segments.contains(&"Providers") || short.ends_with("Provider") {
        Layer::Provider
    } else if segments.contains(&"Commands") || short.ends_with("Command") {
        Layer::Command
    } else if segments.contains(&"Repositories") || short.ends_with("Repository") {
        Layer::Repository
    } else if segments.contains(&"DTOs")
        || segments.contains(&"Data")
        || short.ends_with("Dto")
        || short.ends_with("Data")
    {
        Layer::Dto
    } else if segments.contains(&"Seeders") || short.ends_with("Seeder") {
        Layer::Seeder
    } else if segments.contains(&"Factories") || short.ends_with("Factory") {
        Layer::Factory
    } else if segments.contains(&"Enums") {
        Layer::Enum
    } else if segments.contains(&"Traits") || segments.contains(&"Concerns") {
        Layer::Trait
    } else if segments.contains(&"Actions") || short.ends_with("Action") {
        Layer::Action
    } else if segments.contains(&"Services") || short.ends_with("Service") {
        Layer::Service
    } else if segments.contains(&"Models") {
        Layer::Model
    } else if segments.contains(&"Events") || short.ends_with("Event") {
        Layer::Event
    } else if segments.contains(&"Listeners") || short.ends_with("Listener") {
        Layer::Listener
    } else if segments.contains(&"Jobs") || short.ends_with("Job") {
        Layer::Job
    } else if segments.contains(&"Policies") || short.ends_with("Policy") {
        Layer::Policy
    } else if segments.contains(&"Middleware") {
        Layer::Middleware
    } else {
        Layer::Other
    }
}

fn domain_from_fqcn(fqcn: &str) -> Option<String> {
    let segments: Vec<&str> = fqcn.split('\\').collect();
    if segments.len() < 2 {
        return None;
    }
    let ns_segments = &segments[..segments.len() - 1];
    for marker in ["Domain", "Domains"] {
        if let Some(pos) = ns_segments.iter().position(|s| *s == marker) {
            if let Some(domain) = ns_segments.get(pos + 1) {
                return Some((*domain).to_string());
            }
        }
    }
    for marker in [
        "Controllers",
        "Actions",
        "Services",
        "Models",
        "Events",
        "Listeners",
        "Jobs",
        "Policies",
        "Middleware",
    ] {
        if let Some(pos) = ns_segments.iter().position(|s| *s == marker) {
            if let Some(domain) = ns_segments.get(pos + 1) {
                return Some((*domain).to_string());
            }
        }
    }
    ns_segments.last().map(|s| (*s).to_string())
}

fn is_known_model_ref(raw: &str, fqcn: &str, imports: &BTreeMap<String, String>) -> bool {
    let is_facade = FACADE_ALIASES.iter().any(|(_, target)| *target == fqcn);
    if is_facade {
        return false;
    }
    fqcn.split('\\').any(|seg| seg == "Models")
        || imports
            .values()
            .any(|v| v == fqcn && v.split('\\').any(|seg| seg == "Models"))
        || (imports.contains_key(raw) && fqcn.contains("\\Models\\"))
}

fn laravel_ext_mut(signals: &mut RuntimeSignals) -> &mut BTreeMap<String, Value> {
    signals.extensions.entry("laravel".to_string()).or_default()
}

fn short_name(fqcn: &str) -> &str {
    fqcn.rsplit('\\').next().unwrap_or(fqcn)
}

fn node_text<'a>(node: TsNode<'_>, source: &'a [u8]) -> &'a str {
    node.utf8_text(source).unwrap_or("")
}

fn extract_php_visibility(node: TsNode<'_>, source: &[u8]) -> SymbolVisibility {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "visibility_modifier" {
            return match node_text(child, source).trim() {
                "private" => SymbolVisibility::Private,
                "protected" => SymbolVisibility::Protected,
                _ => SymbolVisibility::Public,
            };
        }
    }
    SymbolVisibility::Public
}

fn extract_header_signature(node: TsNode<'_>, source: &[u8]) -> Option<String> {
    let raw = node_text(node, source);
    let end = raw.find(['{', ';']).unwrap_or(raw.len());
    let collapsed: String = raw[..end].split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    if collapsed.chars().count() > 200 {
        let truncated: String = collapsed.chars().take(200).collect();
        Some(truncated)
    } else {
        Some(collapsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compute_content_hash;

    fn file_input(path: &str, content: &str) -> FileInput {
        FileInput {
            path: path.to_string(),
            content: content.to_string(),
            content_hash: compute_content_hash(content),
        }
    }

    #[test]
    fn helpers_unquote_strip_and_resolve_fqcn() {
        assert_eq!(
            unquote_php_string("'Users/Index'"),
            Some("Users/Index".into())
        );
        assert_eq!(
            unquote_php_string("\"it\\'s\\nok\""),
            Some("it\\'s\nok".into())
        );
        assert_eq!(unquote_php_string("'it\\'s'"), Some("it's".into()));
        assert_eq!(unquote_php_string("not_quoted"), None);

        assert_eq!(strip_class_const("User::class"), Some("User"));
        assert_eq!(
            strip_class_const("\\App\\Models\\User::class"),
            Some("\\App\\Models\\User")
        );
        assert_eq!(strip_class_const("User::FOO"), None);

        let mut imports = BTreeMap::new();
        imports.insert("Account".to_string(), "App\\Models\\User".to_string());
        assert_eq!(
            resolve_fqcn("Account", Some("App\\Http\\Controllers"), &imports),
            "App\\Models\\User"
        );
        assert_eq!(
            resolve_fqcn("Gate", Some("App\\Http\\Controllers"), &imports),
            "Illuminate\\Support\\Facades\\Gate"
        );
        assert_eq!(
            resolve_fqcn("\\Custom\\Thing", Some("App\\Http\\Controllers"), &imports),
            "Custom\\Thing"
        );
        assert_eq!(
            resolve_fqcn("LocalHelper", Some("App\\Services"), &imports),
            "App\\Services\\LocalHelper"
        );
    }

    #[test]
    fn extracts_grouped_and_aliased_imports() {
        let code = r#"<?php
namespace App\Http\Controllers;

use App\Models\{User, Post as Article};
use App\Actions\LeaveAction;
use function App\Helpers\format_name;
use const App\Constants\MAX_ITEMS;

class GroupController {}
"#;
        let (tree, diags) = parse_php("app/Http/Controllers/GroupController.php", code).unwrap();
        assert!(diags.is_empty());
        let (ns, imports) = extract_namespace_and_imports(tree.root_node(), code.as_bytes());
        assert_eq!(ns.as_deref(), Some("App\\Http\\Controllers"));
        assert_eq!(
            imports.get("User").map(String::as_str),
            Some("App\\Models\\User")
        );
        assert_eq!(
            imports.get("Article").map(String::as_str),
            Some("App\\Models\\Post")
        );
        assert_eq!(
            imports.get("LeaveAction").map(String::as_str),
            Some("App\\Actions\\LeaveAction")
        );
        assert!(!imports.contains_key("format_name"));
        assert!(!imports.contains_key("MAX_ITEMS"));
    }

    #[test]
    fn extracts_policy_events_signals_and_page_renders() {
        let code = r#"<?php
namespace App\Http\Controllers;

use App\Events\ItemUpdated;
use App\Models\Item;
use App\Policies\ItemPolicy;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Inertia\Inertia;

class ItemController
{
    public function update(Item $item, \App\Models\User $user)
    {
        Gate::policy(Item::class, ItemPolicy::class);
        Gate::authorize('update', Item::class);
        $user->can('edit', Item::class);

        DB::transaction(function () use ($item) {
            $locked = Item::whereKey($item->id)->lockForUpdate()->firstOrFail();
            Item::update(['name' => $locked->name]);
            DB::afterCommit(function () {
                ItemUpdated::dispatch();
            });
        });

        return Inertia::render('Items/Edit');
    }

    public function show()
    {
        return view('items.show');
    }
}
"#;
        let facts =
            extract_php(&file_input("app/Http/Controllers/ItemController.php", code)).unwrap();
        assert!(facts.diagnostics.is_empty());
        assert_eq!(facts.nodes.len(), 1);
        let node = &facts.nodes[0];
        assert_eq!(node.id, "class:App\\Http\\Controllers\\ItemController");
        assert_eq!(node.layer, Layer::Controller);
        assert!(node.signals.uses_transaction);
        assert!(node.signals.uses_row_lock);
        assert!(node.signals.uses_after_commit);

        assert!(facts.edges.iter().any(|e| {
            e.kind == EdgeKind::Custom("policy_for".into())
                && e.from == "class:App\\Models\\Item"
                && e.to == "class:App\\Policies\\ItemPolicy"
        }));
        assert!(facts.edges.iter().any(|e| {
            e.kind == EdgeKind::Custom("authorizes".into())
                && e.label.as_deref() == Some("update")
                && e.from_method.as_deref() == Some("update")
        }));
        assert!(facts.edges.iter().any(|e| {
            e.kind == EdgeKind::Custom("authorizes".into())
                && e.label.as_deref() == Some("edit")
                && e.from_method.as_deref() == Some("update")
        }));
        assert!(facts.edges.iter().any(|e| {
            e.kind == EdgeKind::DispatchesEvent
                && e.to == "class:App\\Events\\ItemUpdated"
                && e.from_method.as_deref() == Some("update")
        }));
        assert!(facts.edges.iter().any(|e| {
            e.kind == EdgeKind::Reads
                && e.to == "class:App\\Models\\Item"
                && e.from_method.as_deref() == Some("update")
        }));
        assert!(facts.edges.iter().any(|e| {
            e.kind == EdgeKind::Writes
                && e.to == "class:App\\Models\\Item"
                && e.from_method.as_deref() == Some("update")
        }));

        assert_eq!(facts.link_refs.len(), 2);
        assert_eq!(facts.link_refs[0].target, "Items/Edit");
        assert_eq!(facts.link_refs[0].metadata["framework"], "inertia");
        assert_eq!(facts.link_refs[0].metadata["from_method"], "update");
        assert_eq!(facts.link_refs[1].target, "items.show");
        assert_eq!(facts.link_refs[1].metadata["framework"], "blade");
        assert_eq!(facts.link_refs[1].metadata["from_method"], "show");
    }

    #[test]
    fn extracts_model_signals_and_ignores_anonymous_classes() {
        let code = r#"<?php
namespace App\Models;

class Account extends Model
{
    protected $table = 'accounts';
    protected $fillable = ['name', 'email'];
    protected $hidden = ['password'];
    public $afterCommit = true;

    public static function booted(): void
    {
        $anon = new class {
            public function helper(): void {}
        };
    }

    public function getRouteKeyName(): string
    {
        return 'slug';
    }
}
"#;
        let facts = extract_php(&file_input("app/Models/Account.php", code)).unwrap();
        assert_eq!(facts.nodes.len(), 1);
        let node = &facts.nodes[0];
        assert_eq!(node.layer, Layer::Model);
        assert!(node.signals.has_lifecycle_hook);
        assert!(node.signals.uses_after_commit);
        let ext = node.signals.extensions.get("laravel").unwrap();
        assert_eq!(ext.get("table"), Some(&Value::String("accounts".into())));
        assert_eq!(ext.get("route_key"), Some(&Value::String("slug".into())));
        assert_eq!(
            ext.get("fillable"),
            Some(&serde_json::json!(["name", "email"]))
        );
        assert_eq!(ext.get("hidden"), Some(&serde_json::json!(["password"])));
    }

    #[test]
    fn propagates_intra_class_helper_calls_safely_with_cycles() {
        let code = r#"<?php
namespace App\Http\Controllers;

use App\Events\MemberRemoved;

class MembershipController
{
    public function leave()
    {
        $this->executeLeave();
    }

    protected function executeLeave()
    {
        $this->cycleGuard();
        MemberRemoved::dispatch();
    }

    protected function cycleGuard()
    {
        self::executeLeave();
    }

    public function join()
    {
        return null;
    }
}
"#;
        let facts = extract_php(&file_input(
            "app/Http/Controllers/MembershipController.php",
            code,
        ))
        .unwrap();
        let dispatch_methods: BTreeSet<&str> = facts
            .edges
            .iter()
            .filter(|e| e.kind == EdgeKind::DispatchesEvent)
            .filter_map(|e| e.from_method.as_deref())
            .collect();
        assert!(dispatch_methods.contains("executeLeave"));
        assert!(dispatch_methods.contains("leave"));
        assert!(dispatch_methods.contains("cycleGuard"));
        assert!(!dispatch_methods.contains("join"));
        assert!(facts.edges.iter().all(|e| e.from != e.to));
    }

    #[test]
    fn malformed_php_emits_warning_diagnostic_with_line() {
        let code = "<?php\nnamespace App\\Models;\nclass Broken {\n    public function (\n";
        let facts = extract_php(&file_input("app/Models/Broken.php", code)).unwrap();
        assert_eq!(facts.diagnostics.len(), 1);
        assert_eq!(facts.diagnostics[0].severity, DiagnosticSeverity::Warning);
        assert!(facts.diagnostics[0].message.contains("line"));
    }

    #[test]
    fn resolves_root_prefixed_and_use_root_prefixed_facade_aliases() {
        let code = r#"<?php
namespace App\Http\Controllers;

use \Gate;

class AliasController
{
    public function store()
    {
        \DB::transaction(function () {
            Gate::authorize('create');
            \Gate::authorize('store');
        });

        return \Inertia::render('Aliases/Create');
    }
}
"#;
        let facts = extract_php(&file_input(
            "app/Http/Controllers/AliasController.php",
            code,
        ))
        .unwrap();
        assert!(facts.diagnostics.is_empty());

        let node = &facts.nodes[0];
        assert!(node.signals.uses_transaction);

        let abilities: BTreeSet<&str> = facts
            .edges
            .iter()
            .filter(|e| e.kind == EdgeKind::Custom("authorizes".into()))
            .filter_map(|e| e.label.as_deref())
            .collect();
        assert!(abilities.contains("create"));
        assert!(abilities.contains("store"));

        assert_eq!(facts.link_refs.len(), 1);
        assert_eq!(facts.link_refs[0].target, "Aliases/Create");
        assert_eq!(facts.link_refs[0].metadata["framework"], "inertia");
    }

    #[test]
    fn declared_fqcn_ignores_facade_aliases_and_matching_imports() {
        let cases = [
            ("Event", Layer::Model),
            ("Route", Layer::Model),
            ("View", Layer::Model),
            ("Schema", Layer::Model),
        ];
        for (name, expected_layer) in cases {
            let code = format!("<?php\nnamespace App\\Models;\nclass {name} {{}}\n");
            let path = format!("app/Models/{name}.php");
            let facts = extract_php(&file_input(&path, &code)).unwrap();
            assert_eq!(facts.nodes.len(), 1);
            assert_eq!(facts.nodes[0].id, format!("class:App\\Models\\{name}"));
            assert_eq!(facts.nodes[0].label, name);
            assert_eq!(facts.nodes[0].layer, expected_layer);
        }

        let code = r#"<?php
namespace App\Models;

use App\External\Event as Event;
use App\Events\Ping;

class Event
{
    public function make(): Event
    {
        return new Event();
    }
}

interface View {}
trait Route {}
enum Schema {}
"#;
        let facts = extract_php(&file_input("app/Models/Event.php", code)).unwrap();
        assert!(facts.diagnostics.is_empty());

        let node_ids: BTreeSet<&str> = facts.nodes.iter().map(|n| n.id.as_str()).collect();
        assert!(node_ids.contains("class:App\\Models\\Event"));
        assert!(node_ids.contains("class:App\\Models\\View"));
        assert!(node_ids.contains("class:App\\Models\\Route"));
        assert!(node_ids.contains("class:App\\Models\\Schema"));
        assert!(!node_ids
            .iter()
            .any(|id| id.contains("Illuminate\\Support\\Facades\\")));

        // References inside method signatures/bodies still resolve via resolve_fqcn (imports).
        assert!(facts.edges.iter().any(|e| {
            e.from == "class:App\\Models\\Event"
                && e.to == "class:App\\External\\Event"
                && e.kind == EdgeKind::TypeHint
                && e.from_method.as_deref() == Some("make")
        }));
    }

    #[test]
    fn extracts_inheritance_handles_event_new_instanceof_and_dispatches_job() {
        let code = r#"<?php
namespace App\Listeners;

use App\Contracts\HandlesOrders;
use App\Events\OrderPlaced;
use App\Jobs\SendReceiptJob;
use App\Models\Order;
use App\Support\BaseListener;

class SendReceiptListener extends BaseListener implements HandlesOrders
{
    public function handle(OrderPlaced $event): void
    {
        $helper = new Order();
        if ($helper instanceof Order) {
            SendReceiptJob::dispatch();
            dispatch(new SendReceiptJob());
        }
    }
}
"#;
        let facts =
            extract_php(&file_input("app/Listeners/SendReceiptListener.php", code)).unwrap();
        assert!(facts.diagnostics.is_empty());

        let from = "class:App\\Listeners\\SendReceiptListener";
        assert!(facts.edges.iter().any(|e| {
            e.from == from
                && e.to == "class:App\\Support\\BaseListener"
                && e.kind == EdgeKind::Extends
        }));
        assert!(facts.edges.iter().any(|e| {
            e.from == from
                && e.to == "class:App\\Contracts\\HandlesOrders"
                && e.kind == EdgeKind::Implements
        }));
        assert!(facts.edges.iter().any(|e| {
            e.from == from
                && e.to == "class:App\\Events\\OrderPlaced"
                && e.kind == EdgeKind::HandlesEvent
                && e.from_method.as_deref() == Some("handle")
        }));
        assert!(facts.edges.iter().any(|e| {
            e.from == from
                && e.to == "class:App\\Models\\Order"
                && e.kind == EdgeKind::TypeHint
                && e.from_method.as_deref() == Some("handle")
        }));
        assert!(facts.edges.iter().any(|e| {
            e.from == from
                && e.to == "class:App\\Jobs\\SendReceiptJob"
                && e.kind == EdgeKind::DispatchesJob
                && e.from_method.as_deref() == Some("handle")
        }));
    }

    #[test]
    fn extracts_interface_trait_enum_and_multi_namespace_declarations() {
        let code = r#"<?php
namespace App\Contracts {
    interface Billable {}
}

namespace App\Concerns {
    trait HasInvoices {}
}

namespace App\Enums {
    enum InvoiceStatus: string
    {
        case Draft = 'draft';
        case Paid = 'paid';
    }
}
"#;
        let facts = extract_php(&file_input("app/Types.php", code)).unwrap();
        assert!(facts.diagnostics.is_empty());

        let node_ids: BTreeSet<&str> = facts.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(node_ids.len(), 3);
        assert!(node_ids.contains("class:App\\Contracts\\Billable"));
        assert!(node_ids.contains("class:App\\Concerns\\HasInvoices"));
        assert!(node_ids.contains("class:App\\Enums\\InvoiceStatus"));
    }

    #[test]
    fn extracts_php_class_property_and_method_symbols_with_visibility_signature_and_line() {
        let code = r#"<?php
namespace App\Services;

class PaymentService extends BaseService
{
    private string $apiKey;

    protected int $timeout = 30;

    public function charge(int $amount): bool
    {
        return $this->authorize($amount);
    }

    protected function authorize(int $amount): bool
    {
        return true;
    }

    private function logAttempt(): void {}
}
"#;
        let facts = extract_php(&file_input("app/Services/PaymentService.php", code)).unwrap();
        assert!(facts.diagnostics.is_empty());
        assert_eq!(facts.nodes.len(), 1);
        let node = &facts.nodes[0];
        assert_eq!(node.symbols.len(), 6);
        assert_eq!(facts.symbols, node.symbols);

        assert_eq!(node.symbols[0].name, "PaymentService");
        assert_eq!(node.symbols[0].kind, SymbolKind::Class);
        assert_eq!(node.symbols[0].visibility, SymbolVisibility::Public);
        assert_eq!(
            node.symbols[0].signature.as_deref(),
            Some("class PaymentService extends BaseService")
        );
        assert_eq!(node.symbols[0].line, 4);

        assert_eq!(node.symbols[1].name, "apiKey");
        assert_eq!(node.symbols[1].kind, SymbolKind::Property);
        assert_eq!(node.symbols[1].visibility, SymbolVisibility::Private);
        assert_eq!(
            node.symbols[1].signature.as_deref(),
            Some("private string $apiKey")
        );
        assert_eq!(node.symbols[1].line, 6);

        assert_eq!(node.symbols[2].name, "timeout");
        assert_eq!(node.symbols[2].kind, SymbolKind::Property);
        assert_eq!(node.symbols[2].visibility, SymbolVisibility::Protected);
        assert_eq!(node.symbols[2].line, 8);

        assert_eq!(node.symbols[3].name, "charge");
        assert_eq!(node.symbols[3].kind, SymbolKind::Method);
        assert_eq!(node.symbols[3].visibility, SymbolVisibility::Public);
        assert_eq!(
            node.symbols[3].signature.as_deref(),
            Some("public function charge(int $amount): bool")
        );
        assert_eq!(node.symbols[3].line, 10);

        assert_eq!(node.symbols[4].name, "authorize");
        assert_eq!(node.symbols[4].visibility, SymbolVisibility::Protected);
        assert_eq!(node.symbols[4].line, 15);

        assert_eq!(node.symbols[5].name, "logAttempt");
        assert_eq!(node.symbols[5].visibility, SymbolVisibility::Private);
        assert_eq!(node.symbols[5].line, 20);
    }
}
