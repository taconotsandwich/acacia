use std::fs;
use std::path::PathBuf;
use std::process::Command;

use acacia_editor_protocol::editor_lock::{EditorLock, HostMode};
use acacia_editor_protocol::startup::report::StartupReport;
use acacia_editor_protocol::startup::{StartupEvent, StartupStep};
use tempfile::TempDir;

use super::*;
use crate::launch::progress::StepState;

fn step(step: StartupStep) -> StartupEvent {
    StartupEvent::Step {
        step,
        detail: String::new(),
    }
}

/// A shell command standing in for an editor.
fn editor(script: &str) -> Child {
    Command::new("sh").args(["-c", script]).spawn().unwrap()
}

fn no_wake() {}

/// Where a followed editor reports, and what the launcher keeps of it.
struct Fixture {
    project: TempDir,
    files: StartupFiles,
    log: PathBuf,
    log_start: u64,
    stop: AtomicBool,
    progress: Mutex<OpeningProgress>,
}

impl Fixture {
    fn new() -> Self {
        let project = tempfile::tempdir().unwrap();
        Self {
            files: StartupFiles::in_dir(project.path().join("startup")),
            log: project.path().join("editor.log"),
            log_start: 0,
            stop: AtomicBool::new(false),
            progress: Mutex::new(OpeningProgress::new(true, unix_now_ms())),
            project,
        }
    }

    /// A report by the editor `pid`, made by the test in its place.
    fn report(&self, pid: u32) -> StartupReport {
        StartupReport::to_dir(self.files.clone(), pid).unwrap()
    }

    fn follow(&self, editor: &mut EditorProcess) -> OpeningOutcome {
        follow_start(
            &Followed {
                project: self.project.path(),
                files: &self.files,
                log: &self.log,
                log_start: self.log_start,
                stop: &self.stop,
                progress: &self.progress,
                wake: &no_wake,
            },
            editor,
        )
    }

    fn progress(&self) -> OpeningProgress {
        self.progress.lock().unwrap().clone()
    }
}

