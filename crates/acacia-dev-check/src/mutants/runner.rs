//! The runner each test process of a Linux mutation run starts through.
//! cargo runs every test binary as `systemd-run <scope> -- acacia-dev-check
//! mutants-runner <test> <args>`, so the runner begins alone in a transient
//! scope that caps the memory of the test and all it starts.
//!
//! cargo-mutants stops a test run that outlives its timeout with one
//! `SIGTERM` to the process group it started `cargo test` in, and then waits
//! for cargo alone. A process a test starts in a group or session of its own
//! misses that signal, and a scope lives as long as any process is in it. So
//! the runner leaves that group, starts the test in a cgroup it makes inside
//! the scope, and when the test exits or the process that started the runner
//! (cargo, or rustdoc for doctests) is gone, kills that cgroup through
//! `cgroup.kill` and waits until it is empty. That is the only signal it
//! sends, and only after checking that systemd-run made the scope for it.

use std::{
    ffi::OsString,
    fs::{self, File},
    io::{Read, Seek},
    os::{fd::OwnedFd, unix::process::ExitStatusExt},
    path::{Path, PathBuf},
    process::{Command, ExitCode, ExitStatus},
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    process::{Pid, PidfdFlags, getpid, getppid, pidfd_open, setpgid},
};

use super::memory::MEMORY_MAX;

/// Where the unified cgroup hierarchy is mounted.
const CGROUP_ROOT: &str = "/sys/fs/cgroup";

/// The cgroup the runner makes in its scope for the test and all it starts.
const TEST_CGROUP: &str = "test";

/// Runs the test binary and arguments in `args` and exits with its status.
pub(crate) fn run(args: Vec<OsString>) -> ExitCode {
    match run_test(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("acacia-dev-check {}: {error}", super::RUNNER);
            ExitCode::FAILURE
        }
    }
}

fn run_test(args: &[OsString]) -> Result<u8, String> {
    let Some((program, args)) = args.split_first() else {
        return Err("names no test binary to run".to_string());
    };
    let runner = getpid();
    let scope = own_scope(runner)?;
    // The timeout's signal to the test run's process group must reach cargo
    // and never the runner, which stops what the test leaves behind.
    setpgid(None, None).map_err(|error| format!("leave the test run's process group: {error}"))?;
    let started_by = parent()?;
    let test_cgroup = scope.join(TEST_CGROUP);
    fs::create_dir(&test_cgroup).map_err(|error| format!("make {}: {error}", test_cgroup.display()))?;
    join(&test_cgroup, runner)?;
    let spawned = Command::new(program).args(args).spawn();
    if let Err(error) = join(&scope, runner) {
        // Still in the test's cgroup: killing it takes the runner along, and
        // nothing the test started outlives it.
        eprintln!("acacia-dev-check {}: {error}", super::RUNNER);
        stop(&test_cgroup)?;
    }
    let mut test = spawned.map_err(|error| format!("start {}: {error}", Path::new(program).display()))?;
    let waited = pidfd_open(Pid::from_child(&test), PidfdFlags::empty())
        .map_err(|error| format!("watch the test process: {error}"))
        .and_then(|test_exit| wait_for_either(&started_by, &test_exit));
    stop(&test_cgroup)?;
    waited?;
    let status = test
        .wait()
        .map_err(|error| format!("wait for the test process: {error}"))?;
    Ok(exit_code(status))
}

/// The directory of the scope the runner runs in, once `check_scope` holds
/// for it.
fn own_scope(runner: Pid) -> Result<PathBuf, String> {
    let cgroups =
        fs::read_to_string("/proc/self/cgroup").map_err(|error| format!("read /proc/self/cgroup: {error}"))?;
    let path = unified_path(&cgroups).ok_or_else(|| format!("no cgroup v2 path in /proc/self/cgroup: {cgroups:?}"))?;
    let directory = Path::new(CGROUP_ROOT).join(path.trim_start_matches('/'));
    check_scope(path, runner.as_raw_nonzero().get(), |file| {
        let file = directory.join(file);
        fs::read_to_string(&file).map_err(|error| format!("read {}: {error}", file.display()))
    })?;
    Ok(directory)
}

/// The cgroup v2 path in a `/proc/<pid>/cgroup` file.
pub(super) fn unified_path(cgroups: &str) -> Option<&str> {
    cgroups.lines().find_map(|line| line.strip_prefix("0::"))
}

