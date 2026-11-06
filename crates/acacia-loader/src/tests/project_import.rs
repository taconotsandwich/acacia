use super::*;
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, hash_bytes,
};
use acacia_core::AssetId;

#[path = "project_import_refresh.rs"]
mod refresh;
use std::path::Path;

fn publish(project: &Path, target: &ImportTarget, bytes: &[u8]) -> (AssetId, ProjectImportStore) {
    let path = "assets/game.acaciadata";
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    let id = write
        .registry_mut()
        .register_authored_source(path, "GameData")
        .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join("game.bin");
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let digest = prepared.outputs().next().unwrap().object_sha256().clone();
    write
        .manifest_mut(target)
        .upsert(ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(id, AssetKey::project(path).unwrap(), hash_bytes(bytes))
                    .unwrap(),
                vec![],
                vec![],
                ImporterSettings::empty(),
                target.clone(),
                ImporterActionIdentity::new(
                    "test",
                    "1",
                    "data",
                    "acacia-loader",
                    "test-engine",
                    ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: "GameData".into(),
                object_sha256: digest,
                dependencies: vec![],
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    (id, write.commit().unwrap())
}

#[test]
fn mounted_imports_resolve_the_selected_target_and_keep_their_published_generation() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::default();
    let (id, _) = publish(project.path(), &target, b"editor data");
    let client = ImportTarget::standard("web", acacia_asset::ImportRole::Client).unwrap();
    publish(project.path(), &client, b"client data");
    let mut server = AssetServer::new();
    mount_project_imports(
        &mut server,
        Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target.clone(),
    )
    .unwrap();
    assert_eq!(
        server.key_to_id("project://assets/game.acaciadata"),
        Some(id)
    );
    assert_eq!(server.type_name_for_id(id).as_deref(), Some("GameData"));
    assert_eq!(server.fetch_raw_bytes(id).unwrap(), b"editor data");

    publish(project.path(), &target, b"edited data");
    assert_eq!(server.fetch_raw_bytes(id).unwrap(), b"editor data");
    let mut next_session = AssetServer::new();
    mount_project_imports(
        &mut next_session,
        Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target,
    )
    .unwrap();
    assert_eq!(next_session.fetch_raw_bytes(id).unwrap(), b"edited data");
}

#[test]
fn mounted_imports_reject_missing_and_corrupt_objects_without_reading_authored_source() {
    for corrupt in [false, true] {
        let project = tempfile::tempdir().unwrap();
        let target = ImportTarget::default();
        let (id, store) = publish(project.path(), &target, b"imported data");
        std::fs::create_dir_all(project.path().join("assets")).unwrap();
        std::fs::write(
            project.path().join("assets/game.acaciadata"),
            b"authored source",
        )
        .unwrap();
        let output = store.output_path(&target, id).unwrap().unwrap();
        let mut server = AssetServer::new();
        mount_project_imports(
            &mut server,
            Arc::new(ProjectImportStore::open(project.path()).unwrap()),
            target,
        )
        .unwrap();
        if corrupt {
            std::fs::write(output, b"corrupt").unwrap();
        } else {
            std::fs::remove_file(output).unwrap();
        }
        assert!(server.fetch_raw_bytes(id).is_err());
    }
}

#[test]
fn an_unimported_target_does_not_mount_another_targets_assets() {
    let project = tempfile::tempdir().unwrap();
    let (id, _) = publish(project.path(), &ImportTarget::default(), b"editor data");
    let mut server = AssetServer::new();
    let target = ImportTarget::standard("web", acacia_asset::ImportRole::Client).unwrap();
    mount_project_imports(
        &mut server,
        Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target,
    )
    .unwrap();
    assert!(!server.has_catalog_entry(id));
}

#[test]
fn mounted_imports_are_served_behind_a_players_data_directory() {
    let project = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let target = ImportTarget::default();
    let (id, _) = publish(project.path(), &target, b"imported data");
    let mut server = AssetServer::new();
    // A player mounts its data directory before anything else, and the
    // directory holds none of the project's imports.
    server.add_provider(crate::LocalProvider::new(data.path()));
    mount_project_imports(
        &mut server,
        Arc::new(ProjectImportStore::open(project.path()).unwrap()),
        target,
    )
    .unwrap();
    assert_eq!(
        server
            .fetch_raw_bytes(id)
            .unwrap_or_else(|error| panic!("the import was not served: {error}")),
        b"imported data"
    );
}
