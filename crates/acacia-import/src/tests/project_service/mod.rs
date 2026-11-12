use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use acacia_asset::{AssetRegistry, ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailureKind, ImportFailurePhase, WorkerInitialization};

use super::ProjectImportService;
use crate::project_catalog::HostPluginRole;
use crate::test_support::fixture_worker_path;
use crate::worker::WorkerPoolConfig;
use crate::{
    ImportBatchActionCompletion, ImportBatchCancellation, ImportBatchCompletion,
    ImportBatchProgress, ImportOptions, RegistryValidationMode,
};

#[test]
fn concurrent_service_clones_publish_complete_persistent_generations() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project
        .path()
        .canonicalize()
        .expect("canonical project root");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create asset directory");
    let first_source = asset_dir.join("first.txt");
    let second_source = asset_dir.join("second.txt");
    std::fs::write(&first_source, b"first").expect("write first source");
    std::fs::write(&second_source, b"second").expect("write second source");

    let target = ImportTarget::default();
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        target.clone(),
        vec!["acacia-core".to_string()],
        Vec::new(),
    )
    .expect("fixture initialization");
    let service = ProjectImportService::fixture(
        &project_root,
        &fixture_worker_path(),
        &initialization,
        WorkerPoolConfig::default(),
    )
    .expect("start project import service");

    let barrier = Arc::new(Barrier::new(3));
    let first = spawn_import(service.clone(), first_source, Arc::clone(&barrier));
    let second = spawn_import(service.clone(), second_source, Arc::clone(&barrier));
    barrier.wait();
    let first_id = first.join().expect("first import thread");
    let second_id = second.join().expect("second import thread");

    let snapshot = ProjectImportStore::open(&project_root).expect("open committed import store");
    assert_eq!(
        snapshot
            .registry()
            .lookup_by_path("assets/first.txt")
            .map(|entry| entry.id()),
        Some(first_id)
    );
    assert_eq!(
        snapshot
            .registry()
            .lookup_by_path("assets/second.txt")
            .map(|entry| entry.id()),
        Some(second_id)
    );
    let manifest = snapshot
        .manifest(&target)
        .expect("committed target manifest");
    assert!(manifest.output(first_id).is_some());
    assert!(manifest.output(second_id).is_some());

    let transaction = service
        .begin()
        .expect("writer lease released after imports");
    assert!(transaction.output_path(first_id).unwrap().is_some());
    assert!(transaction.output_path(second_id).unwrap().is_some());
}

#[test]
fn pipeline_validation_mode_controls_unbound_importer_bindings() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project
        .path()
        .canonicalize()
        .expect("canonical project root");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create asset directory");
    std::fs::write(asset_dir.join("hero.png"), b"disabled importer source")
        .expect("write disabled importer source");
    let mut write = ProjectImportStore::begin_write(&project_root).expect("begin import store");
    *write.registry_mut() = AssetRegistry::from_toml(
        r#"schema = 1

[[assets]]
id = "11111111-2222-4333-8444-555555555555"
path = "assets/hero.png"
key = "project://assets/hero.png"
type_name = "acacia.image.texture"

[assets.importer]
importer_id = "image"

[assets.importer.settings]
"#,
    )
    .expect("parse disabled importer registry");
    write.commit().expect("commit disabled importer binding");

    let target = ImportTarget::default();
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        target,
        vec!["acacia-core".to_string()],
        Vec::new(),
    )
    .expect("fixture initialization");
    let strict = ProjectImportService::fixture(
        &project_root,
        &fixture_worker_path(),
        &initialization,
        WorkerPoolConfig::default(),
    )
    .expect("start strict import service");
    assert_eq!(
        strict.import_all().unwrap_err().kind(),
        ImportFailureKind::StoreRejected
    );
    drop(strict);

    let tolerant = ProjectImportService::fixture_with_registry_validation_mode(
        &project_root,
        &fixture_worker_path(),
        &initialization,
        WorkerPoolConfig::default(),
        RegistryValidationMode::TolerateUnbound,
    )
    .expect("start tolerant import service");
    assert!(tolerant.import_all().unwrap().is_empty());
    assert_eq!(
        tolerant.skipped_unbound_asset_paths().unwrap(),
        ["assets/hero.png"]
    );
}

