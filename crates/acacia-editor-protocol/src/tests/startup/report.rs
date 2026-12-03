use std::fs::OpenOptions;

use crate::startup::snapshot::StartupVerdict;
use crate::startup::{StartupStep, unix_now_ms};

use super::*;

fn step(step: StartupStep, detail: &str) -> StartupEvent {
    StartupEvent::Step {
        step,
        detail: detail.into(),
    }
}

fn item(done: u64) -> StartupEvent {
    StartupEvent::Item {
        done,
        total: Some(5),
        label: format!("assets/{done}.png"),
    }
}

fn steps(snapshot: &StartupSnapshot) -> Vec<StartupStep> {
    snapshot.steps.iter().map(|record| record.step).collect()
}

#[test]
fn a_step_is_on_disk_when_record_returns() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path().join("startup"));
    let before = unix_now_ms();
    let report = StartupReport::to_dir(files.clone(), 7).unwrap();

    report.record(step(StartupStep::Boot, "Metal"));
    let snapshot = files.read_current().unwrap().unwrap();
    assert_eq!(snapshot.pid, 7);
    assert_eq!(steps(&snapshot), [StartupStep::Boot]);
    assert_eq!(snapshot.steps[0].detail, "Metal");
    assert!(snapshot.steps[0].started_ms >= before);

    report.record(step(StartupStep::Packages, ""));
    let snapshot = files.read_current().unwrap().unwrap();
    assert_eq!(steps(&snapshot), [StartupStep::Boot, StartupStep::Packages]);
    assert!(snapshot.steps[0].ended_ms.is_some());
    assert!(!files.current().with_extension("json.tmp").exists());
}

/// Items wait out the interval, and the last one before the report closes
/// is still written.
#[test]
fn the_last_item_is_written() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path());
    let report = StartupReport::to_dir(files.clone(), 1).unwrap();
    report.record(step(StartupStep::Import, ""));
    for done in 1..=5 {
        report.record(item(done));
    }
    drop(report);

    let snapshot = files.read_current().unwrap().unwrap();
    assert_eq!(snapshot.item.map(|item| item.done), Some(5));
}

#[test]
fn an_item_waits_out_the_interval_since_the_last_write() {
    let now = Instant::now();
    assert_eq!(item_wait(None, now, false), None);
    assert_eq!(item_wait(Some(now), now, false), Some(ITEM_INTERVAL));
    assert_eq!(
        item_wait(Some(now), now + Duration::from_millis(20), false),
        Some(Duration::from_millis(30))
    );
    assert_eq!(item_wait(Some(now), now + ITEM_INTERVAL, false), None);
    // A closing report writes its last item at once.
    assert_eq!(item_wait(Some(now), now, true), None);
}

#[test]
fn ready_keeps_the_start_as_the_last_one_and_ends_the_report() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path());
    let report = StartupReport::to_dir(files.clone(), 1).unwrap();
    report.record(step(StartupStep::Window, ""));
    assert!(files.read_last().unwrap().is_none());

    report.record(StartupEvent::Ready);
    report.record(StartupEvent::Failed { reason: "late".into() });
    let current = files.read_current().unwrap().unwrap();
    assert!(matches!(current.verdict, Some(StartupVerdict::Ready { .. })));
    assert_eq!(files.read_last().unwrap(), Some(current));
}

#[test]
fn a_failed_start_is_not_kept_as_the_last_one() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path());
    let report = StartupReport::to_dir(files.clone(), 1).unwrap();
    report.record(step(StartupStep::Project, ""));
    report.record(StartupEvent::Failed {
        reason: "missing world".into(),
    });
    report.record(StartupEvent::Ready);

    let current = files.read_current().unwrap().unwrap();
    assert!(matches!(
        current.verdict,
        Some(StartupVerdict::Failed { ref reason, .. }) if reason == "missing world"
    ));
    assert!(files.read_last().unwrap().is_none());
}

#[test]
fn the_report_holds_the_lock_while_it_lives_and_a_second_editor_cannot_take_it() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path());
    let report = StartupReport::to_dir(files.clone(), 1).unwrap();
    assert!(files.editor_running().unwrap());

    let second = StartupReport::to_dir(files.clone(), 2);
    assert_eq!(second.err().map(|error| error.kind()), Some(io::ErrorKind::WouldBlock));
    drop(report);
    assert!(!files.editor_running().unwrap());
}

/// A launcher probing at the moment the editor takes the lock only delays
/// it.
#[test]
fn a_probe_holding_the_lock_is_waited_out() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path());
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(files.lock())
        .unwrap();
    let probe = FileLock::try_lock_shared(file).unwrap();
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        drop(probe);
    });

    let report = StartupReport::to_dir(files.clone(), 1).unwrap();
    release.join().unwrap();
    assert!(files.editor_running().unwrap());
    drop(report);
}
