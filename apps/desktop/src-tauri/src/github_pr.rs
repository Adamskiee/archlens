use std::io::{ErrorKind, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use archseam_core::{
    parse_pr_list_json, parse_pr_view_json, validate_git_ref, validate_pr_number, PrReviewError,
    PullRequestSummary,
};

pub const DEFAULT_PR_LIST_LIMIT: usize = 30;
const MIN_PR_LIST_LIMIT: usize = 1;
const MAX_PR_LIST_LIMIT: usize = 100;
const PR_JSON_FIELDS: &str =
    "number,title,author,state,baseRefName,headRefName,baseRefOid,headRefOid,url,isDraft";

/// Raw output captured from an external subprocess execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Abstraction over subprocess invocation so `gh` and `git` calls remain unit-testable.
pub trait CommandRunner: Send + Sync {
    fn run(
        &self,
        program: &str,
        args: &[String],
        cwd: &Path,
        stdin: Option<&[u8]>,
    ) -> Result<CommandOutput, std::io::Error>;
}

/// Default `CommandRunner` executing binaries directly via `std::process::Command` with no shell.
pub struct SystemCommandRunner;

impl CommandRunner for SystemCommandRunner {
    fn run(
        &self,
        program: &str,
        args: &[String],
        cwd: &Path,
        stdin: Option<&[u8]>,
    ) -> Result<CommandOutput, std::io::Error> {
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        if let Some(input_bytes) = stdin {
            command.stdin(Stdio::piped());
            let mut child = command.spawn()?;
            if let Some(mut child_stdin) = child.stdin.take() {
                child_stdin.write_all(input_bytes)?;
            }
            let output = child.wait_with_output()?;
            Ok(CommandOutput {
                success: output.status.success(),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            })
        } else {
            command.stdin(Stdio::null());
            let output = command.output()?;
            Ok(CommandOutput {
                success: output.status.success(),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            })
        }
    }
}

/// Classifies a non-zero `gh` CLI stderr message into a structured `PrReviewError`.
pub fn classify_gh_error(stderr: &str) -> PrReviewError {
    let lower = stderr.to_lowercase();
    if lower.contains("not logged in")
        || lower.contains("gh auth login")
        || lower.contains("http 401")
        || lower.contains("authentication")
    {
        PrReviewError::NotAuthenticated
    } else {
        PrReviewError::NetworkOrRemote(stderr.trim().to_string())
    }
}

fn map_gh_io_error(err: std::io::Error) -> PrReviewError {
    if err.kind() == ErrorKind::NotFound {
        PrReviewError::MissingGhCli
    } else {
        PrReviewError::NetworkOrRemote(err.to_string())
    }
}

/// Lists open GitHub pull requests for `repo_root` using `gh pr list`.
pub fn list_prs_with_runner(
    runner: &dyn CommandRunner,
    repo_root: &Path,
    limit: usize,
) -> Result<Vec<PullRequestSummary>, PrReviewError> {
    let clamped_limit = limit.clamp(MIN_PR_LIST_LIMIT, MAX_PR_LIST_LIMIT);
    let args = vec![
        "pr".to_string(),
        "list".to_string(),
        "--state".to_string(),
        "open".to_string(),
        "--limit".to_string(),
        clamped_limit.to_string(),
        "--json".to_string(),
        PR_JSON_FIELDS.to_string(),
    ];

    let output = runner
        .run("gh", &args, repo_root, None)
        .map_err(map_gh_io_error)?;
    if !output.success {
        return Err(classify_gh_error(&output.stderr));
    }
    parse_pr_list_json(&output.stdout)
}

/// Fetches metadata for a single pull request using `gh pr view`.
pub fn get_pr_view_with_runner(
    runner: &dyn CommandRunner,
    repo_root: &Path,
    pr_number: u64,
) -> Result<PullRequestSummary, PrReviewError> {
    validate_pr_number(pr_number)?;
    let args = vec![
        "pr".to_string(),
        "view".to_string(),
        pr_number.to_string(),
        "--json".to_string(),
        PR_JSON_FIELDS.to_string(),
    ];

    let output = runner
        .run("gh", &args, repo_root, None)
        .map_err(map_gh_io_error)?;
    if !output.success {
        return Err(classify_gh_error(&output.stderr));
    }
    parse_pr_view_json(&output.stdout)
}

/// Fetches the PR head and base branches into isolated `refs/archseam/pr/<n>/` refs.
///
/// Returns `(base_local_ref, head_local_ref)` without touching local branches or the working tree.
pub fn fetch_pr_refs_with_runner(
    runner: &dyn CommandRunner,
    repo_root: &Path,
    pr_number: u64,
    base_ref: &str,
) -> Result<(String, String), PrReviewError> {
    validate_pr_number(pr_number)?;
    let safe_base_ref =
        validate_git_ref(base_ref).map_err(|err| PrReviewError::InvalidRef(err.to_string()))?;

    let head_local_ref = format!("refs/archseam/pr/{pr_number}/head");
    let base_local_ref = format!("refs/archseam/pr/{pr_number}/base");

    let head_args = vec![
        "fetch".to_string(),
        "--no-tags".to_string(),
        "--force".to_string(),
        "origin".to_string(),
        format!("refs/pull/{pr_number}/head:{head_local_ref}"),
    ];
    let head_output = runner
        .run("git", &head_args, repo_root, None)
        .map_err(|err| PrReviewError::GitError(err.to_string()))?;
    if !head_output.success {
        return Err(PrReviewError::GitError(
            head_output.stderr.trim().to_string(),
        ));
    }

    let base_args = vec![
        "fetch".to_string(),
        "--no-tags".to_string(),
        "--force".to_string(),
        "origin".to_string(),
        format!("refs/heads/{safe_base_ref}:{base_local_ref}"),
    ];
    let base_output = runner
        .run("git", &base_args, repo_root, None)
        .map_err(|err| PrReviewError::GitError(err.to_string()))?;
    if !base_output.success {
        return Err(PrReviewError::GitError(
            base_output.stderr.trim().to_string(),
        ));
    }

    Ok((base_local_ref, head_local_ref))
}

/// Posts a Markdown comment body to a GitHub pull request via stdin (`--body-file -`).
pub fn post_pr_comment_with_runner(
    runner: &dyn CommandRunner,
    repo_root: &Path,
    pr_number: u64,
    body: &str,
) -> Result<String, PrReviewError> {
    validate_pr_number(pr_number)?;
    if body.trim().is_empty() {
        return Err(PrReviewError::NetworkOrRemote(
            "comment body must not be empty".to_string(),
        ));
    }

    let args = vec![
        "pr".to_string(),
        "comment".to_string(),
        pr_number.to_string(),
        "--body-file".to_string(),
        "-".to_string(),
    ];
    let output = runner
        .run("gh", &args, repo_root, Some(body.as_bytes()))
        .map_err(map_gh_io_error)?;
    if !output.success {
        return Err(classify_gh_error(&output.stderr));
    }

    Ok(output.stdout.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct RecordedCall {
        program: String,
        args: Vec<String>,
        cwd: std::path::PathBuf,
        stdin: Option<Vec<u8>>,
    }

    struct MockCommandRunner {
        responses: Mutex<VecDeque<Result<CommandOutput, std::io::Error>>>,
        calls: Mutex<Vec<RecordedCall>>,
    }

    impl MockCommandRunner {
        fn new(responses: Vec<Result<CommandOutput, std::io::Error>>) -> Self {
            Self {
                responses: Mutex::new(VecDeque::from(responses)),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<RecordedCall> {
            self.calls.lock().expect("lock calls").clone()
        }
    }

    impl CommandRunner for MockCommandRunner {
        fn run(
            &self,
            program: &str,
            args: &[String],
            cwd: &Path,
            stdin: Option<&[u8]>,
        ) -> Result<CommandOutput, std::io::Error> {
            self.calls.lock().expect("lock calls").push(RecordedCall {
                program: program.to_string(),
                args: args.to_vec(),
                cwd: cwd.to_path_buf(),
                stdin: stdin.map(|bytes| bytes.to_vec()),
            });
            self.responses
                .lock()
                .expect("lock responses")
                .pop_front()
                .expect("unexpected extra command invocation")
        }
    }

    fn ok_output(stdout: &str) -> Result<CommandOutput, std::io::Error> {
        Ok(CommandOutput {
            success: true,
            stdout: stdout.to_string(),
            stderr: String::new(),
        })
    }

    fn err_output(stderr: &str) -> Result<CommandOutput, std::io::Error> {
        Ok(CommandOutput {
            success: false,
            stdout: String::new(),
            stderr: stderr.to_string(),
        })
    }

    #[test]
    fn list_prs_parses_valid_json_and_passes_exact_args() {
        let json = r#"[
            {
                "number": 112,
                "title": "Add GitHub PR visual review",
                "author": { "login": "octocat" },
                "state": "OPEN",
                "baseRefName": "main",
                "headRefName": "feat/pr-review",
                "baseRefOid": "aaa111",
                "headRefOid": "bbb222",
                "url": "https://github.com/org/repo/pull/112",
                "isDraft": false
            }
        ]"#;
        let runner = MockCommandRunner::new(vec![ok_output(json)]);
        let repo_root = Path::new("/tmp/repo");

        let prs = list_prs_with_runner(&runner, repo_root, 500).expect("should parse PR list");
        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].number, 112);
        assert_eq!(prs[0].head_sha, "bbb222");

        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].program, "gh");
        assert_eq!(
            calls[0].args,
            vec![
                "pr",
                "list",
                "--state",
                "open",
                "--limit",
                "100",
                "--json",
                PR_JSON_FIELDS,
            ]
        );
        assert_eq!(calls[0].cwd, repo_root);
        assert!(calls[0].stdin.is_none());
    }

    #[test]
    fn list_prs_maps_not_found_to_missing_gh_cli() {
        let runner = MockCommandRunner::new(vec![Err(std::io::Error::new(
            ErrorKind::NotFound,
            "gh not found",
        ))]);

        let err = list_prs_with_runner(&runner, Path::new("/tmp/repo"), 30)
            .expect_err("missing gh should fail");
        assert_eq!(err, PrReviewError::MissingGhCli);
    }

    #[test]
    fn list_prs_maps_auth_stderr_to_not_authenticated() {
        let runner = MockCommandRunner::new(vec![err_output(
            "To get started with GitHub CLI, please run:  gh auth login",
        )]);

        let err = list_prs_with_runner(&runner, Path::new("/tmp/repo"), 30)
            .expect_err("unauthenticated gh should fail");
        assert_eq!(err, PrReviewError::NotAuthenticated);
    }

    #[test]
    fn list_prs_maps_generic_stderr_to_network_or_remote() {
        let runner = MockCommandRunner::new(vec![err_output("  tls handshake timeout\n")]);

        let err = list_prs_with_runner(&runner, Path::new("/tmp/repo"), 30)
            .expect_err("network failure should fail");
        assert_eq!(
            err,
            PrReviewError::NetworkOrRemote("tls handshake timeout".to_string())
        );
    }

    #[test]
    fn get_pr_view_rejects_zero_without_calling_runner() {
        let runner = MockCommandRunner::new(vec![]);

        let err = get_pr_view_with_runner(&runner, Path::new("/tmp/repo"), 0)
            .expect_err("pr 0 should be rejected");
        assert_eq!(err, PrReviewError::InvalidPrNumber(0));
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn fetch_pr_refs_validates_inputs_and_fetches_into_isolated_refs() {
        let bad_runner = MockCommandRunner::new(vec![]);
        assert!(matches!(
            fetch_pr_refs_with_runner(&bad_runner, Path::new("/tmp/repo"), 0, "main"),
            Err(PrReviewError::InvalidPrNumber(0))
        ));
        assert!(matches!(
            fetch_pr_refs_with_runner(&bad_runner, Path::new("/tmp/repo"), 42, "--upload-pack=sh"),
            Err(PrReviewError::InvalidRef(_))
        ));
        assert!(bad_runner.calls().is_empty());

        let runner = MockCommandRunner::new(vec![ok_output(""), ok_output("")]);
        let repo_root = Path::new("/tmp/repo");
        let (base_ref, head_ref) =
            fetch_pr_refs_with_runner(&runner, repo_root, 42, "main").expect("should fetch refs");

        assert_eq!(base_ref, "refs/archseam/pr/42/base");
        assert_eq!(head_ref, "refs/archseam/pr/42/head");

        let calls = runner.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].program, "git");
        assert_eq!(
            calls[0].args,
            vec![
                "fetch",
                "--no-tags",
                "--force",
                "origin",
                "refs/pull/42/head:refs/archseam/pr/42/head",
            ]
        );
        assert_eq!(calls[1].program, "git");
        assert_eq!(
            calls[1].args,
            vec![
                "fetch",
                "--no-tags",
                "--force",
                "origin",
                "refs/heads/main:refs/archseam/pr/42/base",
            ]
        );
    }

    #[test]
    fn post_pr_comment_sends_body_on_stdin_and_returns_url() {
        let url = "https://github.com/org/repo/pull/42#issuecomment-12345";
        let runner = MockCommandRunner::new(vec![ok_output(&format!("{url}\n"))]);
        let repo_root = Path::new("/tmp/repo");
        let body = "## ArchSeam PR Review\nLooks good.";

        let result =
            post_pr_comment_with_runner(&runner, repo_root, 42, body).expect("should post comment");
        assert_eq!(result, url);

        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].program, "gh");
        assert_eq!(
            calls[0].args,
            vec!["pr", "comment", "42", "--body-file", "-"]
        );
        assert_eq!(calls[0].cwd, repo_root);
        assert_eq!(calls[0].stdin.as_deref(), Some(body.as_bytes()));
    }

    #[test]
    fn post_pr_comment_rejects_empty_body_and_zero_pr_without_calling_runner() {
        let runner = MockCommandRunner::new(vec![]);

        let empty_err = post_pr_comment_with_runner(&runner, Path::new("/tmp/repo"), 42, "  \n\t ")
            .expect_err("empty body should fail");
        assert!(matches!(empty_err, PrReviewError::NetworkOrRemote(_)));

        let zero_err = post_pr_comment_with_runner(&runner, Path::new("/tmp/repo"), 0, "hello")
            .expect_err("pr 0 should fail");
        assert_eq!(zero_err, PrReviewError::InvalidPrNumber(0));
        assert!(runner.calls().is_empty());
    }
}
