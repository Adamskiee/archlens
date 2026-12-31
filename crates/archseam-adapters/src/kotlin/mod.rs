use std::collections::BTreeMap;
use std::path::Path;

use archseam_core::{
    ArchGraph, Confidence, Edge, EdgeKind, Layer, LinkRef, Node, RuntimeSignals, ScanDiagnostic,
    SymbolKind,
};
use serde_json::Value;

use crate::walk::{has_matching_file, walk_files};
use crate::{Adapter, FileFacts, FileInput, ScanError};

use self::extract::{extract_kotlin, KotlinTypeKind};

pub(crate) mod extract;

pub(crate) const ADAPTER_NAME: &str = "kotlin";

const WATCH_PATHS: &[&str] = &["src", "app/src"];
const EXTENSIONS: &[&str] = &["kt", "kts"];
const GRADLE_MARKERS: &[&str] = &[
    "build.gradle.kts",
    "build.gradle",
    "settings.gradle.kts",
    "settings.gradle",
];
const GENERIC_PACKAGE_SEGMENTS: &[&str] = &[
    "controller",
    "controllers",
    "service",
    "services",
    "model",
    "models",
    "entity",
    "entities",
    "repository",
    "repositories",
    "viewmodel",
    "viewmodels",
    "activity",
    "activities",
    "fragment",
    "fragments",
    "usecase",
    "usecases",
    "dto",
    "dtos",
    "event",
    "events",
    "middleware",
    "interceptor",
    "filter",
    "ui",
    "data",
    "domain",
    "util",
    "utils",
];

/// Static tree-sitter adapter for Kotlin source files.
pub struct KotlinAdapter;