/// Wait up to ten seconds for `ready` to hold of the progress.
fn wait_for(fixture: &Fixture, ready: impl Fn(&OpeningProgress) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready(&fixture.progress()) {
        assert!(Instant::now() < deadline, "{:?}", fixture.progress());
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn a_start_shows_its_steps_and_items_as_they_come_and_ends_ready() {
    let fixture = Fixture::new();
    let child = editor("sleep 30");
    let report = fixture.report(child.id());
    report.record(step(StartupStep::Boot));
    let pid = child.id();
    let mut followed = EditorProcess::Spawned(child);

    let outcome = std::thread::scope(|scope| {
        let following = scope.spawn(|| fixture.follow(&mut followed));
        report.record(step(StartupStep::Import));
        report.record(StartupEvent::Item {
            done: 3,
            total: Some(10),
            label: "assets/rock.png".into(),
        });
        wait_for(&fixture, |progress| {
            progress.item().is_some_and(|item| item.done == 3)
                && progress.running().map(|step| step.step) == Some(StartupStep::Import)
        });
        report.record(StartupEvent::Ready);
        following.join().unwrap()
    });

    let EditorProcess::Spawned(mut child) = followed else {
        unreachable!("the editor was spawned");
    };
    assert!(child.try_wait().unwrap().is_none(), "an opened editor runs on");
    stop(&mut child);
    assert_eq!(outcome, OpeningOutcome::Ready);
    let progress = fixture.progress();
    assert_eq!(progress.outcome, Some(OpeningOutcome::Ready));
    assert_eq!(progress.snapshot.map(|snapshot| snapshot.pid), Some(pid));
    assert!(!progress.exited);
}

#[test]
fn a_failed_start_gives_the_reason_and_leaves_the_editor_running() {
    let fixture = Fixture::new();
    let child = editor("sleep 30");
    let report = fixture.report(child.id());
    report.record(step(StartupStep::Project));
    report.record(StartupEvent::Failed {
        reason: "missing world".into(),
    });
    let mut followed = EditorProcess::Spawned(child);

    let outcome = fixture.follow(&mut followed);

    let EditorProcess::Spawned(mut child) = followed else {
        unreachable!("the editor was spawned");
    };
    assert!(child.try_wait().unwrap().is_none());
    stop(&mut child);
    assert_eq!(
        outcome,
        OpeningOutcome::Failed {
            reason: "missing world".into()
        }
    );
}

#[test]
fn an_editor_that_exits_before_its_verdict_says_how_on_which_step_with_its_log() {
    let mut fixture = Fixture::new();
    fs::write(&fixture.log, "an earlier launch\n").unwrap();
    fixture.log_start = fs::metadata(&fixture.log).unwrap().len();
    let log = fixture.log.display().to_string();
    let child = editor(&format!(
        "sleep 0.3; echo 'importing rock.png' >> '{log}'; echo 'out of memory' >> '{log}'; exit 3"
    ));
    let report = fixture.report(child.id());
    report.record(step(StartupStep::Boot));
    report.record(step(StartupStep::Import));

    let outcome = fixture.follow(&mut EditorProcess::Spawned(child));

    assert_eq!(
        outcome,
        OpeningOutcome::Exited {
            status: Some("code 3".into()),
            during: Some(StartupStep::Import),
            log_tail: vec!["importing rock.png".into(), "out of memory".into()],
        }
    );
    let progress = fixture.progress();
    assert!(progress.exited);
    // The clock of the step it was on stopped when it exited.
    let snapshot = progress.snapshot.unwrap();
    assert!(snapshot.steps.last().unwrap().ended_ms.is_some());
}

#[cfg(unix)]
#[test]
fn an_editor_killed_before_its_verdict_names_the_signal() {
    let fixture = Fixture::new();
    let child = editor("sleep 0.2; kill -9 $$");
    let report = fixture.report(child.id());
    report.record(step(StartupStep::World));

    let outcome = fixture.follow(&mut EditorProcess::Spawned(child));

    assert!(
        matches!(
            &outcome,
            OpeningOutcome::Exited { status: Some(status), during: Some(StartupStep::World), .. }
                if status == "signal 9"
        ),
        "{outcome:?}"
    );
}

#[test]
fn an_editor_that_exits_before_its_first_snapshot_ended_on_its_boot() {
    let fixture = Fixture::new();

    let outcome = fixture.follow(&mut EditorProcess::Spawned(editor("exit 1")));

    assert_eq!(
        outcome,
        OpeningOutcome::Exited {
            status: Some("code 1".into()),
            during: None,
            log_tail: Vec::new(),
        }
    );
    assert_eq!(fixture.progress().steps()[0].state, StepState::Failed);
}

#[test]
fn a_snapshot_that_cannot_be_read_stops_the_follow_and_leaves_the_editor_running() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.files.dir()).unwrap();
    fs::write(fixture.files.current(), "{\"pid\":").unwrap();
    let mut followed = EditorProcess::Spawned(editor("sleep 30"));

    let outcome = fixture.follow(&mut followed);

    let EditorProcess::Spawned(mut child) = followed else {
        unreachable!("the editor was spawned");
    };
    assert!(child.try_wait().unwrap().is_none(), "the editor is left running");
    stop(&mut child);
    let OpeningOutcome::Unfollowable { reason } = outcome else {
        panic!("{outcome:?}");
    };
    assert!(reason.contains("startup snapshot cannot be read"), "{reason}");
}

#[test]
fn a_snapshot_another_editor_writes_is_not_followed_as_this_ones() {
    let fixture = Fixture::new();
    let child = editor("sleep 30");
    let report = fixture.report(child.id() + 1);
    report.record(step(StartupStep::Boot));
    let mut followed = EditorProcess::Spawned(child);

    let outcome = fixture.follow(&mut followed);

    let EditorProcess::Spawned(mut child) = followed else {
        unreachable!("the editor was spawned");
    };
    let pid = child.id();
    stop(&mut child);
    assert_eq!(
        outcome,
        OpeningOutcome::Unfollowable {
            reason: format!("another editor (process {}) is reporting for this project", pid + 1)
        }
    );
}

#[test]
fn a_cancelled_start_stops_the_editor_this_launcher_started() {
    let fixture = Fixture::new();
    let child = editor("sleep 30");
    let report = fixture.report(child.id());
    report.record(step(StartupStep::Import));
    fixture.stop.store(true, Ordering::Relaxed);
    let mut followed = EditorProcess::Spawned(child);

    let outcome = fixture.follow(&mut followed);

    let EditorProcess::Spawned(mut child) = followed else {
        unreachable!("the editor was spawned");
    };
    assert!(child.try_wait().unwrap().is_some(), "the editor still runs");
    assert_eq!(outcome, OpeningOutcome::Cancelled);
    let progress = fixture.progress();
    assert!(progress.exited);
    assert_eq!(progress.steps()[3].state, StepState::Cancelled);
}

