use super::*;
use acacia_dylib::importer_dependencies::validate_editor_plugin_dependencies;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[test]
fn host_artifact_budget_precedes_project_access() {
    let project = tempfile::tempdir().unwrap();
    let absent = project.path().join("absent");
    write_importer_plugin(project.path(), "sample", "sample-plugin");
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = false, editor = true }");
    let plugin = resolve_native_plugins(project.path(), &manifest, None, &|| false)
        .unwrap()
        .remove(0)
        .declared;
    for (cancel, deadline, kind) in [
        (true, None, ProcessRunErrorKind::Canceled),
        (false, Some(Instant::now()), ProcessRunErrorKind::Deadline),
    ] {
        let error = host_artifact::build_host_artifact(
            &absent,
            plugin.clone(),
            TARGET_TRIPLE,
            RuntimeRole::Client,
            validate_editor_plugin_dependencies,
            deadline,
            &|| cancel,
        )
        .unwrap_err();
        let NativePluginError::Process(error) = error else {
            panic!("lost process budget: {error}");
        };
        assert_eq!(error.kind, kind);
        assert!(error.cleanup_complete);
        assert!(!absent.exists());
    }
}

#[test]
fn canceling_a_host_plugin_compiler_keeps_the_published_artifact_and_releases_its_lock() {
    let project = tempfile::tempdir().unwrap();
    write_importer_plugin(project.path(), "sample", "sample-plugin");
    let manifest = importer_manifest("sample = { path = \"plugins/sample\", importers = false, editor = true }");
    let plugin = resolve_native_plugins(project.path(), &manifest, None, &|| false)
        .unwrap()
        .remove(0)
        .declared;
    let artifact = host_artifact::build_host_artifact(
        project.path(),
        plugin.clone(),
        TARGET_TRIPLE,
        RuntimeRole::Client,
        validate_editor_plugin_dependencies,
        None,
        &|| false,
    )
    .unwrap();
    let original = std::fs::read(&artifact.path).unwrap();
    let script = project.path().join("plugins/sample/build.rs");
    let started = project.path().join("plugins/sample/compiler-started");
    std::fs::write(
        &script,
        r#"fn main() {
        std::fs::write(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("compiler-started"), "ready").unwrap();
        std::thread::sleep(std::time::Duration::from_secs(30));
    }"#,
    )
    .unwrap();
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
    let result = host_artifact::build_host_artifact(
        project.path(),
        plugin.clone(),
        TARGET_TRIPLE,
        RuntimeRole::Client,
        validate_editor_plugin_dependencies,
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
    assert_eq!(std::fs::read(&artifact.path).unwrap(), original);
    std::fs::remove_file(script).unwrap();
    canceled.store(false, Ordering::Release);
    let retry = host_artifact::build_host_artifact(
        project.path(),
        plugin,
        TARGET_TRIPLE,
        RuntimeRole::Client,
        validate_editor_plugin_dependencies,
        Some(Instant::now() + Duration::from_secs(20)),
        &|| canceled.load(Ordering::Acquire),
    )
    .unwrap();
    assert_eq!(std::fs::read(&retry.path).unwrap(), original);
    assert_eq!(
        acacia_asset::hash_file(&retry.path).unwrap(),
        retry.library_sha256,
    );
}
