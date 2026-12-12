/// A service over `leaf.fmt`, `lone.fmt` and `root.fmt`, which reads the
/// leaf's object, with all three imported and committed in format `initial`.
fn stale_format_service(project_root: &Path, cache_retry: ImportCacheRetry) -> ProjectImportService {
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create asset directory");
    std::fs::write(asset_dir.join("leaf.fmt"), b"leaf").expect("write leaf");
    std::fs::write(asset_dir.join("lone.fmt"), b"lone").expect("write lone");
    std::fs::write(asset_dir.join("root.fmt"), b"root").expect("write root");
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        ImportTarget::default(),
        vec![
            "acacia-core".to_string(),
            crate::worker::test_importers::PACKAGE_STALE_FORMAT.to_string(),
        ],
        Vec::new(),
    )
    .expect("fixture initialization");
    let service = ProjectImportService::fixture_with_modes(
        project_root,
        &fixture_worker_path(),
        &initialization,
        WorkerPoolConfig::default(),
        RegistryValidationMode::Strict,
        cache_retry,
    )
    .expect("start project import service");
    service.import_all().expect("import in format initial");
    std::fs::remove_file(project_root.join("stale-format-runs")).expect("clear the run log");
    service
}

/// The published import of `name`: its asset, object digest and bytes.
fn published_object(project_root: &Path, name: &str) -> (AssetId, Sha256Digest, Vec<u8>) {
    let target = ImportTarget::default();
    let store = ProjectImportStore::open(project_root).expect("open import store");
    let id = store
        .registry()
        .lookup_by_path(&format!("assets/{name}"))
        .expect("registered source")
        .id();
    let digest = store
        .manifest(&target)
        .and_then(|manifest| manifest.output(id))
        .expect("published output")
        .object_sha256
        .clone();
    let path = store
        .output_path(&target, id)
        .expect("resolve published object")
        .expect("published object");
    (id, digest, std::fs::read(path).expect("read published object"))
}

fn failed_load(project_root: &Path, name: &str) -> acacia_asset::FailedLoad {
    let (asset_id, object_sha256, _) = published_object(project_root, name);
    acacia_asset::FailedLoad {
        asset_id,
        object_sha256,
        message: "compiled data does not decode".to_string(),
    }
}

fn head_generation(project_root: &Path) -> Option<Sha256Digest> {
    ProjectImportStore::open(project_root)
        .expect("open import store")
        .generation_sha256()
        .cloned()
}

#[test]
fn failed_load_imports_its_source_again_with_the_sources_depending_on_it() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project root");
    let service = stale_format_service(&project_root, ImportCacheRetry::Once);
    std::fs::write(project_root.join("stale-format"), b"changed").expect("switch format");
    let failed = failed_load(&project_root, "leaf.fmt");

    let crate::FailedLoadRetry::Reimported { outcomes } = service.retry_failed_load(&failed).expect("retry the load")
    else {
        panic!("the stale leaf is imported again");
    };

    let executed = outcomes
        .iter()
        .filter(|outcome| outcome.executed)
        .map(|outcome| outcome.source_path.as_str())
        .collect::<Vec<_>>();
    assert_eq!(executed, ["leaf.fmt", "root.fmt"]);
    assert_eq!(published_object(&project_root, "leaf.fmt").2, b"changed:leaf");
    assert_eq!(published_object(&project_root, "root.fmt").2, b"changed:root<changed:leaf");
    assert_eq!(published_object(&project_root, "lone.fmt").2, b"initial:lone");
    assert_eq!(
        service.retry_failed_load(&failed).expect("report the old object again"),
        crate::FailedLoadRetry::Changed
    );
    for name in ["leaf.fmt", "root.fmt"] {
        assert_eq!(
            service
                .retry_failed_load(&failed_load(&project_root, name))
                .expect("report a fresh object"),
            crate::FailedLoadRetry::AlreadyRetried,
            "{name} was imported from source"
        );
    }
    assert_eq!(
        std::fs::read_to_string(project_root.join("stale-format-runs")).expect("read the run log"),
        "leaf.fmt\nroot.fmt\n"
    );
}

#[test]
fn failed_load_of_an_object_imported_again_before_is_reported() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project root");
    let service = stale_format_service(&project_root, ImportCacheRetry::Once);
    let failed = failed_load(&project_root, "lone.fmt");

    assert!(matches!(
        service.retry_failed_load(&failed).expect("retry the load"),
        crate::FailedLoadRetry::Reimported { .. }
    ));
    assert_eq!(published_object(&project_root, "lone.fmt").1, failed.object_sha256);
    assert_eq!(
        service.retry_failed_load(&failed).expect("report the same object again"),
        crate::FailedLoadRetry::AlreadyRetried
    );
    assert_eq!(
        std::fs::read_to_string(project_root.join("stale-format-runs")).expect("read the run log"),
        "lone.fmt\n"
    );
}

#[test]
fn failed_load_with_retry_off_clears_nothing() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project root");
    let service = stale_format_service(&project_root, ImportCacheRetry::Off);
    std::fs::write(project_root.join("stale-format"), b"changed").expect("switch format");
    let failed = failed_load(&project_root, "leaf.fmt");
    let generation = head_generation(&project_root);

    assert_eq!(
        service.retry_failed_load(&failed).expect("report the load"),
        crate::FailedLoadRetry::Off
    );
    assert_eq!(head_generation(&project_root), generation);
    assert!(!project_root.join("stale-format-runs").exists());
}

#[test]
fn failed_load_whose_import_fails_reports_the_load_as_its_first_attempt() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project root");
    let service = stale_format_service(&project_root, ImportCacheRetry::Once);
    let failed = failed_load(&project_root, "leaf.fmt");
    let generation = head_generation(&project_root);
    std::fs::write(project_root.join("assets/leaf.fmt"), b"leaf broken").expect("break leaf");

    let error = service.retry_failed_load(&failed).expect_err("the broken leaf fails");

    assert!(error.message().contains("leaf.fmt is broken"));
    let first = error.first_attempt().expect("the load is the first attempt");
    assert_eq!(first.phase(), ImportFailurePhase::Evaluation);
    assert_eq!(first.kind(), ImportFailureKind::InvalidOutput);
    assert!(first.message().contains("compiled data does not decode"));
    assert_eq!(head_generation(&project_root), generation);
    assert_eq!(
        service.retry_failed_load(&failed).expect("report the same object again"),
        crate::FailedLoadRetry::AlreadyRetried
    );
}
