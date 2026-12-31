use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use archseam_core::{
    ArchGraph, Confidence, Edge, EdgeKind, Layer, Node, RuntimeSignals, ScanDiagnostic,
};
use serde_json::Value;

use crate::walk::{has_matching_file, walk_files};
use crate::{Adapter, FileFacts, FileInput, ScanError};

use self::extract::{extract_script, TsDialect};

pub(crate) mod extract;

pub(crate) const ADAPTER_NAME: &str = "typescript";

const WATCH_PATHS: &[&str] = &["resources/js", "src", "pages", "app"];
const EXTENSIONS: &[&str] = &["ts", "tsx", "js", "jsx", "vue"];
const EXCLUDED_SUFFIXES: &[&str] = &[".d.ts"];
const PAGE_ROOTS: &[&str] = &["resources/js/pages/", "src/pages/", "pages/"];
const PAGE_EXTENSIONS: &[&str] = &[".tsx", ".ts", ".jsx", ".js", ".vue"];
const IMPORT_EXTENSIONS: &[&str] = &[
    ".ts",
    ".tsx",
    ".js",
    ".jsx",
    ".vue",
    "/index.ts",
    "/index.tsx",
    "/index.js",
    "/index.jsx",
];
const ALIAS_ROOTS: &[&str] = &["resources/js/", "src/"];

/// Embedded `<script>` block extracted from a Vue SFC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScriptSlice<'a> {
    pub(crate) content: &'a str,
    pub(crate) dialect: TsDialect,
    pub(crate) line_offset: u32,
}

/// Static Tree-sitter adapter for TypeScript, TSX, JavaScript, JSX, and Vue SFC files.
pub struct TypeScriptAdapter;

impl Adapter for TypeScriptAdapter {
    fn name(&self) -> &'static str {
        ADAPTER_NAME
    }

    fn supports(&self, project_root: &Path) -> bool {
        project_root.join("package.json").is_file()
            || project_root.join("tsconfig.json").is_file()
            || has_matching_file(project_root, WATCH_PATHS, EXTENSIONS, EXCLUDED_SUFFIXES)
    }

    fn watch_paths(&self) -> &'static [&'static str] {
        WATCH_PATHS
    }

    fn discover_files(&self, project_root: &Path) -> Result<Vec<String>, ScanError> {
        walk_files(project_root, WATCH_PATHS, EXTENSIONS, EXCLUDED_SUFFIXES)
    }

    fn extract_file(&self, project_root: &Path, file: &FileInput) -> Result<FileFacts, ScanError> {
        let ext = file_extension(&file.path);
        let (node_id, layer, label, domain) = classify_file(&file.path, &ext);

        let mut link_refs = Vec::new();
        let mut symbols = Vec::new();
        let mut diagnostics = Vec::new();

        if ext.eq_ignore_ascii_case("vue") {
            for slice in slice_vue_scripts(&file.content) {
                let extracted = extract_script(
                    &file.path,
                    slice.content,
                    &node_id,
                    slice.dialect,
                    slice.line_offset,
                )?;
                link_refs.extend(extracted.link_refs);
                symbols.extend(extracted.symbols);
                diagnostics.extend(extracted.diagnostics);
            }
        } else {
            let dialect = if ext.eq_ignore_ascii_case("tsx") || ext.eq_ignore_ascii_case("jsx") {
                TsDialect::Tsx
            } else {
                TsDialect::TypeScript
            };
            let extracted = extract_script(&file.path, &file.content, &node_id, dialect, 0)?;
            link_refs.extend(extracted.link_refs);
            symbols.extend(extracted.symbols);
            diagnostics.extend(extracted.diagnostics);
        }

        let node = Node {
            id: node_id.clone(),
            label,
            layer,
            domain,
            file: Some(file.path.clone()),
            line: Some(1),
            signals: RuntimeSignals::default(),
            symbols: symbols.clone(),
        };

        if let Some(tsconfig) = load_tsconfig_aliases(project_root) {
            for link_ref in &mut link_refs {
                if link_ref.kind != "ts_import"
                    || link_ref.target.starts_with("./")
                    || link_ref.target.starts_with("../")
                {
                    continue;
                }
                let candidates = tsconfig.resolve_candidates(&link_ref.target);
                if !candidates.is_empty() {
                    link_ref.metadata.insert(
                        "tsconfig_candidates".to_string(),
                        Value::Array(candidates.into_iter().map(Value::String).collect()),
                    );
                }
            }
        }

        Ok(FileFacts {
            adapter: ADAPTER_NAME.to_string(),
            path: file.path.clone(),
            content_hash: file.content_hash.clone(),
            nodes: vec![node],
            edges: Vec::new(),
            link_refs,
            diagnostics,
            symbols,
        })
    }

    fn resolve(&self, facts: &[FileFacts], graph: &mut ArchGraph) -> Vec<ScanDiagnostic> {
        let mut nodes_by_path: BTreeMap<&str, &str> = BTreeMap::new();

        for fact in facts {
            if fact.adapter != ADAPTER_NAME {
                continue;
            }
            for node in &fact.nodes {
                graph.add_node(node.clone());
            }
            for edge in &fact.edges {
                graph.add_edge(edge.clone());
            }
            if let Some(primary) = fact.nodes.first() {
                nodes_by_path.insert(fact.path.as_str(), primary.id.as_str());
            }
        }

        for fact in facts {
            if fact.adapter != ADAPTER_NAME {
                continue;
            }
            for link_ref in &fact.link_refs {
                if link_ref.kind != "ts_import" {
                    continue;
                }
                let tsconfig_candidates: Vec<String> = link_ref
                    .metadata
                    .get("tsconfig_candidates")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                let Some(target_id) = resolve_import_target(
                    &fact.path,
                    &link_ref.target,
                    &tsconfig_candidates,
                    &nodes_by_path,
                ) else {
                    continue;
                };
                if target_id == link_ref.from_node_id {
                    continue;
                }
                let line = link_ref
                    .metadata
                    .get("line")
                    .and_then(Value::as_u64)
                    .map(|n| n as u32);
                graph.add_edge(Edge {
                    from: link_ref.from_node_id.clone(),
                    to: target_id.to_string(),
                    kind: EdgeKind::Imports,
                    confidence: Confidence::Detected,
                    label: Some(link_ref.target.clone()),
                    from_method: None,
                    file: Some(fact.path.clone()),
                    line,
                });
            }
        }

        Vec::new()
    }
}

