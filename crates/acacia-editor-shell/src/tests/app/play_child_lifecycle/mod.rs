//! What is left of the play child after the editor is done with it.
//!
//! Moving play mode out of process buys a crash boundary and takes on a failure
//! mode the in-process backend never had: a second operating-system process that
//! can outlive the editor. These cases hold the four ends of one session against
//! that -- stopping play, shutting the editor down mid-session, losing the editor
//! outright, and a child that stops answering -- and every one of them asks the
//! same question of the operating system afterwards, about the child's own
//! process id.
//!
//! "Gone" here means reaped, not merely finished: a child that exited and was
//! never waited for is still an entry in the process table, and an editor that
//! leaves those behind leaks one per play session. Only a proxy that waited for
//! its child makes the id disappear.
//!
//! Entering play runs a real engine inside the child, and a host with no usable
//! device may refuse it. That refusal is allowed here; what is not allowed is a
//! refusal that arrived because the wire broke, because a child that was already
//! gone would make every assertion below it pass without proving anything.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use acacia_editor::play::ipc_backend::{IpcPlayBackend, CHILD_PATH_VAR};
use acacia_editor::play::{PlayModeBackend, PlaySessionState};
use acacia_editor::session::EditorSession;

/// The deadline the session-driven cases install.
///
/// Far longer than the proxy's own default, because entering play here loads a
/// real project into a real engine: the deadline is present so a wedged child
/// cannot hang the run, not to time the engine.
const ENGINE_DEADLINE: Duration = Duration::from_secs(60);

/// How long an abandoned child is given to notice and leave.
const ORPHAN_GRACE: Duration = Duration::from_secs(5);

/// The deadline the hang case installs: short enough to be over well inside the
/// second it is allowed, long enough that a loaded machine cannot trip it before
/// the request is even written.
const DEADLINE: Duration = Duration::from_millis(200);

/// Stopping play must leave nothing running once the session that owned the
/// child is closed.
#[test]
fn stopping_play_leaves_no_play_child_behind() {
    let temp = tempfile::tempdir().expect("a scratch directory must be creatable");
    let (mut session, _project) =
        EditorSession::create_project(&temp.path().join("play-child-stop"), None)
            .expect("create project");

    let backend = IpcPlayBackend::spawn_with_timeout(&compiled_child(), ENGINE_DEADLINE)
        .expect("the compiled play child must spawn");
    let pid = backend
        .child_id()
        .expect("a spawned proxy must name its child");
    let mut guard = ChildGuard::arm(pid);
    session
        .install_play_backend(backend)
        .expect("the session must accept an out-of-process backend");

    let entered = match session.enter_play_mode() {
        Ok(_) => true,
        Err(refusal) => {
            assert_engine_refusal(&refusal.to_string(), pid);
            false
        }
    };
    if entered {
        assert!(
            session.play_backend_active(),
            "an entered session must be live in the child"
        );
    }

    session
        .exit_play_mode()
        .expect("stopping play must be answered by the child");
    if entered {
        assert_eq!(
            session.play_session_state(),
            PlaySessionState::Stopped,
            "a stopped session must say so"
        );
    }
    assert!(
        !session.play_backend_active(),
        "no live session may survive the stop"
    );
    assert!(
        process_exists(pid),
        "stopping play ends the session, not the process that serves the next one"
    );

    // Closing the project retires the backend, and the child goes with it.
    drop(session);
    assert!(
        !process_exists(pid),
        "the play child must be reaped when the session that owned it is dropped"
    );
    guard.disarm();
}

/// The editor is torn down without stopping play first, which is what closing
/// the window does: the child must still be reaped.
#[test]
fn shutting_the_editor_down_mid_play_leaves_no_play_child_behind() {
    let temp = tempfile::tempdir().expect("a scratch directory must be creatable");
    let (mut session, _project) =
        EditorSession::create_project(&temp.path().join("play-child-shutdown"), None)
            .expect("create project");

    let backend = IpcPlayBackend::spawn_with_timeout(&compiled_child(), ENGINE_DEADLINE)
        .expect("the compiled play child must spawn");
    let pid = backend
        .child_id()
        .expect("a spawned proxy must name its child");
    let mut guard = ChildGuard::arm(pid);
    session
        .install_play_backend(backend)
        .expect("the session must accept an out-of-process backend");

    if let Err(refusal) = session.enter_play_mode() {
        assert_engine_refusal(&refusal.to_string(), pid);
    }
    assert!(
        process_exists(pid),
        "the child must still be running for the shutdown below to mean anything"
    );

    drop(session);
    assert!(
        !process_exists(pid),
        "editor shutdown must reap the play child even with play still active"
    );
    guard.disarm();
}

/// An editor that crashed ran no destructor and sent no shutdown request. All
/// the child is left with is pipes nobody holds, and that has to be enough.
///
/// The case owns the child directly rather than through a proxy because that is
/// what a crash looks like from the child's side: a leaked proxy would leak the
/// pipes with it and the child would wait forever, and a dropped one would
/// perform the very shutdown a crash skips.
#[test]
fn a_play_child_whose_editor_vanished_exits_on_its_own() {
    let mut child = Command::new(compiled_child())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the compiled play child must spawn");
    let pid = child.id();
    let mut guard = ChildGuard::arm(pid);

    // The operating system closes a dead process's descriptors; this is that.
    drop(child.stdin.take());
    drop(child.stdout.take());

    let status = wait_for_exit(&mut child, ORPHAN_GRACE).unwrap_or_else(|| {
        panic!(
            "an abandoned play child must exit within {ORPHAN_GRACE:?} of losing its editor, \
             and pid {pid} was still running"
        )
    });
    assert!(
        status.success(),
        "a child that lost its editor must still leave its loop cleanly, got {status}"
    );
    guard.disarm();
}

