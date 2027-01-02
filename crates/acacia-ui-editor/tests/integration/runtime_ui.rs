//! A running game takes the imports the editor publishes while it runs: Play
//! mounts the generation it entered with, and a refresh mounts the newest.

use acacia_app::{SortLayer, SortOrder};
use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;
use acacia_core::{AssetId, Vector2};
use acacia_ui_mount::engine::UICanvasDocumentHandle;

use acacia_editor_play::{PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::test_support::write_test_manifest;
use acacia_gpu_test_support::{linked_gpu, play_project_on_linked_gpu};
use acacia_node::{NodeFile, create_node, save_world_node};
use std::path::Path;
use std::sync::Arc;
use uuid::Uuid;

use acacia_asset::{
    AssetKey, AssetRegistry, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore,
};

// Play reads live UI canvases through the UI editor package's provider.
extern crate acacia_ui_editor;

const HUD_PATH: &str = "assets/ui/hud.html";

/// The bytes an import writes for `markup`. Play mounts the compiled document
/// the importer staged, so the fixture stages exactly that.
pub(super) fn compiled_ui_document(markup: &str) -> Vec<u8> {
    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("the engine's own authoring surface merges");
    let asset = acacia_ui_compiler::compile_ui_document(HUD_PATH, markup, &manifest)
        .unwrap_or_else(|errors| panic!("fixture markup must compile:\n{errors}"));
    acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&asset))
        .expect("UI NodeAsset encodes")
}

/// Put `markup` on disk and publish it as the import of document `id` that
/// Play will find.
pub(super) fn publish_ui_document(project: &Path, id: AssetId, markup: &str) {
    let source = project.join(HUD_PATH);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, markup).unwrap();
    let type_name = "acacia.node.nodeasset";
    let target = ImportTarget::editor();
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    *write.registry_mut() = AssetRegistry::from_toml(&format!(
        "schema = {FIXTURE_REGISTRY_SCHEMA}\n\n[[assets]]\nid = \"{id}\"\npath = \"{HUD_PATH}\"\nkey = \"project://{HUD_PATH}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"ui-document\"\n\n[assets.importer.settings]\n"
    ))
    .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.uidocdata"));
    std::fs::write(&staged, compiled_ui_document(markup)).unwrap();
    let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
    let object_sha256 = prepared.outputs().next().unwrap().object_sha256().clone();
    let action = ImportActionIdentity::new(
        ImportPrimaryInput::new(
            id,
            AssetKey::project(HUD_PATH).unwrap(),
            acacia_asset::hash_file(&source).unwrap(),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "ui-document",
            "v1",
            "v1",
            "acacia-ui",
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
                type_name: type_name.to_string(),
                object_sha256,
                dependencies: Vec::new(),
                references: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
}

/// A project with the UI package, whose Play draws on the adapter under test,
/// or `None` on a machine without one when the run lets a GPU test pass there.
fn ui_project() -> Option<tempfile::TempDir> {
    linked_gpu()?;
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-ui"], "");
    play_project_on_linked_gpu(project.path());
    Some(project)
}

fn hud(element: &str) -> String {
    format!("<!doctype html><html><body><div id=\"{element}\">Score</div></body></html>")
}

/// The element ids the running game's one canvas holds, of those asked about.
fn shown(backend: &RuntimePlayBackend, elements: &[&str]) -> Vec<String> {
    let snapshots = backend.ui_canvas_snapshots().unwrap();
    let [snapshot] = snapshots.as_slice() else {
        return Vec::new();
    };
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let mut mirrored = acacia_ui_mount::MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(
            acacia_ui_core::UINodeDocument::from_node_bytes(&compiled_ui_document(
                "<!DOCTYPE html><html><body></body></html>",
            ))
            .unwrap()
            .0,
        ),
        None,
    );
    acacia_ui_mount::snapshot::restore(&mut world, &mut mirrored, &snapshot.presentation).unwrap();
    elements
        .iter()
        .filter(|element| mirrored.element_handle(&world, element).is_some())
        .map(|element| (*element).to_owned())
        .collect()
}

