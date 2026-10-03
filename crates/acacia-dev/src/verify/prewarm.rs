use std::{
    ffi::OsStr,
    fs::File,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use crate::fixtures::{Fixture, FIXTURE_DEBUGINFO_ENV};
use crate::process::spawn_isolated_process;
use crate::process_helpers::prewarm_log_paths;
use crate::workspace_artifacts::resolve_workspace_path;

use super::step::Step;

// A compile on a cold cache can run for many minutes; keep the cap generous so
// prewarm only ever aborts on a genuinely stuck build, never on a slow compile.
const PREWARM_TIMEOUT: Duration = Duration::from_secs(3600);

// Cargo flags whose following token is a value, not a positional test-name filter.
const VALUE_FLAGS: &[&str] = &[
    "-p",
    "--package",
    "--test",
    "--bin",
    "--bench",
    "--example",
    "-F",
    "--features",
    "--exclude",
    "--target",
    "--target-dir",
    "--manifest-path",
    "--profile",
    "--config",
    "-j",
    "--jobs",
    "--color",
    "--message-format",
    "--lockfile-path",
    "-Z",
];

// Cargo flags that take no value. Prewarm cannot tell an unknown flag's value
// from a filter, so a step with any other flag is not warmed.
const BOOLEAN_FLAGS: &[&str] = &[
    "--lib",
    "--bins",
    "--tests",
    "--examples",
    "--benches",
    "--all-targets",
    "--doc",
    "--workspace",
    "--all",
    "--no-default-features",
    "--all-features",
    "-r",
    "--release",
    "--locked",
    "--offline",
    "--frozen",
    "-q",
    "--quiet",
    "-v",
    "--verbose",
    "--no-run",
    "--no-fail-fast",
    "--no-deps",
    "--keep-going",
    "--ignore-rust-version",
    "--timings",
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
        let mut compiles = Vec::new();
        if let Some(args) = compile_args(&step.args) {
            compiles.push((args, step.env.clone()));
        }
        // A fixture step runs acacia-dev, which then builds the fixture's row.
        if let Some(fixture) = Fixture::staged_by(&step.args) {
            let args = fixture.build_args().into_iter().map(str::to_string);
            let mut env = step.env.clone();
            env.push((FIXTURE_DEBUGINFO_ENV, "0"));
            compiles.push((args.collect(), env));
        }
        for (args, env) in compiles {
            let command = PrewarmCommand {
                args,
                env,
                removed_env: step.removed_env.clone(),
                workspace_env: step.workspace_env.clone(),
            };
            if !commands.contains(&command) {
                commands.push(command);
            }
        }
    }
    commands
}

fn compile_args(args: &[&str]) -> Option<Vec<String>> {
    // nextest compiles what `cargo test --no-run` compiles with the same cargo
    // flags; its own flags are added when the step runs, never in its arguments.
    let (subcommand, rest) = match args {
        ["nextest", "run", rest @ ..] => ("test", rest),
        [subcommand, rest @ ..] => (*subcommand, rest),
        [] => return None,
    };
    let flags = cargo_flags(head_before_separator(rest))?;
    let compile: Vec<&str> = match subcommand {
        // Cargo cannot compile doctests separately with `--no-run`.
        "test" if flags.contains(&"--doc") => return None,
        "test" => std::iter::once("test")
            .chain(flags.into_iter().filter(|flag| *flag != "--no-run"))
            .chain(["--no-run"])
            .collect(),
        "run" => std::iter::once("build").chain(flags).collect(),
        // clippy passes its arguments through verbatim, tail included: the tokens
        // after `--` reach the lint driver and enter cargo's fingerprint, so a
        // prewarm that dropped them would leave the step nothing to reuse.
        "build" | "check" | "clippy" => args.to_vec(),
        // fmt compiles nothing; anything else is left alone.
        _ => return None,
    };
    Some(compile.into_iter().map(str::to_string).collect())
}

// The cargo flags before `--`, with their values and without positionals,
// which are test-name filters or program arguments that compile nothing.
fn cargo_flags<'a>(head: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut flags = Vec::new();
    let mut index = 0;
    while let Some(token) = head.get(index) {
        if !token.starts_with('-') {
            index += 1;
            continue;
        }
        let width = flag_width(token)?;
        flags.extend_from_slice(head.get(index..index + width)?);
        index += width;
    }
    Some(flags)
}

// How many tokens a known flag spans: `--name=value` and `-j4` carry their
// value in the same token.
fn flag_width(flag: &str) -> Option<usize> {
    if BOOLEAN_FLAGS.contains(&flag) {
        return Some(1);
    }
    if VALUE_FLAGS.contains(&flag) {
        return Some(2);
    }
    let name = match flag.split_once('=') {
        Some((name, _)) if name.starts_with("--") => name,
        Some(_) => return None,
        None if !flag.starts_with("--") => flag.get(..2)?,
        None => return None,
    };
    VALUE_FLAGS.contains(&name).then_some(1)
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
