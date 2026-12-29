use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use archseam_adapters::{
    diff_workspace_against_ref, scan_workspace, watch_paths, WorkspaceScanOptions,
    WorkspaceScanResult,
};
use archseam_core::{
    validate_git_ref, ArchGraph, Confidence, ContextOptions, DiagnosticSeverity, DiffOptions, Edge,
    ImpactHit, Node, ScanDiagnostic, DEFAULT_MAX_DEPTH, DEFAULT_MAX_NODES,
};
use archseam_mcp::{run_stdio_server, ServerConfig};
use clap::{Parser, Subcommand, ValueEnum};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::{json, Value};

const WATCH_DEBOUNCE: Duration = Duration::from_millis(250);

#[derive(Debug, Parser)]
#[command(
    name = "archseam",
    version,
    about = "Framework-aware architecture and dependency explorer"
)]
struct Cli {
    /// Repository root to scan or query.
    #[arg(long, global = true, default_value = ".")]
    project: PathBuf,

    /// Maximum graph traversal depth.
    #[arg(long, global = true, default_value_t = DEFAULT_MAX_DEPTH)]
    depth: usize,

    /// Reuse cached SQLite graph without rescanning.
    #[arg(long, global = true, default_value_t = false)]
    no_scan: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    Summary,
    Text,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum DiffFormat {
    Text,
    Json,
    Markdown,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Scan the project and update the incremental SQLite graph cache.
    Scan {
        /// Re-extract every discovered file instead of reusing cached hashes.
        #[arg(long)]
        full: bool,

        /// Output format (summary or json).
        #[arg(long, value_enum, default_value = "summary")]
        format: OutputFormat,
    },
    /// Show reverse dependents of nodes matching a query.
    Impact {
        /// Substring query matched against node IDs, labels, domains, and files.
        query: String,

        /// Output format (text or json).
        #[arg(long, value_enum, default_value = "text")]
        format: OutputFormat,
    },
    /// Isolate a feature or domain subgraph.
    Feature {
        /// Domain name or fallback node query.
        name: String,

        /// Output format (text or json).
        #[arg(long, value_enum, default_value = "text")]
        format: OutputFormat,
    },
    /// Render a Markdown architecture context packet for matching nodes.
    Context {
        /// Substring query matched against node IDs, labels, domains, and files.
        query: String,

        /// Maximum number of reverse-dependent hits to include.
        #[arg(long, default_value_t = DEFAULT_MAX_NODES)]
        max_nodes: usize,
    },
    /// Semantically compare the current workspace graph against a Git base ref.
    Diff {
        /// Git ref (branch, tag, or commit) to use as the baseline.
        #[arg(long, allow_hyphen_values = true)]
        base: String,

        /// Output format (text, json, or markdown).
        #[arg(long, value_enum, default_value = "text")]
        format: DiffFormat,

        /// Include method-aware reverse-dependent impact for removed/modified nodes.
        #[arg(long, default_value_t = false)]
        impact: bool,
    },
    /// Watch repository source directories and incrementally rescan on changes.
    Watch,
    /// Run the read-only ArchSeam MCP server over stdio.
    Mcp,
    /// Print the ArchSeam CLI version.
    Version,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    if let Err(message) = dispatch(cli) {
        eprintln!("Error: {message}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

fn dispatch(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::Scan { full, format } => run_scan(&cli.project, cli.no_scan, full, format),
        Command::Impact { query, format } => {
            run_impact(&cli.project, cli.no_scan, cli.depth, &query, format)
        }
        Command::Feature { name, format } => {
            run_feature(&cli.project, cli.no_scan, cli.depth, &name, format)
        }
        Command::Context { query, max_nodes } => {
            run_context(&cli.project, cli.no_scan, cli.depth, &query, max_nodes)
        }
        Command::Diff {
            base,
            format,
            impact,
        } => run_diff(&cli.project, cli.no_scan, cli.depth, &base, format, impact),
        Command::Watch => run_watch(&cli.project, cli.no_scan),
        Command::Mcp => run_mcp(cli.project, cli.no_scan),
        Command::Version => {
            println!("archseam {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
    }
}

fn print_diagnostics(diags: &[ScanDiagnostic]) {
    for diag in diags {
        let severity = match diag.severity {
            DiagnosticSeverity::Warning => "warning",
            DiagnosticSeverity::Error => "error",
        };
        match &diag.path {
            Some(path) => eprintln!("[{severity}] ({} @ {path}): {}", diag.adapter, diag.message),
            None => eprintln!("[{severity}] ({}): {}", diag.adapter, diag.message),
        }
    }
}

fn load_workspace(
    project_root: &Path,
    no_scan: bool,
    force_full: bool,
) -> Result<WorkspaceScanResult, String> {
    let result = scan_workspace(
        project_root,
        &WorkspaceScanOptions {
            no_scan,
            force_full,
            cache_path: None,
        },
    )
    .map_err(|err| err.to_string())?;
    print_diagnostics(&result.diagnostics);
    Ok(result)
}

fn require_query<'a>(raw: &'a str, label: &str) -> Result<&'a str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} must be non-empty"));
    }
    Ok(trimmed)
}

fn sorted_nodes(graph: &ArchGraph) -> Vec<Node> {
    let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));
    nodes
}

