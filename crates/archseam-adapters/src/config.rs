use std::fs;
use std::path::Path;

use archseam_core::{ArchGraph, DiagnosticSeverity, Node, ScanDiagnostic};

use crate::ScanError;

const CONFIG_FILE: &str = "archseam.toml";
const CONFIG_ADAPTER: &str = "config";

/// Optional repository configuration loaded from `archseam.toml`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ArchSeamConfig {
    pub scan: ScanConfig,
    pub domains: Vec<DomainRule>,
    pub boundaries: Vec<BoundaryRule>,
}

/// File discovery settings under `[scan]`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ScanConfig {
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

/// Path-prefix domain assignment rule from `[[domains]]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainRule {
    pub prefix: String,
    pub name: String,
}

/// Architectural boundary rule from `[[boundaries]]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundaryRule {
    pub name: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    None,
    Scan,
    Domain,
    Boundary,
}

#[derive(Default)]
struct PendingDomain {
    prefix: Option<String>,
    name: Option<String>,
    start_line: usize,
}

impl PendingDomain {
    fn finish(self, path: &str) -> Result<DomainRule, ScanError> {
        let prefix = self.prefix.filter(|v| !v.is_empty()).ok_or_else(|| {
            parse_err(
                path,
                self.start_line,
                "[[domains]] entry is missing required 'prefix'",
            )
        })?;
        let name = self.name.filter(|v| !v.is_empty()).ok_or_else(|| {
            parse_err(
                path,
                self.start_line,
                "[[domains]] entry is missing required 'name'",
            )
        })?;
        Ok(DomainRule { prefix, name })
    }
}

#[derive(Default)]
struct PendingBoundary {
    name: Option<String>,
    from: Option<String>,
    to: Option<String>,
    start_line: usize,
}

impl PendingBoundary {
    fn finish(self, path: &str) -> Result<BoundaryRule, ScanError> {
        let name = self.name.filter(|v| !v.is_empty()).ok_or_else(|| {
            parse_err(
                path,
                self.start_line,
                "[[boundaries]] entry is missing required 'name'",
            )
        })?;
        let from = self.from.filter(|v| !v.is_empty()).ok_or_else(|| {
            parse_err(
                path,
                self.start_line,
                "[[boundaries]] entry is missing required 'from'",
            )
        })?;
        let to = self.to.filter(|v| !v.is_empty()).ok_or_else(|| {
            parse_err(
                path,
                self.start_line,
                "[[boundaries]] entry is missing required 'to'",
            )
        })?;
        Ok(BoundaryRule { name, from, to })
    }
}

/// Loads `archseam.toml` from `project_root` if present.
///
/// Missing `archseam.toml` returns `Ok(ArchSeamConfig::default())`.
pub fn load_config(project_root: &Path) -> Result<ArchSeamConfig, ScanError> {
    let config_path = project_root.join(CONFIG_FILE);
    if !config_path.exists() {
        return Ok(ArchSeamConfig::default());
    }

    let content = fs::read_to_string(&config_path).map_err(|err| ScanError::Io {
        path: Some(config_path.display().to_string()),
        message: err.to_string(),
    })?;

    parse_config(&content, &config_path.display().to_string())
}

