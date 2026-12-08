// SPDX-License-Identifier: MIT
//! Binary entrypoint for the `tersely` CLI.

use std::path::PathBuf;
use std::process;

use clap::{Args, Parser, Subcommand};

use tersely::cli::OutputOptions;
use tersely::cli::check::{CheckArgs, run_cli};
use tersely::cli::check_msg::cmd_check_msg;
use tersely::cli::deletions::cmd_deletions;
use tersely::cli::init::cmd_init;
use tersely::cli::rules::cmd_rules;
use tersely::lsp::{LspArgs, run_stdio};

#[derive(Parser)]
#[command(
    name = "tersely",
    version = env!("CARGO_PKG_VERSION"),
    about = "Terse, unambiguous English linter and skills CLI."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Args, Clone, Debug)]
struct RulesArgs {
    /// Explain these rules with examples.
    #[arg(value_name = "RULE")]
    rules: Vec<String>,
    /// Read settings from PATH instead of discovering configuration.
    #[arg(long, value_name = "PATH")]
    config: Option<PathBuf>,
    /// Ignore configuration files and use defaults.
    #[arg(long)]
    isolated: bool,
}

#[derive(Args, Clone, Debug)]
struct InitArgs {
    /// Target project directory.
    #[arg(long, default_value = ".", value_name = "DIR")]
    dir: PathBuf,
    /// Overwrite existing files.
    #[arg(long)]
    force: bool,
}

#[derive(Args, Clone, Debug)]
struct DeletionsArgs {
    /// The commit that the worktrees started from.
    base: String,
    /// Worktrees labeled alphabetically starting from `A`.
    #[arg(required = true, value_name = "WORKTREE")]
    worktrees: Vec<PathBuf>,
}

#[derive(Args, Clone, Debug)]
struct CheckMsgArgs {
    /// Path to the commit message file.
    file: PathBuf,
    /// Show findings at or above this severity.
    #[arg(long, value_name = "LEVEL", value_parser = ["suggestion", "warning", "error"])]
    min_severity: Option<String>,
    /// Output format.
    #[arg(long, default_value = "text", value_parser = ["text", "grouped", "json", "github", "sarif"])]
    format: String,
    /// Print per-rule finding counts.
    #[arg(long)]
    statistics: bool,
    /// Write output to PATH instead of standard output.
    #[arg(long, value_name = "PATH")]
    output_file: Option<PathBuf>,
    /// Exit 1 when warnings exceed N.
    #[arg(long, value_name = "N")]
    max_warnings: Option<usize>,
    /// Exit 0 even when findings remain.
    #[arg(long)]
    exit_zero: bool,
    /// Read settings from PATH instead of discovering configuration.
    #[arg(long, value_name = "PATH")]
    config: Option<PathBuf>,
    /// Ignore configuration files and use defaults.
    #[arg(long)]
    isolated: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Check the comments of code files and the Markdown files.
    Check(CheckArgs),
    /// List each rule with its severity and description, or explain rules.
    Rules(RulesArgs),
    /// Install the tersely skills and agents into a project.
    Init(InitArgs),
    /// Show each comment block that the worktrees changed against a commit.
    Deletions(DeletionsArgs),
    /// Check a commit message file against Tersely rules, except its known trailers.
    #[command(name = "check-msg")]
    CheckMsg(CheckMsgArgs),
    /// Run the Tersely language server over standard input and output.
    Lsp(LspArgs),
}

fn main() {
    let cli = Cli::parse();
    let code = match cli.command {
        Commands::Check(args) => run_cli(args),
        Commands::Rules(args) => cmd_rules(&args.rules, args.config.as_deref(), args.isolated),
        Commands::Init(args) => cmd_init(&args.dir, args.force),
        Commands::Deletions(args) => cmd_deletions(&args.base, &args.worktrees),
        Commands::CheckMsg(args) => {
            let output = OutputOptions {
                min_severity: args.min_severity,
                format: args.format,
                statistics: args.statistics,
                output_file: args.output_file,
                max_warnings: args.max_warnings,
                exit_zero: args.exit_zero,
            };
            cmd_check_msg(&args.file, &output, args.config.as_deref(), args.isolated)
        }
        Commands::Lsp(args) => match run_stdio(&args) {
            Ok(()) => 0,
            Err(err) => {
                eprintln!("error: {err}");
                2
            }
        },
    };
    process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_check_with_all_flags_and_subcommands() -> Result<(), Box<dyn std::error::Error>> {
        let cli = Cli::try_parse_from([
            "tersely",
            "check",
            "-",
            "src",
            "--exclude",
            "vendor/*",
            "--stdin-filename",
            "pkg/x.py",
            "--select",
            "Modals,Semicolon",
            "--ignore",
            "Ascii",
            "--no-warn-ignored",
            "--ignore-directives",
            "--fix",
            "--unsafe-fixes",
            "--fix-dry-run",
            "--suppress-all",
            "--suppress-rule",
            "Modals",
            "--prune-suppressions",
            "--suppressions-location",
            "sup.json",
            "--pass-on-unpruned-suppressions",
            "--comments-only",
            "--same-structure",
            "--show-settings",
            "--show-files",
            "--min-severity",
            "suggestion",
            "--format",
            "sarif",
            "--statistics",
            "--output-file",
            "out.sarif",
            "--max-warnings",
            "0",
            "--exit-zero",
            "--config",
            "other.toml",
            "--isolated",
        ])?;
        let Commands::Check(args) = cli.command else {
            return Err("expected Check subcommand".into());
        };
        assert!(args.fix);
        assert!(args.unsafe_fixes);
        assert!(args.fix_dry_run);
        assert!(args.suppress_all);
        assert_eq!(args.suppress_rule, vec!["Modals"]);
        assert!(args.prune_suppressions);
        assert_eq!(args.suppressions_location.as_deref(), Some(std::path::Path::new("sup.json")));
        assert!(args.pass_on_unpruned_suppressions);
        assert!(args.comments_only);
        assert!(args.same_structure);

        assert!(matches!(
            Cli::try_parse_from(["tersely", "rules", "Modals", "--isolated"])?.command,
            Commands::Rules(_)
        ));
        assert!(matches!(
            Cli::try_parse_from(["tersely", "init", "--dir", "tmp", "--force"])?.command,
            Commands::Init(_)
        ));
        assert!(matches!(
            Cli::try_parse_from(["tersely", "deletions", "HEAD", "wt_a", "wt_b"])?.command,
            Commands::Deletions(_)
        ));
        assert!(matches!(
            Cli::try_parse_from(["tersely", "check-msg", "MSG", "--format", "json"])?.command,
            Commands::CheckMsg(_)
        ));
        let Commands::Lsp(lsp_args) =
            Cli::try_parse_from(["tersely", "lsp", "--config", "other.toml", "--isolated"])?.command
        else {
            return Err("expected Lsp subcommand".into());
        };
        assert_eq!(lsp_args.config.as_deref(), Some(std::path::Path::new("other.toml")));
        assert!(lsp_args.isolated);
        assert!(matches!(Cli::try_parse_from(["tersely", "lsp"])?.command, Commands::Lsp(_)));
        Ok(())
    }

    #[test]
    fn version_renders_name_and_crate_version() -> Result<(), Box<dyn std::error::Error>> {
        let err = Cli::try_parse_from(["tersely", "--version"]).err().ok_or("expected version display error")?;
        assert_eq!(err.kind(), clap::error::ErrorKind::DisplayVersion);
        assert_eq!(err.to_string(), format!("tersely {}\n", env!("CARGO_PKG_VERSION")));
        Ok(())
    }
}