fn sorted_edges(graph: &ArchGraph) -> Vec<Edge> {
    let mut edges = graph.edges().to_vec();
    edges.sort_by(|a, b| {
        (
            a.from.as_str(),
            a.to.as_str(),
            a.kind.as_str(),
            a.from_method.as_deref(),
            a.label.as_deref(),
            a.file.as_deref(),
            a.line,
        )
            .cmp(&(
                b.from.as_str(),
                b.to.as_str(),
                b.kind.as_str(),
                b.from_method.as_deref(),
                b.label.as_deref(),
                b.file.as_deref(),
                b.line,
            ))
    });
    edges
}

fn canonical_graph_json(graph: &ArchGraph) -> Result<String, String> {
    let value = json!({
        "nodes": sorted_nodes(graph),
        "edges": sorted_edges(graph),
    });
    serde_json::to_string_pretty(&value).map_err(|err| format!("failed to serialize graph: {err}"))
}

fn format_scan_summary(graph: &ArchGraph, diagnostic_count: usize) -> String {
    let mut nodes_by_layer: BTreeMap<String, usize> = BTreeMap::new();
    for node in graph.nodes() {
        *nodes_by_layer
            .entry(node.layer.as_str().to_string())
            .or_insert(0) += 1;
    }

    let mut edges_by_kind: BTreeMap<String, usize> = BTreeMap::new();
    for edge in graph.edges() {
        *edges_by_kind
            .entry(edge.kind.as_str().to_string())
            .or_insert(0) += 1;
    }

    let mut lines = vec!["ArchSeam scan summary".to_string()];

    if !nodes_by_layer.is_empty() {
        lines.push(String::new());
        lines.push("Nodes by layer:".to_string());
        for (layer, count) in nodes_by_layer {
            lines.push(format!("  {layer:<18} {count:>6}"));
        }
    }

    if !edges_by_kind.is_empty() {
        lines.push(String::new());
        lines.push("Edges by kind:".to_string());
        for (kind, count) in edges_by_kind {
            lines.push(format!("  {kind:<18} {count:>6}"));
        }
    }

    lines.push(String::new());
    lines.push(format!(
        "Total: {} nodes, {} edges, {} diagnostics.",
        graph.node_count(),
        graph.edge_count(),
        diagnostic_count
    ));
    lines.join("\n")
}

fn run_scan(
    project_root: &Path,
    no_scan: bool,
    force_full: bool,
    format: OutputFormat,
) -> Result<(), String> {
    if format == OutputFormat::Text {
        return Err("unsupported --format 'text' for scan (expected 'summary' or 'json')".into());
    }

    let result = load_workspace(project_root, no_scan, force_full)?;
    // Keep volatile cache/incremental statistics on stderr so stdout stays deterministic.
    let mode = if result.from_cache {
        "cached"
    } else if force_full {
        "full"
    } else {
        "incremental"
    };
    eprintln!(
        "[scan] mode={mode} updated={} reused={} removed={} cache={}",
        result.updated_files,
        result.reused_files,
        result.removed_files,
        result.cache_path.display()
    );

    match format {
        OutputFormat::Summary => {
            println!(
                "{}",
                format_scan_summary(&result.graph, result.diagnostics.len())
            );
        }
        OutputFormat::Json => {
            println!("{}", canonical_graph_json(&result.graph)?);
        }
        OutputFormat::Text => unreachable!("rejected above"),
    }

    Ok(())
}

