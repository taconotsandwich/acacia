use super::*;
use acacia_editor_protocol::build::{BuildReport, BuildResultKind};
use acacia_process_supervisor::ProcessRunErrorKind;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

/// A project for the host's target with one native build step, which runs
/// `script` with the path of the returned marker as `$0`.
fn project(script: &str) -> (tempfile::TempDir, PathBuf) {
    let project = tempfile::tempdir().unwrap();
    let marker = project.path().join("started");
    std::fs::write(
        project.path().join("cancel-game.acaprj"),
        format!(
            "[project]\n\n\
             [engine.packages]\nenabled = ['acacia-platform-build', '{platform}']\n\n\
             [build.native.step]\nrun = ['/bin/sh', '-c', '{script}', '{marker}']\ntargets = ['{token}']\n\n\
             [build.native.step.outputs]\n{token} = ['libstep.a']\n",
            platform = acacia_engine_packages::host_platform_package_id(),
            marker = marker.display(),
            token = TargetPlatform::detect_host().package_token(),
        ),
    )
    .unwrap();
    (project, marker)
}

fn build(project: &Path, cancellation: Option<Arc<AtomicBool>>) -> (BuildReport, Result<BuildPaths, BuildError>) {
    build_project_report_outcome(
        project,
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
        RuntimeRole::Client,
        BuildOptions {
            import_worker: Some(fixture_import_worker_path()),
            cancellation,
            ..BuildOptions::default()
        },
    )
}

fn stage_ids(report: &BuildReport) -> Vec<&str> {
    report.stages.iter().map(|stage| stage.stage.as_str()).collect()
}

#[track_caller]
fn assert_canceled(error: BuildError) {
    let BuildError::Process(error) = error else {
        panic!("a canceled build lost its process error: {error:?}");
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Canceled);
    assert!(error.cleanup_complete, "{error}");
}

/// Runs `run` with a flag that is set once `marker` exists.
fn cancel_at<T: std::fmt::Debug>(marker: &Path, run: impl FnOnce(Arc<AtomicBool>) -> T) -> T {
    let canceled = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let watcher = std::thread::spawn({
        let (marker, canceled, finished) = (marker.to_path_buf(), Arc::clone(&canceled), Arc::clone(&finished));
        move || {
            while !marker.exists() && !finished.load(Ordering::Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            canceled.store(true, Ordering::Release);
        }
    });
    let result = run(canceled);
    finished.store(true, Ordering::Release);
    watcher.join().unwrap();
    assert!(marker.exists(), "the build never reached its native step: {result:?}");
    result
}

#[test]
fn a_build_canceled_before_it_starts_leaves_the_project_untouched() {
    let (project, _) = project("exit 0");
    let (report, outcome) = build(project.path(), Some(Arc::new(AtomicBool::new(true))));

    assert_canceled(outcome.unwrap_err());
    assert_eq!(report.result, BuildResultKind::Cancelled);
    assert_eq!(report.errors, Vec::<String>::new());
    assert_eq!(stage_ids(&report), Vec::<&str>::new());
    let entries: Vec<_> = std::fs::read_dir(project.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, ["cancel-game.acaprj"]);
}

#[test]
fn a_held_product_lock_is_waited_for_until_the_deadline_or_a_cancel() {
    let root = tempfile::tempdir().unwrap();
    let canceled = AtomicBool::new(false);
    let later = || Some(Instant::now() + Duration::from_secs(5));
    let first = lock_build(root.path(), later(), Some(&canceled)).unwrap();
    let soon = Some(Instant::now() + Duration::from_millis(40));
    let BuildError::Process(error) = lock_build(root.path(), soon, Some(&canceled)).unwrap_err() else {
        panic!("expected lock deadline");
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Deadline);
    canceled.store(true, Ordering::Release);
    assert_canceled(lock_build(root.path(), later(), Some(&canceled)).unwrap_err());
    drop(first);
    canceled.store(false, Ordering::Release);
    lock_build(root.path(), later(), Some(&canceled)).unwrap();
}

#[test]
fn a_build_waits_while_another_build_of_its_product_runs_and_a_cancel_ends_the_wait() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("lock-game.acaprj"),
        format!(
            "[project]\n[engine.packages]\nenabled = ['acacia-platform-build', '{}']\n",
            acacia_engine_packages::host_platform_package_id()
        ),
    )
    .unwrap();
    let host = TargetPlatform::detect_host();
    let context = BuildContext::new(project.path(), BuildProfile::Dev, host, RuntimeRole::Client, None).unwrap();
    let running = lock_build(context.paths.cache_dir(), None, None).unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    let waiting = std::thread::spawn({
        let (project, canceled) = (project.path().to_path_buf(), Arc::clone(&canceled));
        move || {
            let options = BuildOptions {
                cancellation: Some(canceled),
                ..BuildOptions::default()
            };
            build_project_report_outcome(&project, BuildProfile::Dev, host, RuntimeRole::Client, options)
        }
    });
    std::thread::sleep(Duration::from_millis(300));
    if waiting.is_finished() {
        let (report, _) = waiting.join().unwrap();
        panic!("the build did not wait: {:?} {:?}", report.result, report.errors);
    }

    canceled.store(true, Ordering::Release);
    let (report, outcome) = waiting.join().unwrap();
    assert_canceled(outcome.unwrap_err());
    assert_eq!(report.result, BuildResultKind::Cancelled);
    assert_eq!(stage_ids(&report), Vec::<&str>::new());
    assert!(!context.paths.data_dir().exists());
    drop(running);
}

