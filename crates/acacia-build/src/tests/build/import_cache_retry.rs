use super::*;
use acacia_asset::FailedLoad;
use acacia_import::FailedLoadRetry;
use acacia_project::manifest::ImportCacheRetry;

/// The answer the build's import service gives a failed load of an object
/// no import published: `Off` when the service clears nothing, `Changed`
/// when it would.
fn failed_load_answer(import_cache_retry: Option<ImportCacheRetry>) -> FailedLoadRetry {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"import-cache-retry\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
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
    let answer = service
        .retry_failed_load(&FailedLoad {
            asset_id: AssetId::from_stable_name("never-imported"),
            object_sha256: acacia_asset::hash_bytes(b"never imported"),
            message: "does not decode".to_string(),
        })
        .unwrap();
    service.shutdown().unwrap();
    answer
}

#[test]
fn the_build_import_takes_the_import_cache_retry_it_names() {
    assert_eq!(failed_load_answer(Some(ImportCacheRetry::Off)), FailedLoadRetry::Off);
    assert_eq!(failed_load_answer(None), FailedLoadRetry::Changed);
}