/// Parses an `archseam.toml` subset containing `[scan]`, `[[domains]]`, and `[[boundaries]]`.
pub fn parse_config(source: &str, path: &str) -> Result<ArchSeamConfig, ScanError> {
    let mut config = ArchSeamConfig::default();
    let mut section = Section::None;
    let mut pending_domain: Option<PendingDomain> = None;
    let mut pending_boundary: Option<PendingBoundary> = None;

    let lines: Vec<&str> = source.lines().collect();
    let mut idx = 0usize;

    while idx < lines.len() {
        let line_no = idx + 1;
        let stripped = strip_comment(lines[idx]);
        let trimmed = stripped.trim();
        idx += 1;

        if trimmed.is_empty() {
            continue;
        }

        if let Some(header) = parse_section_header(trimmed) {
            flush_pending(
                &mut config,
                &mut pending_domain,
                &mut pending_boundary,
                path,
            )?;
            section = match header {
                "[scan]" => Section::Scan,
                "[[domains]]" => {
                    pending_domain = Some(PendingDomain {
                        start_line: line_no,
                        ..Default::default()
                    });
                    Section::Domain
                }
                "[[boundaries]]" => {
                    pending_boundary = Some(PendingBoundary {
                        start_line: line_no,
                        ..Default::default()
                    });
                    Section::Boundary
                }
                other => {
                    return Err(parse_err(
                        path,
                        line_no,
                        &format!("unknown section header '{other}'"),
                    ));
                }
            };
            continue;
        }

        if section == Section::None {
            return Err(parse_err(
                path,
                line_no,
                "key-value entry must appear under [scan], [[domains]], or [[boundaries]]",
            ));
        }

        let Some((raw_key, raw_value)) = split_key_value(trimmed) else {
            return Err(parse_err(path, line_no, "expected 'key = value'"));
        };
        let key = raw_key.trim();
        let value_start = raw_value.trim();

        match section {
            Section::Scan => {
                if !matches!(key, "include" | "exclude") {
                    return Err(parse_err(
                        path,
                        line_no,
                        &format!("unknown key '{key}' in [scan]"),
                    ));
                }
                let arr = parse_string_array(&lines, &mut idx, value_start, line_no, path)?;
                if key == "include" {
                    config.scan.include = arr;
                } else {
                    config.scan.exclude = arr;
                }
            }
            Section::Domain => {
                let dom = pending_domain.as_mut().expect("active domain");
                let val = parse_quoted_string(value_start, line_no, path)?;
                match key {
                    "prefix" => dom.prefix = Some(val),
                    "name" => dom.name = Some(val),
                    _ => {
                        return Err(parse_err(
                            path,
                            line_no,
                            &format!("unknown key '{key}' in [[domains]]"),
                        ));
                    }
                }
            }
            Section::Boundary => {
                let bnd = pending_boundary.as_mut().expect("active boundary");
                let val = parse_quoted_string(value_start, line_no, path)?;
                match key {
                    "name" => bnd.name = Some(val),
                    "from" => bnd.from = Some(val),
                    "to" => bnd.to = Some(val),
                    _ => {
                        return Err(parse_err(
                            path,
                            line_no,
                            &format!("unknown key '{key}' in [[boundaries]]"),
                        ));
                    }
                }
            }
            Section::None => unreachable!(),
        }
    }

    flush_pending(
        &mut config,
        &mut pending_domain,
        &mut pending_boundary,
        path,
    )?;

    Ok(config)
}

/// Overrides each node's `domain` using the longest matching normalized path prefix in `rules`.
pub(crate) fn apply_domain_rules(nodes: &mut [Node], rules: &[DomainRule]) {
    if rules.is_empty() {
        return;
    }

    let normalized_rules: Vec<(String, &str)> = rules
        .iter()
        .map(|rule| (normalize_rule_path(&rule.prefix), rule.name.as_str()))
        .filter(|(prefix, _)| !prefix.is_empty())
        .collect();

    for node in nodes {
        let Some(file) = node.file.as_deref() else {
            continue;
        };
        let norm_file = normalize_rule_path(file);
        let best = normalized_rules
            .iter()
            .filter(|(prefix, _)| norm_file.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _)| prefix.len());
        if let Some((_, name)) = best {
            node.domain = Some((*name).to_string());
        }
    }
}

/// Returns `true` when `rel_posix` matches any exclusion prefix or glob pattern.
pub(crate) fn is_excluded(rel_posix: &str, patterns: &[String]) -> bool {
    let norm_path = normalize_rule_path(rel_posix);
    patterns.iter().any(|raw| {
        let pat = normalize_rule_path(raw);
        if pat.is_empty() {
            return false;
        }
        if !pat.contains('*') {
            if pat.ends_with('/') {
                return norm_path.starts_with(&pat);
            }
            return norm_path == pat || norm_path.starts_with(&format!("{pat}/"));
        }
        glob_match(&pat, &norm_path)
    })
}

