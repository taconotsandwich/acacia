use acacia_editor_protocol::jobs::{Job, JobId, JobStatus, JobStore, new_session_id};
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use super::support;

/// How long the CLI may take to reach the compiler; its work before the
/// compiler stretches on a loaded host.
const COMPILER_ENTRY: Duration = Duration::from_secs(20);

#[test]
fn interrupting_test_commands_reports_cancellation_and_reaps_the_compiler() {
    for action in ["list", "run"] {
        let mut fixture = Fixture::start(action, "30");
        fixture.wait_for_compiler();
        // SAFETY: `kill` takes only integers and touches no Rust memory; the PID is
        // `fixture.child`, the CLI this fixture spawned and has not reaped yet (its `Drop` waits on
        // it later), so `SIGINT` reaches that process and not a recycled PID.
        let signal = unsafe { libc::kill(fixture.child.id().try_into().unwrap(), libc::SIGINT) };
        assert_eq!(signal, 0, "signal owned CLI: {}", std::io::Error::last_os_error());
        fixture.assert_failure("canceled");
    }
}

#[test]
fn listing_tests_reports_the_build_deadline_and_reaps_the_compiler() {
    // The deadline must outlast the compiler entry. A shorter one can expire
    // before the compiler starts, and then there is no compiler to reap.
    let timeout = (COMPILER_ENTRY.as_secs() + 1).to_string();
    let mut fixture = Fixture::start("list", &timeout);
    fixture.wait_for_compiler();
    fixture.assert_failure("timeout");
}

#[test]
fn closing_editor_build_control_reaps_the_owned_compiler_group() {
    let mut fixture = Fixture::start("build", "30");
    fixture.wait_for_compiler();
    drop(fixture.child.stdin.take());
    fixture.assert_build_canceled();
}