#[test]
fn failed_catalog_reload_blocks_execution_until_explicit_recovery() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project
        .path()
        .canonicalize()
        .expect("canonical project root");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create asset directory");
    let source = asset_dir.join("reload.txt");
    std::fs::write(&source, b"before").expect("write source");
    write_project_manifest(&project_root, &[]);

    let target = ImportTarget::default();
    let service = ProjectImportService::open_with_worker(
        &project_root,
        HostPluginRole::Client,
        &target,
        &fixture_worker_path(),
    )
    .expect("start manifest-backed import service");
    let first = service.import_file(&source).expect("initial import");
    assert_eq!(
        std::fs::read(&first.artifacts[0].output_path).unwrap(),
        b"before"
    );

    std::fs::write(&source, b"after").expect("modify source");
    std::fs::write(project_root.join("acacia.toml"), "[project").expect("corrupt project manifest");
    let reload_failure = service.reload_importers().unwrap_err();
    assert_eq!(
        reload_failure.kind(),
        acacia_import_protocol::ImportFailureKind::InvalidInput
    );
    let blocked = service.import_file(&source).unwrap_err();
    assert_eq!(
        blocked.kind(),
        acacia_import_protocol::ImportFailureKind::InvalidInput
    );
    assert_eq!(
        ProjectImportStore::open(&project_root)
            .unwrap()
            .read_output(&target, first.asset_id)
            .unwrap()
            .unwrap(),
        b"before"
    );

    write_project_manifest(&project_root, &[]);
    service
        .reload_importers()
        .expect("recover importer catalog");
    let recovered = service.import_file(&source).expect("import after recovery");
    assert!(recovered.executed);
    assert_eq!(
        std::fs::read(&recovered.artifacts[0].output_path).unwrap(),
        b"after"
    );
}

#[test]
fn reload_rejects_a_catalog_that_invalidates_the_persisted_registry() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project
        .path()
        .canonicalize()
        .expect("canonical project root");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create asset directory");
    let source = asset_dir.join("image.png");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-fbx/tests/fixtures/red_diffuse.png"),
        &source,
    )
    .expect("copy image fixture");
    write_project_manifest(&project_root, &["acacia-rendering"]);

    let target = ImportTarget::default();
    let service = ProjectImportService::open_with_worker(
        &project_root,
        HostPluginRole::Client,
        &target,
        &fixture_worker_path(),
    )
    .expect("start manifest-backed import service");
    service.import_file(&source).expect("import image");

    write_project_manifest(&project_root, &[]);
    let failure = service.reload_importers().unwrap_err();
    assert_eq!(
        failure.kind(),
        acacia_import_protocol::ImportFailureKind::StoreRejected
    );
    assert_eq!(
        service.import_file(&source).unwrap_err().kind(),
        acacia_import_protocol::ImportFailureKind::StoreRejected
    );

    write_project_manifest(&project_root, &["acacia-rendering"]);
    service.reload_importers().expect("restore image catalog");
}

#[test]
fn dependency_query_reads_only_the_published_registry() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project
        .path()
        .canonicalize()
        .expect("canonical project root");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create asset directory");
    std::fs::write(asset_dir.join("query-only.txt"), b"source").expect("write source");

    let target = ImportTarget::default();
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        target,
        vec!["acacia-core".to_string()],
        Vec::new(),
    )
    .expect("fixture initialization");
    let service = ProjectImportService::fixture(
        &project_root,
        &fixture_worker_path(),
        &initialization,
        WorkerPoolConfig::default(),
    )
    .expect("start project import service");

    assert!(
        service
            .dependency_index()
            .expect("read published dependency index")
            .is_empty()
    );

    let snapshot = ProjectImportStore::open(&project_root).expect("open import store");
    assert!(snapshot.generation_sha256().is_none());
    assert!(
        snapshot
            .registry()
            .lookup_by_path("assets/query-only.txt")
            .is_none()
    );
}

#[test]
fn generation_activation_switches_exact_head_without_importing_changed_source() {
    let fixture = ActivationFixture::new();
    let (asset_id, first_generation) = fixture.import_bytes(b"first");
    let (_, second_generation) = fixture.import_bytes(b"second");

    assert_eq!(
        ProjectImportStore::open(&fixture.project_root)
            .unwrap()
            .generation_sha256(),
        Some(&second_generation)
    );
    let activation = fixture
        .service
        .prepare_generation_activation(&second_generation, &first_generation)
        .expect("prepare exact generation activation");
    let head_path = activation.head_path();
    assert_eq!(
        activation.commit().expect("activate first generation"),
        first_generation
    );

    let snapshot =
        ProjectImportStore::open(&fixture.project_root).expect("open activated generation");
    assert_eq!(snapshot.head_path(), head_path);
    assert_eq!(snapshot.generation_sha256(), Some(&first_generation));
    assert_eq!(
        snapshot
            .read_output(&fixture.target, asset_id)
            .expect("read activated output")
            .expect("activated output exists"),
        b"first"
    );
    assert_eq!(std::fs::read(&fixture.source).unwrap(), b"second");
}

#[test]
fn generation_activation_rejects_advanced_head_without_changing_it() {
    let fixture = ActivationFixture::new();
    let (_, first_generation) = fixture.import_bytes(b"first");
    let (_, current_generation) = fixture.import_bytes(b"current");

    let failure = match fixture
        .service
        .prepare_generation_activation(&first_generation, &first_generation)
    {
        Ok(_) => panic!("advanced HEAD must reject activation"),
        Err(failure) => failure,
    };

    assert_eq!(failure.phase(), ImportFailurePhase::Publication);
    assert_eq!(failure.kind(), ImportFailureKind::StoreRejected);
    assert_eq!(
        ProjectImportStore::open(&fixture.project_root)
            .unwrap()
            .generation_sha256(),
        Some(&current_generation)
    );
}

