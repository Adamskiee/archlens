use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Edge, Node, Symbol};

/// Severity level for non-fatal scan diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Warning,
    Error,
}

/// Non-fatal diagnostic reported for unreadable, unparseable, or partially resolved files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanDiagnostic {
    pub severity: DiagnosticSeverity,
    pub adapter: String,
    #[serde(default)]
    pub path: Option<String>,
    pub message: String,
}

/// Unresolved reference emitted during per-file extraction for Stage 2 cross-adapter linking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkRef {
    pub from_node_id: String,
    pub kind: String,
    pub target: String,
    #[serde(default)]
    pub metadata: BTreeMap<String, serde_json::Value>,
}

/// Normalized, cacheable per-file facts keyed by adapter, relative POSIX path, and content hash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileFacts {
    pub adapter: String,
    pub path: String,
    pub content_hash: String,
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub link_refs: Vec<LinkRef>,
    #[serde(default)]
    pub diagnostics: Vec<ScanDiagnostic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbols: Vec<Symbol>,
}