/// Evaluates `[[boundaries]]` rules against `graph` and emits warning diagnostics for violations.
pub fn evaluate_boundaries(graph: &ArchGraph, rules: &[BoundaryRule]) -> Vec<ScanDiagnostic> {
    let mut diagnostics = Vec::new();
    if rules.is_empty() {
        return diagnostics;
    }

    for rule in rules {
        let Some(from_selector) = BoundarySelector::parse(&rule.from) else {
            diagnostics.push(ScanDiagnostic {
                severity: DiagnosticSeverity::Warning,
                adapter: CONFIG_ADAPTER.to_string(),
                path: Some(CONFIG_FILE.to_string()),
                message: format!(
                    "boundary rule '{}' has invalid 'from' selector '{}' (expected layer:<name> or domain:<name>)",
                    rule.name, rule.from
                ),
            });
            continue;
        };
        let Some(to_selector) = BoundarySelector::parse(&rule.to) else {
            diagnostics.push(ScanDiagnostic {
                severity: DiagnosticSeverity::Warning,
                adapter: CONFIG_ADAPTER.to_string(),
                path: Some(CONFIG_FILE.to_string()),
                message: format!(
                    "boundary rule '{}' has invalid 'to' selector '{}' (expected layer:<name> or domain:<name>)",
                    rule.name, rule.to
                ),
            });
            continue;
        };

        for edge in graph.edges() {
            let (Some(from_node), Some(to_node)) = (graph.node(&edge.from), graph.node(&edge.to))
            else {
                continue;
            };
            if from_selector.matches(from_node) && to_selector.matches(to_node) {
                diagnostics.push(ScanDiagnostic {
                    severity: DiagnosticSeverity::Warning,
                    adapter: CONFIG_ADAPTER.to_string(),
                    path: edge.file.clone().or_else(|| from_node.file.clone()),
                    message: format!(
                        "boundary violation '{}': {} ({}) -> {} ({}) via {}",
                        rule.name,
                        from_node.id,
                        rule.from,
                        to_node.id,
                        rule.to,
                        edge.kind.as_str()
                    ),
                });
            }
        }
    }

    diagnostics
}

enum BoundarySelector {
    Layer(String),
    Domain(String),
}

impl BoundarySelector {
    fn parse(raw: &str) -> Option<Self> {
        let (kind, value) = raw.trim().split_once(':')?;
        let value = value.trim().to_ascii_lowercase();
        if value.is_empty() {
            return None;
        }
        match kind.trim().to_ascii_lowercase().as_str() {
            "layer" => Some(Self::Layer(value)),
            "domain" => Some(Self::Domain(value)),
            _ => None,
        }
    }

    fn matches(&self, node: &Node) -> bool {
        match self {
            Self::Layer(wanted) => node.layer.as_str().eq_ignore_ascii_case(wanted),
            Self::Domain(wanted) => node
                .domain
                .as_deref()
                .is_some_and(|d| d.eq_ignore_ascii_case(wanted)),
        }
    }
}

