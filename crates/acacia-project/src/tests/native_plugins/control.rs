use super::*;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

#[test]
fn importer_preparation_budget_precedes_project_access() {
    let project = tempfile::tempdir().unwrap();
    let absent = project.path().join("absent");
    for (cancel, deadline, kind) in [
        (true, None, ProcessRunErrorKind::Canceled),
        (false, Some(Instant::now()), ProcessRunErrorKind::Deadline),
    ] {
        let error = prepare_host_importer_artifacts(
            &absent,
            &importer_manifest(""),
            HostPluginRole::Client,
            deadline,
            &|| cancel,
        )
        .unwrap_err();
        let NativePluginError::Process(error) = error else {
            panic!("lost process budget");
        };
        assert_eq!(error.kind, kind);
        assert!(error.cleanup_complete);
        assert!(!absent.exists());
    }
}

#[test]
fn canceling_an_importer_compiler_keeps_the_published_artifact_and_releases_its_lock() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-importer");
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = true }");
    let artifacts = prepare_host_importer_artifacts(
        project.path(),
        &manifest,
        HostPluginRole::Client,
        None,
        &|| false,
    )
    .unwrap();
    let original = std::fs::read(&artifacts[0].path).unwrap();
    let script = project.path().join("plugins/sample/build.rs");
    let started = project.path().join("plugins/sample/compiler-started");
    std::fs::write(&script, r#"fn main() {
        std::fs::write(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("compiler-started"), "ready").unwrap();
        std::thread::sleep(std::time::Duration::from_secs(30));
    }"#).unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&canceled);
    let marker = started.clone();
    let cancel = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !marker.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        signal.store(true, Ordering::Release);
    });
    let result = prepare_host_importer_artifacts(
        project.path(),
        &manifest,
        HostPluginRole::Client,
        Some(Instant::now() + Duration::from_secs(20)),
        &|| canceled.load(Ordering::Acquire),
    );
    cancel.join().unwrap();
    assert!(started.exists(), "compiler did not start: {result:?}");
    let NativePluginError::Process(error) = result.unwrap_err() else {
        panic!("lost compiler cancellation");
    };
    assert_eq!(error.kind, ProcessRunErrorKind::Canceled);
    assert!(error.cleanup_complete, "{error}");
    assert_eq!(std::fs::read(&artifacts[0].path).unwrap(), original);
    std::fs::remove_file(script).unwrap();
    canceled.store(false, Ordering::Release);
    let retry = prepare_host_importer_artifacts(
        project.path(),
        &manifest,
        HostPluginRole::Client,
        Some(Instant::now() + Duration::from_secs(20)),
        &|| canceled.load(Ordering::Acquire),
    )
    .unwrap();
    assert_eq!(std::fs::read(&artifacts[0].path).unwrap(), original);
    assert_eq!(
        acacia_asset::hash_file(&retry[0].path).unwrap(),
        retry[0].library_sha256,
    );
}
