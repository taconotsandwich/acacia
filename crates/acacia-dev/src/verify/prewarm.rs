use std::{
    ffi::OsStr,
    fs::File,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use wait_timeout::ChildExt;

use crate::process_helpers::prewarm_log_paths;

use super::{
    artifact::resolve_workspace_path,
    step::{isolate_process_group, terminate_process_group, Step},
};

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
        "test" => Some(test_compile_args(args)),
        "run" => Some(run_build_args(args)),
        "build" | "check" => Some(args.iter().map(|arg| (*arg).to_string()).collect()),
        // clippy is its own lint compile; fmt compiles nothing; anything else is left alone.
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
            "-p" | "--package" => {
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

pub(crate) fn run_prewarm(commands: &[PrewarmCommand], root: &Path, log_dir: &Path, quiet: bool) {
    let total = commands.len();
    for (index, command) in commands.iter().enumerate() {
        run_one(command, index, total, root, log_dir, quiet);
    }
}

fn run_one(
    command: &PrewarmCommand,
    index: usize,
    total: usize,
    root: &Path,
    log_dir: &Path,
    quiet: bool,
) {
    let started = Instant::now();
    let line = command.command_line();
    let (stdout_log, stderr_log) = prewarm_log_paths(log_dir, index, &command.slug_source());
    let (stdout, stderr) = match (File::create(&stdout_log), File::create(&stderr_log)) {
        (Ok(stdout), Ok(stderr)) => (stdout, stderr),
        _ => {
            eprintln!("prewarm: skipping {line}: could not open its log files");
            return;
        }
    };
    let mut process = Command::new("cargo");
    process.current_dir(root);
    process.args(command.args.iter().map(OsStr::new));
    for (key, value) in &command.env {
        process.env(key, value);
    }
    for (key, relative_path) in &command.workspace_env {
        let path = match resolve_workspace_path(root, relative_path) {
            Ok(path) => path,
            Err(error) => {
                eprintln!("prewarm: skipping {line}: invalid workspace environment: {error}");
                return;
            }
        };
        process.env(key, path);
    }
    process.stdout(Stdio::from(stdout));
    process.stderr(Stdio::from(stderr));
    isolate_process_group(&mut process);
    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(err) => {
            eprintln!("prewarm: could not start {line}: {err}");
            return;
        }
    };
    match child.wait_timeout(PREWARM_TIMEOUT) {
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
            terminate_process_group(&mut child);
            eprintln!(
                "prewarm: {line} exceeded {}s; the step will report it",
                PREWARM_TIMEOUT.as_secs()
            );
        }
        Err(err) => {
            terminate_process_group(&mut child);
            eprintln!("prewarm: {line} could not be awaited: {err}");
        }
    }
}
