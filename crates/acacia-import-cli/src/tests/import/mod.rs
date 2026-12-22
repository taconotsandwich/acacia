use super::*;
use acacia_asset::RuntimeRole;

#[test]
fn selected_import_role_sets_the_target_texture_format() {
    let editor = ImportTarget::for_role("linux", ImportRole::Editor).unwrap();
    let client = ImportTarget::for_role("linux", ImportRole::Client).unwrap();
    let server = ImportTarget::for_role("linux", ImportRole::Server).unwrap();

    assert_eq!(editor.texture_format(), acacia_asset::TextureFormatOverride::Original);
    assert_eq!(client.texture_format(), acacia_asset::TextureFormatOverride::Bc);
    assert_eq!(server.texture_format(), acacia_asset::TextureFormatOverride::Bc);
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
        ProjectImportService::open_with_worker(project.path(), RuntimeRole::Client, &target, Path::new(&worker))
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
        RuntimeRole::Client,
        &target,
        RegistryValidationMode::Strict,
        ImportPreparationControl {
            worker: Some(worker.into()),
            ..preparation_control(cache_retry, &Arc::default())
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

#[test]
fn a_path_names_the_file_it_imports_under_the_assets_folder() {
    let sources = asset_sources(&["assets/a/red.png".to_owned(), "assets/hero.gltf#Body".to_owned()]).unwrap();
    assert_eq!(sources, ["assets/a/red.png", "assets/hero.gltf"]);
    for path in [
        "red.png",
        "assets",
        "assets/",
        "assets/../acacia.toml",
        "assets/a/../../b",
        "/assets/red.png",
        "#assets/red.png",
    ] {
        let error = asset_sources(&[path.to_owned()]).unwrap_err();
        assert!(
            matches!(error, ImportCliError::AssetPathOutsideAssets { path: ref given } if given == path),
            "{path}: {error}"
        );
    }
}

/// A project whose one asset is a red image, imported by the fixture worker.
fn project_with_red_image() -> (tempfile::TempDir, ProjectImportService) {
    let project = tempfile::tempdir().expect("project tempdir");
    std::fs::write(
        project.path().join("acacia.toml"),
        concat!(
            "[project]\nname = \"paths-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n",
            "[engine.packages]\nenabled = [\"acacia-rendering\"]\n"
        ),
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
    let service =
        ProjectImportService::open_with_worker(project.path(), RuntimeRole::Client, &target, Path::new(&worker))
            .expect("open fixture import service");
    (project, service)
}

#[test]
fn imported_paths_answer_the_asset_of_each_in_order_and_a_forced_import_runs_again() {
    let (project, service) = project_with_red_image();
    let canceled = Arc::new(AtomicBool::new(false));
    let sources = vec!["assets/red.png".to_owned()];

    let first = import_sources(&service, &sources, false, &canceled).expect("import the image");
    let store = acacia_asset::ProjectImportStore::open(project.path()).expect("open import store");
    assert_eq!(
        first,
        [store
            .registry()
            .lookup_by_path("assets/red.png")
            .expect("the image is registered")
            .id()]
    );

    let second = import_sources(&service, &sources, true, &canceled).expect("import the image again");
    assert_eq!(second, first);
    service.shutdown().expect("shut the import service down");
}

#[test]
fn a_canceled_import_of_paths_ends_canceled() {
    let (_project, service) = project_with_red_image();
    let canceled = Arc::new(AtomicBool::new(true));
    let error = import_sources(&service, &["assets/red.png".to_owned()], false, &canceled).unwrap_err();
    assert!(matches!(error, ImportCliError::Canceled), "{error}");
    service.shutdown().expect("shut the import service down");
}

#[test]
fn an_import_of_a_missing_assets_folder_fails_before_it_opens_a_service() {
    let project = tempfile::tempdir().expect("project tempdir");
    let canceled = Arc::new(AtomicBool::new(false));
    let error = cmd_import_report(project.path(), "linux", ImportRole::Client, false, None, &canceled).unwrap_err();
    assert!(
        matches!(error, ImportCliError::MissingAssetsDirectory { .. }),
        "{error}"
    );
    let error = cmd_import_paths(
        project.path(),
        "linux",
        ImportRole::Client,
        &["assets/red.png".to_owned()],
        false,
        None,
        &canceled,
    )
    .unwrap_err();
    assert!(
        matches!(error, ImportCliError::MissingAssetsDirectory { .. }),
        "{error}"
    );
}
