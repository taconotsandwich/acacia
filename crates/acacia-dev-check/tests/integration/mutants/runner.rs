//! The leak the runner stops, reproduced: a test that starts a process in a
//! session of its own, as acacia-process-supervisor's tests do, run through
//! the gate's real runner in a real systemd user scope, then ended the ways
//! cargo-mutants ends a test run.

use super::*;
use rustix::{
    event::{PollFd, PollFlags, poll},
    io::Errno,
    process::{Pid, PidfdFlags, RawPid, Signal, getsid, kill_process_group, pidfd_open, pidfd_send_signal},
};
use std::{
    io::{BufRead, BufReader, ErrorKind, Write},
    os::{
        fd::OwnedFd,
        unix::process::{CommandExt, ExitStatusExt},
    },
    path::PathBuf,
    process::{Child, ChildStdin, Stdio},
};

/// A test binary that starts `sleep` in a session of its own, outside every
/// process group a timeout's signal reaches, and waits for it to get there
/// through the FIFO it makes at `$1`. It prints its own process id, that
/// helper's and its parent's, the runner's, then exits with the status it
/// reads, or runs until it is killed.
const LEAKING_TEST: &str = r#"#!/bin/sh
mkfifo "$1"
setsid sh -c 'echo "$$" > "$0"; exec sleep infinity' "$1" </dev/null >/dev/null 2>&1 &
read -r helper < "$1"
echo "$$ $helper $PPID"
read -r status
exit "$status"
"#;

#[test]
fn a_test_that_exits_leaves_nothing_it_started_in_its_scope() {
    if let Some(failure) = scope_failure() {
        return assert_documented_fallback(&failure);
    }
    for status in [0, 3] {
        let mut run = LeakingRun::start();
        writeln!(run.status, "{status}").unwrap();
        // cargo reads the runner's status as the test's.
        assert_eq!(run.cargo.wait().unwrap().code(), Some(status));
        run.assert_nothing_left();
    }
}

#[test]
fn a_test_run_stopped_on_timeout_leaves_nothing_of_its_test_in_its_scope() {
    if let Some(failure) = scope_failure() {
        return assert_documented_fallback(&failure);
    }
    let mut run = LeakingRun::start();
    // How cargo-mutants 27.1.0 stops a test run that outlives its timeout:
    // one SIGTERM to the process group it started cargo in, then a wait for
    // cargo alone.
    kill_process_group(Pid::from_child(&run.cargo), Signal::TERM).unwrap();
    assert_eq!(run.cargo.wait().unwrap().signal(), Some(Signal::TERM.as_raw()));
    run.assert_nothing_left();
}

/// Why `systemd-run` cannot make the capped scope here, or `None` when it
/// can. Where it can, the runner must work: a broken runner fails these
/// tests rather than pass as the fallback.
fn scope_failure() -> Option<String> {
    let output = Command::new("systemd-run")
        .args(SCOPE)
        .args(["--", "true"])
        .stdin(Stdio::null())
        .output();
    match output {
        Ok(output) if output.status.success() => None,
        Ok(output) => Some(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        Err(error) => Some(error.to_string()),
    }
}

/// With no scope there is no runner and no cleanup: the gate must bound the
/// run by its cgroup or stop, as documented.
fn assert_documented_fallback(failure: &str) {
    eprintln!("no systemd user scope here ({failure}); asserting the documented fallback");
    let root = repository();
    let output = host_scope_run(root.path(), &["package", "mutation-diff-fixture"]);
    memory::assert_bounded_without_a_scope(root.path(), &output, "");
}

/// A leaking test run through the runner, as cargo runs it.
struct LeakingRun {
    /// Plays cargo: the leader of the process group cargo-mutants signals,
    /// which starts the test through the runner and waits for it.
    cargo: Child,
    /// The leaking test's standard input, where it reads its exit status.
    status: ChildStdin,
    runner: OwnedFd,
    test: OwnedFd,
    helper: OwnedFd,
    /// The cgroup directory of the scope the runner made.
    scope: PathBuf,
    _directory: tempfile::TempDir,
}

impl LeakingRun {
    fn start() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let test = directory.path().join("leaking-test");
        acacia_process_supervisor::write_executable(&test, LEAKING_TEST.as_bytes()).expect("write the executable");
        let mut cargo = Command::new("sh")
            .args(["-c", r#""$@"; exit $?"#, "cargo"])
            .args(runner_program())
            .arg(&test)
            .arg(directory.path().join("helper-started"))
            .current_dir(directory.path())
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let status = cargo.stdin.take().unwrap();
        let mut line = String::new();
        BufReader::new(cargo.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let ids: Vec<RawPid> = line.split_whitespace().map(|id| id.parse().unwrap()).collect();
        let [test, helper, runner] = ids[..] else {
            panic!("the leaking test printed no process ids: {line:?}");
        };
        let open = |id| pidfd_open(Pid::from_raw(id).unwrap(), PidfdFlags::empty()).unwrap();
        let (runner, test, helper_exit) = (open(runner), open(test), open(helper));
        // The helper leads a session of its own, so the signal to cargo's
        // process group misses it.
        let helper_id = Pid::from_raw(helper).unwrap();
        assert_eq!(getsid(Some(helper_id)).unwrap(), helper_id);
        assert_ne!(getsid(Some(helper_id)), getsid(Some(Pid::from_child(&cargo))));
        let cgroup = fs::read_to_string(format!("/proc/{helper}/cgroup")).unwrap();
        let path = cgroup.lines().find_map(|line| line.strip_prefix("0::")).unwrap();
        let scope = &path[..path.rfind(".scope").unwrap() + ".scope".len()];
        assert!(scope.rsplit('/').next().unwrap().starts_with("run-"), "{cgroup}");
        Self {
            cargo,
            status,
            runner,
            test,
            helper: helper_exit,
            scope: Path::new("/sys/fs/cgroup").join(scope.trim_start_matches('/')),
            _directory: directory,
        }
    }

    /// Asserts that once the runner has returned, no process is left in its
    /// scope, the test and its helper included.
    fn assert_nothing_left(&self) {
        wait_for_exit(&self.runner);
        match fs::read_to_string(self.scope.join("cgroup.events")) {
            Ok(events) => assert!(events.contains("populated 0\n"), "{}: {events}", self.scope.display()),
            // systemd removes the scope once it is empty.
            Err(error) => assert!(
                error.kind() == ErrorKind::NotFound || error.raw_os_error() == Some(Errno::NODEV.raw_os_error()),
                "{}: {error}",
                self.scope.display()
            ),
        }
        // Out of the cgroup, they are only finishing their exits.
        wait_for_exit(&self.test);
        wait_for_exit(&self.helper);
    }
}

impl Drop for LeakingRun {
    fn drop(&mut self) {
        // A failed assertion must not leave the processes behind. Each
        // descriptor names its process alone, so a gone one is never another.
        for process in [&self.helper, &self.test, &self.runner] {
            let _ = pidfd_send_signal(process, Signal::KILL);
        }
        let _ = self.cargo.kill();
        let _ = self.cargo.wait();
    }
}

/// Blocks until the process of the descriptor `process` has exited.
fn wait_for_exit(process: &OwnedFd) {
    poll(&mut [PollFd::new(process, PollFlags::IN)], None).expect("wait for a process to exit");
}