/// A child that stops answering must fail the call that is waiting on it rather
/// than hold the thread that made it, and it must not survive that failure.
#[test]
fn a_child_that_stops_answering_is_killed_rather_than_waited_for() {
    let temp = tempfile::tempdir().expect("a scratch directory must be creatable");
    let backend = spawn_stand_in(&silent_child(temp.path()));
    let pid = backend
        .child_id()
        .expect("a spawned proxy must name its child");
    let mut guard = ChildGuard::arm(pid);

    let started = Instant::now();
    // `snapshot` observes through `&self`, so neither call needs a mutable
    // binding.
    let error = backend
        .snapshot()
        .expect_err("an answer that never comes must fail the call");
    let waited = started.elapsed();
    assert!(
        waited < Duration::from_secs(1),
        "the call must end on its own deadline, waited {waited:?}"
    );
    let message = error.to_string();
    assert!(
        message.contains("did not answer within 200 ms"),
        "the failure must name the deadline, got {message}"
    );
    assert!(
        !process_exists(pid),
        "the deadline must kill and reap the child it gave up on"
    );

    let again = Instant::now();
    let second = backend
        .snapshot()
        .expect_err("a retired proxy must refuse every later call");
    assert_eq!(
        second.to_string(),
        message,
        "a retired proxy must repeat the failure that retired it"
    );
    assert!(
        again.elapsed() < Duration::from_millis(200),
        "a retired proxy must fail fast rather than wait again, took {:?}",
        again.elapsed()
    );
    guard.disarm();
}

/// The compiled play child, named the way the play crate's own cases name it.
fn compiled_child() -> PathBuf {
    let named = std::env::var_os(CHILD_PATH_VAR).unwrap_or_else(|| {
        panic!(
            "{CHILD_PATH_VAR} is unset. Build the child and name it:\n\
             cargo build -p acacia-play-child\n\
             export {CHILD_PATH_VAR}=$CARGO_TARGET_DIR/debug/acacia-play-child"
        )
    });
    PathBuf::from(named)
}

/// A stand-in child that takes one request and then answers nothing, ever.
///
/// `exec` matters: the sleeping process has to be the one the proxy spawned, or
/// killing that one would leave this one behind and the case would be proving
/// the opposite of what it says.
fn silent_child(directory: &Path) -> PathBuf {
    let stand_in = directory.join("silent-play-child");
    std::fs::write(&stand_in, "#!/bin/sh\nread request\nexec sleep 30\n")
        .expect("a stand-in child must be writable");
    std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755))
        .expect("a stand-in child must be executable");
    stand_in
}

/// Spawns the stand-in, riding out the moment in which another case's fork
/// still holds the freshly written script open for writing.
///
/// Every child this process spawns is forked from it, and a fork taken between
/// the script's write and its close inherits the write descriptor until that
/// fork execs. Executing the script inside that window fails with `ETXTBSY`;
/// the window closes by itself, so the spawn is retried rather than serialized
/// against every other case in the binary.
fn spawn_stand_in(stand_in: &Path) -> IpcPlayBackend {
    let mut attempts = 0;
    loop {
        match IpcPlayBackend::spawn_with_timeout(stand_in, DEADLINE) {
            Ok(backend) => return backend,
            Err(error) if attempts < 50 && error.to_string().contains("Text file busy") => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => panic!("the stand-in child must spawn: {error}"),
        }
    }
}

/// Whether the operating system still knows `pid`.
///
/// A reaped child leaves the process table entirely, so this reads `false` only
/// once the child both exited and was waited for -- which is the difference
/// between a retired child and a leak. `/proc` answers without spawning
/// anything where it exists; `kill -0` answers the same question elsewhere, and
/// a host that offers neither fails loudly rather than reporting an absence it
/// never checked.
fn process_exists(pid: u32) -> bool {
    if Path::new("/proc/self").exists() {
        return Path::new(&format!("/proc/{pid}")).exists();
    }
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("kill(1) must be available to ask whether a process is still running")
        .success()
}

/// Wait up to `grace` for `child` to finish, and say how it ended.
fn wait_for_exit(child: &mut Child, grace: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + grace;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {}
            Err(_) => return None,
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Insist that a refused enter is the engine's refusal and not a broken wire.
///
/// A transport failure retires the child on the spot, so a case that accepted
/// one would go on to assert that nothing was left running -- about a process
/// that had already been reaped by the failure itself.
fn assert_engine_refusal(refusal: &str, pid: u32) {
    for transport in [
        "did not answer within",
        "closed its answer stream",
        "could not be started",
        "reading the play child's answer failed",
        "sending a play request to the child failed",
    ] {
        assert!(
            !refusal.contains(transport),
            "entering play must be refused over a healthy wire, got {refusal}"
        );
    }
    assert!(
        process_exists(pid),
        "a child that refused to enter play must still be running, got {refusal}"
    );
}

/// Kills whatever a case leaves running, so a failed assertion cannot leak a
/// play child into the rest of the run.
///
/// A case that reaped its child disarms the guard: once an id is free the
/// operating system may hand it to somebody else, and a guard that signalled it
/// anyway would be the leak it exists to prevent.
struct ChildGuard {
    pid: u32,
    armed: bool,
}

impl ChildGuard {
    fn arm(pid: u32) -> Self {
        Self { pid, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if !self.armed || !process_exists(self.pid) {
            return;
        }
        let _ = Command::new("kill")
            .args(["-9", &self.pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