#[cfg(unix)]
#[test]
fn a_build_canceled_while_a_step_runs_stops_the_step_and_the_build() {
    let (project, marker) = project("printf ready > \"$0\"; sleep 30 & wait");
    let (report, outcome) = cancel_at(&marker, |canceled| build(project.path(), Some(canceled)));

    assert_canceled(outcome.unwrap_err());
    assert_eq!(report.result, BuildResultKind::Cancelled);
    assert_eq!(report.errors, Vec::<String>::new());
    assert_eq!(stage_ids(&report).last(), Some(&"run_native_build_steps"));
    drop(acacia_asset::ProjectImportStore::acquire_write_fence(project.path()).unwrap());
}

#[cfg(unix)]
#[test]
fn a_canceled_test_player_build_stops_its_running_step() {
    let (project, marker) = project("printf ready > \"$0\"; sleep 30 & wait");
    let result = cancel_at(&marker, |canceled| {
        build_packaged_project_tests(
            project.path(),
            TestPlayerBuildOptions {
                target: TargetPlatform::detect_host(),
                profile: BuildProfile::Dev,
                options: BuildOptions {
                    import_worker: Some(fixture_import_worker_path()),
                    ..BuildOptions::default()
                },
            },
            &canceled,
            std::time::Instant::now() + std::time::Duration::from_secs(600),
        )
    });

    assert_canceled(result.unwrap_err());
}

#[cfg(unix)]
#[test]
fn a_failed_step_is_a_failure_with_and_without_an_unset_flag() {
    for cancellation in [None, Some(Arc::new(AtomicBool::new(false)))] {
        let (project, _) = project("echo native-fail >&2; exit 3");
        let (report, outcome) = build(project.path(), cancellation);

        let error = outcome.unwrap_err();
        assert!(
            matches!(error, BuildError::NativeBuild(_)),
            "unexpected error: {error:?}"
        );
        assert_eq!(report.result, BuildResultKind::Failed);
        assert_eq!(report.errors, [error.to_string()]);
        assert_eq!(stage_ids(&report).last(), Some(&"run_native_build_steps"));
    }
}

#[test]
fn a_cancel_that_leaves_processes_behind_is_reported_as_a_failure() {
    let mut error = acacia_process_supervisor::check_cancellation("compile", None, &|| true).unwrap_err();
    error.cleanup_complete = false;
    let message = error.to_string();
    let (report, _) = build_report_from_execution(
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        std::time::Duration::ZERO,
        BuildExecution {
            paths: Err(error.into()),
            stages: Vec::new(),
            bundle_size: None,
            warnings: Vec::new(),
        },
    );
    assert_eq!(report.result, BuildResultKind::Failed);
    assert_eq!(report.errors, [message]);
}
