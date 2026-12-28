use std::collections::BTreeMap;

use archlens_core::{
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
