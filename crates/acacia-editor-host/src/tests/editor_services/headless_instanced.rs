use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore, hash_bytes,
};
use acacia_core::AssetId;
use acacia_editor::state::{AssetEntry, ConsoleLevel, EditorState};
use acacia_editor::test_play_backend::Backend;
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue, routes::api};
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, TransformData3D};
use uuid::Uuid;

use super::*;
use crate::render_coordinator::tick::EditorSurfaceMetrics;
use crate::test_support::world_view::TestWorldView;
use crate::thumbnails::ThumbnailCache;

const MODEL_SOURCE_PATH: &str = "assets/models/cube.fbx";
const MODEL_INSTANCE_PATH: &str = "assets/models/cube.fbx#node.acacia";

fn metrics() -> EditorSurfaceMetrics {
    EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    }
}

fn node_3d(id: u128, name: &str, parent: Option<u128>, instance: Option<&str>) -> NodeData {
    NodeData {
        id: Uuid::from_u128(id),
        name: name.into(),
        order: 0,
        parent: parent.map(Uuid::from_u128),
        dimension: Some("3d".into()),
        transform_3d: Some(TransformData3D::default()),
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: instance.map(Into::into),
        overrides: None,
    }
}

fn publish_model_fragment(
    project_root: &Path,
    source_id: AssetId,
    fragment_id: AssetId,
    child_name: &str,
    child_id: u128,
) {
    let fragment = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x800),
            name: "cube".into(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(0x810, "cube", None, None),
            node_3d(child_id, child_name, Some(0x810), None),
        ],
    };
    let bytes = acacia_node::binary::write::write_binary(&fragment).unwrap();
    let target = ImportTarget::editor();
    let mut write = ProjectImportStore::begin_write(project_root).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{fragment_id}.bin"));
    std::fs::write(&staged, &bytes).unwrap();
    let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
    let object_sha256 = prepared.outputs().next().unwrap().object_sha256().clone();
    let outputs = vec![
        ManifestOutput {
            asset_id: source_id,
            subasset: None,
            type_name: "acacia.asset.model".into(),
            object_sha256: object_sha256.clone(),
            dependencies: Vec::new(),
            references: Vec::new(),
        },
        ManifestOutput {
            asset_id: fragment_id,
            subasset: Some("node.acacia".into()),
            type_name: "acacia.node.nodeasset".into(),
            object_sha256,
            dependencies: Vec::new(),
            references: Vec::new(),
        },
    ];
    acacia_editor_test_support::import_registry::register_outputs(write.registry_mut(), MODEL_SOURCE_PATH, &outputs);
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action: ImportActionIdentity::new(
                ImportPrimaryInput::new(
                    source_id,
                    AssetKey::project(MODEL_SOURCE_PATH).unwrap(),
                    hash_bytes(&bytes),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                ImporterSettings::empty(),
                target.clone(),
                ImporterActionIdentity::new(
                    "test.model",
                    "1",
                    "test",
                    "test-package",
                    "acacia-test-engine",
                    ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs,
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
}

fn write_instanced_project(root: &Path, packages: &str, source_id: AssetId, fragment_id: AssetId) {
    std::fs::create_dir_all(root.join("assets/worlds")).unwrap();
    std::fs::create_dir_all(root.join("assets/models")).unwrap();
    std::fs::write(
        root.join("headless-instanced.acaprj"),
        format!(
            "[project]\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [{packages}]\n\
             [build]\nstartup_world = \"assets/worlds/main.acacia\"\n"
        ),
    )
    .unwrap();
    publish_model_fragment(root, source_id, fragment_id, "CubeMeshV1", 0x811);
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x900),
            name: "main".into(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            node_3d(0x901, "Root", None, None),
            node_3d(0x902, "CubeInstance", Some(0x901), Some(MODEL_INSTANCE_PATH)),
        ],
    };
    let toml = acacia_node::to_toml_string(&world).unwrap();
    std::fs::write(root.join("assets/worlds/main.acacia"), toml).unwrap();
}