fn normalize_rule_path(path: &str) -> String {
    let mut normalized = path.replace('\\', "/");
    while let Some(stripped) = normalized.strip_prefix("./") {
        normalized = stripped.to_string();
    }
    normalized
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let mut dp = vec![vec![false; t.len() + 1]; p.len() + 1];
    dp[0][0] = true;

    let mut i = 0usize;
    while i < p.len() {
        if p[i] == b'*' && i + 2 < p.len() && p[i + 1] == b'*' && p[i + 2] == b'/' {
            // `**/` matches zero or more directory prefixes (including empty at root).
            for j in 0..=t.len() {
                if dp[i][j] {
                    dp[i + 3][j] = true;
                }
                if j > 0 && t[j - 1] == b'/' {
                    for k in 0..j {
                        if dp[i][k] {
                            dp[i + 3][j] = true;
                            break;
                        }
                    }
                }
            }
            i += 3;
            continue;
        }
        if p[i] == b'*' {
            if i + 1 < p.len() && p[i + 1] == b'*' {
                // `**` matches zero or more of any character including `/`.
                for j in 0..=t.len() {
                    if dp[i][j] {
                        dp[i + 2][j] = true;
                    }
                    if j > 0 && dp[i + 2][j - 1] {
                        dp[i + 2][j] = true;
                    }
                }
                i += 2;
                continue;
            }
            // Single `*` matches zero or more non-`/` characters.
            for j in 0..=t.len() {
                if dp[i][j] {
                    dp[i + 1][j] = true;
                }
                if j > 0 && t[j - 1] != b'/' && dp[i + 1][j - 1] {
                    dp[i + 1][j] = true;
                }
            }
            i += 1;
            continue;
        }

        for j in 1..=t.len() {
            if dp[i][j - 1] && p[i] == t[j - 1] {
                dp[i + 1][j] = true;
            }
        }
        i += 1;
    }

    dp[p.len()][t.len()]
}

fn flush_pending(
    config: &mut ArchSeamConfig,
    pending_domain: &mut Option<PendingDomain>,
    pending_boundary: &mut Option<PendingBoundary>,
    path: &str,
) -> Result<(), ScanError> {
    if let Some(dom) = pending_domain.take() {
        config.domains.push(dom.finish(path)?);
    }
    if let Some(bnd) = pending_boundary.take() {
        config.boundaries.push(bnd.finish(path)?);
    }
    Ok(())
}

fn parse_section_header(trimmed: &str) -> Option<&str> {
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        Some(trimmed)
    } else {
        None
    }
}

fn split_key_value(trimmed: &str) -> Option<(&str, &str)> {
    trimmed.split_once('=')
}

fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;

    for (i, &b) in bytes.iter().enumerate() {
        if escape {
            escape = false;
            continue;
        }
        if in_double {
            match b {
                b'\\' => escape = true,
                b'"' => in_double = false,
                _ => {}
            }
            continue;
        }
        if in_single {
            if b == b'\'' {
                in_single = false;
            }
            continue;
        }
        match b {
            b'"' => in_double = true,
            b'\'' => in_single = true,
            b'#' => return &line[..i],
            _ => {}
        }
    }

    line
}

fn parse_quoted_string(raw: &str, line_no: usize, path: &str) -> Result<String, ScanError> {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        return Ok(inner.to_string());
    }
    if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            let Some(escaped) = chars.next() else {
                return Err(parse_err(path, line_no, "trailing backslash in string"));
            };
            match escaped {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => {
                    return Err(parse_err(
                        path,
                        line_no,
                        &format!("unsupported escape sequence '\\{other}'"),
                    ));
                }
            }
        }
        return Ok(out);
    }

    Err(parse_err(
        path,
        line_no,
        &format!("expected quoted string, found '{trimmed}'"),
    ))
}

fn parse_string_array(
    lines: &[&str],
    idx: &mut usize,
    first_chunk: &str,
    start_line: usize,
    path: &str,
) -> Result<Vec<String>, ScanError> {
    if !first_chunk.starts_with('[') {
        return Err(parse_err(
            path,
            start_line,
            &format!("expected array starting with '[', found '{first_chunk}'"),
        ));
    }

    let mut buffer = String::from(first_chunk);
    while !has_closing_bracket(&buffer) {
        if *idx >= lines.len() {
            return Err(parse_err(
                path,
                start_line,
                "unterminated array (missing ']')",
            ));
        }
        let next = strip_comment(lines[*idx]).trim();
        *idx += 1;
        if !next.is_empty() {
            buffer.push(' ');
            buffer.push_str(next);
        }
    }

    let inner = buffer
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| parse_err(path, start_line, "unexpected trailing content after ']'"))?
        .trim();

    if inner.is_empty() {
        return Ok(Vec::new());
    }

    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;

    for ch in inner.chars() {
        if escape {
            current.push(ch);
            escape = false;
            continue;
        }
        if in_double {
            current.push(ch);
            if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            current.push(ch);
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_double = true;
                current.push(ch);
            }
            '\'' => {
                in_single = true;
                current.push(ch);
            }
            ',' => {
                let item = current.trim();
                if !item.is_empty() {
                    items.push(parse_quoted_string(item, start_line, path)?);
                }
                current.clear();
            }
            other => current.push(other),
        }
    }

    if in_double || in_single {
        return Err(parse_err(path, start_line, "unterminated string in array"));
    }

    let tail = current.trim();
    if !tail.is_empty() {
        items.push(parse_quoted_string(tail, start_line, path)?);
    }

    Ok(items)
}

