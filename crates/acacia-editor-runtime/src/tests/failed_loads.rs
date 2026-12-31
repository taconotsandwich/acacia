use std::path::Path;
use std::sync::Arc;

use acacia_asset::{
    AssetKey, AssetRegistry, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore,
    REGISTRY_SCHEMA, Sha256Digest, hash_bytes,
};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_editor_play::PlayFailedLoad;
use acacia_loader::{AssetError, AssetEvent};

use crate::RuntimePlayBackend;
use crate::failed_loads::{FailedLoads, ServedImports, collect_each_frame, served_decode_failures, take};
use acacia_editor_play::{PlayModeBackend, PlaySessionStart};

use super::{no_package_project, node_world_at};

/// Publish one text asset in `project`'s editor import, and answer it with
/// the object its import holds.
fn served_text(project: &Path) -> (AssetId, Sha256Digest) {
    let id = AssetId::new();
    let target = ImportTarget::editor();
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    *write.registry_mut() = AssetRegistry::from_toml(&format!(
        "schema = {REGISTRY_SCHEMA}\n\n[[assets]]\nid = \"{id}\"\npath = \"notes.txt\"\nkey = \"project://notes.txt\"\n\
         type_name = \"acacia.asset.text\"\n\n[assets.importer]\nimporter_id = \"test-text\"\n\n\
         [assets.importer.settings]\n"
    ))
    .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.bin"));
    std::fs::write(&staged, b"written by an older engine").unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let object = prepared.outputs().next().unwrap().object_sha256().clone();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(id, AssetKey::project("notes.txt").unwrap(), hash_bytes(b"notes")).unwrap(),
                Vec::new(),
                Vec::new(),
                ImporterSettings::empty(),
                target.clone(),
                ImporterActionIdentity::new(
                    "test-text",
                    "1",
                    "1",
                    "acacia-editor-runtime-tests",
                    "acacia-test-engine",
                    ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: "acacia.asset.text".to_string(),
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

/// A world served `project`'s import, holding `events` as one frame's.
fn world_serving(project: &Path, events: Vec<AssetEvent>) -> World {
    let mut world = World::new();
    world.register_event::<AssetEvent>();
    world.insert_resource(ServedImports(Arc::new(ProjectImportStore::open(project).unwrap())));
    for event in events {
        world.send_event(event);
    }
    world.swap_events();
    world
}

fn failed(id: AssetId, error: AssetError) -> AssetEvent {
    AssetEvent::Failed {
        id,
        error: Arc::new(error),
    }
}

#[test]
fn a_served_asset_that_does_not_decode_is_noted_with_the_object_it_read() {
    let project = tempfile::tempdir().unwrap();
    let (id, object) = served_text(project.path());
    let world = world_serving(
        project.path(),
        vec![
            failed(id, AssetError::Deserialize("bad header".to_owned())),
            failed(id, AssetError::NotFound("no bytes".to_owned())),
            failed(AssetId::new(), AssetError::Deserialize("bad header".to_owned())),
            AssetEvent::Loaded {
                id,
                type_id: acacia_core::AssetTypeId::of::<String>(),
            },
        ],
    );

    assert_eq!(
        served_decode_failures(&world),
        [PlayFailedLoad {
            asset_id: id,
            object_sha256: object.to_string(),
            message: "deserialization error: bad header".to_owned(),
        }],
        "only a decode failure of an asset the import serves is noted"
    );
}

#[test]
fn a_noted_object_is_handed_over_once() {
    let load = PlayFailedLoad {
        asset_id: AssetId::new(),
        object_sha256: "ab".repeat(32),
        message: "deserialization error: bad header".to_owned(),
    };
    let mut loads = FailedLoads::default();

    loads.note(vec![load.clone(), load.clone()]);
    assert_eq!(loads.take(), std::slice::from_ref(&load));
    loads.note(vec![load]);

    assert!(
        loads.take().is_empty(),
        "an object noted before is not handed over again"
    );
}

#[test]
fn a_step_hands_over_what_its_frames_failed_to_decode_once() {
    let project = no_package_project();
    let mut backend = RuntimePlayBackend::new(&[]);
    backend
        .enter(PlaySessionStart::new(&node_world_at(10.0), project.path()))
        .unwrap();
    let (id, object) = served_text(project.path());
    let session = backend.session.as_mut().unwrap();
    let world = &mut session.app.world;
    world.insert_resource(ServedImports(Arc::new(
        ProjectImportStore::open(project.path()).unwrap(),
    )));
    world.send_event(failed(id, AssetError::Deserialize("bad header".to_owned())));

    let stepped = backend.step(2).unwrap();
    let again = backend.step(1).unwrap();

    assert_eq!(
        stepped.failed_loads,
        [PlayFailedLoad {
            asset_id: id,
            object_sha256: object.to_string(),
            message: "deserialization error: bad header".to_owned(),
        }],
        "the step that ran the frame hands its failed load over"
    );
    assert!(again.failed_loads.is_empty(), "a failed load is handed over once");
}

#[test]
fn an_app_whose_frames_run_elsewhere_notes_each_frames_decode_failures_once() {
    let project = tempfile::tempdir().unwrap();
    let (id, object) = served_text(project.path());
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.world.insert_resource(ServedImports(Arc::new(
        ProjectImportStore::open(project.path()).unwrap(),
    )));
    collect_each_frame(&mut app);

    app.world
        .send_event(failed(id, AssetError::Deserialize("bad header".to_owned())));
    app.update();
    app.update();
    let noted = take(&mut app.world);
    app.world
        .send_event(failed(id, AssetError::Deserialize("bad header".to_owned())));
    app.update();

    assert_eq!(
        noted,
        [PlayFailedLoad {
            asset_id: id,
            object_sha256: object.to_string(),
            message: "deserialization error: bad header".to_owned(),
        }],
        "the frame that held the failure noted it"
    );
    assert!(
        take(&mut app.world).is_empty(),
        "an object noted before is not noted again"
    );
}