impl Adapter for KotlinAdapter {
    fn name(&self) -> &'static str {
        ADAPTER_NAME
    }

    fn supports(&self, project_root: &Path) -> bool {
        GRADLE_MARKERS
            .iter()
            .any(|marker| project_root.join(marker).is_file())
            || has_matching_file(project_root, WATCH_PATHS, EXTENSIONS, &[])
    }

    fn watch_paths(&self) -> &'static [&'static str] {
        WATCH_PATHS
    }

    fn discover_files(&self, project_root: &Path) -> Result<Vec<String>, ScanError> {
        walk_files(project_root, WATCH_PATHS, EXTENSIONS, &[])
    }

    fn extract_file(&self, _project_root: &Path, file: &FileInput) -> Result<FileFacts, ScanError> {
        let extracted = extract_kotlin(&file.path, &file.content)?;
        let package = extracted.package.as_deref();

        let (node_id, label, line) = match &extracted.primary_type {
            Some(primary) => {
                let fqn = match package {
                    Some(pkg) => format!("{pkg}.{}", primary.name),
                    None => primary.name.clone(),
                };
                (format!("kotlin:{fqn}"), primary.name.clone(), primary.line)
            }
            None => (
                format!("kotlin:{}", file.path),
                file_stem(&file.path),
                1,
            ),
        };

        let layer = classify_layer(
            &label,
            package,
            &file.path,
            extracted.has_composable,
        );
        let domain = derive_domain(&file.path, package);

        let mut link_refs = Vec::new();
        for import_entry in extracted.imports {
            let mut metadata = BTreeMap::new();
            metadata.insert("line".to_string(), Value::from(import_entry.line));
            metadata.insert("wildcard".to_string(), Value::Bool(import_entry.is_wildcard));
            link_refs.push(LinkRef {
                from_node_id: node_id.clone(),
                kind: "kotlin_import".to_string(),
                target: import_entry.target,
                metadata,
            });
        }

        for supertype in extracted.supertypes {
            let mut metadata = BTreeMap::new();
            metadata.insert("line".to_string(), Value::from(supertype.line));
            metadata.insert(
                "is_constructor_call".to_string(),
                Value::Bool(supertype.is_constructor_call),
            );
            if let Some(pkg) = package {
                metadata.insert("package".to_string(), Value::String(pkg.to_string()));
            }
            link_refs.push(LinkRef {
                from_node_id: node_id.clone(),
                kind: "kotlin_supertype".to_string(),
                target: supertype.name,
                metadata,
            });
        }

        let mut signals = RuntimeSignals::default();
        if let Some(primary) = &extracted.primary_type {
            let type_kind = match primary.kind {
                KotlinTypeKind::DataClass => Some("data_class"),
                KotlinTypeKind::SealedClass => Some("sealed_class"),
                KotlinTypeKind::EnumClass => Some("enum_class"),
                KotlinTypeKind::Interface => Some("interface"),
                KotlinTypeKind::Object => Some("object"),
                KotlinTypeKind::Class => None,
            };
            if let Some(kind_name) = type_kind {
                signals
                    .extensions
                    .entry("kotlin".to_string())
                    .or_default()
                    .insert("type_kind".to_string(), Value::String(kind_name.to_string()));
            }
        }

        let node = Node {
            id: node_id,
            label,
            layer,
            domain,
            file: Some(file.path.clone()),
            line: Some(line),
            signals,
            symbols: extracted.symbols.clone(),
        };

        Ok(FileFacts {
            adapter: ADAPTER_NAME.to_string(),
            path: file.path.clone(),
            content_hash: file.content_hash.clone(),
            nodes: vec![node],
            edges: Vec::new(),
            link_refs,
            diagnostics: extracted.diagnostics,
            symbols: extracted.symbols,
        })
    }

    fn resolve(&self, facts: &[FileFacts], graph: &mut ArchGraph) -> Vec<ScanDiagnostic> {
        let mut by_fqn: BTreeMap<String, String> = BTreeMap::new();
        let mut by_simple: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut by_pkg_simple: BTreeMap<(String, String), String> = BTreeMap::new();
        let mut is_interface_by_id: BTreeMap<String, bool> = BTreeMap::new();
        let mut imports_by_node: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for fact in facts {
            if fact.adapter != ADAPTER_NAME {
                continue;
            }
            for node in &fact.nodes {
                graph.add_node(node.clone());
                if let Some(fqn) = node.id.strip_prefix("kotlin:") {
                    by_fqn.insert(fqn.to_string(), node.id.clone());
                    let simple = fqn.rsplit('.').next().unwrap_or(fqn);
                    by_simple
                        .entry(simple.to_string())
                        .or_default()
                        .push(node.id.clone());
                    if let Some((pkg, name)) = fqn.rsplit_once('.') {
                        by_pkg_simple.insert((pkg.to_string(), name.to_string()), node.id.clone());
                    }
                }
                let is_iface = node
                    .symbols
                    .iter()
                    .find(|sym| sym.name == node.label)
                    .is_some_and(|sym| sym.kind == SymbolKind::Interface);
                is_interface_by_id.insert(node.id.clone(), is_iface);
            }
            for edge in &fact.edges {
                graph.add_edge(edge.clone());
            }
            for link_ref in &fact.link_refs {
                if link_ref.kind == "kotlin_import" {
                    let is_wildcard = link_ref
                        .metadata
                        .get("wildcard")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if !is_wildcard {
                        imports_by_node
                            .entry(link_ref.from_node_id.clone())
                            .or_default()
                            .push(link_ref.target.clone());
                    }
                }
            }
        }

        for fact in facts {
            if fact.adapter != ADAPTER_NAME {
                continue;
            }
            for link_ref in &fact.link_refs {
                let line = link_ref
                    .metadata
                    .get("line")
                    .and_then(Value::as_u64)
                    .map(|n| n as u32);
                match link_ref.kind.as_str() {
                    "kotlin_import" => {
                        let is_wildcard = link_ref
                            .metadata
                            .get("wildcard")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        if is_wildcard {
                            continue;
                        }
                        if let Some(target_id) = by_fqn.get(&link_ref.target) {
                            if target_id == &link_ref.from_node_id {
                                continue;
                            }
                            graph.add_edge(Edge {
                                from: link_ref.from_node_id.clone(),
                                to: target_id.clone(),
                                kind: EdgeKind::Imports,
                                confidence: Confidence::Detected,
                                label: Some(link_ref.target.clone()),
                                from_method: None,
                                file: Some(fact.path.clone()),
                                line,
                            });
                        }
                    }
                    "kotlin_supertype" => {
                        let pkg = link_ref.metadata.get("package").and_then(Value::as_str);
                        let imports = imports_by_node
                            .get(&link_ref.from_node_id)
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        let Some(target_id) = resolve_type_target(
                            &link_ref.target,
                            pkg,
                            imports,
                            &by_fqn,
                            &by_pkg_simple,
                            &by_simple,
                        ) else {
                            continue;
                        };
                        if target_id == link_ref.from_node_id {
                            continue;
                        }
                        let is_constructor_call = link_ref
                            .metadata
                            .get("is_constructor_call")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let target_is_interface = is_interface_by_id
                            .get(&target_id)
                            .copied()
                            .unwrap_or(false);
                        let kind = if target_is_interface || !is_constructor_call {
                            EdgeKind::Implements
                        } else {
                            EdgeKind::Extends
                        };
                        graph.add_edge(Edge {
                            from: link_ref.from_node_id.clone(),
                            to: target_id,
                            kind,
                            confidence: Confidence::Detected,
                            label: Some(link_ref.target.clone()),
                            from_method: None,
                            file: Some(fact.path.clone()),
                            line,
                        });
                    }
                    _ => {}
                }
            }
        }

        Vec::new()
    }
}

