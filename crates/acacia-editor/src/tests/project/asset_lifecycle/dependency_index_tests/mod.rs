use super::*;
use crate::state::InspectorField;
use acacia_asset::{AssetRegistry, ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_file_lock::{FileLock, TryLockError};
use std::fs::File;

const EDITOR_DEPENDENCY_PACKAGE: &str = "acacia-test-import-editor-dependency";
const EDITOR_LIFECYCLE_PACKAGE: &str = "acacia-test-import-editor-lifecycle";
const MULTI_OUTPUT_PACKAGE: &str = "acacia-test-import-multi-output";

fn assert_writer_lease_is_held(project: &Path) -> File {
    let lock_path = project.join("caches/imports/.writer.lock");
    let probe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock_path)
        .expect("open writer lock probe");
    match FileLock::try_lock(probe) {
        Err(TryLockError::WouldBlock(probe)) => probe,
        Err(TryLockError::Error(error)) => {
            panic!("writer lock probe failed: {error}")
        }
        Ok(_) => panic!("writer lock probe unexpectedly acquired the retained lease"),
    }
}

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
fn prepared_registry_refresh_materializes_candidate_assets_without_publishing_head() {
    let project_dir = tempfile::tempdir().expect("project");
    let project_root = project_dir
        .path()
        .canonicalize()
        .expect("canonical project");
    let source = project_root.join("assets/candidate.lifecycletest");
    std::fs::create_dir_all(source.parent().expect("asset parent")).expect("create assets");
    std::fs::write(&source, b"candidate").expect("write candidate source");
    let service = fixture_worker_service(&project_root, &[EDITOR_LIFECYCLE_PACKAGE]);

    let prepared =
        prepare_asset_registry_refresh(&service, &project_root).expect("prepare registry refresh");

    assert!(
        prepared.changed,
        "a newly discovered package-owned source must retain a staged write"
    );
    assert!(
        prepared
            .assets
            .iter()
            .any(|asset| asset.path == "assets/candidate.lifecycletest")
    );
    assert!(
        prepared
            .write
            .registry()
            .lookup_by_path("assets/candidate.lifecycletest")
            .is_some()
    );
    drop(assert_writer_lease_is_held(&project_root));
    drop(prepared);
    assert!(
        ProjectImportStore::open(&project_root)
            .expect("open store after prepared write release")
            .generation_sha256()
            .is_none(),
        "preparation must not publish the candidate generation"
    );
}

fn imported_multi_output_project() -> (
    tempfile::TempDir,
    PathBuf,
    PathBuf,
    ProjectImportService,
    AssetId,
) {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    let project_root = project_dir
        .path()
        .canonicalize()
        .expect("canonicalize project temp dir");
    let assets_dir = project_root.join("assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    let source = assets_dir.join("model.multi");
    std::fs::write(&source, "first source").expect("write multi-output source");
    let service = fixture_worker_service(&project_root, &[MULTI_OUTPUT_PACKAGE]);
    let mut transaction = service.begin().expect("begin multi-output import");
    let outcome = transaction
        .import_file(&source)
        .expect("import multi-output source");
    transaction.commit().expect("publish multi-output import");
    (project_dir, project_root, source, service, outcome.asset_id)
}

fn inspection_rows(entry: &AssetEntry) -> Vec<InspectorField> {
    entry
        .inspector_fields
        .iter()
        .filter(|field| {
            matches!(
                field.group.as_str(),
                "Import Action" | "Import Inputs" | "Import Output" | "Import Artifacts"
            )
        })
        .cloned()
        .collect()
}

fn inspection_value<'a>(entry: &'a AssetEntry, group: &str, name: &str) -> &'a str {
    entry
        .inspector_fields
        .iter()
        .find(|field| field.group == group && field.name == name)
        .unwrap_or_else(|| panic!("missing inspection field {group}/{name}"))
        .value
        .as_str()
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
    service.import_all().expect("publish dependency graph");
    let store = ProjectImportStore::open(&project_root).expect("open published dependency graph");
    let generation_sha256 = store
        .generation_sha256()
        .expect("dependency graph generation");
    let index = service
        .dependency_index_for_generation(generation_sha256)
        .expect("read exact published dependency index");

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
    std::fs::write(assets_dir.join("Player.CS"), "class Player {}")
        .expect("write direct authored source");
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
        Some("acacia.node.nodeasset")
    );
    assert_eq!(
        registry
            .lookup_by_path("assets/Player.CS")
            .map(|entry| entry.type_name()),
        Some("acacia.asset.script")
    );
    assert!(registry.lookup_by_path("assets/music.WAV").is_none());
    assert!(registry.lookup_by_path("assets/ignored.unknown").is_none());
}