#[test]
fn closing_the_input_of_a_worker_cancels_its_job_and_reaps_the_compiler() {
    let session = new_session_id();
    let job = Job {
        job_id: JobId::new(&session, 1),
        label: "Acacia.Project.Test.List".into(),
        status: JobStatus::Running,
        progress_percent: 0,
        message: String::new(),
        cancellation_requested: false,
        result: None,
        queued_at_ms: 1,
        started_at_ms: Some(1),
        duration_ms: None,
    };
    let mut store = None;
    let mut fixture = Fixture::start_command("30", Stdio::piped(), |command, project| {
        store
            .insert(JobStore::open(project, &session).unwrap())
            .write(&job)
            .unwrap();
        command
            .args(["--worker-job", job.job_id.as_str()])
            .args(["internal", "route", "Acacia.Project.Test.List", "--project"])
            .arg(project);
    });
    let mut stdin = fixture.child.stdin.take().unwrap();
    writeln!(stdin, r#"{{"buildTimeoutSecs":30}}"#).unwrap();
    fixture.wait_for_compiler();
    drop(stdin);
    let status = fixture.wait(Instant::now());
    assert_eq!(status.code(), Some(130), "{}", fixture.output());
    let ended = JobStore::read(&fixture.project, job.job_id.as_str()).unwrap();
    assert_eq!(ended.status, JobStatus::Cancelled, "{ended:?}");
    assert!(ended.cancellation_requested);
    fixture.assert_compiler_reaped();
}

#[test]
fn losing_editor_build_lifetime_owner_reaps_the_owned_compiler_group() {
    let (reader, writer) = std::io::pipe().unwrap();
    // Only this process retains the pipe writer, just as the Editor does.
    let mut owner = LifetimeOwner(
        Command::new("/bin/sleep")
            .arg("120")
            .stdin(Stdio::null())
            .stdout(Stdio::from(writer))
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut fixture = Fixture::start_with_stdin("build", "30", Stdio::from(reader));
    fixture.wait_for_compiler();
    owner.0.kill().unwrap();
    owner.0.wait().unwrap();
    fixture.assert_build_canceled();
}

#[test]
fn editor_build_command_preserves_typed_capability_failures() {
    let directory = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_acacia"))
        .args(["test", "build", "--project"])
        .arg(directory.path())
        .args(["--host", "app", "--target", "web"])
        .output()
        .unwrap();
    assert!(!output.status.success(), "{output:?}");
    let response: Result<acacia_test_runner::TestImage, acacia_test::TestFailure> =
        serde_json::from_slice(&output.stdout).unwrap();
    let failure = response.unwrap_err();
    assert_eq!(failure.kind, acacia_test::FailureKind::Capability);
    assert!(failure.message.contains("require the Player host"));
}

struct Fixture {
    child: Child,
    build_deadline: Instant,
    compiler_marker: PathBuf,
    stdout: PathBuf,
    stderr: PathBuf,
    project: PathBuf,
    _directory: tempfile::TempDir,
}

impl Fixture {
    fn start(action: &str, timeout: &str) -> Self {
        Self::start_with_stdin(
            action,
            timeout,
            if action == "build" {
                Stdio::piped()
            } else {
                Stdio::null()
            },
        )
    }

    fn start_with_stdin(action: &str, timeout: &str, stdin: Stdio) -> Self {
        Self::start_command(timeout, stdin, |command, project| {
            command.args(["test", action, "--project"]).arg(project);
            if action == "build" {
                command
                    .args(["--cancel-on-stdin-close", "--build-timeout-ms"])
                    .arg((timeout.parse::<u64>().unwrap() * 1000).to_string());
            } else {
                command.args(["--format", "json", "--build-timeout-secs", timeout]);
            }
        })
    }

    fn start_command(timeout: &str, stdin: Stdio, arguments: impl FnOnce(&mut Command, &Path)) -> Self {
        support::stage_import_worker_beside(Path::new(env!("CARGO_BIN_EXE_acacia")));
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().join("project");
        let scripts = project.join("scripts");
        fs::create_dir_all(scripts.join("src")).unwrap();
        fs::write(
            project.join("acacia.toml"),
            r#"[project]
name = "cli-cancellation-qualification"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-script-rs"]
[native_plugins]
game = { path = "scripts", importers = false }
"#,
        )
        .unwrap();
        fs::write(
            scripts.join("Cargo.toml"),
            "[package]\nname = \"cli-cancellation-qualification\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[features]\nacacia-tests = []\n",
        )
        .unwrap();
        fs::write(scripts.join("src/lib.rs"), "").unwrap();
        acacia_project::cargo_workspace::write_default(&project, &["scripts"]).unwrap();
        let compiler = directory.path().join("blocked-cargo");
        acacia_process_supervisor::write_executable(
            &compiler,
            concat!(
                "#!/bin/sh\nsleep 120 &\n",
                "printf '[%s,%s]' \"$$\" \"$!\" > \"$ACACIA_CLI_COMPILER_MARKER.tmp\"\n",
                "mv \"$ACACIA_CLI_COMPILER_MARKER.tmp\" \"$ACACIA_CLI_COMPILER_MARKER\"\nwait\n",
            )
            .as_bytes(),
        )
        .unwrap();
        let compiler_marker = directory.path().join("compiler-pids.json");
        let stdout = directory.path().join("stdout");
        let stderr = directory.path().join("stderr");
        let mut command = Command::new(env!("CARGO_BIN_EXE_acacia"));
        arguments(&mut command, &project);
        let child = command
            .env("CARGO", compiler)
            .env("ACACIA_CLI_COMPILER_MARKER", &compiler_marker)
            .stdin(stdin)
            .stdout(fs::File::create(&stdout).unwrap())
            .stderr(fs::File::create(&stderr).unwrap())
            .spawn()
            .unwrap();
        Self {
            child,
            build_deadline: Instant::now() + Duration::from_secs(timeout.parse().unwrap()),
            compiler_marker,
            stdout,
            stderr,
            project,
            _directory: directory,
        }
    }

    fn compiler_pids(&self) -> Option<[i32; 2]> {
        fs::read(&self.compiler_marker)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    }

    fn wait_for_compiler(&mut self) {
        let deadline = Instant::now() + COMPILER_ENTRY;
        while self.compiler_pids().is_none() {
            assert!(
                self.child.try_wait().unwrap().is_none() && Instant::now() < deadline,
                "CLI did not enter the compiler: {}",
                self.output()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits for the CLI to exit within 15 s of `stop`, when it was told to
    /// stop.
    fn wait(&mut self, stop: Instant) -> ExitStatus {
        let deadline = stop + Duration::from_secs(15);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "CLI did not exit: {}", self.output());
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn assert_failure(&mut self, expected: &str) {
        // A CLI that times out stops at its build deadline, not when asked.
        let stop = if expected == "timeout" {
            self.build_deadline
        } else {
            Instant::now()
        };
        let status = self.wait(stop);
        assert!(!status.success(), "{}", self.output());
        // Parsing the entire stream rejects an extra JSON event or diagnostic.
        let document: serde_json::Value = serde_json::from_slice(&fs::read(&self.stdout).unwrap())
            .unwrap_or_else(|error| panic!("invalid JSON: {error}; {}", self.output()));
        assert_eq!(document["error"]["kind"], expected, "{}", self.output());
        self.assert_compiler_reaped();
    }

    fn assert_build_canceled(&mut self) {
        let status = self.wait(Instant::now());
        assert!(!status.success(), "{}", self.output());
        let response: Result<acacia_test_runner::TestImage, acacia_test::TestFailure> =
            serde_json::from_slice(&fs::read(&self.stdout).unwrap())
                .unwrap_or_else(|error| panic!("invalid build acknowledgment: {error}; {}", self.output()));
        let failure = response.unwrap_err();
        assert_eq!(failure.kind, acacia_test::FailureKind::Canceled, "{failure:?}");
        assert!(failure.message.contains("cleanup-complete=true"), "{failure:?}");
        self.assert_compiler_reaped();
    }

    fn assert_compiler_reaped(&self) {
        let pids = self.compiler_pids().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while pids.into_iter().any(alive) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            pids.into_iter().all(|pid| !alive(pid)),
            "compiler descendants survived: {pids:?}"
        );
        // SAFETY: Signal `0` only probes for existence and delivers nothing; `pids[0]` passed the
        // positive-PID assertion in `alive` above, so `-pids[0]` names that one process group
        // rather than the `-1` broadcast target, and no memory is passed.
        let group = unsafe { libc::kill(-pids[0], 0) };
        assert!(
            group == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH),
            "owned compiler process group {} survived",
            pids[0]
        );
        fs::remove_file(&self.compiler_marker).unwrap();
    }

    fn output(&self) -> String {
        format!(
            "stdout={}\nstderr={}",
            fs::read_to_string(&self.stdout).unwrap(),
            fs::read_to_string(&self.stderr).unwrap()
        )
    }
}

struct LifetimeOwner(Child);

impl Drop for LifetimeOwner {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

fn alive(pid: i32) -> bool {
    assert!(pid > 0, "invalid owned process ID");
    // SAFETY: Signal `0` delivers nothing and only reports whether `pid` exists; the assertion
    // above makes `pid` positive, so this probes one process and never a group or the `-1`
    // broadcast.
    unsafe { libc::kill(pid, 0) == 0 }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        // A failed assertion must also release the fixture's compiler processes.
        if let Some(pids) = self.compiler_pids() {
            for pid in pids.into_iter().filter(|pid| *pid > 0) {
                // SAFETY: The filter keeps only positive PIDs, so each `kill` targets one compiler
                // process the fixture recorded, never a process group or the `-1` broadcast; `kill`
                // takes no pointers and its result is ignored on purpose.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
    }
}