/// Returns `true` when `rel_posix` resides under a known frontend pages directory.
pub(crate) fn is_page_path(rel_posix: &str) -> bool {
    let lower = rel_posix.to_ascii_lowercase();
    PAGE_ROOTS.iter().any(|root| lower.starts_with(root))
}

/// Normalizes a frontend page path or Inertia render target by stripping known page root
/// prefixes and script/component extensions.
pub(crate) fn normalize_page_stem(path_or_target: &str) -> String {
    let mut normalized = path_or_target.replace('\\', "/");
    while let Some(stripped) = normalized
        .strip_prefix("./")
        .or_else(|| normalized.strip_prefix('/'))
    {
        normalized = stripped.to_string();
    }

    let lower = normalized.to_ascii_lowercase();
    for root in PAGE_ROOTS {
        if lower.starts_with(root) {
            normalized = normalized[root.len()..].to_string();
            break;
        }
    }

    let lower = normalized.to_ascii_lowercase();
    for ext in PAGE_EXTENSIONS {
        if lower.ends_with(ext) {
            normalized.truncate(normalized.len() - ext.len());
            break;
        }
    }

    normalized
}

/// Scans `<script ...>...</script>` blocks inside a `.vue` file case-insensitively and preserves
/// each block's 0-based `line_offset`.
pub(crate) fn slice_vue_scripts(source: &str) -> Vec<ScriptSlice<'_>> {
    let lower = source.to_ascii_lowercase();
    let mut slices = Vec::new();
    let mut cursor = 0;

    while let Some(rel_open) = lower[cursor..].find("<script") {
        let open_start = cursor + rel_open;
        let after_tag = open_start + "<script".len();
        let next_byte = lower.as_bytes().get(after_tag).copied();
        if !matches!(next_byte, Some(b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')) {
            cursor = after_tag;
            continue;
        }

        let Some(rel_gt) = lower[after_tag..].find('>') else {
            break;
        };
        let gt_pos = after_tag + rel_gt;
        let attrs = &lower[after_tag..gt_pos];

        if attrs.trim_end().ends_with('/') {
            cursor = gt_pos + 1;
            continue;
        }

        let body_start = gt_pos + 1;
        let Some(rel_close) = lower[body_start..].find("</script") else {
            break;
        };
        let close_start = body_start + rel_close;
        let body_end = close_start;

        let close_after = close_start + "</script".len();
        let next_cursor = lower[close_after..]
            .find('>')
            .map_or(lower.len(), |offset| close_after + offset + 1);

        let dialect = detect_script_dialect(attrs);
        let line_offset = source[..body_start]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count() as u32;

        slices.push(ScriptSlice {
            content: &source[body_start..body_end],
            dialect,
            line_offset,
        });

        cursor = next_cursor;
    }

    slices
}

