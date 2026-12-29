use std::collections::BTreeMap;

use archseam_core::{
    ArchGraph, Confidence, DiagnosticSeverity, Edge, EdgeKind, FileFacts, Layer, ScanDiagnostic,
};
use serde_json::Value;

use crate::typescript::{normalize_page_stem, ADAPTER_NAME as TS_ADAPTER_NAME};
use crate::CrossAdapterLinker;

const LINKER_NAME: &str = "inertia-page-linker";

/// Cross-adapter Stage 2 linker connecting backend `page_render` references (such as
/// `Inertia::render(...)`, `inertia(...)`, `Route::view(...)`, and `view(...)`) to
/// extracted TypeScript/TSX/JSX/Vue page or component nodes.
///
/// This linker only adds `EdgeKind::Custom("renders_page")` edges and never creates or
/// overwrites nodes in `ArchGraph`.
pub struct InertiaPageLinker;

impl CrossAdapterLinker for InertiaPageLinker {
    fn name(&self) -> &'static str {
        LINKER_NAME
    }

    fn link(&self, facts: &[FileFacts], graph: &mut ArchGraph) -> Vec<ScanDiagnostic> {
        let mut exact_stems: BTreeMap<String, String> = BTreeMap::new();
        let mut lower_stems: BTreeMap<String, String> = BTreeMap::new();

        for fact in facts {
            if fact.adapter != TS_ADAPTER_NAME {
                continue;
            }
            for node in &fact.nodes {
                if !matches!(node.layer, Layer::Page | Layer::Component) {
                    continue;
                }
                let raw_path = node.file.as_deref().unwrap_or(fact.path.as_str());
                let stem = normalize_page_stem(raw_path);
                let lower = stem.to_ascii_lowercase();
                exact_stems.entry(stem).or_insert_with(|| node.id.clone());
                lower_stems.entry(lower).or_insert_with(|| node.id.clone());
            }
        }

        let mut diagnostics = Vec::new();

        for fact in facts {
            for link_ref in &fact.link_refs {
                if link_ref.kind != "page_render" {
                    continue;
                }

                let target_stem = normalize_page_stem(&link_ref.target);
                let matched = exact_stems
                    .get(&target_stem)
                    .map(|id| (id, Confidence::Detected))
                    .or_else(|| {
                        lower_stems
                            .get(&target_stem.to_ascii_lowercase())
                            .map(|id| (id, Confidence::Inferred))
                    });

                if let Some((matched_id, confidence)) = matched {
                    let from_method = link_ref
                        .metadata
                        .get("from_method")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let line = link_ref
                        .metadata
                        .get("line")
                        .and_then(Value::as_u64)
                        .map(|n| n as u32);

                    graph.add_edge(Edge {
                        from: link_ref.from_node_id.clone(),
                        to: matched_id.clone(),
                        kind: EdgeKind::Custom("renders_page".to_string()),
                        confidence,
                        label: Some(link_ref.target.clone()),
                        from_method,
                        file: Some(fact.path.clone()),
                        line,
                    });
                } else {
                    let framework = link_ref.metadata.get("framework").and_then(Value::as_str);
                    if framework == Some("inertia") {
                        diagnostics.push(ScanDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            adapter: LINKER_NAME.to_string(),
                            path: Some(fact.path.clone()),
                            message: format!("unresolved Inertia page target: {}", link_ref.target),
                        });
                    }
                }
            }
        }

        diagnostics
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use archseam_core::{LinkRef, Node, RuntimeSignals};
    use serde_json::json;

    fn ts_fact(path: &str, id: &str, layer: Layer) -> FileFacts {
        FileFacts {
            adapter: TS_ADAPTER_NAME.to_string(),
            path: path.to_string(),
            content_hash: "ts-hash".to_string(),
            nodes: vec![Node {
                id: id.to_string(),
                label: id.to_string(),
                layer,
                domain: None,
                file: Some(path.to_string()),
                line: Some(1),
                signals: RuntimeSignals::default(),
                symbols: Vec::new(),
            }],
            edges: Vec::new(),
            link_refs: Vec::new(),
            diagnostics: Vec::new(),
            symbols: Vec::new(),
        }
    }

    fn laravel_render_fact(target: &str) -> FileFacts {
        let mut metadata = BTreeMap::new();
        metadata.insert("framework".to_string(), json!("inertia"));
        metadata.insert("from_method".to_string(), json!("show"));
        metadata.insert("line".to_string(), json!(12));
        FileFacts {
            adapter: "laravel".to_string(),
            path: "app/Http/Controllers/HomeController.php".to_string(),
            content_hash: "php-hash".to_string(),
            nodes: Vec::new(),
            edges: Vec::new(),
            link_refs: vec![LinkRef {
                from_node_id: "class:App\\Http\\Controllers\\HomeController".to_string(),
                kind: "page_render".to_string(),
                target: target.to_string(),
                metadata,
            }],
            diagnostics: Vec::new(),
            symbols: Vec::new(),
        }
    }

    #[test]
    fn matches_component_layer_fallback_with_exact_and_case_insensitive_confidence() {
        let facts = vec![
            ts_fact(
                "resources/js/components/Modal.vue",
                "component:resources/js/components/Modal.vue",
                Layer::Component,
            ),
            laravel_render_fact("resources/js/components/Modal"),
            laravel_render_fact("resources/js/components/modal"),
        ];

        let mut graph = ArchGraph::new();
        let diags = InertiaPageLinker.link(&facts, &mut graph);
        assert!(diags.is_empty());
        assert_eq!(graph.edge_count(), 2);

        let exact = graph
            .edges()
            .iter()
            .find(|e| e.label.as_deref() == Some("resources/js/components/Modal"))
            .expect("exact component edge");
        assert_eq!(exact.to, "component:resources/js/components/Modal.vue");
        assert_eq!(exact.confidence, Confidence::Detected);
        assert_eq!(exact.kind, EdgeKind::Custom("renders_page".to_string()));

        let lower = graph
            .edges()
            .iter()
            .find(|e| e.label.as_deref() == Some("resources/js/components/modal"))
            .expect("case-insensitive component edge");
        assert_eq!(lower.to, "component:resources/js/components/Modal.vue");
        assert_eq!(lower.confidence, Confidence::Inferred);
    }

    #[test]
    fn page_stem_collision_keeps_first_inserted_winner() {
        let facts = vec![
            ts_fact(
                "resources/js/pages/Users/Index.tsx",
                "page:resources/js/pages/Users/Index.tsx",
                Layer::Page,
            ),
            ts_fact(
                "src/pages/Users/Index.vue",
                "page:src/pages/Users/Index.vue",
                Layer::Page,
            ),
            laravel_render_fact("Users/Index"),
        ];

        let mut graph = ArchGraph::new();
        let diags = InertiaPageLinker.link(&facts, &mut graph);
        assert!(diags.is_empty());
        assert_eq!(graph.edge_count(), 1);

        let edge = &graph.edges()[0];
        assert_eq!(edge.to, "page:resources/js/pages/Users/Index.tsx");
        assert_eq!(edge.confidence, Confidence::Detected);
    }
}