#[test]
fn generation_activation_rejects_catalog_incompatible_candidate_without_changing_head() {
    let fixture = ActivationFixture::new();
    let (_, current_generation) = fixture.import_bytes(b"current");
    let current = ProjectImportStore::open(&fixture.project_root).expect("open current generation");
    let compatible_registry = current.registry().clone();
    let registry_source = compatible_registry.to_toml().expect("serialize registry");
    let importer_id = compatible_registry
        .lookup_by_path("assets/activation.txt")
        .and_then(|entry| entry.importer())
        .map(|binding| binding.importer_id())
        .expect("fixture source has an importer binding");
    let incompatible_source = registry_source.replacen(
        &format!("importer_id = \"{importer_id}\""),
        "importer_id = \"missing\"",
        1,
    );
    assert_ne!(incompatible_source, registry_source);
    let incompatible_registry =
        AssetRegistry::from_toml(&incompatible_source).expect("parse incompatible registry");

    let mut write =
        ProjectImportStore::begin_write(&fixture.project_root).expect("begin incompatible write");
    *write.registry_mut() = incompatible_registry;
    let incompatible = write.commit().expect("publish incompatible candidate");
    let incompatible_generation = incompatible
        .generation_sha256()
        .cloned()
        .expect("candidate generation digest");

    let mut restore =
        ProjectImportStore::begin_write(&fixture.project_root).expect("begin current restore");
    *restore.registry_mut() = compatible_registry;
    let restored = restore
        .commit()
        .expect("restore compatible current generation");
    assert_eq!(
        restored.generation_sha256(),
        Some(&current_generation),
        "restoring identical state must select the exact original generation"
    );

    let failure = match fixture
        .service
        .prepare_generation_activation(&current_generation, &incompatible_generation)
    {
        Ok(_) => panic!("catalog-incompatible generation must reject activation"),
        Err(failure) => failure,
    };

    assert_eq!(failure.phase(), ImportFailurePhase::Publication);
    assert_eq!(failure.kind(), ImportFailureKind::StoreRejected);
    assert_eq!(
        ProjectImportStore::open(&fixture.project_root)
            .unwrap()
            .generation_sha256(),
        Some(&current_generation)
    );
}

include!("batch_tests.rs");
include!("action_cache_tests.rs");
include!("deletion_tests.rs");
include!("selected_batch_tests.rs");
include!("cache_recovery_tests.rs");

struct ActivationFixture {
    _project: tempfile::TempDir,
    project_root: PathBuf,
    source: PathBuf,
    target: ImportTarget,
    service: ProjectImportService,
}

impl ActivationFixture {
    fn new() -> Self {
        let project = tempfile::tempdir().expect("project tempdir");
        let project_root = project
            .path()
            .canonicalize()
            .expect("canonical project root");
        let asset_dir = project_root.join("assets");
        std::fs::create_dir(&asset_dir).expect("create asset directory");
        let source = asset_dir.join("activation.txt");
        std::fs::write(&source, b"initial").expect("write source");
        let target = ImportTarget::default();
        let initialization = WorkerInitialization::new(
            "acacia-test-engine",
            target.clone(),
            vec!["acacia-core".to_owned()],
            Vec::new(),
        )
        .expect("fixture initialization");
        let service = ProjectImportService::fixture(
            &project_root,
            &fixture_worker_path(),
            &initialization,
            WorkerPoolConfig::default(),
        )
        .expect("start project import service");
        Self {
            _project: project,
            project_root,
            source,
            target,
            service,
        }
    }

    fn import_bytes(&self, bytes: &[u8]) -> (AssetId, Sha256Digest) {
        std::fs::write(&self.source, bytes).expect("write activation source");
        let outcome = self
            .service
            .import_file(&self.source)
            .expect("import activation source");
        let generation = ProjectImportStore::open(&self.project_root)
            .expect("open imported generation")
            .generation_sha256()
            .cloned()
            .expect("imported generation digest");
        (outcome.asset_id, generation)
    }
}

fn spawn_import(
    service: ProjectImportService,
    source: PathBuf,
    barrier: Arc<Barrier>,
) -> std::thread::JoinHandle<acacia_core::AssetId> {
    std::thread::spawn(move || {
        barrier.wait();
        service
            .import_file(&source)
            .expect("concurrent import")
            .asset_id
    })
}

fn write_project_manifest(project_root: &Path, packages: &[&str]) {
    let packages = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project_root.join("acacia.toml"),
        format!(
            "[project]\nname = \"service-reload\"\n\n[engine]\nversion = \"acacia-test-engine\"\n\n[engine.packages]\nenabled = [{packages}]\n"
        ),
    )
    .expect("write project manifest");
}