fn sort_hits(hits: &mut [ImpactHit]) {
    hits.sort_by(|a, b| {
        (
            a.node_id.as_str(),
            a.target_id.as_str(),
            a.edge.kind.as_str(),
            a.edge.label.as_deref(),
            a.edge.from_method.as_deref(),
        )
            .cmp(&(
                b.node_id.as_str(),
                b.target_id.as_str(),
                b.edge.kind.as_str(),
                b.edge.label.as_deref(),
                b.edge.from_method.as_deref(),
            ))
    });
}

fn format_location(file: Option<&str>, line: Option<u32>) -> String {
    match (file, line) {
        (Some(path), Some(line)) => format!(" ({path}:{line})"),
        (Some(path), None) => format!(" ({path})"),
        (None, _) => String::new(),
    }
}

fn format_impact_text(
    graph: &ArchGraph,
    targets: &[String],
    levels: &BTreeMap<usize, Vec<ImpactHit>>,
    depth: usize,
) -> String {
    let mut lines = Vec::new();
    for id in targets {
        if let Some(node) = graph.node(id) {
            lines.push(format!(
                "Target: {} ({}){}",
                node.label,
                node.layer,
                format_location(node.file.as_deref(), node.line)
            ));
        }
    }

    if levels.is_empty() {
        lines.push(format!("No reverse dependents found within depth {depth}."));
        return lines.join("\n");
    }

    for (level, hits) in levels {
        lines.push(String::new());
        lines.push(format!("Depth {level}:"));
        for hit in hits {
            let Some(node) = graph.node(&hit.node_id) else {
                continue;
            };
            let target_label = graph
                .node(&hit.target_id)
                .map(|t| t.label.as_str())
                .unwrap_or(hit.target_id.as_str());
            let inferred = if hit.edge.confidence == Confidence::Inferred {
                " [inferred]"
            } else {
                ""
            };
            let method = hit
                .edge
                .from_method
                .as_deref()
                .map(|m| format!(" [method: {m}]"))
                .unwrap_or_default();
            lines.push(format!(
                "  - [{}] {} via {}{}{} -> {}{}",
                node.layer,
                node.label,
                hit.edge.kind,
                method,
                inferred,
                target_label,
                format_location(node.file.as_deref(), node.line)
            ));
        }
    }

    lines.join("\n")
}

fn format_impact_json(
    query: &str,
    targets: &[String],
    depth: usize,
    levels: &BTreeMap<usize, Vec<ImpactHit>>,
) -> Result<String, String> {
    let mut total_hits = 0usize;
    let level_values: Vec<Value> = levels
        .iter()
        .map(|(level, hits)| {
            total_hits += hits.len();
            json!({
                "depth": level,
                "hits": hits,
            })
        })
        .collect();

    let payload = json!({
        "query": query,
        "targets": targets,
        "depth": depth,
        "total_hits": total_hits,
        "levels": level_values,
    });
    serde_json::to_string_pretty(&payload)
        .map_err(|err| format!("failed to serialize impact output: {err}"))
}

fn run_impact(
    project_root: &Path,
    no_scan: bool,
    depth: usize,
    raw_query: &str,
    format: OutputFormat,
) -> Result<(), String> {
    if format == OutputFormat::Summary {
        return Err("unsupported --format 'summary' for impact (expected 'text' or 'json')".into());
    }

    let query = require_query(raw_query, "query")?;
    let result = load_workspace(project_root, no_scan, false)?;
    let targets = result.graph.find_node_ids(query);
    if targets.is_empty() {
        return Err(format!("no node found matching '{query}'"));
    }

    let target_refs: Vec<&str> = targets.iter().map(String::as_str).collect();
    let mut levels = result.graph.impact(&target_refs, depth);
    for hits in levels.values_mut() {
        sort_hits(hits);
    }

    match format {
        OutputFormat::Text => {
            println!(
                "{}",
                format_impact_text(&result.graph, &targets, &levels, depth)
            );
        }
        OutputFormat::Json => {
            println!("{}", format_impact_json(query, &targets, depth, &levels)?);
        }
        OutputFormat::Summary => unreachable!("rejected above"),
    }

    Ok(())
}