fn model_assets(source_id: AssetId, fragment_id: AssetId, digest: &str) -> Vec<AssetEntry> {
    vec![
        AssetEntry::new(source_id.to_string(), "cube", "acacia.asset.model", MODEL_SOURCE_PATH)
            .with_import_action_sha256(digest),
        AssetEntry::new(
            fragment_id.to_string(),
            "cube",
            "acacia.node.nodeasset",
            MODEL_INSTANCE_PATH,
        )
        .with_import_action_sha256(digest),
    ]
}

fn session_for_project(root: &Path, source_id: AssetId, fragment_id: AssetId) -> EditorSession {
    let mut state = EditorState::default();
    let canonical = root.canonicalize().unwrap();
    state.set_project("headless-instanced", canonical.display().to_string(), "Loaded");
    state.set_assets(model_assets(source_id, fragment_id, "v1"));
    let mut session = EditorSession::from_state(state);
    assert!(session.open_world("assets/worlds/main.acacia").is_success());
    session
}

#[test]
fn headless_instanced_world_handles_edits_reimport_and_enter_play_before_render_frame() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let source_id = AssetId::new();
    let fragment_id = AssetId::subasset(source_id, "node.acacia");
    write_instanced_project(project.path(), "\"acacia-rendering3d\"", source_id, fragment_id);

    let session = session_for_project(project.path(), source_id, fragment_id);
    let services = EditorServices::headless(session).unwrap();
    services
        .session()
        .borrow_mut()
        .install_play_backend(Backend::default())
        .unwrap();

    // Startup initialized the headless views and expanded the instanced world.
    assert!(
        services
            .render()
            .test_views()
            .viewport
            .world()
            .expect("viewport loaded the startup world")
            .lookup_by_id(Uuid::from_u128(0x902))
            .is_some()
    );

    let host = acacia_editor::host::EditorHost::new();
    let create = EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE).with_argument(
        "options",
        EditorHostValue::Object(
            [
                ("name".into(), EditorHostValue::String("Created".into())),
                ("dimension".into(), EditorHostValue::String("3d".into())),
            ]
            .into_iter()
            .collect(),
        ),
    );
    let created = services.dispatch(&host, metrics(), &create);
    assert!(created.is_success(), "{created:?}");
    assert!(created.refresh_hints.iter().any(|hint| hint == "World"));

    // Simulate a background reimport publishing a new artifact revision for the
    // instanced model, then tick background work so it runs `reflect_authoring`.
    publish_model_fragment(project.path(), source_id, fragment_id, "CubeMeshV2", 0x812);
    services
        .session()
        .borrow_mut()
        .edit_context()
        .state()
        .set_assets(model_assets(source_id, fragment_id, "v2"));
    let thumbnails = ThumbnailCache::<()>::new(|_| ());
    let tick = services.background().tick(
        &mut services.session().borrow_mut(),
        services.render(),
        &thumbnails,
        Instant::now() + Duration::from_secs(1),
    );
    assert!(
        !tick.imported_assets.is_empty(),
        "background tick must observe the reimported model digest change"
    );
    assert!(
        services
            .render()
            .test_views()
            .viewport
            .world()
            .expect("viewport reloaded after background reimport")
            .lookup_by_id(acacia_node::remap_descendant_id(
                Uuid::from_u128(0x902),
                Uuid::from_u128(0x812),
            ))
            .is_some(),
        "reimported fragment child must appear in the reflected viewport world"
    );

    // Entering Play before any `Viewport.RenderFrame` must seed the viewport
    // without failing on a missing project root.
    let enter = EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE);
    let entered = services.dispatch(&host, metrics(), &enter);
    assert!(entered.is_success(), "{entered:?}");
    assert!(services.session().borrow().play_session_state().is_active());

    let exit = EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_EXIT_PLAY_MODE);
    assert!(services.dispatch(&host, metrics(), &exit).is_success());

    let errors: Vec<_> = services
        .session()
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.level == ConsoleLevel::Error)
        .map(|entry| entry.message.clone())
        .collect();
    assert!(
        errors.is_empty(),
        "headless edits, reimport, and EnterPlayMode must log no errors: {errors:?}"
    );
    services.shutdown();
}

