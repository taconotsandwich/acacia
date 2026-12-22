//! What the workspace's development tool crates share: finding the workspace,
//! running helpers, reading tool pins, the default engine profile, and the
//! shape of a Just task's binary.

use std::{
    env, fmt, io,
    path::PathBuf,
    process::{Command, ExitCode},
};

mod arguments;
pub mod cargo_target;
pub mod dev_tools;
mod environment;
pub mod git_source_files;
pub mod host_telemetry;
pub mod kani_setup;
pub mod process;
pub mod process_helpers;
pub mod step_needs;
pub mod test_support;
pub mod workspace_artifacts;
mod workspace_metadata;

pub use arguments::{ParseArgsError, parse_clap, prepare_clap_args};
pub use environment::{EnvVarError, drop_cargo_run_environment, positive_env_usize};
pub use workspace_metadata::{WorkspaceMetadataError, workspace_metadata};

/// The engine profile selector every task that takes `--engine-profile`
/// resolves when none is given: the core package alone. A wider profile runs
/// only when a selector names it.
pub const DEFAULT_ENGINE_PROFILE: &str = "core";

#[derive(Debug, thiserror::Error)]
pub enum SimpleTaskError {
    #[error("{0}")]
    Args(#[from] ParseArgsError),
    #[error("{0}")]
    Run(#[source] Box<dyn std::error::Error + Send + Sync>),
}

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceRootError {
    #[error("{source}")]
    CurrentDir {
        #[source]
        source: io::Error,
    },
    #[error("read {}: {source}", path.display())]
    ReadManifest {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not find workspace Cargo.toml")]
    NotFound,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ToolRequirementError {
    #[error("PATH is not set")]
    PathUnset,
    #[error("{tool} is required")]
    Missing { tool: String },
}

/// A task binary's exit status, with a failure reported the one way every task
/// does.
pub fn task_exit<E: fmt::Display>(result: Result<(), E>) -> ExitCode {
    match result {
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
    run: impl FnOnce() -> Result<(), Box<dyn std::error::Error + Send + Sync>>,
) -> Result<(), SimpleTaskError> {
    let args = prepare_clap_args(&args, &[]);
    let options: HelpOptions = parse_clap(command, &args)?;
    if options.help {
        println!("Usage: just {command}\n\n{description}\n\n  -h, --help  Show this help");
        Ok(())
    } else {
        run().map_err(SimpleTaskError::Run)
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
    pub fn parse(command: &str, args: &[String]) -> Result<Self, ParseArgsError> {
        let clap_args = prepare_clap_args(args, &[]);
        parse_clap(command, &clap_args)
    }
}

pub fn workspace_root() -> Result<PathBuf, WorkspaceRootError> {
    let mut dir = env::current_dir().map_err(|source| WorkspaceRootError::CurrentDir { source })?;
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.exists() {
            let text = std::fs::read_to_string(&manifest)
                .map_err(|source| WorkspaceRootError::ReadManifest { path: manifest, source })?;
            if text.contains("[workspace]") {
                return Ok(dir);
            }
        }
        if !dir.pop() {
            return Err(WorkspaceRootError::NotFound);
        }
    }
}

pub fn require_tool_in_path(tool: &str) -> Result<(), ToolRequirementError> {
    // `find_executable` reports a missing tool and an unset `PATH` the same
    // way, so the environment is checked first to keep the two messages apart.
    if env::var_os("PATH").is_none() {
        return Err(ToolRequirementError::PathUnset);
    }
    if acacia_fs::find_executable(tool).is_some() {
        return Ok(());
    }
    Err(ToolRequirementError::Missing { tool: tool.to_owned() })
}

pub fn cargo_subcommand_command(subcommand: &str) -> Command {
    let mut command = Command::new("cargo");
    command.arg(subcommand);
    command
}

pub mod probe_kind;
