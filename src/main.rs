// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};
use std::process;

use clap::{Args, Parser, Subcommand};

use tersely::Error;
use tersely::frontend::cli::{
    CommandResult, ConfigArgs, DiffArgs, ExitStatus, OutputOptions, check, check_msg, debug, deletions, init, rules,
};
use tersely::frontend::lsp;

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
    /// Explain these rules, with examples.
    #[arg(value_name = "RULE")]
    rules: Vec<String>,
    #[command(flatten)]
    settings: ConfigArgs,
}

#[derive(Args, Clone, Debug)]
struct InitArgs {
    /// Write to the project in this folder.
    #[arg(long, default_value = ".", value_name = "DIR")]
    dir: PathBuf,
    /// Install for Claude Code (`claude`), for Antigravity (`agy`) or for both (`all`).
    #[arg(long, value_enum, default_value_t = init::TargetSelection::All)]
    target: init::TargetSelection,
    /// Overwrite the files that exist.
    #[arg(long)]
    force: bool,
}

#[derive(Args, Clone, Debug)]
struct DeletionsArgs {
    /// Compare the worktrees with this commit.
    base: String,
    /// Compare these worktrees, which the output names with the letters from `A`.
    #[arg(required = true, value_name = "WORKTREE")]
    worktrees: Vec<PathBuf>,
    #[command(flatten)]
    diff: DiffArgs,
}

#[derive(Args, Clone, Debug)]
struct CheckMsgArgs {
    /// Check the commit message in this file.
    file: PathBuf,
    #[command(flatten)]
    output: OutputOptions,
    #[command(flatten)]
    settings: ConfigArgs,
}

#[derive(Args, Clone, Debug)]
struct PathArgs {
    /// Read these files and folders.
    #[arg(required = true, value_name = "PATHS")]
    paths: Vec<String>,
    #[command(flatten)]
    settings: ConfigArgs,
}

#[derive(Args, Clone, Debug)]
struct JudgeArgs {
    /// Print the rows of the plain comments of these files and folders.
    #[arg(required = true, value_name = "PATHS")]
    paths: Vec<String>,
    /// Print how many rows reach the judgment and the time that it requires for each, instead of the rows.
    #[arg(long)]
    time: bool,
    #[command(flatten)]
    settings: ConfigArgs,
}

#[derive(Subcommand)]
enum DebugCommands {
    /// Print each block of each doc comment that a plugin of the parse layer reads: its line, its scope and its text.
    Blocks(PathArgs),
    /// Print the units that the rules read in each file: the scope, the first place and each sentence of each unit.
    Prose(PathArgs),
    /// Print each row of each plain comment as a JSON line: what the judgment of its shape decides, and its stratum.
    Judge(JudgeArgs),
}

#[derive(Subcommand)]
enum Commands {
    /// Check the comments of code files, the Markdown files and the reStructuredText files.
    ///
    /// Without a path, it checks the current folder.
    /// In a git repository, a folder yields the files that git tracks or lists as new.
    /// The check reads a file that you name even if git ignores it, unless `exclude` of the configuration names it.
    Check(check::Args),
    /// Check a commit message.
    ///
    /// It skips a line that starts with `#`, the text after a scissors line, and a type prefix such as `fix:`.
    /// It also skips the known trailers of the last paragraph, to which the setting `trailers` adds others.
    /// It reads no directive.
    #[command(name = "check-msg")]
    CheckMsg(CheckMsgArgs),
    /// List the rules with their severities, or print the explanation of each rule that you name.
    ///
    /// The severity is the one that `severity` of the configuration sets, not the one of `per-file-severity`.
    Rules(RulesArgs),
    /// Install the skills and the agents of Tersely into `.claude/` and `.agents/` of a project.
    Init(InitArgs),
    /// Show each comment block that the worktrees changed against a commit.
    ///
    /// The skill `tersely-audit` uses it to compare the work of its deleters.
    /// The output shows each old block with a column for each worktree, where `-` marks a removed or rewritten line.
    /// Below it, the output shows the block that each worktree leaves.
    /// The header of that block lists each added word, such as `+callee`.
    /// A line with `~` shows a sentence that the old block does not contain word for word.
    Deletions(DeletionsArgs),
    /// Run the language server over standard input and standard output.
    Lsp(ConfigArgs),
    /// Print what the readers decide, for the tests that compare them with the doc tools.
    /// The output can change in any release.
    #[command(hide = true, subcommand)]
    Debug(DebugCommands),
}

