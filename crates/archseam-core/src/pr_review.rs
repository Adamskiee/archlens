use std::collections::BTreeMap;
use std::fmt::{self, Write};

use serde::{Deserialize, Serialize};

use crate::diff::{AlertSeverity, GraphDiff, StructuralAlert, StructuralAlertKind};
use crate::facts::ScanDiagnostic;
use crate::git_diff::GitDiffOverlay;

/// Per-cluster diff status counts so collapsed clusters display accurate overlay badges.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffBadgeCounts {
    pub added: usize,
    pub modified: usize,
    pub impacted: usize,
}

/// Metadata summary for a GitHub pull request returned by the `gh` CLI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestSummary {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub state: String,
    pub base_ref: String,
    pub head_ref: String,
    pub base_sha: String,
    pub head_sha: String,
    pub url: String,
    pub is_draft: bool,
    #[serde(default)]
    pub body: String,
}

/// Summary counts of structural review alerts by severity and category.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrAlertCounts {
    pub total: usize,
    pub critical: usize,
    pub warning: usize,
    pub lost_signals: usize,
    pub new_cycles: usize,
    pub cross_domain_edges: usize,
}

/// Complete architecture review payload for a GitHub pull request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrReviewResult {
    pub pr: PullRequestSummary,
    pub merge_base: String,
    pub overlay: GitDiffOverlay,
    pub cluster_counts: BTreeMap<String, DiffBadgeCounts>,
    pub diff: GraphDiff,
    pub alerts: Vec<StructuralAlert>,
    pub alert_counts: PrAlertCounts,
    pub base_diagnostics: Vec<ScanDiagnostic>,
    pub head_diagnostics: Vec<ScanDiagnostic>,
}

/// Errors produced when validating PR inputs, invoking `gh`, or parsing PR payloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrReviewError {
    MissingGhCli,
    NotAuthenticated,
    NetworkOrRemote(String),
    InvalidPrNumber(u64),
    InvalidRef(String),
    ParseError(String),
    GitError(String),
}

impl fmt::Display for PrReviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PrReviewError::MissingGhCli => write!(
                f,
                "GitHub CLI (`gh`) is not installed or not on PATH. Install it from https://cli.github.com/ and run `gh auth login`."
            ),
            PrReviewError::NotAuthenticated => write!(
                f,
                "GitHub CLI (`gh`) is not authenticated. Run `gh auth login` and try again."
            ),
            PrReviewError::NetworkOrRemote(msg) => {
                write!(f, "Network or remote error while contacting GitHub: {msg}")
            }
            PrReviewError::InvalidPrNumber(num) => {
                write!(f, "Invalid pull request number `{num}`: must be greater than 0.")
            }
            PrReviewError::InvalidRef(msg) => write!(f, "Invalid Git ref: {msg}"),
            PrReviewError::ParseError(msg) => write!(f, "Failed to parse pull request JSON: {msg}"),
            PrReviewError::GitError(msg) => write!(f, "Git error: {msg}"),
        }
    }
}

impl std::error::Error for PrReviewError {}

