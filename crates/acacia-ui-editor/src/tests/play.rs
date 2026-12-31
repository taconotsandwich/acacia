use std::path::Path;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, Sha256Digest, hash_bytes,
};
use acacia_core::AssetId;

use super::hydrate_documents;

/// A world with one screen-space canvas that names `document`.
fn world_showing(document: AssetId) -> acacia_ecs::World {
    let mut world = acacia_ecs::World::new();
    world.register_component::<acacia_ui_mount::UICanvas>("UICanvas");
    let entity = world.spawn();
    let canvas = acacia_editor_test_support::ui_fixtures::screen_space_canvas(acacia_loader::Handle::new(document));
    world.add_component(entity, canvas);
    world
}

/// Publish `bytes` as the imported output of the UI document at `path`, and
/// answer its id and the object the bytes are stored as.
fn published_document(project: &Path, path: &str, bytes: &[u8]) -> (AssetId, Sha256Digest) {
    let target = ImportTarget::default();
    let type_name = "acacia.node.nodeasset";
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    let id = write.registry_mut().register_authored_source(path, type_name).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.bin"));
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let object = prepared.outputs().next().unwrap().object_sha256().clone();
    let action = ImportActionIdentity::new(
        ImportPrimaryInput::new(
            id,
            AssetKey::project(path).unwrap(),
            hash_bytes(b"<!DOCTYPE html><html></html>"),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "test-ui",
            "1",
            "1",
            "acacia-ui-editor-tests",
            "acacia-test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action,
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: type_name.to_owned(),
                object_sha256: object.clone(),
                dependencies: Vec::new(),
                references: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    (id, object)
}

#[test]
fn hydrate_documents_skips_nil_canvas_asset_ids() {
    let temp = tempfile::tempdir().unwrap();
    let not_a_dir = temp.path().join("not-a-dir");
    std::fs::write(&not_a_dir, b"x").unwrap();
    let mut world = world_showing(AssetId::NIL);
    let mut failed_loads = Vec::new();

    let loaded = hydrate_documents(&mut world, &not_a_dir, &mut failed_loads).unwrap();

    assert_eq!(loaded, 0);
    assert!(failed_loads.is_empty(), "{failed_loads:?}");
}

#[test]
fn a_document_that_does_not_decode_stays_out_and_names_its_object() {
    let project = tempfile::tempdir().unwrap();
    let (id, object) = published_document(project.path(), "assets/ui/hud.html", b"written by an older engine");
    let mut world = world_showing(id);
    let mut failed_loads = Vec::new();

    let loaded = hydrate_documents(&mut world, project.path(), &mut failed_loads).unwrap();

    assert_eq!(loaded, 0, "a document that does not decode does not load");
    assert_eq!(failed_loads.len(), 1, "{failed_loads:?}");
    assert_eq!(
        (failed_loads[0].asset_id, &failed_loads[0].object_sha256),
        (id, &object)
    );
    assert!(
        failed_loads[0]
            .message
            .starts_with(&format!("UI document {id} does not decode: ")),
        "{}",
        failed_loads[0].message
    );
}
