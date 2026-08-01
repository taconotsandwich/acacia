use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use acacia_asset::{
    hash_file, AssetKey, ImportActionIdentity, ImportExecuteRequest, ImportPrimaryInput,
    ImportResult, ImportTarget, ImporterActionIdentity, ImporterImplementation, ImporterSettings,
};
use acacia_core::AssetId;
use acacia_import_protocol::{
    ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase,
    WorkerInitialization,
};

use crate::registry::ImporterRegistry;
use crate::worker::{WorkerPoolConfig, WorkerStartupError};

const IMPORTER_ID: &str = "test-supervisor-probe";
const PACKAGE_ID: &str = "acacia-test-import-supervisor-probe";
const ENGINE_IDENTITY: &str = "acacia-test-engine";

#[test]
fn request_timeout_retires_worker_and_next_request_uses_replacement() {
    let project = tempfile::tempdir().unwrap();
    let registry = Arc::new(probe_registry(pool_config(
        1,
        Duration::from_secs(5),
        Duration::from_secs(2),
    )));
    let stalled = probe_request(project.path(), "stalled.supervisor", "sleep:5000");
    let stalled_request = stalled.request.clone();
    let worker_registry = Arc::clone(&registry);
    let active = std::thread::spawn(move || worker_registry.execute(IMPORTER_ID, &stalled_request));
    let _stalled_pid = wait_for_pid(&stalled.source.with_extension("entered"));

    let failure = active.join().unwrap().unwrap_err();

    assert_execution_failure(&failure, ImportFailureKind::TimedOut, &stalled.request);
    #[cfg(unix)]
    wait_for_process_exit(_stalled_pid);
    let next = probe_request(project.path(), "next.supervisor", "success");
    execute_pid(&registry, &next.request);
}

#[test]
fn abort_is_attempted_once_and_next_request_uses_replacement() {
    let project = tempfile::tempdir().unwrap();
    let registry = probe_registry(pool_config(
        1,
        Duration::from_secs(5),
        Duration::from_secs(5),
    ));
    let abort = probe_request(project.path(), "abort.supervisor", "abort");

    let failure = registry.execute(IMPORTER_ID, &abort.request).unwrap_err();

    assert_execution_failure(
        &failure,
        ImportFailureKind::ImporterUnavailable,
        &abort.request,
    );
    assert_eq!(
        std::fs::read_to_string(abort.source.with_extension("attempts")).unwrap(),
        "attempt\n"
    );
    let next = probe_request(project.path(), "next.supervisor", "success");
    execute_pid(&registry, &next.request);
}

#[test]
fn max_workers_one_times_out_waiting_for_a_lease() {
    let project = tempfile::tempdir().unwrap();
    let registry = Arc::new(probe_registry(pool_config(
        1,
        Duration::from_millis(250),
        Duration::from_secs(10),
    )));
    let blocked = probe_request(project.path(), "blocked.supervisor", "block");
    let entered = blocked.source.with_extension("entered");
    let worker_registry = Arc::clone(&registry);
    let blocked_request = blocked.request.clone();
    let active = std::thread::spawn(move || worker_registry.execute(IMPORTER_ID, &blocked_request));
    wait_for_file(&entered);
    let waiting = probe_request(project.path(), "waiting.supervisor", "success");

    let waiting_result = registry.execute(IMPORTER_ID, &waiting.request);
    let active_result = active.join().unwrap();

    let failure = waiting_result.unwrap_err();
    assert_execution_failure(&failure, ImportFailureKind::TimedOut, &waiting.request);
    let active_failure = active_result.unwrap_err();
    assert_execution_failure(
        &active_failure,
        ImportFailureKind::TimedOut,
        &blocked.request,
    );
}

#[test]
fn max_workers_two_allows_a_second_request_while_one_worker_is_busy() {
    let project = tempfile::tempdir().unwrap();
    let registry = Arc::new(probe_registry(pool_config(
        2,
        Duration::from_secs(5),
        Duration::from_secs(10),
    )));
    let blocked = probe_request(project.path(), "blocked.supervisor", "block");
    let entered = blocked.source.with_extension("entered");
    let worker_registry = Arc::clone(&registry);
    let blocked_request = blocked.request.clone();
    let (finished_tx, finished_rx) = mpsc::sync_channel(1);
    let active = std::thread::spawn(move || {
        let result = worker_registry.execute(IMPORTER_ID, &blocked_request);
        finished_tx.send(()).unwrap();
        result
    });
    wait_for_file(&entered);
    let parallel = probe_request(project.path(), "parallel.supervisor", "success");

    let parallel_result = registry.execute(IMPORTER_ID, &parallel.request);
    let completed_early = finished_rx.try_recv();
    let active_result = active.join().unwrap();

    result_pid(&parallel_result.unwrap());
    assert_eq!(completed_early, Err(mpsc::TryRecvError::Empty));
    let active_failure = active_result.unwrap_err();
    assert_execution_failure(
        &active_failure,
        ImportFailureKind::TimedOut,
        &blocked.request,
    );
}