/// Runs `command` from the absolute `current_dir`, which `main` reads once.
/// The commands join each relative path of the user to `current_dir`, and they never read the current directory.
fn run_command(command: Commands, current_dir: &Path) -> CommandResult {
    match command {
        Commands::Check(mut args) => {
            args.settings = args.settings.with_absolute_paths(current_dir);
            check::run(&args, current_dir)
        }
        Commands::Rules(args) => rules::run(&args.rules, &args.settings.with_absolute_paths(current_dir), current_dir),
        Commands::Init(args) => {
            let write_mode = if args.force { init::WriteMode::Overwrite } else { init::WriteMode::SkipExisting };
            init::run(&current_dir.join(&args.dir), write_mode, args.target)
        }
        Commands::Deletions(args) => deletions::run(&args.base, &args.worktrees, &args.diff, current_dir),
        Commands::CheckMsg(args) => {
            check_msg::run(&args.file, &args.output, &args.settings.with_absolute_paths(current_dir), current_dir)
        }
        Commands::Lsp(args) => {
            lsp::run_stdio(&args.with_absolute_paths(current_dir), current_dir).map(|()| ExitStatus::Clean)
        }
        Commands::Debug(DebugCommands::Blocks(args)) => {
            debug::print_blocks(&args.paths, &args.settings.with_absolute_paths(current_dir), current_dir)
        }
        Commands::Debug(DebugCommands::Prose(args)) => {
            debug::print_prose(&args.paths, &args.settings.with_absolute_paths(current_dir), current_dir)
        }
        Commands::Debug(DebugCommands::Judge(args)) => {
            let judge_mode = if args.time { debug::JudgeMode::Timing } else { debug::JudgeMode::Rows };
            debug::print_judgments(
                &args.paths,
                &args.settings.with_absolute_paths(current_dir),
                judge_mode,
                current_dir,
            )
        }
    }
}