#[cfg(unix)]
#[test]
fn source_reconciliation_finds_importable_sources_under_a_symlinked_ancestor() {
    let parent = tempfile::tempdir().expect("create parent temp dir");
    let assets_dir = parent.path().join("real/project/assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    std::fs::write(
        assets_dir.join("typed.acaciadata"),
        "type = \"acacia.test.TypedData\"\n\nvalue = 1\n",
    )
    .expect("write data source");
    std::os::unix::fs::symlink(parent.path().join("real"), parent.path().join("link"))
        .expect("link project parent");
    let project_dir = parent.path().join("link/project");
    write_manifest(&project_dir, &[]);

    let service = project_import_service_for_project(&project_dir).expect("open project service");
    load_asset_registry(&service, &project_dir).expect("reconcile sources");
    let store = ProjectImportStore::open(&project_dir).expect("open project import store");

    assert_eq!(
        store
            .registry()
            .lookup_by_path("assets/typed.acaciadata")
            .map(|entry| entry.type_name()),
        Some("acacia.test.TypedData")
    );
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
    assert!(core_extensions.iter().any(|i| i == "acacia"));
    assert!(!core_extensions.iter().any(|i| i == "wav"));

    let audio_project = tempfile::tempdir().expect("create audio project temp dir");
    write_manifest(audio_project.path(), &["acacia-audio"]);
    let audio_service =
        project_import_service_for_project(audio_project.path()).expect("open audio service");
    let audio_extensions =
        project_importable_extensions(&audio_service).expect("resolve audio catalog");
    assert!(audio_extensions.iter().any(|i| i == "wav"));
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

#[test]
fn registered_import_source_exposes_configured_importer_inspection() {
    let project_dir = tempfile::tempdir().expect("create project temp dir");
    let project_root = project_dir
        .path()
        .canonicalize()
        .expect("canonicalize project temp dir");
    let assets_dir = project_root.join("assets");
    std::fs::create_dir_all(&assets_dir).expect("create assets dir");
    std::fs::write(assets_dir.join("model.multi"), "source").expect("write imported source");
    let service = fixture_worker_service(&project_root, &[MULTI_OUTPUT_PACKAGE]);
    write_bound_sources(&project_root, &service, &["assets/model.multi"]);
    let store = ProjectImportStore::open(&project_root).expect("open registered import store");
    let entries =
        asset_entries_from_store(&service, &project_root, &store, AssetLifecycleScan::Fast)
            .expect("build registered asset entries");
    let entry = entries
        .iter()
        .find(|entry| entry.path == "assets/model.multi")
        .expect("registered source is present");

    assert_eq!(entry.lifecycle_state, AssetLifecycleState::Registered);
    assert_eq!(
        inspection_value(entry, "Import Action", "Publication"),
        "Not published"
    );
    assert_eq!(
        inspection_value(entry, "Import Action", "Importer"),
        "test-multi-output"
    );
    assert_eq!(inspection_value(entry, "Import Action", "Algorithm"), "v1");
    assert!(
        entry
            .inspector_fields
            .iter()
            .all(|field| field.group != "Import Output")
    );
}

#[test]
fn selected_multi_output_assets_expose_committed_import_inspection() {
    let (_project_dir, project_root, _source, service, primary_id) =
        imported_multi_output_project();
    let store = ProjectImportStore::open(&project_root).expect("open committed import store");
    let manifest = store
        .manifest(service.target())
        .expect("target manifest is committed");
    let record = manifest
        .record_for_output(primary_id)
        .expect("primary output has a committed record");
    let primary_output = manifest
        .output(primary_id)
        .expect("primary output is committed");
    let generated_output = record
        .outputs
        .iter()
        .find(|output| output.subasset.is_some())
        .expect("multi-output import publishes a generated output");
    let entries =
        asset_entries_from_store(&service, &project_root, &store, AssetLifecycleScan::Fast)
            .expect("build committed asset entries");
    let mut state = EditorState::default();
    state.set_assets(entries);

    state.select_asset(&primary_id.to_string());
    let primary_snapshot = state.snapshot();
    let primary = primary_snapshot
        .assets
        .iter()
        .find(|entry| entry.id == primary_id.to_string())
        .expect("primary asset is selected from the committed snapshot");
    assert_eq!(
        primary_snapshot
            .inspector_sections
            .iter()
            .filter(|section| section.title.starts_with("Import "))
            .map(|section| section.title.as_str())
            .collect::<Vec<_>>(),
        [
            "Import Action",
            "Import Inputs",
            "Import Output",
            "Import Artifacts",
        ]
    );
    assert_eq!(
        inspection_value(primary, "Import Action", "Published Action SHA-256"),
        record.action.sha256().to_string()
    );
    assert_eq!(
        inspection_value(primary, "Import Action", "Importer"),
        record.action.importer().importer_id()
    );
    assert_eq!(
        inspection_value(primary, "Import Inputs", "Primary Source"),
        record.action.primary().source_key().to_string()
    );
    assert_eq!(
        inspection_value(primary, "Import Output", "Selected Output"),
        "Primary"
    );
    assert_eq!(
        inspection_value(primary, "Import Output", "Published Object SHA-256"),
        primary_output.object_sha256.to_string()
    );
    let artifact_section = primary_snapshot
        .inspector_sections
        .iter()
        .find(|section| section.title == "Import Artifacts")
        .expect("primary selection exposes its atomic artifact graph");
    assert_eq!(artifact_section.fields.len(), record.outputs.len());
    let generated_artifact = artifact_section
        .fields
        .iter()
        .find(|field| field.name == generated_output.subasset.as_deref().unwrap())
        .expect("generated artifact is listed on the primary action");
    assert!(
        generated_artifact
            .value
            .contains(&format!("asset_id={}", generated_output.asset_id))
    );
    assert!(
        generated_artifact
            .value
            .contains(&format!("object_sha256={}", generated_output.object_sha256))
    );

    state.select_asset(&generated_output.asset_id.to_string());
    let generated_snapshot = state.snapshot();
    assert_eq!(
        generated_snapshot.selected_asset_id,
        generated_output.asset_id.to_string()
    );
    assert_eq!(
        generated_snapshot
            .inspector_sections
            .iter()
            .find(|section| section.title == "Import Output")
            .and_then(|section| {
                section
                    .fields
                    .iter()
                    .find(|field| field.name == "Selected Output")
            })
            .map(|field| field.value.as_str()),
        generated_output.subasset.as_deref()
    );
    let generated = generated_snapshot
        .assets
        .iter()
        .find(|entry| entry.id == generated_output.asset_id.to_string())
        .expect("generated asset is selected from the committed snapshot");
    assert_eq!(
        inspection_value(generated, "Import Action", "Published Action SHA-256"),
        record.action.sha256().to_string()
    );
    assert_eq!(
        inspection_value(generated, "Import Output", "Selected Output"),
        generated_output
            .subasset
            .as_deref()
            .expect("generated output has a fragment")
    );
    assert_eq!(
        inspection_value(generated, "Import Output", "Type"),
        generated_output.type_name
    );
    assert_eq!(
        inspection_value(generated, "Import Output", "Published Object SHA-256"),
        generated_output.object_sha256.to_string()
    );
    assert_eq!(
        inspection_value(generated, "Import Output", "Dependencies"),
        format!("asset_id={primary_id}")
    );
    assert!(
        inspection_rows(generated)
            .iter()
            .all(|field| !field.editable
                && field.field_key.is_empty()
                && field.editor_kind == "none")
    );
}

#[test]
fn stale_asset_inspection_marks_import_required_without_replacing_last_success() {
    let (_project_dir, project_root, source, service, primary_id) = imported_multi_output_project();
    let before_store =
        ProjectImportStore::open(&project_root).expect("open committed import store");
    let before_generation = before_store
        .generation_sha256()
        .expect("import generation is committed")
        .clone();
    let before_entries = asset_entries_from_store(
        &service,
        &project_root,
        &before_store,
        AssetLifecycleScan::Fast,
    )
    .expect("build current asset entries");
    let before = before_entries
        .iter()
        .find(|entry| entry.id == primary_id.to_string())
        .expect("primary asset is present");
    let published_inspection = inspection_rows(before);

    std::fs::write(&source, "changed source").expect("change imported source");
    let after_store =
        ProjectImportStore::open(&project_root).expect("reopen committed import store");
    let after_entries = asset_entries_from_store(
        &service,
        &project_root,
        &after_store,
        AssetLifecycleScan::Full,
    )
    .expect("evaluate stale asset entries");
    let after = after_entries
        .iter()
        .find(|entry| entry.id == primary_id.to_string())
        .expect("stale primary asset is present");

    assert_eq!(after.lifecycle_state, AssetLifecycleState::ImportStale);
    assert_eq!(inspection_rows(after), published_inspection);
    assert_eq!(
        after_store
            .generation_sha256()
            .expect("active generation remains committed"),
        &before_generation
    );
}