fn format_feature_text(name: &str, subgraph: &ArchGraph, depth: usize) -> String {
    let nodes = sorted_nodes(subgraph);
    let edges = sorted_edges(subgraph);
    let mut lines = vec![format!(
        "Feature: {name} (depth={depth}, {} nodes, {} edges)",
        nodes.len(),
        edges.len()
    )];

    if !nodes.is_empty() {
        lines.push(String::new());
        lines.push("Nodes:".to_string());
        for node in &nodes {
            lines.push(format!(
                "  - [{}] {}{}",
                node.layer,
                node.label,
                format_location(node.file.as_deref(), node.line)
            ));
        }
    }

    if !edges.is_empty() {
        lines.push(String::new());
        lines.push("Edges:".to_string());
        for edge in &edges {
            let from_label = subgraph
                .node(&edge.from)
                .map(|n| n.label.as_str())
                .unwrap_or(edge.from.as_str());
            let to_label = subgraph
                .node(&edge.to)
                .map(|n| n.label.as_str())
                .unwrap_or(edge.to.as_str());
            lines.push(format!("  - {from_label} --{}--> {to_label}", edge.kind));
        }
    }

    lines.join("\n")
}

fn format_feature_json(name: &str, subgraph: &ArchGraph, depth: usize) -> Result<String, String> {
    let payload = json!({
        "feature": name,
        "depth": depth,
        "nodes": sorted_nodes(subgraph),
        "edges": sorted_edges(subgraph),
    });
    serde_json::to_string_pretty(&payload)
        .map_err(|err| format!("failed to serialize feature output: {err}"))
}

fn run_feature(
    project_root: &Path,
    no_scan: bool,
    depth: usize,
    raw_name: &str,
    format: OutputFormat,
) -> Result<(), String> {
    if format == OutputFormat::Summary {
        return Err(
            "unsupported --format 'summary' for feature (expected 'text' or 'json')".into(),
        );
    }

    let name = require_query(raw_name, "feature name")?;
    let result = load_workspace(project_root, no_scan, false)?;
    let subgraph = result.graph.feature_subgraph(name, depth);
    if subgraph.node_count() == 0 {
        return Err(format!("no nodes matched feature '{name}'"));
    }

    match format {
        OutputFormat::Text => {
            println!("{}", format_feature_text(name, &subgraph, depth));
        }
        OutputFormat::Json => {
            println!("{}", format_feature_json(name, &subgraph, depth)?);
        }
        OutputFormat::Summary => unreachable!("rejected above"),
    }

    Ok(())
}

fn run_context(
    project_root: &Path,
    no_scan: bool,
    depth: usize,
    raw_query: &str,
    max_nodes: usize,
) -> Result<(), String> {
    let query = require_query(raw_query, "query")?;
    let result = load_workspace(project_root, no_scan, false)?;
    let targets = result.graph.find_node_ids(query);
    if targets.is_empty() {
        return Err(format!("no node found matching '{query}'"));
    }

    let target_refs: Vec<&str> = targets.iter().map(String::as_str).collect();
    let markdown = result.graph.render_context_markdown_with_options(
        &target_refs,
        ContextOptions {
            max_depth: depth,
            max_nodes,
        },
    );
    println!("{markdown}");
    Ok(())
}

fn run_diff(
    project_root: &Path,
    no_scan: bool,
    depth: usize,
    raw_base: &str,
    format: DiffFormat,
    include_impact: bool,
) -> Result<(), String> {
    let valid_ref = validate_git_ref(raw_base).map_err(|err| err.to_string())?;
    let head = load_workspace(project_root, no_scan, false)?;
    let diff_result = diff_workspace_against_ref(
        project_root,
        &head.graph,
        &valid_ref,
        DiffOptions {
            include_impact,
            max_depth: depth,
        },
    )
    .map_err(|err| err.to_string())?;

    print_diagnostics(&diff_result.base_diagnostics);

    match format {
        DiffFormat::Text => println!("{}", diff_result.diff.render_text()),
        DiffFormat::Markdown => println!("{}", diff_result.diff.render_markdown()),
        DiffFormat::Json => {
            let json = serde_json::to_string_pretty(&diff_result.diff)
                .map_err(|err| format!("failed to serialize diff output: {err}"))?;
            println!("{json}");
        }
    }

    Ok(())
}

fn should_rescan_event(event: &Event) -> bool {
    !matches!(event.kind, EventKind::Access(_))
}

fn run_watch_rescan(project_root: &Path) {
    match load_workspace(project_root, false, false) {
        Ok(result) => {
            eprintln!(
                "[watch] rescanned: {} nodes, {} edges (updated={} reused={} removed={})",
                result.graph.node_count(),
                result.graph.edge_count(),
                result.updated_files,
                result.reused_files,
                result.removed_files
            );
        }
        Err(err) => {
            eprintln!("[watch] rescan failed: {err}");
        }
    }
}

