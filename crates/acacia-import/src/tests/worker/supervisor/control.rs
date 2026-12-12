use super::*;
use crate::ImportPreparationControl;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    os::unix::fs::PermissionsExt,
    sync::atomic::{AtomicBool, Ordering},
};

fn initialization() -> WorkerInitialization {
    WorkerInitialization::new(
        ENGINE_IDENTITY,
        ImportTarget::default(),
        vec!["acacia-core".into(), PACKAGE_ID.into()],
        Vec::new(),
    )
    .unwrap()
}

#[test]
fn build_control_interrupts_a_worker_that_never_sends_hello() {
    let directory = tempfile::tempdir().unwrap();
    let executable = directory.path().join("stalled-worker");
    std::fs::write(
        &executable,
        "#!/bin/sh\nsleep 30 &\nprintf '%s' \"$!\" > \"$0.child\"\nprintf '%s' \"$$\" > \"$0.pid\"\nwait\n",
    )
    .unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
    for cancel in [false, true] {
        let marker = executable.with_extension("pid");
        let descendant = executable.with_extension("child");
        let _ = std::fs::remove_file(&marker);
        let _ = std::fs::remove_file(&descendant);
        let canceled = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&canceled);
        let started = marker.clone();
        let deadline = Instant::now() + Duration::from_secs(5);
        let trigger = std::thread::spawn(move || {
            if cancel {
                wait_for_file(&started);
                let requested = Instant::now();
                signal.store(true, Ordering::Release);
                requested
            } else {
                deadline
            }
        });
        let control = ImportPreparationControl {
            deadline: Some(deadline),
            canceled,
            worker: None,
            cache_retry: None,
        };
        let initialization = initialization();
        let result = WorkerSupervisor::start(
            &executable,
            &initialization,
            pool_config(1, Duration::from_secs(10), Duration::from_secs(10)),
            crate::worker::worker_request_hooks(&initialization),
            control,
        );
        let completed = Instant::now();
        let interrupted = trigger.join().unwrap();
        let cleanup_elapsed = completed.saturating_duration_since(interrupted);
        let error = match result {
            Err(WorkerStartupError::Process(error)) => error,
            _ => panic!("startup lost its build cancellation/deadline"),
        };
        assert_eq!(
            error.kind,
            if cancel {
                ProcessRunErrorKind::Canceled
            } else {
                ProcessRunErrorKind::Deadline
            }
        );
        assert!(error.cleanup_complete, "{error}");
        assert!(
            cleanup_elapsed < Duration::from_secs(2),
            "cleanup took {cleanup_elapsed:?}"
        );
        wait_for_process_exit(wait_for_pid(&marker));
        wait_for_process_exit(wait_for_pid(&descendant));
    }
}

#[test]
fn build_cancellation_interrupts_an_importer_ignoring_cooperative_cancel() {
    let directory = tempfile::tempdir().unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    let control = ImportPreparationControl {
        deadline: Some(Instant::now() + Duration::from_secs(30)),
        canceled: Arc::clone(&canceled),
        worker: None,
        cache_retry: None,
    };
    let registry = Arc::new(
        ImporterRegistry::start_worker_with_config(
            &fixture_worker_path(),
            &initialization(),
            pool_config(1, Duration::from_secs(10), Duration::from_secs(20)),
            control,
        )
        .unwrap(),
    );
    let request = probe_request(directory.path(), "ignored-cancel.supervisor", "block");
    let worker_registry = Arc::clone(&registry);
    let work = request.request.clone();
    let thread = std::thread::spawn(move || worker_registry.execute(IMPORTER_ID, &work, &mut ()));
    let pid = wait_for_pid(&request.source.with_extension("entered"));
    canceled.store(true, Ordering::Release);
    let failure = thread.join().unwrap().unwrap_err();
    assert_execution_failure(&failure, ImportFailureKind::Canceled, &request.request);
    let process = failure.into_process().unwrap();
    assert_eq!(process.kind, ProcessRunErrorKind::Canceled);
    assert!(process.cleanup_complete, "{process}");
    wait_for_process_exit(pid);
}

#[test]
fn importer_requests_share_the_original_build_deadline() {
    let directory = tempfile::tempdir().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let registry = ImporterRegistry::start_worker_with_config(
        &fixture_worker_path(),
        &initialization(),
        pool_config(1, Duration::from_secs(10), Duration::from_secs(20)),
        ImportPreparationControl {
            deadline: Some(deadline),
            canceled: Arc::new(AtomicBool::new(false)),
            worker: None,
            cache_retry: None,
        },
    )
    .unwrap();
    let first = probe_request(directory.path(), "first.supervisor", "success");
    let pid = execute_pid(&registry, &first.request);
    std::thread::sleep(
        deadline
            .saturating_duration_since(Instant::now())
            .saturating_sub(Duration::from_millis(200)),
    );
    let second = probe_request(directory.path(), "late.supervisor", "block");
    let started = Instant::now();
    let failure = registry.execute(IMPORTER_ID, &second.request, &mut ()).unwrap_err();
    assert_execution_failure(&failure, ImportFailureKind::TimedOut, &second.request);
    let process = failure.into_process().unwrap();
    assert_eq!(process.kind, ProcessRunErrorKind::Deadline);
    assert!(process.cleanup_complete, "{process}");
    assert!(started.elapsed() < Duration::from_secs(2));
    wait_for_process_exit(pid);
}

#[test]
fn cancellation_before_checkout_retires_the_already_started_worker() {
    let directory = tempfile::tempdir().unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    let registry = ImporterRegistry::start_worker_with_config(
        &fixture_worker_path(),
        &initialization(),
        pool_config(1, Duration::from_secs(10), Duration::from_secs(20)),
        ImportPreparationControl {
            deadline: None,
            canceled: Arc::clone(&canceled),
            worker: None,
            cache_retry: None,
        },
    )
    .unwrap();
    let first = probe_request(directory.path(), "first.supervisor", "success");
    let pid = execute_pid(&registry, &first.request);
    canceled.store(true, Ordering::Release);
    let second = probe_request(directory.path(), "canceled.supervisor", "success");
    let failure = registry.execute(IMPORTER_ID, &second.request, &mut ()).unwrap_err();
    let process = failure.into_process().unwrap();
    assert_eq!(process.kind, ProcessRunErrorKind::Canceled);
    assert!(process.cleanup_complete, "{process}");
    assert!(!second.source.with_extension("entered").exists());
    wait_for_process_exit(pid);
    let shutdown = registry.shutdown().unwrap_err();
    assert_eq!(shutdown.kind, ProcessRunErrorKind::Canceled);
    assert!(shutdown.cleanup_complete, "{shutdown}");
}