#[derive(Debug, Default, Deserialize)]
struct RawGhAuthor {
    #[serde(default)]
    login: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPullRequest {
    number: u64,
    title: String,
    #[serde(default)]
    author: Option<RawGhAuthor>,
    state: String,
    base_ref_name: String,
    head_ref_name: String,
    #[serde(default)]
    base_ref_oid: Option<String>,
    head_ref_oid: String,
    url: String,
    #[serde(default)]
    is_draft: bool,
    #[serde(default)]
    body: Option<String>,
}

impl From<RawPullRequest> for PullRequestSummary {
    fn from(raw: RawPullRequest) -> Self {
        Self {
            number: raw.number,
            title: raw.title,
            author: raw.author.and_then(|a| a.login).unwrap_or_default(),
            state: raw.state,
            base_ref: raw.base_ref_name,
            head_ref: raw.head_ref_name,
            base_sha: raw.base_ref_oid.unwrap_or_default(),
            head_sha: raw.head_ref_oid,
            url: raw.url,
            is_draft: raw.is_draft,
            body: raw.body.unwrap_or_default(),
        }
    }
}

/// Validates that a pull request number is strictly positive.
pub fn validate_pr_number(pr_number: u64) -> Result<u64, PrReviewError> {
    if pr_number == 0 {
        return Err(PrReviewError::InvalidPrNumber(pr_number));
    }
    Ok(pr_number)
}

/// Parses the JSON array output of `gh pr list --json ...`.
pub fn parse_pr_list_json(raw: &str) -> Result<Vec<PullRequestSummary>, PrReviewError> {
    let items: Vec<RawPullRequest> =
        serde_json::from_str(raw).map_err(|err| PrReviewError::ParseError(err.to_string()))?;
    Ok(items.into_iter().map(PullRequestSummary::from).collect())
}

/// Parses the JSON object output of `gh pr view --json ...`.
pub fn parse_pr_view_json(raw: &str) -> Result<PullRequestSummary, PrReviewError> {
    let item: RawPullRequest =
        serde_json::from_str(raw).map_err(|err| PrReviewError::ParseError(err.to_string()))?;
    Ok(PullRequestSummary::from(item))
}

/// Aggregates severity and category counts for a slice of structural alerts.
pub fn build_pr_alert_counts(alerts: &[StructuralAlert]) -> PrAlertCounts {
    let mut counts = PrAlertCounts {
        total: alerts.len(),
        ..PrAlertCounts::default()
    };
    for alert in alerts {
        match alert.severity {
            AlertSeverity::Critical => counts.critical += 1,
            AlertSeverity::Warning => counts.warning += 1,
        }
        match alert.kind {
            StructuralAlertKind::LostSignal => counts.lost_signals += 1,
            StructuralAlertKind::NewCycle => counts.new_cycles += 1,
            StructuralAlertKind::CrossDomainEdge => counts.cross_domain_edges += 1,
        }
    }
    counts
}

/// Renders a pull request review summary as Markdown suitable for PR comments or reports.
pub fn render_pr_review_markdown(result: &PrReviewResult) -> String {
    let short_sha: String = result.merge_base.chars().take(7).collect();
    let mut out = String::new();

    let _ = writeln!(
        out,
        "## ArchSeam PR Review — #{}: {}",
        result.pr.number, result.pr.title
    );
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "**Branches:** `{}` → `{}` (merge-base `{}`)",
        result.pr.head_ref, result.pr.base_ref, short_sha
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "### Summary");
    let _ = writeln!(out);
    let _ = writeln!(out, "| Metric | Count |");
    let _ = writeln!(out, "| --- | --- |");
    let _ = writeln!(out, "| Added nodes | {} |", result.diff.summary.added_nodes);
    let _ = writeln!(
        out,
        "| Modified nodes | {} |",
        result.diff.summary.modified_nodes
    );
    let _ = writeln!(
        out,
        "| Removed nodes | {} |",
        result.diff.summary.removed_nodes
    );
    let _ = writeln!(
        out,
        "| Impacted nodes | {} |",
        result.overlay.summary.impacted_nodes
    );
    let _ = writeln!(out, "| Added edges | {} |", result.diff.summary.added_edges);
    let _ = writeln!(
        out,
        "| Modified edges | {} |",
        result.diff.summary.modified_edges
    );
    let _ = writeln!(
        out,
        "| Removed edges | {} |",
        result.diff.summary.removed_edges
    );
    let _ = writeln!(
        out,
        "| Changed files | {} |",
        result.overlay.summary.changed_files
    );
    let _ = writeln!(
        out,
        "| Removed files | {} |",
        result.overlay.summary.removed_files
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "### Structural Alerts");
    let _ = writeln!(out);

