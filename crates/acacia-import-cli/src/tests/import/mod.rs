use super::*;

#[test]
fn selected_import_role_sets_target_and_host_plugin_policy() {
    let editor = ImportTarget::for_role("linux", ImportRole::Editor).unwrap();
    let client = ImportTarget::for_role("linux", ImportRole::Client).unwrap();
    let server = ImportTarget::for_role("linux", ImportRole::Server).unwrap();

    assert_eq!(editor.texture_format(), acacia_asset::TextureFormatOverride::Original);
    assert_eq!(client.texture_format(), acacia_asset::TextureFormatOverride::Bc);
    assert_eq!(server.texture_format(), acacia_asset::TextureFormatOverride::Bc);
    assert_eq!(host_plugin_role(editor.role()), HostPluginRole::Client);
    assert_eq!(host_plugin_role(client.role()), HostPluginRole::Client);
    assert_eq!(host_plugin_role(server.role()), HostPluginRole::Server);
}

#[test]
fn imports_assets_through_the_project_service() {
    let project = tempfile::tempdir().expect("project tempdir");
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"import-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"acacia-rendering\"]\n",
    )
    .expect("write project manifest");
    let assets = project.path().join("assets");
    std::fs::create_dir_all(&assets).expect("create assets");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-fbx/tests/fixtures/red_diffuse.png"),
        assets.join("red.png"),
    )
    .expect("copy image");
    let worker = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
        .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the exact fixture worker");
    let target = ImportTarget::standard("linux", ImportRole::Client).expect("test import target");
    let import_service =
        ProjectImportService::open_with_worker(project.path(), HostPluginRole::Client, &target, Path::new(&worker))
            .expect("open fixture import service");

    let (imported, report) = import_service.import_all_report().expect("import assets");
    assert_eq!(imported.len(), 1);
    assert_eq!(report.executed_count, 1);
    assert!(report.total_ms >= 0.0);

    let store = acacia_asset::ProjectImportStore::open(project.path()).expect("open import store");
    assert!(store.manifest(&target).is_some());
    assert!(store.registry().lookup_by_path("assets/red.png").is_some());
}

/// The project setting that turns the stale cache retry off.
const RETRY_OFF: &str = "[assets]\nimport_cache_retry = \"off\"\n";

/// Open the service an import of a project whose manifest ends with `assets`
/// runs with when the command names `cache_retry`, and answer what it does
/// with a load that failed: `Off` when it keeps its caches, `Changed` when it
/// would retry but nothing published the object.
fn retry_of_a_failed_load(assets: &str, cache_retry: Option<ImportCacheRetry>) -> acacia_import::FailedLoadRetry {
    let project = tempfile::tempdir().expect("project tempdir");
    std::fs::write(
        project.path().join("acacia.toml"),
        format!(
            "[project]\nname = \"retry-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n\
             [engine.packages]\nenabled = [\"acacia-rendering\"]\n\n{assets}"
        ),
    )
    .expect("write project manifest");
    std::fs::create_dir_all(project.path().join("assets")).expect("create assets");
    let worker = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
        .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the exact fixture worker");
    let target = ImportTarget::standard("linux", ImportRole::Client).expect("test import target");
    let import_service = ProjectImportService::open_with_registry_validation_mode(
        project.path(),
        HostPluginRole::Client,
        &target,
        RegistryValidationMode::Strict,
        ImportPreparationControl {
            worker: Some(worker.into()),
            ..preparation_control(cache_retry)
        },
    )
    .expect("open fixture import service");
    let failed = acacia_asset::FailedLoad {
        asset_id: acacia_core::AssetId::new(),
        object_sha256: acacia_asset::hash_bytes(b"written by an older engine"),
        message: "the output does not decode".to_owned(),
    };
    let retry = import_service
        .retry_failed_load(&failed)
        .expect("answer the failed load");
    import_service.shutdown().expect("shut the import service down");
    retry
}

#[test]
fn a_cache_retry_the_command_names_reaches_the_import_service() {
    assert_eq!(
        retry_of_a_failed_load("", Some(ImportCacheRetry::Off)),
        acacia_import::FailedLoadRetry::Off
    );
}

#[test]
fn without_a_cache_retry_the_project_setting_decides() {
    assert_eq!(
        retry_of_a_failed_load(RETRY_OFF, None),
        acacia_import::FailedLoadRetry::Off
    );
    assert_eq!(
        retry_of_a_failed_load("", None),
        acacia_import::FailedLoadRetry::Changed,
        "a project that names no setting retries once"
    );
}

#[test]
fn a_cache_retry_the_command_names_overrides_the_project_setting() {
    assert_eq!(
        retry_of_a_failed_load(RETRY_OFF, Some(ImportCacheRetry::Once)),
        acacia_import::FailedLoadRetry::Changed
    );
}