fn detect_script_dialect(attrs_lower: &str) -> TsDialect {
    let mut rest = attrs_lower;
    while let Some(idx) = rest.find("lang") {
        let after_lang = &rest[idx + "lang".len()..];
        let trimmed = after_lang.trim_start();
        if let Some(after_eq) = trimmed.strip_prefix('=') {
            let value_raw = after_eq.trim_start();
            let value = if let Some(inner) = value_raw.strip_prefix('"') {
                inner.split('"').next().unwrap_or("")
            } else if let Some(inner) = value_raw.strip_prefix('\'') {
                inner.split('\'').next().unwrap_or("")
            } else {
                value_raw
                    .split(|ch: char| ch.is_ascii_whitespace() || ch == '/')
                    .next()
                    .unwrap_or("")
            };
            return match value.trim() {
                "tsx" | "jsx" => TsDialect::Tsx,
                _ => TsDialect::TypeScript,
            };
        }
        rest = after_lang;
    }
    TsDialect::TypeScript
}

fn file_extension(rel_posix: &str) -> String {
    Path::new(rel_posix)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn classify_ts_layer(rel_posix: &str, file_name: &str, stem: &str, ext: &str) -> Layer {
    let lower_path = format!("/{}", rel_posix.to_ascii_lowercase());
    let lower_file = file_name.to_ascii_lowercase();
    let lower_stem = stem.to_ascii_lowercase();
    let test_suffix = format!(".test.{ext}");
    let spec_suffix = format!(".spec.{ext}");

    if lower_path.contains("/__tests__/")
        || lower_file.ends_with(&test_suffix)
        || lower_file.ends_with(&spec_suffix)
    {
        Layer::Test
    } else if lower_path.contains("/config/") || lower_file.contains(".config.") {
        Layer::Config
    } else if lower_path.contains("/layouts/") || stem.ends_with("Layout") {
        Layer::Layout
    } else if lower_path.contains("/hooks/")
        || stem
            .strip_prefix("use")
            .and_then(|rest| rest.chars().next())
            .is_some_and(|ch| ch.is_ascii_uppercase())
    {
        Layer::Hook
    } else if lower_path.contains("/stores/")
        || lower_file.contains(".store.")
        || stem.ends_with("Store")
    {
        Layer::Store
    } else if lower_path.contains("/contexts/")
        || lower_file.contains(".context.")
        || stem.ends_with("Context")
    {
        Layer::Context
    } else if lower_path.contains("/middleware/") || lower_stem == "middleware" {
        Layer::Middleware
    } else if lower_path.contains("/api/")
        || lower_file.contains(".api.")
        || stem.ends_with("Client")
    {
        Layer::Api
    } else if lower_path.contains("/services/")
        || lower_file.contains(".service.")
        || stem.ends_with("Service")
    {
        Layer::Service
    } else if lower_path.contains("/schemas/")
        || lower_file.contains(".schema.")
        || stem.ends_with("Schema")
    {
        Layer::Schema
    } else if lower_path.contains("/types/")
        || lower_file.contains(".types.")
        || lower_stem == "types"
    {
        Layer::Type
    } else if lower_path.contains("/utils/")
        || lower_path.contains("/lib/")
        || lower_path.contains("/helpers/")
        || lower_file.contains(".util.")
        || lower_file.contains(".utils.")
    {
        Layer::Util
    } else if matches!(ext, "tsx" | "jsx" | "vue") {
        Layer::Component
    } else {
        Layer::Other
    }
}

fn classify_file(rel_posix: &str, ext: &str) -> (String, Layer, String, Option<String>) {
    if is_page_path(rel_posix) {
        let stem = normalize_page_stem(rel_posix);
        let domain = stem
            .rsplit_once('/')
            .map(|(dir, _)| dir.split('/').next().unwrap_or(dir).to_string());
        return (format!("page:{rel_posix}"), Layer::Page, stem, domain);
    }

    let path = Path::new(rel_posix);
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(rel_posix);
    let label = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(rel_posix)
        .to_string();

    let layer = classify_ts_layer(rel_posix, file_name, &label, ext);
    let prefix = if matches!(ext, "tsx" | "jsx" | "vue") {
        "component"
    } else {
        "module"
    };

    (format!("{prefix}:{rel_posix}"), layer, label, None)
}

#[derive(Debug, Default)]
struct TsConfigAliases {
    base_url: Option<String>,
    paths: Vec<(String, Vec<String>)>,
}

impl TsConfigAliases {
    fn resolve_candidates(&self, specifier: &str) -> Vec<String> {
        let mut candidates = Vec::new();
        let base_prefix = self
            .base_url
            .as_deref()
            .and_then(normalize_posix_relative)
            .unwrap_or_default();

        let join_base = |target: &str| -> Option<String> {
            let joined = if base_prefix.is_empty() {
                target.to_string()
            } else {
                format!("{base_prefix}/{target}")
            };
            normalize_posix_relative(&joined)
        };

        for (pattern, targets) in &self.paths {
            if let Some((pat_prefix, pat_suffix)) = pattern.split_once('*') {
                if let Some(rest) = specifier
                    .strip_prefix(pat_prefix)
                    .and_then(|s| s.strip_suffix(pat_suffix))
                {
                    for target in targets {
                        let replaced = target.replace('*', rest);
                        if let Some(norm) = join_base(&replaced) {
                            candidates.push(norm);
                        }
                    }
                }
            } else if specifier == pattern {
                for target in targets {
                    if let Some(norm) = join_base(target) {
                        candidates.push(norm);
                    }
                }
            }
        }

        if candidates.is_empty() && self.base_url.is_some() {
            if let Some(norm) = join_base(specifier) {
                candidates.push(norm);
            }
        }

        candidates
    }
}

fn load_tsconfig_aliases(project_root: &Path) -> Option<TsConfigAliases> {
    let raw = fs::read_to_string(project_root.join("tsconfig.json")).ok()?;
    parse_tsconfig_aliases(&raw)
}

fn parse_tsconfig_aliases(raw: &str) -> Option<TsConfigAliases> {
    let cleaned = strip_jsonc(raw);
    let json: Value = serde_json::from_str(&cleaned).ok()?;
    let compiler_options = json.get("compilerOptions")?.as_object()?;

    let base_url = compiler_options
        .get("baseUrl")
        .and_then(Value::as_str)
        .map(str::to_string);

    let mut paths = Vec::new();
    if let Some(paths_obj) = compiler_options.get("paths").and_then(Value::as_object) {
        for (pattern, value) in paths_obj {
            if let Some(arr) = value.as_array() {
                let targets: Vec<String> = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                if !targets.is_empty() {
                    paths.push((pattern.clone(), targets));
                }
            }
        }
    }

    if base_url.is_none() && paths.is_empty() {
        return None;
    }

    Some(TsConfigAliases { base_url, paths })
}

/// Strips `//` line comments, `/* */` block comments, and trailing commas outside string literals.
fn strip_jsonc(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut no_comments = String::with_capacity(input.len());
    let mut i = 0usize;
    let mut in_string = false;
    let mut escape = false;

    while i < bytes.len() {
        let ch = bytes[i];
        if in_string {
            no_comments.push(ch as char);
            if escape {
                escape = false;
            } else if ch == b'\\' {
                escape = true;
            } else if ch == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == b'"' {
            in_string = true;
            no_comments.push('"');
            i += 1;
            continue;
        }
        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    no_comments.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        // Preserve multi-byte UTF-8 characters properly.
        let ch_str = &input[i..];
        let c = ch_str.chars().next().expect("valid utf8 boundary");
        no_comments.push(c);
        i += c.len_utf8();
    }

    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let mut j = 0usize;
    let mut in_str = false;
    let mut esc = false;

    while j < chars.len() {
        let c = chars[j];
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            j += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
            j += 1;
            continue;
        }
        if c == ',' {
            let mut k = j + 1;
            while k < chars.len() && chars[k].is_whitespace() {
                k += 1;
            }
            if k < chars.len() && matches!(chars[k], '}' | ']') {
                j += 1;
                continue;
            }
        }
        out.push(c);
        j += 1;
    }

    out
}

fn resolve_import_target<'a>(
    from_path: &str,
    specifier: &str,
    tsconfig_candidates: &[String],
    nodes_by_path: &BTreeMap<&'a str, &'a str>,
) -> Option<&'a str> {
    let mut candidates = if specifier.starts_with("./") || specifier.starts_with("../") {
        let dir = from_path.rsplit_once('/').map_or("", |(parent, _)| parent);
        let joined = if dir.is_empty() {
            specifier.to_string()
        } else {
            format!("{dir}/{specifier}")
        };
        normalize_posix_relative(&joined).into_iter().collect()
    } else {
        let mut cands: Vec<String> = tsconfig_candidates.to_vec();
        if let Some(rest) = specifier.strip_prefix("@/") {
            for root in ALIAS_ROOTS {
                if let Some(norm) = normalize_posix_relative(&format!("{root}{rest}")) {
                    if !cands.contains(&norm) {
                        cands.push(norm);
                    }
                }
            }
        }
        cands
    };

    if candidates.is_empty() {
        return None;
    }

    for base in candidates.drain(..) {
        if let Some(id) = nodes_by_path.get(base.as_str()) {
            return Some(id);
        }
        for ext in IMPORT_EXTENSIONS {
            let candidate = format!("{base}{ext}");
            if let Some(id) = nodes_by_path.get(candidate.as_str()) {
                return Some(id);
            }
        }
    }

    None
}