#[cfg(unix)]
#[test]
fn startup_timeout_kills_the_silent_process_tree() {
    use std::os::unix::fs::PermissionsExt;

    let project = tempfile::tempdir().unwrap();
    let executable = project.path().join("silent-worker");
    let pids_path = PathBuf::from(format!("{}.pids", executable.to_string_lossy()));
    std::fs::write(
        &executable,
        b"#!/bin/sh\npids=\"${0}.pids\"\ntemporary=\"${pids}.tmp\"\nsleep 30 &\nchild=$!\nprintf '%s %s\\n' \"$$\" \"$child\" > \"$temporary\"\nmv \"$temporary\" \"$pids\"\nwait \"$child\"\n",
    )
    .unwrap();
    let mut permissions = executable.metadata().unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&executable, permissions).unwrap();
    let initialization = acacia_import_protocol::WorkerInitialization::new(
        ENGINE_IDENTITY,
        ImportTarget::default(),
        vec!["acacia-core".to_string()],
        Vec::new(),
    )
    .unwrap();
    let config = WorkerPoolConfig::new(
        NonZeroUsize::MIN,
        Duration::from_secs(5),
        Duration::from_secs(1),
        Duration::from_secs(1),
        Duration::from_secs(1),
    )
    .unwrap();

    let failure =
        match ImporterRegistry::start_worker_with_config(&executable, &initialization, config) {
            Ok(_) => panic!("silent worker must exceed its startup deadline"),
            Err(failure) => failure,
        };

    assert!(matches!(failure, WorkerStartupError::TimedOut { .. }));
    wait_for_file(&pids_path);
    let pids = std::fs::read_to_string(pids_path)
        .unwrap()
        .split_whitespace()
        .map(|pid| pid.parse::<u32>().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(pids.len(), 2);
    for pid in pids {
        wait_for_process_exit(pid);
    }
}

struct ProbeRequest {
    request: ImportExecuteRequest,
    source: PathBuf,
}

fn probe_registry(config: WorkerPoolConfig) -> ImporterRegistry {
    let initialization = WorkerInitialization::new(
        ENGINE_IDENTITY,
        ImportTarget::default(),
        vec!["acacia-core".to_string(), PACKAGE_ID.to_string()],
        Vec::new(),
    )
    .expect("supervisor fixture initialization");
    ImporterRegistry::start_worker_with_config(&fixture_worker_path(), &initialization, config)
        .expect("start supervisor fixture worker")
}

fn pool_config(
    max_workers: usize,
    acquire_timeout: Duration,
    request_timeout: Duration,
) -> WorkerPoolConfig {
    WorkerPoolConfig::new(
        NonZeroUsize::new(max_workers).unwrap(),
        Duration::from_secs(5),
        acquire_timeout,
        request_timeout,
        Duration::from_secs(1),
    )
    .unwrap()
}

fn probe_request(project: &Path, source_name: &str, command: &str) -> ProbeRequest {
    let source = project.join(source_name);
    std::fs::write(&source, command).unwrap();
    let source_key = AssetKey::project(source_name).unwrap();
    let asset_id = AssetId::new();
    let primary =
        ImportPrimaryInput::new(asset_id, source_key, hash_file(&source).unwrap()).unwrap();
    let action_variant = match command {
        "success" | "abort" | "block" => command.to_string(),
        value => {
            let milliseconds = value.strip_prefix("sleep:").unwrap();
            format!("sleep-{milliseconds}-milliseconds")
        }
    };
    let importer = ImporterActionIdentity::new(
        IMPORTER_ID,
        "v1",
        action_variant,
        PACKAGE_ID,
        ENGINE_IDENTITY,
        ImporterImplementation::BuiltIn,
    )
    .unwrap();
    let identity = ImportActionIdentity::new(
        primary,
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        importer,
    )
    .unwrap();
    let output_dir = project.join(format!("objects-{asset_id}"));
    let request = ImportExecuteRequest::new(
        identity,
        source.to_string_lossy(),
        output_dir.to_string_lossy(),
        project.to_string_lossy(),
    )
    .unwrap();
    ProbeRequest { request, source }
}

fn execute_pid(registry: &ImporterRegistry, request: &ImportExecuteRequest) -> u32 {
    let result = registry.execute(IMPORTER_ID, request).unwrap();
    result_pid(&result)
}

fn result_pid(result: &ImportResult) -> u32 {
    assert_eq!(result.outputs.len(), 1);
    std::fs::read_to_string(&result.outputs[0].output_path)
        .unwrap()
        .parse()
        .unwrap()
}

fn wait_for_file(path: &Path) {
    let started = Instant::now();
    while !path.is_file() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "timed out waiting for `{}`",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn fixture_worker_path() -> PathBuf {
    let executable = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
        .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture worker");
    Path::new(&executable).to_path_buf()
}

fn wait_for_pid(path: &Path) -> u32 {
    wait_for_file(path);
    std::fs::read_to_string(path).unwrap().parse().unwrap()
}

fn assert_execution_failure(
    failure: &ImportFailure,
    kind: ImportFailureKind,
    request: &ImportExecuteRequest,
) {
    assert_eq!(failure.phase(), ImportFailurePhase::Execution);
    assert_eq!(failure.kind(), kind);
    assert_eq!(failure.target(), request.target());
    match failure.context() {
        ImportFailureContext::Action {
            source_path,
            action,
        } => {
            assert_eq!(source_path, request.source_path());
            assert_eq!(action.as_ref(), request.identity());
        }
        context => panic!("expected action failure context, received {context:?}"),
    }
}

#[cfg(unix)]
fn wait_for_process_exit(pid: u32) {
    let pid = i32::try_from(pid).unwrap();
    let started = Instant::now();
    loop {
        let result = unsafe { libc::kill(pid, 0) };
        if result == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "process {pid} survived containment termination"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
