use std::path::PathBuf;
use std::process::ExitCode;

use archseam_mcp::{run_stdio_server, ServerConfig};

enum CliAction {
    Run(ServerConfig),
    Help,
}

fn usage() -> &'static str {
    "Usage: archseam-mcp [--project <PATH>] [--no-scan]\n\
     \n\
     Options:\n\
       --project <PATH>  Repository root to inspect (default: .)\n\
       --no-scan         Load only from the cached SQLite graph without rescanning\n\
       -h, --help        Show this help text"
}

fn parse_args<I, S>(args: I) -> Result<CliAction, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut project_root = PathBuf::from(".");
    let mut no_scan = false;
    let mut iter = args.into_iter().map(Into::into);

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--project" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "missing value for --project".to_string())?;
                project_root = PathBuf::from(value);
            }
            "--no-scan" => {
                no_scan = true;
            }
            "-h" | "--help" => {
                return Ok(CliAction::Help);
            }
            other => {
                if let Some(value) = other.strip_prefix("--project=") {
                    if value.is_empty() {
                        return Err("missing value for --project".to_string());
                    }
                    project_root = PathBuf::from(value);
                } else {
                    return Err(format!("unknown argument: {other}"));
                }
            }
        }
    }

    Ok(CliAction::Run(ServerConfig {
        project_root,
        no_scan,
    }))
}

#[tokio::main]
async fn main() -> ExitCode {
    let config = match parse_args(std::env::args().skip(1)) {
        Ok(CliAction::Run(config)) => config,
        Ok(CliAction::Help) => {
            println!("{}", usage());
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("archseam-mcp error: {message}");
            eprintln!("{}", usage());
            return ExitCode::FAILURE;
        }
    };

    if let Err(err) = run_stdio_server(config).await {
        eprintln!("archseam-mcp error: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_defaults_to_current_directory() {
        let action = parse_args(Vec::<&str>::new()).expect("parse succeeds");
        match action {
            CliAction::Run(config) => {
                assert_eq!(config.project_root, PathBuf::from("."));
                assert!(!config.no_scan);
            }
            CliAction::Help => panic!("expected Run"),
        }
    }

    #[test]
    fn parse_args_supports_project_and_no_scan() {
        let action = parse_args(["--project", "/repo", "--no-scan"]).expect("parse succeeds");
        match action {
            CliAction::Run(config) => {
                assert_eq!(config.project_root, PathBuf::from("/repo"));
                assert!(config.no_scan);
            }
            CliAction::Help => panic!("expected Run"),
        }

        let action = parse_args(["--project=/other"]).expect("parse succeeds");
        match action {
            CliAction::Run(config) => {
                assert_eq!(config.project_root, PathBuf::from("/other"));
                assert!(!config.no_scan);
            }
            CliAction::Help => panic!("expected Run"),
        }
    }

    #[test]
    fn parse_args_rejects_missing_value_and_unknown_flags() {
        assert!(parse_args(["--project"]).is_err());
        assert!(parse_args(["--project="]).is_err());
        assert!(parse_args(["--bogus"]).is_err());
    }

    #[test]
    fn parse_args_returns_help() {
        assert!(matches!(parse_args(["--help"]), Ok(CliAction::Help)));
        assert!(matches!(parse_args(["-h"]), Ok(CliAction::Help)));
    }
}