fn main() {
    let cli = Cli::parse();
    // A path relative to a current directory that Tersely cannot read has no meaning, so Tersely stops here.
    let result = std::env::current_dir()
        .map_err(|err| Error::Io { context: "cannot read the current directory".to_string(), source: err })
        .and_then(|current_dir| run_command(cli.command, &current_dir));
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
    use std::{env, fs};

    use clap::{Arg, Command, CommandFactory};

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
            "modals,semicolon",
            "--no-warn-ignored",
            "--ignore-directives",
            "--fix",
            "--unsafe-fixes",
            "--fix-dry-run",
            "--suppress-all",
            "--suppress-rule",
            "modals",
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
        assert_eq!(args.suppress_rule, vec!["modals"]);
        assert!(args.prune_suppressions);
        assert_eq!(args.suppressions_location.as_deref(), Some(Path::new("sup.json")));
        assert!(args.pass_on_unpruned_suppressions);

        for flag in ["--comments-only", "--same-structure"] {
            let Commands::Check(args) = Cli::try_parse_from(["tersely", "check", flag])?.command else {
                return Err("expected Check subcommand".into());
            };
            assert!(args.comments_only || args.same_structure);
            for clash in ["--fix", "--show-files", "--suppress-rule=modals"] {
                let err = Cli::try_parse_from(["tersely", "check", flag, clash]).err().ok_or("expected a conflict")?;
                assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict, "{flag} {clash}");
            }
        }
        let both = Cli::try_parse_from(["tersely", "check", "--comments-only", "--same-structure"]);
        assert!(both.is_err());

        assert!(matches!(
            Cli::try_parse_from(["tersely", "rules", "modals", "--isolated"])?.command,
            Commands::Rules(_)
        ));
        let Commands::Init(default_init) = Cli::try_parse_from(["tersely", "init", "--dir", "tmp", "--force"])?.command
        else {
            return Err("expected Init subcommand".into());
        };
        assert_eq!(default_init.target, init::TargetSelection::All);
        for (flag, expected) in [
            ("claude", init::TargetSelection::Claude),
            ("agy", init::TargetSelection::Agy),
            ("all", init::TargetSelection::All),
        ] {
            let Commands::Init(parsed_init) = Cli::try_parse_from(["tersely", "init", "--target", flag])?.command
            else {
                return Err("expected Init subcommand".into());
            };
            assert_eq!(parsed_init.target, expected, "{flag}");
        }
        assert!(Cli::try_parse_from(["tersely", "init", "--target", "unknown"]).is_err());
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
        assert_eq!(lsp_args.config.as_deref(), Some(Path::new("other.toml")));
        assert!(lsp_args.isolated);
        assert!(matches!(Cli::try_parse_from(["tersely", "lsp"])?.command, Commands::Lsp(_)));
        Ok(())
    }

    const COMMAND_PAGE_NOTICE: &str = "<!-- `UPDATE_GENERATED=1 cargo test --bin tersely` writes this page from the help of the commands. Do not edit it. -->";

    /// This table contains the pages that describe the subject of the options under a help heading.
    const PAGE_LINKS_BY_HEADING: [(&str, &str); 6] = [
        ("Files", "[Files that Tersely reads](files.md)"),
        ("Rules", "[Rules](../rules/index.md) and [Directives](directives.md)"),
        ("Fixes", "[Fixes](fixes.md)"),
        ("Suppressions file", "[Suppressions file](suppressions-file.md)"),
        ("Settings", "[Configuration](../configuration/index.md)"),
        ("Output", "[Output and exit status](output.md)"),
    ];

    /// Returns a help text with each sentence on a line of its own.
    fn sentence_lines(help: &str) -> Vec<String> {
        // Clap joins the lines of a paragraph, and it removes the last stop from a help of one paragraph.
        let help_with_stop = format!("{}.", help.trim_end_matches('.'));
        let separated_help = help_with_stop.replace(". ", ".\n");
        separated_help.lines().filter(|line| !line.is_empty()).map(str::to_string).collect()
    }

    fn quoted_list(names: impl Iterator<Item = String>) -> String {
        names.map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
    }

    fn help_text(arg: &Arg) -> String {
        arg.get_long_help().or_else(|| arg.get_help()).map(ToString::to_string).unwrap_or_default()
    }

    /// Returns the list item of `arg`, with its help, its possible values and its default.
    fn argument_item(arg: &Arg) -> String {
        let mut lines = sentence_lines(&help_text(arg));
        // Clap gives a flag the values and the default of a boolean, which the page does not show.
        if arg.get_action().takes_values() {
            let values = arg.get_possible_values();
            if !values.is_empty() {
                let value_list = quoted_list(values.iter().map(|value| value.get_name().to_string()));
                lines.push(format!("The values are {value_list}."));
            }
            if let [default] = arg.get_default_values() {
                lines.push(format!("The default is `{}`.", default.display()));
            }
        }
        format!("- `{arg}`: {}", lines.join("\n  "))
    }

    /// Returns the section of `command` on the page of the commands.
    /// For another command than `check`, the section lists the options that it shares with `check` by name only.
    fn command_section(command: &mut Command, check: &Command) -> String {
        let usage = command.render_usage().to_string();
        let about = command.get_long_about().or_else(|| command.get_about()).map(ToString::to_string);
        let mut paragraphs = vec![
            format!("## `tersely {}`", command.get_name()),
            sentence_lines(&about.unwrap_or_default()).join("\n"),
            format!("```text\n{}\n```", usage.trim_start_matches("Usage: ")),
        ];
        let is_shared = |arg: &Arg| {
            command.get_name() != check.get_name() && check.get_arguments().any(|check_arg| check_arg == arg)
        };
        let (shared_args, own_args): (Vec<&Arg>, Vec<&Arg>) =
            command.get_arguments().filter(|arg| arg.get_id() != "help").partition(|arg| is_shared(arg));
        for group in own_args.chunk_by(|arg, next_arg| arg.get_help_heading() == next_arg.get_help_heading()) {
            if let Some(heading) = group[0].get_help_heading() {
                paragraphs.push(format!("### {heading}"));
                let page_links = PAGE_LINKS_BY_HEADING.iter().find(|(name, _)| *name == heading);
                paragraphs.extend(page_links.map(|(_, links)| format!("See {links}.")));
            }
            let items: Vec<String> = group.iter().map(|arg| argument_item(arg)).collect();
            paragraphs.push(items.join("\n"));
        }
        if !shared_args.is_empty() {
            let shared_list = quoted_list(shared_args.iter().map(ToString::to_string));
            paragraphs.push(format!("These options work as in [`tersely check`](#tersely-check): {shared_list}."));
        }
        paragraphs.join("\n\n")
    }

    /// Returns the page of the commands, which contains the help of each command that `tersely --help` lists.
    fn command_page() -> String {
        let mut cli = Cli::command();
        cli.build();
        let check = cli.find_subcommand("check").cloned().unwrap_or_default();
        let sections = cli
            .get_subcommands_mut()
            .filter(|command| !command.is_hide_set() && command.get_name() != "help")
            .map(|command| command_section(command, &check));
        let paragraphs: Vec<String> =
            [COMMAND_PAGE_NOTICE.to_string(), "# Commands".to_string()].into_iter().chain(sections).collect();
        format!("{}\n", paragraphs.join("\n\n"))
    }

    #[test]
    fn the_page_of_the_commands_contains_their_help() -> Result<(), Box<dyn std::error::Error>> {
        let page_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/reference/commands.md");
        let expected_page = command_page();
        if env::var_os("UPDATE_GENERATED").is_some_and(|value| value == "1") {
            fs::write(&page_path, &expected_page)?;
        }
        assert!(
            fs::read_to_string(&page_path)? == expected_page,
            "{} is out of date: run `UPDATE_GENERATED=1 cargo test --bin tersely`",
            page_path.display()
        );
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
