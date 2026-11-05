//! What the workspace's development tool crates share: finding the workspace,
//! running helpers, reading tool pins, and the shape of a Just task's binary.

use std::{
    env,
    path::PathBuf,
    process::{Command, ExitCode},
};

mod arguments;
pub mod cargo_target;
pub mod dev_tools;
mod environment;
pub mod git_source_files;
pub mod kani_setup;
pub mod process;
pub mod process_helpers;
pub mod test_support;
pub mod workspace_artifacts;
mod workspace_metadata;

pub use arguments::{parse_clap, prepare_clap_args};
pub use environment::drop_cargo_run_environment;
pub use workspace_metadata::workspace_metadata;

/// Runs a task binary: drops the `cargo run` environment, hands `run` the
/// arguments, and reports a failure the one way every task does.
pub fn run_task(run: impl FnOnce(Vec<String>) -> Result<(), String>) -> ExitCode {
    drop_cargo_run_environment();
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("just task: {message}");
            ExitCode::FAILURE
        }
    }
}

pub fn print_task_help(binary: &str) {
    println!("{binary} is an internal implementation binary.");
    println!();
    println!("Use Just from the workspace root:");
    println!();
    println!("  just --list");
}

pub fn trim_separator(args: &mut Vec<String>) {
    while args.first().is_some_and(|arg| arg == "--") {
        args.remove(0);
    }
}

#[derive(clap::Parser)]
#[command(disable_help_flag = true, disable_version_flag = true, color = clap::ColorChoice::Never)]
struct HelpOptions {
    #[arg(long)]
    help: bool,
}

/// A task with no options of its own: prints its help, or runs.
pub fn simple_task(
    command: &str,
    description: &str,
    args: Vec<String>,
    run: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let args = prepare_clap_args(&args, &[]);
    let options: HelpOptions = parse_clap(command, &args)?;
    if options.help {
        println!("Usage: just {command}\n\n{description}\n\n  -h, --help  Show this help");
        Ok(())
    } else {
        run()
    }
}

#[derive(Debug, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
pub struct SelectionOptions {
    #[arg(default_value = "all")]
    pub selection: String,
    #[arg(long)]
    pub help: bool,
}

impl SelectionOptions {
    pub fn parse(command: &str, args: &[String]) -> Result<Self, String> {
        let clap_args = prepare_clap_args(args, &[]);
        parse_clap(command, &clap_args)
    }
}

pub fn workspace_root() -> Result<PathBuf, String> {
    let mut dir = env::current_dir().map_err(|err| err.to_string())?;
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.exists() {
            let text = std::fs::read_to_string(&manifest)
                .map_err(|err| format!("read {}: {err}", manifest.display()))?;
            if text.contains("[workspace]") {
                return Ok(dir);
            }
        }
        if !dir.pop() {
            return Err("could not find workspace Cargo.toml".to_string());
        }
    }
}

pub fn require_tool_in_path(tool: &str) -> Result<(), String> {
    // `find_executable` reports a missing tool and an unset `PATH` the same
    // way, so the environment is checked first to keep the two messages apart.
    if env::var_os("PATH").is_none() {
        return Err("PATH is not set".to_string());
    }
    if acacia_fs::find_executable(tool).is_some() {
        return Ok(());
    }
    Err(format!("{tool} is required"))
}

pub fn cargo_subcommand_command(subcommand: &str) -> Command {
    let mut command = Command::new("cargo");
    command.arg(subcommand);
    command
}