/// An editor this launcher did not start is known by its lock, so its exit
/// is seen without a status, and stopping does not stop it.
#[test]
fn an_attached_editor_is_followed_by_its_lock_and_never_stopped() {
    let fixture = Fixture::new();
    let lock = EditorLock::acquire(fixture.project.path(), HostMode::Live).unwrap();
    let report = fixture.report(4242);
    report.record(step(StartupStep::Packages));
    fixture.stop.store(true, Ordering::Relaxed);

    let outcome = std::thread::scope(|scope| {
        let following = scope.spawn(|| fixture.follow(&mut EditorProcess::Attached));
        wait_for(&fixture, |progress| progress.snapshot.is_some());
        assert!(!following.is_finished(), "stopping must not end it");
        drop(lock);
        following.join().unwrap()
    });

    assert_eq!(
        outcome,
        OpeningOutcome::Exited {
            status: None,
            during: Some(StartupStep::Packages),
            log_tail: Vec::new(),
        }
    );
}

#[test]
fn a_snapshot_unreadable_for_a_while_is_reported_until_it_reads_again() {
    let fixture = Fixture::new();
    // A directory in the snapshot's place reads as an I/O error.
    fs::create_dir_all(fixture.files.current()).unwrap();
    let child = editor("sleep 30");
    let pid = child.id();
    let mut followed = EditorProcess::Spawned(child);

    let outcome = std::thread::scope(|scope| {
        let following = scope.spawn(|| fixture.follow(&mut followed));
        wait_for(&fixture, |progress| progress.read_error.is_some());
        fs::remove_dir(fixture.files.current()).unwrap();
        let report = fixture.report(pid);
        report.record(step(StartupStep::Boot));
        wait_for(&fixture, |progress| {
            progress.read_error.is_none() && progress.snapshot.is_some()
        });
        fixture.stop.store(true, Ordering::Relaxed);
        following.join().unwrap()
    });

    assert_eq!(outcome, OpeningOutcome::Cancelled);
}

#[cfg(unix)]
#[test]
fn an_editor_that_crashes_after_its_start_says_how() {
    let project = tempfile::tempdir().unwrap();
    let stop = AtomicBool::new(false);
    for (script, crash) in [
        ("sleep 0.1; kill -11 $$", Some("signal 11")),
        ("exit 4", Some("code 4")),
        ("exit 0", None),
    ] {
        let mut editor = EditorProcess::Spawned(editor(script));
        assert_eq!(
            wait_exit(project.path(), &mut editor, &stop).as_deref(),
            crash,
            "{script}"
        );
    }
}

#[test]
fn waiting_for_the_exit_stops_an_editor_this_launcher_started_and_waits_out_another() {
    let project = tempfile::tempdir().unwrap();
    let stop = AtomicBool::new(true);
    let mut spawned = EditorProcess::Spawned(editor("sleep 30"));
    assert_eq!(wait_exit(project.path(), &mut spawned, &stop), None);
    let EditorProcess::Spawned(mut child) = spawned else {
        unreachable!("the editor was spawned");
    };
    assert!(child.try_wait().unwrap().is_some());

    let lock = EditorLock::acquire(project.path(), HostMode::Headless).unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(lock);
    });
    assert_eq!(wait_exit(project.path(), &mut EditorProcess::Attached, &stop), None);
    release.join().unwrap();
    assert_eq!(find_editor(project.path()).unwrap(), None);
}

#[test]
fn the_log_tail_is_the_last_lines_this_launch_wrote() {
    let temp = tempfile::tempdir().unwrap();
    let log = temp.path().join("editor.log");
    assert!(log_tail(&log, 0, 20).is_empty(), "a missing log has none");

    fs::write(&log, "earlier\none\ntwo\nthree\n").unwrap();
    assert_eq!(log_tail(&log, 8, 20), ["one", "two", "three"]);
    assert_eq!(log_tail(&log, 8, 2), ["two", "three"]);
    assert_eq!(log_tail(&log, 0, 20), ["earlier", "one", "two", "three"]);
}

#[test]
fn a_long_log_is_read_from_its_end_from_a_whole_line() {
    let temp = tempfile::tempdir().unwrap();
    let log = temp.path().join("editor.log");
    let long = "x".repeat(100 * 1024);
    fs::write(&log, format!("{long}\nlast but one\nlast\n")).unwrap();

    assert_eq!(log_tail(&log, 0, 20), ["last but one", "last"]);
}