fn step_until_shown(backend: &mut RuntimePlayBackend, element: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        backend.step(1).unwrap();
        if shown(backend, &["first", "second"]) == [element] {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the canvas never showed {element}: {:?}",
            shown(backend, &["first", "second"])
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn a_running_canvas_shows_its_document_once_it_is_imported_again() {
    crate::initialize_editor_registry();
    let Some(project) = ui_project() else {
        return;
    };
    let id = AssetId::new();
    publish_ui_document(project.path(), id, &hud("first"));
    let mut backend = RuntimePlayBackend::new(&[]);
    backend
        .enter(PlaySessionStart::new(&ui_canvas_world(id), project.path()))
        .unwrap();
    step_until_shown(&mut backend, "first");

    publish_ui_document(project.path(), id, &hud("second"));
    for _ in 0..10 {
        backend.step(1).unwrap();
    }
    assert_eq!(
        shown(&backend, &["first", "second"]),
        ["first"],
        "Play holds the generation it entered with until it is refreshed"
    );

    backend.refresh_imports().unwrap();
    step_until_shown(&mut backend, "second");
    backend.exit().unwrap();
}

fn ui_canvas_world(document: AssetId) -> NodeFile {
    let mut app = RuntimePlayBackend::build_app();
    app.add_plugin(acacia_ui::UIPlugin);
    let entity = create_node(&mut app.world, acacia_node::NodeDimension::General);
    app.world.assign_id(entity);
    app.world.add_component(
        entity,
        acacia_ui_mount::UICanvas::default()
            .with_document_id_handle(acacia_loader::Handle::<acacia_node::NodeAsset>::new(document))
            .with_mode(acacia_ui_mount::RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(acacia_ui_mount::CanvasScaleMode::ConstantPixelSize)
            .with_target_window(acacia_window::PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::new(1280.0, 720.0))
            .with_screen_match_mode(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );
    save_world_node(&app.world, Uuid::new_v4(), "UIWorld", &[entity]).expect("world should serialize")
}

#[test]
fn enter_hydrates_ui_documents_for_live_play_snapshots() {
    crate::initialize_editor_registry();
    let Some(project) = ui_project() else {
        return;
    };
    let asset_id = AssetId::new();
    let markup = "<!doctype html><html><body><div id=\"probe\">Ready</div></body></html>";
    publish_ui_document(project.path(), asset_id, markup);

    let world = ui_canvas_world(asset_id);
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    backend.step(1).unwrap();

    {
        let world = backend.play_session().unwrap().world();
        let server = world.resource::<acacia_loader::AssetServer>();
        let imported = server
            .load_key::<acacia_node::NodeAsset>("project://assets/ui/hud.html")
            .expect("Play scripts can resolve imported assets by canonical key");
        assert_eq!(imported.id(), asset_id);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while imported.state() == acacia_core::AssetState::Loading {
            assert!(std::time::Instant::now() < deadline, "imported document load timed out");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(
            imported.get().is_some(),
            "the imported document loads through AssetServer"
        );
    }

    let snapshots = backend.ui_canvas_snapshots().unwrap();
    assert_eq!(snapshots.len(), 1);
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let mut mirrored = acacia_ui_mount::MountedUIInstance::mount(
        &mut world,
        canvas,
        std::sync::Arc::new(
            acacia_ui_core::UINodeDocument::from_node_bytes(&compiled_ui_document(
                "<!DOCTYPE html><html><body></body></html>",
            ))
            .unwrap()
            .0,
        ),
        None,
    );
    acacia_ui_mount::snapshot::restore(&mut world, &mut mirrored, &snapshots[0].presentation).unwrap();
    assert!(mirrored.element_handle(&world, "probe").is_some());
}
