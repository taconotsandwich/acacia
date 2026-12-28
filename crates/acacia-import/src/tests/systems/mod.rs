use std::path::PathBuf;

use acacia_asset::hash_bytes;
#[cfg(feature = "import-worker-fixtures")]
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_core::AssetState;
#[cfg(feature = "import-worker-fixtures")]
use acacia_import_protocol::WorkerInitialization;
use acacia_loader::{AssetServer, Text, TextLoader};

use super::*;
use crate::pipeline::ArtifactChange;
#[cfg(feature = "import-worker-fixtures")]
use crate::test_support::fixture_worker_path;

#[test]
fn applies_changes_for_every_recorded_artifact_path() {
    let test_dir = crate::test_dir::TestDir::new("acacia-import-system-artifacts-");
    let added_path = test_dir.join("added.custom");
    let updated_path = test_dir.join("updated.data");
    std::fs::write(&added_path, b"added").expect("write added artifact");
    std::fs::write(&updated_path, b"updated").expect("write updated artifact");

    let added_id = AssetId::new();
    let updated_id = AssetId::new();
    let removed_id = AssetId::new();
    let unchanged_id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    let removed_handle = server.load_from_bytes::<Text>(removed_id, b"old");

    apply_import_outcome(
        &server,
        ImportOutcome {
            asset_id: updated_id,
            importer_id: "test".to_string(),
            source_path: "assets/source.test".to_string(),
            executed: true,
            artifacts: vec![
                change(ArtifactChangeKind::Added, added_id, added_path),
                change(ArtifactChangeKind::Updated, updated_id, updated_path),
                change(
                    ArtifactChangeKind::Removed,
                    removed_id,
                    PathBuf::from("removed.not-read"),
                ),
                change(
                    ArtifactChangeKind::Unchanged,
                    unchanged_id,
                    PathBuf::from("unchanged.not-read"),
                ),
            ],
        },
    );

    let reloads = server.drain_reload_requests();
    assert_eq!(reloads.len(), 2);
    assert!(
        reloads
            .iter()
            .any(|reload| reload.asset_id == added_id && reload.new_bytes == b"added")
    );
    assert!(
        reloads
            .iter()
            .any(|reload| reload.asset_id == updated_id && reload.new_bytes == b"updated")
    );
    assert_eq!(removed_handle.state(), AssetState::Missing);
}

#[cfg(feature = "import-worker-fixtures")]
#[test]
fn changed_paths_import_as_one_atomic_selected_batch() {
    let project = tempfile::tempdir().expect("project tempdir");
    let project_root = project.path().canonicalize().expect("canonical project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir(&asset_dir).expect("create assets");
    let valid = asset_dir.join("valid.txt");
    let failing = asset_dir.join("failing.fail");
    std::fs::write(&valid, b"valid").expect("write valid source");
    std::fs::write(&failing, b"failing").expect("write failing source");
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        ImportTarget::default(),
        vec![
            "acacia-core".to_string(),
            crate::worker::test_importers::PACKAGE_FAILING_AFTER_WRITE.to_string(),
        ],
        Vec::new(),
    )
    .expect("fixture initialization");
    let service = ProjectImportService::fixture(
        &project_root,
        &fixture_worker_path(),
        &initialization,
        crate::worker::WorkerPoolConfig::default(),
    )
    .expect("start fixture project service");

    import_changed_paths(&service, vec![valid, failing])
        .expect_err("one failed action rejects the whole selected batch");

    let snapshot = ProjectImportStore::open(&project_root).expect("open unchanged project");
    assert!(snapshot.generation_sha256().is_none());
    assert!(snapshot.registry().all_entries().is_empty());
}

fn change(kind: ArtifactChangeKind, asset_id: AssetId, output_path: PathBuf) -> ArtifactChange {
    ArtifactChange {
        kind,
        asset_id,
        subasset: None,
        type_name: <acacia_loader::Text as acacia_core::Asset>::TYPE_NAME.to_string(),
        output_path,
        object_sha256: hash_bytes(b"test artifact"),
        dependencies: Vec::new(),
    }
}

