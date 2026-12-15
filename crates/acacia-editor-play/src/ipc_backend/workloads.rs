use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

use acacia_inspection::{InspectionRequest, InspectionUnavailable, PlaySessionId};

use super::IpcPlayBackend;
use crate::PlayModeBackend;

#[derive(Clone, Copy)]
pub enum Case {
    Cancellation,
    DescendantDeadline,
    BlockedWrite,
    CrashedDescendant,
    InspectionDeadline,
    SnapshotDeadline,
}

const SCRIPTS: [(&str, &str); 4] = [
    ("answer-hang.sh", "#!/bin/sh\nread request\nexec sleep 30\n"),
    ("descendant-hang.sh", "#!/bin/sh\nsleep 30 &\nread request\nwait\n"),
    ("blocked-write.sh", "#!/bin/sh\nexec sleep 30\n"),
    ("crashed-descendant.sh", "#!/bin/sh\nsleep 30 &\nread request\nexit 7\n"),
];

/// Failure preparing the shell scripts and manifest for an IPC workload.
#[derive(Debug, thiserror::Error)]
pub enum WorkloadPrepareError {
    #[error("failed to create IPC workload directory {}: {source}", .path.display())]
    CreateDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to write IPC workload file {}: {source}", .path.display())]
    WriteFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub fn prepare(destination: &Path) -> Result<(), WorkloadPrepareError> {
    fs::create_dir_all(destination).map_err(|source| WorkloadPrepareError::CreateDir {
        path: destination.to_path_buf(),
        source,
    })?;
    for (name, script) in SCRIPTS {
        let path = destination.join(name);
        fs::write(&path, script).map_err(|source| WorkloadPrepareError::WriteFile { path, source })?;
    }
    let manifest = destination.join("manifest.json");
    fs::write(&manifest, serde_json::to_vec(&SCRIPTS).unwrap())
        .map_err(|source| WorkloadPrepareError::WriteFile { path: manifest, source })
}

fn command(destination: &Path, name: &str) -> Command {
    let recorded: Vec<(String, String)> =
        serde_json::from_slice(&fs::read(destination.join("manifest.json")).expect("prepared IPC scripts manifest"))
            .expect("decode prepared IPC scripts manifest");
    assert_eq!(recorded, SCRIPTS.map(|(name, text)| (name.to_owned(), text.to_owned())));
    let expected = SCRIPTS.iter().find(|(candidate, _)| *candidate == name).unwrap().1;
    let script = destination.join(name);
    assert_eq!(fs::read_to_string(&script).expect("prepared IPC script"), expected);
    let mut command = Command::new("/bin/sh");
    command.arg(script);
    command
}

fn measure<T>(timed: bool, operation: impl FnOnce() -> T) -> (T, Duration) {
    let started = timed.then(Instant::now);
    let result = operation();
    (result, started.map_or(Duration::ZERO, |started| started.elapsed()))
}

fn execute(destination: &Path, case: Case, timed: bool) -> Duration {
    let (script, timeout) = match case {
        Case::Cancellation => ("answer-hang.sh", Duration::from_secs(20)),
        Case::DescendantDeadline => ("descendant-hang.sh", Duration::from_millis(150)),
        Case::BlockedWrite => ("blocked-write.sh", Duration::from_millis(150)),
        Case::CrashedDescendant => ("crashed-descendant.sh", Duration::from_secs(20)),
        Case::InspectionDeadline | Case::SnapshotDeadline => ("answer-hang.sh", Duration::from_millis(200)),
    };
    let mut child = command(destination, script);
    let mut backend = IpcPlayBackend::spawn_command(&mut child, timeout).unwrap();
    match case {
        Case::Cancellation => {
            let canceled = Arc::new(AtomicBool::new(false));
            backend.set_cancellation(Arc::clone(&canceled));
            let trigger = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                canceled.store(true, Ordering::Release);
            });
            let (failure, elapsed) = measure(timed, || backend.step(1).unwrap_err());
            trigger.join().unwrap();
            assert!(failure.to_string().contains("canceled"), "{failure}");
            assert!(!backend.shutdown().unwrap().unwrap().success());
            elapsed
        }
        Case::DescendantDeadline => {
            let (failure, elapsed) = measure(timed, || backend.snapshot().unwrap_err());
            assert!(
                failure.to_string().contains("did not answer within 150 ms"),
                "{failure}"
            );
            assert!(!failure.to_string().contains("cleanup failed"), "{failure}");
            assert!(!backend.shutdown().unwrap().unwrap().success());
            elapsed
        }
        Case::BlockedWrite => {
            let value = "x".repeat(1024 * 1024);
            let (failure, elapsed) = measure(timed, || backend.send_command("Game", "field", &value).unwrap_err());
            assert!(failure.to_string().contains("did not answer"), "{failure}");
            assert!(!failure.to_string().contains("cleanup failed"), "{failure}");
            backend.shutdown().unwrap();
            elapsed
        }
        Case::CrashedDescendant => {
            let (failure, elapsed) = measure(timed, || backend.snapshot().unwrap_err());
            assert!(failure.to_string().contains("exited with status 7"), "{failure}");
            assert!(!failure.to_string().contains("cleanup failed"), "{failure}");
            assert_eq!(backend.shutdown().unwrap().unwrap().code(), Some(7));
            elapsed
        }
        Case::InspectionDeadline => {
            let request = InspectionRequest {
                session: PlaySessionId::fresh(),
                domain: "fixture".to_owned(),
                query: vec![0xff, b'\n'],
            };
            let (reply, elapsed) = measure(timed, || backend.inspect(request));
            let Err(InspectionUnavailable::SessionEnded { detail }) = reply else {
                panic!("the request must end with the session, got {reply:?}");
            };
            assert!(
                detail.contains("did not answer within 200 ms"),
                "the answer must name the deadline, got {detail}"
            );
            elapsed
        }
        Case::SnapshotDeadline => {
            let (error, elapsed) = measure(timed, || {
                backend
                    .snapshot()
                    .expect_err("an answer that never comes must fail the call")
            });
            let message = error.to_string();
            assert!(
                message.contains("did not answer within 200 ms"),
                "the failure must name the deadline, got {message}"
            );
            assert!(
                message.contains("killed by a signal"),
                "the failure must say the hung child was killed, got {message}"
            );
            assert_eq!(
                backend
                    .snapshot()
                    .expect_err("a retired channel must refuse")
                    .to_string(),
                message,
                "later calls must repeat the failure without touching the pipes"
            );
            let status = backend
                .shutdown()
                .expect("child cleanup must succeed")
                .expect("the hung child must already have been reaped");
            assert!(
                status.code().is_none(),
                "the hung child must have been killed rather than left to exit, got {status}"
            );
            elapsed
        }
    }
}

pub fn run(destination: &Path, case: Case, timed: bool) -> Duration {
    let destination = destination.to_path_buf();
    let (completed, completion) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _ = completed.send(execute(&destination, case, timed));
    });
    let elapsed = completion
        .recv_timeout(Duration::from_secs(60))
        .expect("IPC workload hang watchdog expired");
    worker.join().expect("IPC workload thread");
    elapsed
}

#[cfg(test)]
pub(crate) fn check(case: Case) {
    let fixture = tempfile::tempdir().unwrap();
    prepare(fixture.path()).unwrap();
    let started = Instant::now();
    run(fixture.path(), case, false);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "IPC cancellation and cleanup must finish before the 20 s request timeout or 30 s child exit"
    );
}
