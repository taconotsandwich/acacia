use std::sync::{Arc, atomic::AtomicBool};

use super::*;
use acacia_asset::{FailedLoad, ImportTarget};
use acacia_import::{FailedLoadRetry, ProjectImportService};
use acacia_project::manifest::ImportCacheRetry;

/// The project setting that turns the stale cache retry off.
const RETRY_OFF: &str = "[assets]\nimport_cache_retry = \"off\"\n";

/// A failed load of an object no import published.
fn never_imported() -> FailedLoad {
    FailedLoad {
        asset_id: AssetId::from_stable_name("never-imported"),
        object_sha256: acacia_asset::hash_bytes(b"never imported"),
        message: "does not decode".to_string(),
    }
}

/// A project of no packages whose manifest ends with `assets`.
fn project_without_packages(assets: &str) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        format!("[project]\nname = \"import-cache-retry\"\n[engine.packages]\nenabled = []\n{assets}"),
    )
    .unwrap();
    project
}

/// The answer the build's import service gives a failed load of an object
/// no import published: `Off` when the service clears nothing, `Changed`
/// when it would.
fn failed_load_answer(import_cache_retry: Option<ImportCacheRetry>) -> FailedLoadRetry {
    let project = project_without_packages("");
    let mut ctx = BuildContext::new(
        project.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    ctx.import_cache_retry = import_cache_retry;
    let service = assets::project_import_service_with_worker(&ctx, Some(fixture_import_worker_path())).unwrap();
    answer_and_shut_down(&service)
}

fn answer_and_shut_down(service: &ProjectImportService) -> FailedLoadRetry {
    let answer = service.retry_failed_load(&never_imported()).unwrap();
    service.shutdown().unwrap();
    answer
}

#[test]
fn the_build_import_takes_the_import_cache_retry_it_names() {
    assert_eq!(failed_load_answer(Some(ImportCacheRetry::Off)), FailedLoadRetry::Off);
    assert_eq!(failed_load_answer(None), FailedLoadRetry::Changed);
}

/// The answer the service a standalone import opens gives a failed load of an
/// object no import published, for a project whose manifest ends with
/// `assets` and an import that names `cache_retry`.
fn standalone_failed_load_answer(assets: &str, cache_retry: Option<ImportCacheRetry>) -> FailedLoadRetry {
    let project = project_without_packages(assets);
    fixture_import_worker_path();
    let target = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    let service = open_import_service(project.path(), &target, cache_retry, &Arc::default()).unwrap();
    answer_and_shut_down(&service)
}

#[test]
fn a_cache_retry_a_standalone_import_names_reaches_its_import_service() {
    assert_eq!(
        standalone_failed_load_answer("", Some(ImportCacheRetry::Off)),
        FailedLoadRetry::Off
    );
}

#[test]
fn without_a_cache_retry_the_project_setting_decides_for_a_standalone_import() {
    assert_eq!(standalone_failed_load_answer(RETRY_OFF, None), FailedLoadRetry::Off);
    assert_eq!(
        standalone_failed_load_answer("", None),
        FailedLoadRetry::Changed,
        "a project that names no setting retries once"
    );
}

#[test]
fn a_cache_retry_a_standalone_import_names_overrides_the_project_setting() {
    assert_eq!(
        standalone_failed_load_answer(RETRY_OFF, Some(ImportCacheRetry::Once)),
        FailedLoadRetry::Changed
    );
}

#[test]
fn a_canceled_standalone_import_opens_no_service() {
    let project = project_without_packages("");
    fixture_import_worker_path();
    let target = ImportTarget::standard("linux", ImportRole::Client).unwrap();
    let canceled = Arc::new(AtomicBool::new(true));

    let opened = open_import_service(project.path(), &target, None, &canceled);

    assert!(opened.is_err(), "a canceled import opened its service");
}

#[test]
fn a_standalone_import_service_is_for_the_target_it_names() {
    let project = project_without_packages("");
    fixture_import_worker_path();
    for role in [ImportRole::Editor, ImportRole::Client, ImportRole::Server] {
        let target = ImportTarget::for_role("linux", role).unwrap();

        let service = open_import_service(project.path(), &target, None, &Arc::default()).unwrap();

        assert_eq!(service.target(), &target, "{role:?}");
        service.shutdown().unwrap();
    }
}