#[test]
fn directory_removal_reconciles_children_without_hiding_replacements() {
    let project = tempfile::tempdir().unwrap();
    let folder = project.path().join("assets/folder");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("replaced.txt"), b"replacement").unwrap();
    let mut registry = acacia_asset::AssetRegistry::new();
    let mut register = |path| registry.register_authored_source(path, "test.text").unwrap();
    let removed = register("assets/folder/gone.txt");
    let replaced = register("assets/folder/replaced.txt");
    let unrelated = register("assets/folder-extra/unseen.txt");
    let manifest = acacia_asset::ImportManifest::new(acacia_asset::ImportTarget::default());
    let missing =
        collect_missing_outputs(project.path(), &registry, &manifest, &["assets/folder".into()], false).unwrap();
    assert_eq!(missing, HashSet::from([removed]));
    assert!(!missing.contains(&replaced));
    let rescanned = collect_missing_outputs(project.path(), &registry, &manifest, &[], true).unwrap();
    assert_eq!(rescanned, HashSet::from([removed, unrelated]));
}

#[test]
fn changed_asset_ids_excludes_unchanged_artifacts() {
    let changed = AssetId::new();
    let unchanged = AssetId::new();
    let outcome = ImportOutcome {
        asset_id: changed,
        importer_id: "copy".to_string(),
        source_path: "assets/changed.txt".to_string(),
        executed: true,
        artifacts: vec![
            change(ArtifactChangeKind::Updated, changed, PathBuf::from("a.bin")),
            change(ArtifactChangeKind::Unchanged, unchanged, PathBuf::from("b.bin")),
        ],
    };

    let ids: Vec<AssetId> = outcome.changed_asset_ids().collect();
    assert_eq!(ids, vec![changed]);
}

#[cfg(feature = "import-worker-fixtures")]
#[test]
fn missing_outputs_finds_removed_source_files_from_service() {
    let temp = tempfile::tempdir().expect("tempdir");
    let project_root = temp.path().join("project");
    let asset_dir = project_root.join("assets");
    std::fs::create_dir_all(&asset_dir).expect("create assets");
    let gone = asset_dir.join("gone.txt");
    let kept = asset_dir.join("kept.txt");
    std::fs::write(&gone, b"gone").expect("write gone");
    std::fs::write(&kept, b"kept").expect("write kept");
    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        ImportTarget::default(),
        vec!["acacia-core".to_string()],
        Vec::new(),
    )
    .expect("fixture initialization");
    let service = ProjectImportService::fixture(
        &project_root,
        &fixture_worker_path(),
        &initialization,
        crate::worker::WorkerPoolConfig::default(),
    )
    .expect("start fixture project service");

    import_changed_paths(&service, vec![gone.clone(), kept.clone()]).expect("import sources");
    let snapshot = ProjectImportStore::open(&project_root).expect("open store");
    let gone_id = snapshot
        .registry()
        .lookup_by_path("assets/gone.txt")
        .expect("gone registry entry")
        .id();
    let kept_id = snapshot
        .registry()
        .lookup_by_path("assets/kept.txt")
        .expect("kept registry entry")
        .id();

    std::fs::remove_file(&gone).expect("remove source");
    let missing_file = missing_outputs(&service, &[gone], false).expect("missing file");
    assert!(missing_file.contains(&gone_id));
    assert!(!missing_file.contains(&kept_id));

    let missing_dir = missing_outputs(&service, &[service.asset_dir().to_path_buf()], false)
        .expect("missing outputs under asset dir");
    assert!(missing_dir.contains(&gone_id));
}

#[test]
fn rescan_marks_assets_newly_ignored_by_acaciaignore_missing() {
    let project = tempfile::tempdir().unwrap();
    let assets = project.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(assets.join("keep.txt"), b"keep").unwrap();
    std::fs::write(assets.join("scratch.txt"), b"scratch").unwrap();
    std::fs::write(project.path().join(".acaciaignore"), "scratch.txt\n").unwrap();

    let mut registry = acacia_asset::AssetRegistry::new();
    let keep = registry
        .register_authored_source("assets/keep.txt", "test.text")
        .unwrap();
    let scratch = registry
        .register_authored_source("assets/scratch.txt", "test.text")
        .unwrap();
    let manifest = acacia_asset::ImportManifest::new(acacia_asset::ImportTarget::default());

    let missing = collect_missing_outputs(project.path(), &registry, &manifest, &[], true).unwrap();
    assert_eq!(missing, HashSet::from([scratch]));
    assert!(!missing.contains(&keep));
}