fn normalize_posix_relative(path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for segment in normalized.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compute_content_hash;

    #[test]
    fn identifies_page_paths_and_normalizes_stems_case_insensitively() {
        assert!(is_page_path("resources/js/pages/Users/Index.tsx"));
        assert!(is_page_path("resources/js/Pages/Billing/Show.jsx"));
        assert!(is_page_path("src/pages/Home.tsx"));
        assert!(is_page_path("pages/About.vue"));
        assert!(!is_page_path("resources/js/components/Button.tsx"));

        assert_eq!(
            normalize_page_stem("resources/js/pages/Users/Index.tsx"),
            "Users/Index"
        );
        assert_eq!(
            normalize_page_stem("resources/js/Pages/Billing/Show.jsx"),
            "Billing/Show"
        );
        assert_eq!(
            normalize_page_stem("src/pages/Settings/Profile.vue"),
            "Settings/Profile"
        );
        assert_eq!(normalize_page_stem("pages/About.ts"), "About");
        assert_eq!(normalize_page_stem("./Users/Index.tsx"), "Users/Index");
    }

    #[test]
    fn slices_vue_scripts_case_insensitively_with_line_offsets() {
        let vue = r#"<template>
  <div>Hello</div>
</template>
<SCRIPT setup lang="ts">
import UserCard from '@/components/UserCard.vue';
</SCRIPT>
<script lang='tsx' />
<script lang="tsx">
export const View = () => <div />;
</script>
"#;
        let slices = slice_vue_scripts(vue);
        assert_eq!(slices.len(), 2);
        assert_eq!(slices[0].dialect, TsDialect::TypeScript);
        assert_eq!(slices[0].line_offset, 3);
        assert!(slices[0].content.contains("import UserCard"));
        assert_eq!(slices[1].dialect, TsDialect::Tsx);
        assert_eq!(slices[1].line_offset, 7);
        assert!(slices[1].content.contains("export const View"));
    }

    #[test]
    fn resolves_relative_and_alias_imports_without_phantom_nodes() {
        let adapter = TypeScriptAdapter;
        let root = Path::new(".");

        let files = [
            FileInput {
                path: "resources/js/pages/Users/Index.tsx".to_string(),
                content: r#"
import React from 'react';
import { Button } from '@/components/Button';
import { formatName } from '../../lib/format';
import { missing } from './DoesNotExist';
"#
                .to_string(),
                content_hash: compute_content_hash("index"),
            },
            FileInput {
                path: "resources/js/components/Button/index.tsx".to_string(),
                content: "export const Button = () => null;".to_string(),
                content_hash: compute_content_hash("button"),
            },
            FileInput {
                path: "resources/js/lib/format.ts".to_string(),
                content: "export const formatName = (s: string) => s;".to_string(),
                content_hash: compute_content_hash("format"),
            },
        ];

        let facts: Vec<FileFacts> = files
            .iter()
            .map(|file| adapter.extract_file(root, file).expect("extract"))
            .collect();

        let mut graph = ArchGraph::new();
        let diags = adapter.resolve(&facts, &mut graph);
        assert!(diags.is_empty());
        assert_eq!(graph.node_count(), 3);
        assert_eq!(graph.edge_count(), 2);

        let targets: Vec<&str> = graph.edges().iter().map(|e| e.to.as_str()).collect();
        assert!(targets.contains(&"component:resources/js/components/Button/index.tsx"));
        assert!(targets.contains(&"module:resources/js/lib/format.ts"));
        assert!(graph
            .edges()
            .iter()
            .all(|e| e.kind == EdgeKind::Imports && e.confidence == Confidence::Detected));
    }

    #[test]
    fn supports_requires_manifest_or_real_frontend_source_files() {
        let base =
            std::env::temp_dir().join(format!("archseam-ts-supports-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create temp dir");

        assert!(!TypeScriptAdapter.supports(&base));

        // Rust/Go-like src/ directory without TS/JS/Vue files must return false.
        std::fs::create_dir_all(base.join("src")).expect("create src dir");
        std::fs::write(base.join("src/main.rs"), "fn main() {}\n").expect("write main.rs");
        assert!(!TypeScriptAdapter.supports(&base));

        // Declaration files alone must not trigger TypeScriptAdapter.
        std::fs::write(base.join("src/types.d.ts"), "export type Id = string;\n")
            .expect("write d.ts");
        assert!(!TypeScriptAdapter.supports(&base));

        // A real .ts file inside src/ triggers support.
        std::fs::write(base.join("src/index.ts"), "export const ok = true;\n").expect("write ts");
        assert!(TypeScriptAdapter.supports(&base));

        // Next.js app/ directory with a .tsx file triggers support.
        let next_dir = base.join("next-only");
        std::fs::create_dir_all(next_dir.join("app")).expect("create next app dir");
        std::fs::write(
            next_dir.join("app/page.tsx"),
            "export default function Page() { return null; }\n",
        )
        .expect("write page.tsx");
        assert!(TypeScriptAdapter.supports(&next_dir));

        // package.json or tsconfig.json alone triggers support.
        let pkg_dir = base.join("pkg-only");
        std::fs::create_dir_all(&pkg_dir).expect("create pkg dir");
        std::fs::write(pkg_dir.join("package.json"), "{}\n").expect("write package.json");
        assert!(TypeScriptAdapter.supports(&pkg_dir));

        let ts_cfg_dir = base.join("tsconfig-only");
        std::fs::create_dir_all(&ts_cfg_dir).expect("create tsconfig dir");
        std::fs::write(ts_cfg_dir.join("tsconfig.json"), "{}\n").expect("write tsconfig.json");
        assert!(TypeScriptAdapter.supports(&ts_cfg_dir));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parses_jsonc_tsconfig_with_comments_and_trailing_commas() {
        let raw = r#"{
  // Base compiler configuration
  "compilerOptions": {
    "baseUrl": "./src", /* inline comment */
    "paths": {
      "@app/*": ["features/*",],
      "utils": ["lib/utils/index.ts",],
    },
  },
}
"#;
        let aliases = parse_tsconfig_aliases(raw).expect("parse jsonc tsconfig");
        assert_eq!(aliases.base_url.as_deref(), Some("./src"));
        assert_eq!(
            aliases.resolve_candidates("@app/auth/login"),
            vec!["src/features/auth/login"]
        );
        assert_eq!(
            aliases.resolve_candidates("utils"),
            vec!["src/lib/utils/index.ts"]
        );
        assert_eq!(
            aliases.resolve_candidates("shared/logger"),
            vec!["src/shared/logger"]
        );
    }
}
