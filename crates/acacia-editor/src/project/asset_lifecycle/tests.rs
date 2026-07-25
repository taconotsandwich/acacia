use super::*;
use acacia_asset::{AssetRegistry, ImportTarget, ProjectImportStore};

const EDITOR_DEPENDENCY_PACKAGE: &str = "acacia-test-import-editor-dependency";
const EDITOR_LIFECYCLE_PACKAGE: &str = "acacia-test-import-editor-lifecycle";

fn fixture_worker_service(project_root: &Path, packages: &[&str]) -> ProjectImportService {
    let executable = fixture_worker_executable();
    assert!(
        executable
            .metadata()
            .map(|metadata| metadata.is_file())
            .unwrap_or(false),
        "ACACIA_IMPORT_FIXTURE_WORKER_PATH must name an existing file"
    );
    let mut enabled_packages = std::collections::BTreeSet::from(["acacia-core".to_string()]);
    enabled_packages.extend(packages.iter().map(|package| (*package).to_string()));
    let initialization = acacia_import_protocol::WorkerInitialization::new(
        "test-engine",
        ImportTarget::default(),
        enabled_packages.into_iter().collect(),
        Vec::new(),
    )
    .expect("construct fixture worker initialization");
    acacia_import::start_project_import_service_fixture(
        project_root,
        &executable,
        &initialization,
        acacia_import::WorkerPoolConfig::default(),
    )
    .expect("start importer fixture worker")
}

fn write_bound_sources(project_dir: &Path, service: &ProjectImportService, sources: &[&str]) {
    let mut assets = AssetRegistry::new();
    for source in sources {
        service
            .register_imported_source(
                &mut assets,
                source,
                acacia_asset::asset_type_for_path(source),
            )
            .expect("register imported source");
    }
    let mut write = ProjectImportStore::begin_write(project_dir).expect("begin project import");
    *write.registry_mut() = assets;
    write.commit().expect("publish asset registry");
}

#[test]
fn dependency_index_includes_missing_inputs_and_every_owner() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    let project_root = project_dir
        .path()
        .canonicalize()
        .expect("canonicalize project temp dir");
    let assets_dir = project_root.join("assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    std::fs::write(assets_dir.join("first.watchmodel"), "first").expect("write first source");
    std::fs::write(assets_dir.join("second.watchmodel"), "second").expect("write second source");

    let service = fixture_worker_service(&project_root, &[EDITOR_DEPENDENCY_PACKAGE]);
    write_bound_sources(
        &project_root,
        &service,
        &["assets/first.watchmodel", "assets/second.watchmodel"],
    );

    let index = service.dependency_index().expect("build dependency index");

    assert_eq!(
        index.get("assets/shared.bin"),
        Some(&vec![
            "assets/first.watchmodel".to_string(),
            "assets/second.watchmodel".to_string(),
        ])
    );
    assert_eq!(
        index.get("assets/missing.claimed"),
        Some(&vec![
            "assets/first.watchmodel".to_string(),
            "assets/second.watchmodel".to_string(),
        ])
    );
}

fn write_manifest(project_dir: &Path, enabled_packages: &[&str]) {
    let packages = enabled_packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!("[engine.packages]\nenabled = [{packages}]\n"),
    )
    .expect("write project manifest");
}

#[test]
fn source_reconciliation_uses_project_catalog_and_direct_authored_types() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    write_manifest(project_dir.path(), &[]);
    let assets_dir = project_dir.path().join("assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    std::fs::write(
        assets_dir.join("SCENE.ACACIA"),
        "[node_file]\nid = \"11111111-1111-4111-8111-111111111111\"\nname = \"Scene\"\nformat_version = 1\n",
    )
    .expect("write node source");
    std::fs::write(assets_dir.join("theme.CSS"), "body {}").expect("write direct authored source");
    std::fs::write(assets_dir.join("music.WAV"), []).expect("write disabled-package source");
    std::fs::write(assets_dir.join("ignored.unknown"), []).expect("write unknown source");

    let service =
        project_import_service_for_project(project_dir.path()).expect("open project service");
    load_asset_registry(&service, project_dir.path()).expect("reconcile sources");
    let store = ProjectImportStore::open(project_dir.path()).expect("open project import store");
    let registry = store.registry();

    assert_eq!(
        registry
            .lookup_by_path("assets/SCENE.ACACIA")
            .map(|entry| entry.type_name()),
        Some("Node")
    );
    assert_eq!(
        registry
            .lookup_by_path("assets/theme.CSS")
            .map(|entry| entry.type_name()),
        Some("CSS")
    );
    assert!(registry.lookup_by_path("assets/music.WAV").is_none());
    assert!(registry.lookup_by_path("assets/ignored.unknown").is_none());
}

#[cfg(feature = "editor-package-acacia-audio")]
#[test]
fn project_importable_extensions_respect_enabled_packages() {
    let core_project = tempfile::tempdir().expect("create core project temp dir");
    write_manifest(core_project.path(), &[]);
    let core_service =
        project_import_service_for_project(core_project.path()).expect("open core service");
    let core_extensions =
        project_importable_extensions(&core_service).expect("resolve core catalog");
    assert!(core_extensions.contains(&"acacia".to_string()));
    assert!(!core_extensions.contains(&"wav".to_string()));

    let audio_project = tempfile::tempdir().expect("create audio project temp dir");
    write_manifest(audio_project.path(), &["acacia-audio"]);
    let audio_service =
        project_import_service_for_project(audio_project.path()).expect("open audio service");
    let audio_extensions =
        project_importable_extensions(&audio_service).expect("resolve audio catalog");
    assert!(audio_extensions.contains(&"wav".to_string()));
}

#[test]
fn full_lifecycle_scan_uses_one_supplied_worker_catalog_for_all_sources() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    let project_root = project_dir
        .path()
        .canonicalize()
        .expect("canonicalize project temp dir");
    write_manifest(&project_root, &[]);
    let assets_dir = project_root.join("assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    let sources = [
        assets_dir.join("first.lifecycletest"),
        assets_dir.join("second.lifecycletest"),
    ];
    for source in &sources {
        std::fs::write(source, source.to_string_lossy().as_bytes()).expect("write source");
    }

    let service = fixture_worker_service(&project_root, &[EDITOR_LIFECYCLE_PACKAGE]);
    let mut transaction = service.begin().expect("begin lifecycle imports");
    for source in &sources {
        transaction
            .import_file(source)
            .expect("import lifecycle source");
    }
    transaction.commit().expect("save imported state");

    std::fs::write(
        sources[0].with_extension("lifecycletest.sidecar"),
        "changed analysis input",
    )
    .expect("write lifecycle sidecar");
    let store = ProjectImportStore::open(&project_root).expect("open imported state");
    let entries =
        asset_entries_from_store(&service, &project_root, &store, AssetLifecycleScan::Full)
            .expect("run full lifecycle scan");

    assert_eq!(entries.len(), 2);
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry.path == "assets/first.lifecycletest")
            .expect("first lifecycle asset")
            .lifecycle_state,
        AssetLifecycleState::ImportStale
    );
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry.path == "assets/second.lifecycletest")
            .expect("second lifecycle asset")
            .lifecycle_state,
        AssetLifecycleState::Imported
    );
}