fn run_watch(project_root: &Path, no_scan: bool) -> Result<(), String> {
    if no_scan {
        return Err("watch cannot be combined with --no-scan".into());
    }

    let initial = load_workspace(project_root, false, false)?;
    eprintln!(
        "[watch] initial scan: {} nodes, {} edges (updated={} reused={} removed={} cache={})",
        initial.graph.node_count(),
        initial.graph.edge_count(),
        initial.updated_files,
        initial.reused_files,
        initial.removed_files,
        initial.cache_path.display()
    );

    let paths = watch_paths(project_root);
    let (tx, rx) = mpsc::channel();
    let mut watcher = RecommendedWatcher::new(tx, notify::Config::default())
        .map_err(|err| format!("failed to initialize file watcher: {err}"))?;

    for path in &paths {
        watcher
            .watch(path, RecursiveMode::Recursive)
            .map_err(|err| format!("failed to watch {}: {err}", path.display()))?;
        eprintln!("[watch] watching {}", path.display());
    }

    eprintln!(
        "[watch] ready (debounce={}ms). Press Ctrl+C to stop.",
        WATCH_DEBOUNCE.as_millis()
    );

    loop {
        match rx.recv() {
            Ok(Ok(event)) => {
                if !should_rescan_event(&event) {
                    continue;
                }
                // Coalesce burst saves within a trailing 250ms quiet window before rescanning.
                let mut deadline = Instant::now() + WATCH_DEBOUNCE;
                let mut disconnected = false;
                loop {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        break;
                    }
                    match rx.recv_timeout(remaining) {
                        Ok(Ok(next_event)) => {
                            if should_rescan_event(&next_event) {
                                deadline = Instant::now() + WATCH_DEBOUNCE;
                            }
                        }
                        Ok(Err(err)) => {
                            eprintln!("[watch] watcher error: {err}");
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }

                run_watch_rescan(project_root);
                if disconnected {
                    return Ok(());
                }
            }
            Ok(Err(err)) => {
                eprintln!("[watch] watcher error: {err}");
            }
            Err(_) => return Ok(()),
        }
    }
}

fn run_mcp(project_root: PathBuf, no_scan: bool) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("failed to initialize Tokio runtime: {err}"))?;

    runtime
        .block_on(run_stdio_server(ServerConfig {
            project_root,
            no_scan,
        }))
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, ModifyKind};

    #[test]
    fn global_flags_parse_before_and_after_subcommand() {
        let before = Cli::try_parse_from([
            "archseam",
            "--project",
            "/tmp/repo",
            "--depth",
            "4",
            "--no-scan",
            "impact",
            "Order",
            "--format",
            "json",
        ])
        .expect("parse flags before subcommand");
        assert_eq!(before.project, PathBuf::from("/tmp/repo"));
        assert_eq!(before.depth, 4);
        assert!(before.no_scan);
        assert!(matches!(
            before.command,
            Command::Impact {
                ref query,
                format: OutputFormat::Json
            } if query == "Order"
        ));

        let after = Cli::try_parse_from([
            "archseam",
            "impact",
            "Order",
            "--project",
            "/tmp/repo",
            "--depth",
            "4",
            "--no-scan",
            "--format",
            "json",
        ])
        .expect("parse flags after subcommand");
        assert_eq!(after.project, PathBuf::from("/tmp/repo"));
        assert_eq!(after.depth, 4);
        assert!(after.no_scan);
    }

    #[test]
    fn diff_subcommand_parses_flags() {
        let cli = Cli::try_parse_from([
            "archseam",
            "--project",
            "/tmp/repo",
            "--depth",
            "4",
            "diff",
            "--base",
            "main",
            "--format",
            "markdown",
            "--impact",
        ])
        .expect("parse diff flags");
        assert_eq!(cli.project, PathBuf::from("/tmp/repo"));
        assert_eq!(cli.depth, 4);
        assert!(matches!(
            cli.command,
            Command::Diff {
                ref base,
                format: DiffFormat::Markdown,
                impact: true
            } if base == "main"
        ));
    }

    #[test]
    fn watch_ignores_access_only_events() {
        let access = Event::new(EventKind::Access(AccessKind::Any));
        let create = Event::new(EventKind::Create(CreateKind::File));
        let modify = Event::new(EventKind::Modify(ModifyKind::Any));
        assert!(!should_rescan_event(&access));
        assert!(should_rescan_event(&create));
        assert!(should_rescan_event(&modify));
    }
}