    if result.alerts.is_empty() {
        let _ = writeln!(out, "No structural regression alerts detected.");
    } else {
        for alert in &result.alerts {
            let severity = match alert.severity {
                AlertSeverity::Critical => "CRITICAL",
                AlertSeverity::Warning => "WARNING",
            };
            let _ = writeln!(out, "- **{severity}** — {}: {}", alert.title, alert.message);
        }
    }

    if !result.overlay.deleted_nodes.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "### Deleted Nodes");
        let _ = writeln!(out);
        for node in &result.overlay.deleted_nodes {
            let _ = writeln!(out, "- `{}` (`{}`)", node.label, node.file);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::DiffSummary;
    use crate::git_diff::{DeletedNodeInfo, DiffMode, GitDiffOverlaySummary};

    fn sample_overlay(deleted_nodes: Vec<DeletedNodeInfo>) -> GitDiffOverlay {
        let deleted_node_ids = deleted_nodes.iter().map(|n| n.id.clone()).collect();
        let removed_files = deleted_nodes.iter().map(|n| n.file.clone()).collect();
        GitDiffOverlay {
            base_ref: "main".to_string(),
            diff_mode: DiffMode::MergeBase,
            merge_base: Some("abcdef1234567890".to_string()),
            changed_files: BTreeMap::new(),
            added_node_ids: vec!["n1".to_string()],
            modified_node_ids: vec!["n2".to_string()],
            impacted_node_ids: vec!["n3".to_string(), "n4".to_string()],
            removed_files,
            deleted_node_ids,
            deleted_nodes: deleted_nodes.clone(),
            node_diff_spans: BTreeMap::new(),
            summary: GitDiffOverlaySummary {
                added_nodes: 1,
                modified_nodes: 1,
                impacted_nodes: 2,
                changed_files: 3,
                removed_files: deleted_nodes.len(),
                deleted_nodes: deleted_nodes.len(),
            },
        }
    }

    fn sample_result(
        merge_base: &str,
        alerts: Vec<StructuralAlert>,
        deleted_nodes: Vec<DeletedNodeInfo>,
    ) -> PrReviewResult {
        let alert_counts = build_pr_alert_counts(&alerts);
        PrReviewResult {
            pr: PullRequestSummary {
                number: 42,
                title: "Refactor checkout locking".to_string(),
                author: "octocat".to_string(),
                state: "OPEN".to_string(),
                base_ref: "main".to_string(),
                head_ref: "feat/checkout-lock".to_string(),
                base_sha: "11111112222222".to_string(),
                head_sha: "33333334444444".to_string(),
                url: "https://github.com/org/repo/pull/42".to_string(),
                is_draft: false,
                body: "Checkout locking refactor description.".to_string(),
            },
            merge_base: merge_base.to_string(),
            overlay: sample_overlay(deleted_nodes),
            cluster_counts: BTreeMap::new(),
            diff: GraphDiff {
                summary: DiffSummary {
                    added_nodes: 1,
                    removed_nodes: 2,
                    modified_nodes: 3,
                    added_edges: 4,
                    removed_edges: 5,
                    modified_edges: 6,
                    ..DiffSummary::default()
                },
                ..GraphDiff::default()
            },
            alerts,
            alert_counts,
            base_diagnostics: Vec::new(),
            head_diagnostics: Vec::new(),
        }
    }

    #[test]
    fn parse_pr_list_json_handles_valid_entries_and_null_author() {
        let raw = r#"[
            {
                "number": 12,
                "title": "Add billing guard",
                "author": { "login": "alice" },
                "state": "OPEN",
                "baseRefName": "main",
                "headRefName": "feat/billing",
                "baseRefOid": "aaa111",
                "headRefOid": "bbb222",
                "url": "https://github.com/org/repo/pull/12",
                "isDraft": false,
                "body": "Adds billing guard checks."
            },
            {
                "number": 13,
                "title": "Bot update",
                "author": null,
                "state": "OPEN",
                "baseRefName": "main",
                "headRefName": "chore/deps",
                "headRefOid": "ccc333",
                "url": "https://github.com/org/repo/pull/13",
                "isDraft": true,
                "body": null
            }
        ]"#;

        let prs = parse_pr_list_json(raw).expect("valid pr list json");
        assert_eq!(prs.len(), 2);
        assert_eq!(
            prs[0],
            PullRequestSummary {
                number: 12,
                title: "Add billing guard".to_string(),
                author: "alice".to_string(),
                state: "OPEN".to_string(),
                base_ref: "main".to_string(),
                head_ref: "feat/billing".to_string(),
                base_sha: "aaa111".to_string(),
                head_sha: "bbb222".to_string(),
                url: "https://github.com/org/repo/pull/12".to_string(),
                is_draft: false,
                body: "Adds billing guard checks.".to_string(),
            }
        );
        assert_eq!(prs[1].author, "");
        assert_eq!(prs[1].base_sha, "");
        assert_eq!(prs[1].body, "");
        assert!(prs[1].is_draft);
    }

    #[test]
    fn parse_pr_view_json_supports_with_and_without_base_ref_oid() {
        let with_base = r#"{
            "number": 7,
            "title": "With base OID",
            "author": { "login": "bob" },
            "state": "OPEN",
            "baseRefName": "main",
            "headRefName": "feat/one",
            "baseRefOid": "deadbeef",
            "headRefOid": "cafebabe",
            "url": "https://github.com/org/repo/pull/7",
            "isDraft": false,
            "body": "PR description body"
        }"#;
        let parsed = parse_pr_view_json(with_base).expect("valid view json with baseRefOid");
        assert_eq!(parsed.base_sha, "deadbeef");
        assert_eq!(parsed.head_sha, "cafebabe");
        assert_eq!(parsed.body, "PR description body");

        let without_base = r#"{
            "number": 8,
            "title": "Without base OID",
            "author": {},
            "state": "MERGED",
            "baseRefName": "main",
            "headRefName": "feat/two",
            "headRefOid": "1234567",
            "url": "https://github.com/org/repo/pull/8",
            "isDraft": false
        }"#;
        let parsed = parse_pr_view_json(without_base).expect("valid view json without baseRefOid");
        assert_eq!(parsed.author, "");
        assert_eq!(parsed.base_sha, "");
        assert_eq!(parsed.head_sha, "1234567");
        assert_eq!(parsed.body, "");
    }

    #[test]
    fn parse_pr_json_rejects_malformed_input() {
        assert!(matches!(
            parse_pr_list_json("{not valid json"),
            Err(PrReviewError::ParseError(_))
        ));
        assert!(matches!(
            parse_pr_view_json("[]"),
            Err(PrReviewError::ParseError(_))
        ));
    }

    #[test]
    fn validate_pr_number_rejects_zero_and_accepts_positive() {
        assert_eq!(
            validate_pr_number(0),
            Err(PrReviewError::InvalidPrNumber(0))
        );
        assert_eq!(validate_pr_number(42), Ok(42));
    }

    #[test]
    fn error_display_messages_are_actionable() {
        let missing = PrReviewError::MissingGhCli.to_string();
        assert!(missing.contains("gh"));
        assert!(missing.contains("gh auth login"));

        let unauth = PrReviewError::NotAuthenticated.to_string();
        assert!(unauth.contains("gh auth login"));

        let network =
            PrReviewError::NetworkOrRemote("connection timed out".to_string()).to_string();
        assert!(network.contains("connection timed out"));
    }

    #[test]
    fn build_pr_alert_counts_aggregates_severities_and_kinds() {
        let alerts = vec![
            StructuralAlert {
                id: "a1".to_string(),
                kind: StructuralAlertKind::LostSignal,
                severity: AlertSeverity::Critical,
                title: "Lost row lock".to_string(),
                message: "Removed lockForUpdate".to_string(),
                node_ids: vec!["n1".to_string()],
                edge_refs: Vec::new(),
                signal_field: Some("uses_row_lock".to_string()),
            },
            StructuralAlert {
                id: "a2".to_string(),
                kind: StructuralAlertKind::NewCycle,
                severity: AlertSeverity::Critical,
                title: "New dependency cycle".to_string(),
                message: "Cycle between A and B".to_string(),
                node_ids: vec!["a".to_string(), "b".to_string()],
                edge_refs: Vec::new(),
                signal_field: None,
            },
            StructuralAlert {
                id: "a3".to_string(),
                kind: StructuralAlertKind::CrossDomainEdge,
                severity: AlertSeverity::Warning,
                title: "Cross-domain edge".to_string(),
                message: "Billing calls Inventory".to_string(),
                node_ids: vec!["b".to_string(), "i".to_string()],
                edge_refs: Vec::new(),
                signal_field: None,
            },
        ];

        assert_eq!(
            build_pr_alert_counts(&alerts),
            PrAlertCounts {
                total: 3,
                critical: 2,
                warning: 1,
                lost_signals: 1,
                new_cycles: 1,
                cross_domain_edges: 1,
            }
        );
    }

    #[test]
    fn render_pr_review_markdown_includes_alerts_and_deleted_nodes() {
        let alerts = vec![
            StructuralAlert {
                id: "a1".to_string(),
                kind: StructuralAlertKind::LostSignal,
                severity: AlertSeverity::Critical,
                title: "Lost row lock".to_string(),
                message: "Removed lockForUpdate in OrderService".to_string(),
                node_ids: vec!["n1".to_string()],
                edge_refs: Vec::new(),
                signal_field: Some("uses_row_lock".to_string()),
            },
            StructuralAlert {
                id: "a2".to_string(),
                kind: StructuralAlertKind::CrossDomainEdge,
                severity: AlertSeverity::Warning,
                title: "Cross-domain edge".to_string(),
                message: "Checkout imports Billing".to_string(),
                node_ids: vec!["n2".to_string()],
                edge_refs: Vec::new(),
                signal_field: None,
            },
        ];
        let deleted = vec![DeletedNodeInfo {
            id: "del:app/OldService.php".to_string(),
            file: "app/OldService.php".to_string(),
            label: "OldService".to_string(),
            domain: Some("checkout".to_string()),
        }];

        let md = render_pr_review_markdown(&sample_result("abcdef1234567890", alerts, deleted));

        assert!(md.contains("## ArchSeam PR Review — #42: Refactor checkout locking"));
        assert!(md.contains("**Branches:** `feat/checkout-lock` → `main` (merge-base `abcdef1`)"));
        assert!(md.contains("| Added nodes | 1 |"));
        assert!(md.contains("| Modified nodes | 3 |"));
        assert!(md.contains("| Removed nodes | 2 |"));
        assert!(md.contains("| Impacted nodes | 2 |"));
        assert!(md.contains("| Added edges | 4 |"));
        assert!(md.contains("| Modified edges | 6 |"));
        assert!(md.contains("| Removed edges | 5 |"));
        assert!(md.contains("| Changed files | 3 |"));
        assert!(md.contains("| Removed files | 1 |"));
        assert!(
            md.contains("- **CRITICAL** — Lost row lock: Removed lockForUpdate in OrderService")
        );
        assert!(md.contains("- **WARNING** — Cross-domain edge: Checkout imports Billing"));
        assert!(md.contains("### Deleted Nodes"));
        assert!(md.contains("`OldService` (`app/OldService.php`)"));
    }

    #[test]
    fn render_pr_review_markdown_handles_empty_alerts_and_no_deleted_nodes() {
        let md = render_pr_review_markdown(&sample_result("abc12", Vec::new(), Vec::new()));

        assert!(md.contains("## ArchSeam PR Review — #42: Refactor checkout locking"));
        assert!(md.contains("**Branches:** `feat/checkout-lock` → `main` (merge-base `abc12`)"));
        assert!(md.contains("No structural regression alerts detected."));
        assert!(!md.contains("### Deleted Nodes"));
    }
}