/// Checks that the cgroup at `path`, whose files `read` returns, is a scope
/// systemd-run made for the process `runner`: a `run-*.scope` that holds
/// only that process, with the cap the run asks for. systemd-run moves itself
/// into the scope it makes and then becomes the command, so the scope holds
/// the runner alone when it starts, and every process in it later descends
/// from the runner. Anything else, such as the caller's own cgroup when no
/// scope was made, is refused before any process starts.
pub(super) fn check_scope(
    path: &str,
    runner: i32,
    read: impl Fn(&str) -> Result<String, String>,
) -> Result<(), String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if !(name.starts_with("run-") && name.ends_with(".scope")) {
        return Err(format!("cgroup {path} is not a scope systemd-run made"));
    }
    let processes = read("cgroup.procs")?;
    if processes.split_whitespace().ne([runner.to_string().as_str()]) {
        return Err(format!(
            "scope {path} holds other processes than the runner {runner} ({}), so it was not made for it",
            processes.split_whitespace().collect::<Vec<_>>().join(" ")
        ));
    }
    for (file, expected) in [
        ("memory.max", MEMORY_MAX.to_string()),
        ("memory.swap.max", "0".to_string()),
    ] {
        let value = read(file)?;
        if value.trim() != expected {
            return Err(format!(
                "scope {path} has {file} {}, not the run's {expected}",
                value.trim()
            ));
        }
    }
    Ok(())
}

/// A descriptor that turns readable when the process that started the
/// runner exits: cargo, or rustdoc for doctests.
fn parent() -> Result<OwnedFd, String> {
    let gone = || "the test run ended before its test started".to_string();
    let parent = getppid().ok_or_else(gone)?;
    let exit = pidfd_open(parent, PidfdFlags::empty()).map_err(|error| format!("watch the test run: {error}"))?;
    // A parent that exited before the descriptor was opened left the runner
    // to another process, and its id may name an unrelated one by now.
    if getppid() != Some(parent) {
        return Err(gone());
    }
    Ok(exit)
}

/// Moves the runner into the cgroup at `directory`.
fn join(directory: &Path, runner: Pid) -> Result<(), String> {
    let procs = directory.join("cgroup.procs");
    fs::write(&procs, runner.as_raw_nonzero().to_string())
        .map_err(|error| format!("move the runner into {}: {error}", directory.display()))
}

/// Blocks until either process descriptor turns readable, as its process
/// exits. The runner handles no signal, so the kernel restarts the wait
/// rather than interrupt it.
fn wait_for_either(first: &OwnedFd, second: &OwnedFd) -> Result<(), String> {
    let mut exits = [PollFd::new(first, PollFlags::IN), PollFd::new(second, PollFlags::IN)];
    poll(&mut exits, None)
        .map(drop)
        .map_err(|error| format!("wait for the test: {error}"))
}

/// Kills every process in the cgroup at `directory`, forks racing the kill
/// included, and blocks until the cgroup is empty.
fn stop(directory: &Path) -> Result<(), String> {
    let kill = directory.join("cgroup.kill");
    fs::write(&kill, "1").map_err(|error| format!("write {}: {error}", kill.display()))?;
    let path = directory.join("cgroup.events");
    let events_error = |error: &dyn std::fmt::Display| format!("read {}: {error}", path.display());
    let events = File::open(&path).map_err(|error| events_error(&error))?;
    wait_until_empty(
        || {
            let mut text = String::new();
            (&events)
                .rewind()
                .and_then(|()| (&events).read_to_string(&mut text))
                .map_err(|error| events_error(&error))?;
            Ok(text)
        },
        // The kernel reports a change of the file's values since it was
        // last read as a priority event.
        || {
            poll(&mut [PollFd::new(&events, PollFlags::PRI)], None)
                .map(drop)
                .map_err(|error| events_error(&error))
        },
    )
}

/// Reads a `cgroup.events` file with `read` until it says the cgroup is
/// empty, blocking in `changed` until the file changes between reads.
pub(super) fn wait_until_empty(
    mut read: impl FnMut() -> Result<String, String>,
    mut changed: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    while populated(&read()?)? {
        changed()?;
    }
    Ok(())
}

/// Whether a `cgroup.events` file says a process is in its cgroup or below.
pub(super) fn populated(events: &str) -> Result<bool, String> {
    match events.lines().find_map(|line| line.strip_prefix("populated ")) {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => Err(format!("cgroup.events names no population: {events:?}")),
    }
}

/// The status the runner exits with for the test's `status`: its exit code,
/// or 128 plus the signal that ended it, as a shell reports one.
pub(super) fn exit_code(status: ExitStatus) -> u8 {
    status
        .code()
        .or_else(|| status.signal().map(|signal| 128 + signal))
        .and_then(|code| u8::try_from(code).ok())
        .unwrap_or(1)
}

#[cfg(test)]
#[path = "../tests/mutants/runner.rs"]
mod tests;