fn has_closing_bracket(buffer: &str) -> bool {
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;

    for ch in buffer.chars() {
        if escape {
            escape = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            ']' => return true,
            _ => {}
        }
    }

    false
}

fn parse_err(path: &str, line_no: usize, message: &str) -> ScanError {
    ScanError::Parse {
        adapter: CONFIG_ADAPTER.to_string(),
        path: path.to_string(),
        message: format!("line {line_no}: {message}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use archseam_core::{Confidence, Edge, EdgeKind, Layer, RuntimeSignals};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock drift")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "archseam-config-{prefix}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn load_config_returns_default_when_missing() {
        let dir = TempDir::new("missing");
        let config = load_config(&dir.0).expect("missing config is ok");
        assert_eq!(config, ArchSeamConfig::default());
    }

    #[test]
    fn parses_full_config_with_comments_and_multiline_arrays() {
        let src = r#"
# Top-level comment
[scan]
include = ["modules/Billing", 'packages/shared'] # inline comment
exclude = [
    "app/Legacy/**",
    "**/*.stories.tsx", # trailing comma allowed
]

[[domains]]
prefix = "app/Billing/"
name = "Billing"

[[domains]]
prefix = "modules/Auth/"
name = "Auth"

[[boundaries]]
name = "controllers-no-models"
from = "layer:controller"
to = "layer:model"

[[boundaries]]
name = "billing-no-auth"
from = "domain:Billing"
to = "domain:auth"
"#;

        let config = parse_config(src, "archseam.toml").expect("valid config");
        assert_eq!(
            config.scan.include,
            vec!["modules/Billing", "packages/shared"]
        );
        assert_eq!(
            config.scan.exclude,
            vec!["app/Legacy/**", "**/*.stories.tsx"]
        );
        assert_eq!(
            config.domains,
            vec![
                DomainRule {
                    prefix: "app/Billing/".to_string(),
                    name: "Billing".to_string(),
                },
                DomainRule {
                    prefix: "modules/Auth/".to_string(),
                    name: "Auth".to_string(),
                },
            ]
        );
        assert_eq!(config.boundaries.len(), 2);
        assert_eq!(config.boundaries[0].name, "controllers-no-models");
        assert_eq!(config.boundaries[1].to, "domain:auth");
    }

    #[test]
    fn rejects_invalid_syntax_with_line_numbers() {
        let bad_section = "[unknown]\nfoo = \"bar\"\n";
        let err = parse_config(bad_section, "archseam.toml").expect_err("must fail");
        assert!(err.to_string().contains("line 1"), "got: {err}");

        let missing_field = "[[domains]]\nprefix = \"app/\"\n";
        let err = parse_config(missing_field, "archseam.toml").expect_err("must fail");
        assert!(err.to_string().contains("line 1"), "got: {err}");
        assert!(err.to_string().contains("name"), "got: {err}");

        let unterminated = "[scan]\ninclude = [\n  \"src\",\n";
        let err = parse_config(unterminated, "archseam.toml").expect_err("must fail");
        assert!(err.to_string().contains("line 2"), "got: {err}");
        assert!(err.to_string().contains("unterminated"), "got: {err}");
    }

    #[test]
    fn applies_longest_matching_domain_prefix() {
        let rules = vec![
            DomainRule {
                prefix: "app/".to_string(),
                name: "Core".to_string(),
            },
            DomainRule {
                prefix: "app/Billing/".to_string(),
                name: "Billing".to_string(),
            },
        ];

        let mut nodes = vec![
            Node {
                id: "class:Invoice".to_string(),
                label: "Invoice".to_string(),
                layer: Layer::Model,
                domain: Some("Old".to_string()),
                file: Some("app/Billing/Invoice.php".to_string()),
                line: Some(1),
                signals: RuntimeSignals::default(),
                symbols: Vec::new(),
            },
            Node {
                id: "class:Helper".to_string(),
                label: "Helper".to_string(),
                layer: Layer::Service,
                domain: None,
                file: Some("app/Support/Helper.php".to_string()),
                line: Some(1),
                signals: RuntimeSignals::default(),
                symbols: Vec::new(),
            },
        ];

        apply_domain_rules(&mut nodes, &rules);
        assert_eq!(nodes[0].domain.as_deref(), Some("Billing"));
        assert_eq!(nodes[1].domain.as_deref(), Some("Core"));
    }

    #[test]
    fn matches_exclude_prefixes_and_globs() {
        let patterns = vec![
            "app/Legacy".to_string(),
            "**/*.stories.tsx".to_string(),
            "resources/js/vendor/*".to_string(),
        ];

        assert!(is_excluded("app/Legacy/Old.php", &patterns));
        assert!(is_excluded("app/Legacy", &patterns));
        assert!(!is_excluded("app/LegacyExtra/New.php", &patterns));
        assert!(is_excluded("src/components/Button.stories.tsx", &patterns));
        assert!(is_excluded("Button.stories.tsx", &patterns));
        assert!(is_excluded("resources/js/vendor/lib.js", &patterns));
        assert!(!is_excluded("resources/js/vendor/sub/lib.js", &patterns));
    }

    #[test]
    fn evaluates_layer_and_domain_boundary_rules_case_insensitively() {
        let mut graph = ArchGraph::new();
        graph.add_node(Node {
            id: "controller:OrderController".to_string(),
            label: "OrderController".to_string(),
            layer: Layer::Controller,
            domain: Some("Billing".to_string()),
            file: Some("app/Billing/OrderController.php".to_string()),
            line: Some(1),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
        graph.add_node(Node {
            id: "model:User".to_string(),
            label: "User".to_string(),
            layer: Layer::Model,
            domain: Some("Auth".to_string()),
            file: Some("app/Auth/User.php".to_string()),
            line: Some(1),
            signals: RuntimeSignals::default(),
            symbols: Vec::new(),
        });
        graph.add_edge(Edge {
            from: "controller:OrderController".to_string(),
            to: "model:User".to_string(),
            kind: EdgeKind::TypeHint,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: Some("app/Billing/OrderController.php".to_string()),
            line: Some(12),
        });

        let rules = vec![
            BoundaryRule {
                name: "no-controller-to-model".to_string(),
                from: "LAYER:Controller".to_string(),
                to: "layer:model".to_string(),
            },
            BoundaryRule {
                name: "no-billing-to-auth".to_string(),
                from: "domain:billing".to_string(),
                to: "DOMAIN:Auth".to_string(),
            },
            BoundaryRule {
                name: "ok-model-to-controller".to_string(),
                from: "layer:model".to_string(),
                to: "layer:controller".to_string(),
            },
        ];

        let diags = evaluate_boundaries(&graph, &rules);
        assert_eq!(diags.len(), 2);
        assert!(diags
            .iter()
            .all(|d| d.severity == DiagnosticSeverity::Warning));
        assert!(diags[0].message.contains("no-controller-to-model"));
        assert!(diags[0].message.contains("controller:OrderController"));
        assert!(diags[0].message.contains("model:User"));
        assert!(diags[0].message.contains("type_hint"));
        assert!(diags[1].message.contains("no-billing-to-auth"));
    }
}
