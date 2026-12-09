// SPDX-License-Identifier: MIT
//! Binary entrypoint for the `tersely` CLI.

use std::path::PathBuf;
use std::process;

use clap::{Args, Parser, Subcommand};

use tersely::cli::check::{CheckArgs, run_cli};
use tersely::cli::check_msg::cmd_check_msg;
use tersely::cli::debug::{cmd_debug_roles, cmd_debug_rules};
use tersely::cli::deletions::cmd_deletions;
use tersely::cli::init::cmd_init;
use tersely::cli::rules::cmd_rules;
use tersely::cli::{ConfigArgs, DiffArgs, ExitStatus, OutputOptions};
use tersely::lsp::run_stdio;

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
    #[command(flatten)]
    settings: ConfigArgs,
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
    #[command(flatten)]
    diff: DiffArgs,
}

#[derive(Args, Clone, Debug)]
struct CheckMsgArgs {
    /// Path to the commit message file.
    file: PathBuf,
    #[command(flatten)]
    output: OutputOptions,
    #[command(flatten)]
    settings: ConfigArgs,
}

#[derive(Args, Clone, Debug)]
struct RolesArgs {
    /// Print the rows of the comments of these files and folders.
    #[arg(required = true, value_name = "PATHS")]
    paths: Vec<String>,
    #[command(flatten)]
    settings: ConfigArgs,
}

#[derive(Subcommand)]
enum DebugCommands {
    /// Print each row of each comment block as a JSON line: the role that its reader gives it, and its text.
    Roles(RolesArgs),
    /// Print each rule of prose as a JSON line: its name, its level and its examples.
    Rules,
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
    Lsp(ConfigArgs),
    /// Print what the readers decide and what the rules of prose hold, for the tests.
    /// The output can change in any release.
    #[command(hide = true, subcommand)]
    Debug(DebugCommands),
}

fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Commands::Check(args) => run_cli(&args),
        Commands::Rules(args) => cmd_rules(&args.rules, &args.settings),
        Commands::Init(args) => cmd_init(&args.dir, args.force),
        Commands::Deletions(args) => cmd_deletions(&args.base, &args.worktrees, &args.diff),
        Commands::CheckMsg(args) => cmd_check_msg(&args.file, &args.output, &args.settings),
        Commands::Lsp(args) => run_stdio(&args).map(|()| ExitStatus::Clean),
        Commands::Debug(DebugCommands::Roles(args)) => cmd_debug_roles(&args.paths, &args.settings),
        Commands::Debug(DebugCommands::Rules) => cmd_debug_rules(),
    };
    let code = match result {
        Ok(status) => status.code(),
        Err(err) => {
            eprintln!("error: {err}");
            ExitStatus::Failed.code()
        }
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

        for flag in ["--comments-only", "--same-structure"] {
            let Commands::Check(args) = Cli::try_parse_from(["tersely", "check", flag])?.command else {
                return Err("expected Check subcommand".into());
            };
            assert!(args.comments_only || args.same_structure);
            for clash in ["--fix", "--show-files", "--suppress-rule=Modals"] {
                let err = Cli::try_parse_from(["tersely", "check", flag, clash]).err().ok_or("expected a conflict")?;
                assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict, "{flag} {clash}");
            }
        }
        let both = Cli::try_parse_from(["tersely", "check", "--comments-only", "--same-structure"]);
        assert!(both.is_err());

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