fn resolve_type_target(
    raw_target: &str,
    package: Option<&str>,
    imports: &[String],
    by_fqn: &BTreeMap<String, String>,
    by_pkg_simple: &BTreeMap<(String, String), String>,
    by_simple: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    if let Some(id) = by_fqn.get(raw_target) {
        return Some(id.clone());
    }

    let simple = raw_target.rsplit('.').next().unwrap_or(raw_target);
    for imp in imports {
        if imp.rsplit('.').next() == Some(simple) {
            if let Some(id) = by_fqn.get(imp) {
                return Some(id.clone());
            }
        }
    }

    if let Some(pkg) = package {
        if let Some(id) = by_pkg_simple.get(&(pkg.to_string(), simple.to_string())) {
            return Some(id.clone());
        }
    }

    match by_simple.get(simple) {
        Some(matches) if matches.len() == 1 => Some(matches[0].clone()),
        _ => None,
    }
}

fn classify_layer(
    label: &str,
    package: Option<&str>,
    path: &str,
    has_composable: bool,
) -> Layer {
    let lower_pkg = package.unwrap_or_default().to_ascii_lowercase();
    let lower_path = path.to_ascii_lowercase();

    if label.ends_with("Controller")
        || (label.ends_with("Resource")
            && (lower_pkg.contains("controller") || lower_path.contains("/controller")))
    {
        Layer::Controller
    } else if label.ends_with("Service") {
        Layer::Service
    } else if label.ends_with("ViewModel") {
        Layer::Custom("viewmodel".to_string())
    } else if label.ends_with("Model") || label.ends_with("Entity") {
        Layer::Model
    } else if label.ends_with("Event") {
        Layer::Event
    } else if label.ends_with("Middleware")
        || label.ends_with("Interceptor")
        || label.ends_with("Filter")
    {
        Layer::Middleware
    } else if label.ends_with("Repository") || label.ends_with("Dao") {
        Layer::Custom("repository".to_string())
    } else if label.ends_with("Activity") {
        Layer::Custom("activity".to_string())
    } else if label.ends_with("Fragment") {
        Layer::Custom("fragment".to_string())
    } else if label.ends_with("UseCase") || label.ends_with("Interactor") {
        Layer::Custom("usecase".to_string())
    } else if label.ends_with("Dto")
        || label.ends_with("Request")
        || label.ends_with("Response")
    {
        Layer::Custom("dto".to_string())
    } else if has_composable {
        Layer::Custom("composable".to_string())
    } else {
        Layer::Other
    }
}

fn derive_domain(path: &str, package: Option<&str>) -> Option<String> {
    let lower = path.to_ascii_lowercase();
    for marker in ["/features/", "/feature/"] {
        if let Some(idx) = lower.find(marker) {
            let after = &path[idx + marker.len()..];
            if let Some(segment) = after.split('/').next() {
                if !segment.is_empty() && !segment.contains('.') {
                    return Some(title_case(segment));
                }
            }
        }
    }

    if let Some(pkg) = package {
        let segments: Vec<&str> = pkg.split('.').filter(|s| !s.is_empty()).collect();
        let candidate = if segments.len() >= 4 {
            Some(segments[3])
        } else if segments.len() == 3 {
            Some(segments[2])
        } else {
            None
        };
        if let Some(candidate) = candidate {
            if !GENERIC_PACKAGE_SEGMENTS.contains(&candidate.to_ascii_lowercase().as_str()) {
                return Some(title_case(candidate));
            }
        }
    }

    None
}

fn title_case(segment: &str) -> String {
    let mut chars = segment.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string()
}