#[test]
fn headless_project_without_rendering_registers_no_views_and_rejects_capture() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let source_id = AssetId::new();
    let fragment_id = AssetId::subasset(source_id, "node.acacia");
    write_instanced_project(project.path(), "", source_id, fragment_id);

    let session = session_for_project(project.path(), source_id, fragment_id);
    let services = EditorServices::headless(session).unwrap();
    assert!(!services.session().borrow().presentation().renders_3d);
    assert!(services.render().with_viewport(|_| ()).is_none());

    services
        .session()
        .borrow_mut()
        .install_play_backend(Backend::default())
        .unwrap();
    let host = acacia_editor::host::EditorHost::new();
    let create = EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE).with_argument(
        "options",
        EditorHostValue::Object(
            [
                ("name".into(), EditorHostValue::String("LogicOnly".into())),
                ("dimension".into(), EditorHostValue::String("general".into())),
            ]
            .into_iter()
            .collect(),
        ),
    );
    assert!(services.dispatch(&host, metrics(), &create).is_success());
    assert!(
        services
            .dispatch(
                &host,
                metrics(),
                &EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE)
            )
            .is_success()
    );
    assert!(
        services
            .dispatch(
                &host,
                metrics(),
                &EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_EXIT_PLAY_MODE)
            )
            .is_success()
    );

    let capture_error = services
        .ensure_offscreen_renderers()
        .expect_err("a project without acacia-rendering has no offscreen renderers");
    assert!(capture_error.contains("acacia-rendering"), "{capture_error}");
    assert!(services.render().with_viewport(|_| ()).is_none());

    let errors: Vec<_> = services
        .session()
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.level == ConsoleLevel::Error)
        .map(|entry| entry.message.clone())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    services.shutdown();
}

#[test]
fn install_offscreen_renderers_loads_world_once_and_replaces_thumbnail_renderer() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let source_id = AssetId::new();
    let fragment_id = AssetId::subasset(source_id, "node.acacia");
    write_instanced_project(project.path(), "\"acacia-rendering3d\"", source_id, fragment_id);

    let session = session_for_project(project.path(), source_id, fragment_id);
    let services = EditorServices::headless(session).unwrap();

    let viewport = TestWorldView::new(64, 48);
    let game_view = TestWorldView::new(64, 48);
    let asset_preview = TestWorldView::new(64, 48);
    let thumbnails = TestWorldView::new(128, 128);
    let viewport_reloads = Rc::clone(&viewport.reload_count);
    let game_reloads = Rc::clone(&game_view.reload_count);
    let thumb_framed = Rc::clone(&thumbnails.framed_origin);
    let views = crate::world_view::WorldViews {
        viewport: Box::new(viewport),
        asset_preview: Box::new(asset_preview),
        game_view: Box::new(game_view),
        thumbnails: Box::new(thumbnails),
    };

    {
        let mut session = services.session().borrow_mut();
        services.install_offscreen_renderers(&mut session, views).unwrap();
    }
    assert_eq!(
        viewport_reloads.get(),
        1,
        "offscreen renderer open must load the project world once, not twice"
    );
    assert_eq!(
        game_reloads.get(),
        1,
        "offscreen renderer open must load the runtime world once, not twice"
    );

    // Verify the handed-over thumbnail renderer is owned by background work
    // (dropping it would drop the last strong reference to its shared counter).
    assert_eq!(Rc::strong_count(&thumb_framed), 2);
    services.shutdown();
    assert_eq!(Rc::strong_count(&thumb_framed), 1);
}
