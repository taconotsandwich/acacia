use std::{
    ffi::OsStr,
    fs::File,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use crate::process_helpers::prewarm_log_paths;

use super::{artifact::resolve_workspace_path, process::spawn_isolated_process, step::Step};

// A compile on a cold cache can run for many minutes; keep the cap generous so
// prewarm only ever aborts on a genuinely stuck build, never on a slow compile.
const PREWARM_TIMEOUT: Duration = Duration::from_secs(3600);

// Flags whose following token is a value, not a positional test-name filter.
const VALUE_FLAGS: &[&str] = &[
    "-p",
    "--package",
    "--test",
    "--bin",
    "--bench",
    "--example",
    "--features",
    "--exclude",
    "--target",
    "--manifest-path",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PrewarmCommand {
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(&'static str, &'static str)>,
    pub(crate) removed_env: Vec<&'static str>,
    pub(crate) workspace_env: Vec<(&'static str, &'static str)>,
}

impl PrewarmCommand {
    fn command_line(&self) -> String {
        let mut line = String::from("cargo");
        for arg in &self.args {
            line.push(' ');
            line.push_str(arg);
        }
        line
    }

    fn slug_source(&self) -> String {
        self.args.join(" ")
    }
}

pub(crate) fn prewarm_commands(
    steps: &[Step],
    skip: impl Fn(&Step) -> bool,
) -> Vec<PrewarmCommand> {
    let mut commands: Vec<PrewarmCommand> = Vec::new();
    for step in steps {
        if skip(step) || step.program != "cargo" {
            continue;
        }
        let Some(args) = compile_args(&step.args) else {
            continue;
        };
        let command = PrewarmCommand {
            args,
            env: step.env.clone(),
            removed_env: step.removed_env.clone(),
            workspace_env: step.workspace_env.clone(),
        };
        if !commands.contains(&command) {
            commands.push(command);
        }
    }
    commands
}

fn compile_args(args: &[&str]) -> Option<Vec<String>> {
    match *args.first()? {
        // Cargo cannot compile doctests separately with `--no-run`.
        "test" if head_before_separator(args).contains(&"--doc") => None,
        "test" => Some(test_compile_args(args)),
        "run" => Some(run_build_args(args)),
        // clippy passes its arguments through verbatim, tail included: the tokens
        // after `--` reach the lint driver and enter cargo's fingerprint, so a
        // prewarm that dropped them would leave the step nothing to reuse.
        "build" | "check" | "clippy" => Some(args.iter().map(|arg| (*arg).to_string()).collect()),
        // fmt compiles nothing; anything else is left alone.
        _ => None,
    }
}

fn test_compile_args(args: &[&str]) -> Vec<String> {
    let head = head_before_separator(args);
    let mut result = Vec::new();
    if let Some(subcommand) = head.first() {
        result.push((*subcommand).to_string());
    }
    let mut index = 1;
    while index < head.len() {
        let token = head[index];
        if token == "--no-run" {
            index += 1;
            continue;
        }
        if token.starts_with('-') {
            result.push(token.to_string());
            if VALUE_FLAGS.contains(&token) {
                if let Some(value) = head.get(index + 1) {
                    result.push((*value).to_string());
                    index += 2;
                    continue;
                }
            }
            index += 1;
            continue;
        }
        // A bare positional token is a test-name filter; compiling does not need it.
        index += 1;
    }
    result.push("--no-run".to_string());
    result
}

fn run_build_args(args: &[&str]) -> Vec<String> {
    let head = head_before_separator(args);
    let mut result = vec!["build".to_string()];
    let mut index = 1;
    while index < head.len() {
        let token = head[index];
        match token {
            "-p" | "--package" | "--target-dir" => {
                result.push(token.to_string());
                if let Some(value) = head.get(index + 1) {
                    result.push((*value).to_string());
                    index += 2;
                    continue;
                }
                index += 1;
            }
            "--locked" => {
                result.push(token.to_string());
                index += 1;
            }
            _ => index += 1,
        }
    }
    result
}

fn head_before_separator<'a>(args: &'a [&'a str]) -> &'a [&'a str] {
    let end = args
        .iter()
        .position(|arg| *arg == "--")
        .unwrap_or(args.len());
    &args[..end]
}

pub(crate) fn run_prewarm(
    commands: &[PrewarmCommand],
    root: &Path,
    log_dir: &Path,
    quiet: bool,
) -> Result<(), String> {
    let total = commands.len();
    for (index, command) in commands.iter().enumerate() {
        run_one(command, index, total, root, log_dir, quiet)?;
    }
    Ok(())
}

fn run_one(
    command: &PrewarmCommand,
    index: usize,
    total: usize,
    root: &Path,
    log_dir: &Path,
    quiet: bool,
) -> Result<(), String> {
    let started = Instant::now();
    let line = command.command_line();
    let (stdout_log, stderr_log) = prewarm_log_paths(log_dir, index, &command.slug_source());
    let (stdout, stderr) = match (File::create(&stdout_log), File::create(&stderr_log)) {
        (Ok(stdout), Ok(stderr)) => (stdout, stderr),
        _ => {
            eprintln!("prewarm: skipping {line}: could not open its log files");
            return Ok(());
        }
    };
    let mut process = Command::new("cargo");
    process.current_dir(root);
    process.args(command.args.iter().map(OsStr::new));
    for key in &command.removed_env {
        process.env_remove(key);
    }
    for (key, value) in &command.env {
        process.env(key, value);
    }
    for (key, relative_path) in &command.workspace_env {
        let path = match resolve_workspace_path(root, relative_path) {
            Ok(path) => path,
            Err(error) => {
                eprintln!("prewarm: skipping {line}: invalid workspace environment: {error}");
                return Ok(());
            }
        };
        process.env(key, path);
    }
    process.stdout(Stdio::from(stdout));
    process.stderr(Stdio::from(stderr));
    let deadline = started + PREWARM_TIMEOUT;
    let mut child = match spawn_isolated_process(&mut process, deadline) {
        Ok(child) => child,
        Err(err) => {
            if err.kind() == std::io::ErrorKind::Interrupted {
                return Err(format!("prewarm interrupted before starting {line}: {err}"));
            }
            eprintln!("prewarm: could not start {line}: {err}");
            return Ok(());
        }
    };
    let wait_result = child.wait_until(deadline);
    let interrupted = matches!(
        &wait_result,
        Err(error) if error.kind() == std::io::ErrorKind::Interrupted
    );
    let cleanup_result = if interrupted { Ok(()) } else { child.finish() };
    drop(child);
    if let Err(error) = cleanup_result {
        return Err(format!("prewarm {line} could not be cleaned up: {error}"));
    }
    match wait_result {
        Ok(Some(status)) if status.success() => {
            if !quiet {
                println!(
                    "prewarm [{}/{total}] {line} ({:.1?})",
                    index + 1,
                    started.elapsed()
                );
            }
        }
        Ok(Some(status)) => {
            eprintln!("prewarm: {line} did not build cleanly ({status}); the step will report it");
        }
        Ok(None) => {
            eprintln!(
                "prewarm: {line} exceeded {}s; the step will report it",
                PREWARM_TIMEOUT.as_secs()
            );
        }
        Err(err) => {
            if err.kind() == std::io::ErrorKind::Interrupted {
                return Err(format!("prewarm interrupted after cleaning {line}: {err}"));
            }
            eprintln!("prewarm: {line} could not be awaited: {err}");
        }
    }
    Ok(())
}
