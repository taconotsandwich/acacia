extern crate acacia_editor_ui;

use acacia_app::App;
use acacia_editor_host::{
    project_init::empty_editor,
    session_thread::{SessionHandle, SessionThread},
};
use acacia_loader::{
    loader::{AssetLoader, LoadContext},
    Handle,
};
use acacia_runtime::NativeScriptHost;
use acacia_scripting_core::PendingScriptFields;
use acacia_ui::{
    CanvasScaleMode, CanvasScreenMatchMode, CompiledUiDocumentLoader, RenderMode, UICanvas,
    UiDocumentStore, UiPlugin,
};
use acacia_window::{WindowCommands, WindowState, Windows, PRIMARY_WINDOW_ID};

fn fixture() -> (App, SessionThread, acacia_core::Entity) {
    let markup = include_str!("../../../ui/editor.html").replace(
        "<link rel=\"stylesheet\" href=\"editor.css\">",
        &format!("<style>{}</style>", include_str!("../../../ui/editor.css")),
    );
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled =
        acacia_ui_compiler::compile_ui_document("assets/ui/editor.html", &markup, &manifest)
            .unwrap();
    let id = acacia_core::AssetId::new();
    let loaded = CompiledUiDocumentLoader
        .load(&compiled.to_bytes(), &mut LoadContext::new(id))
        .unwrap();
    let document = Handle::new(id);
    assert!(document.set_loading());
    assert!(document.set_loaded(loaded));
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        session.activate_tool("move");
        session
    })
    .unwrap();
    let mut app = App::new();
    app.add_plugin(UiPlugin);
    let primary = WindowState {
        width: 1280,
        height: 720,
        ..WindowState::default()
    };
    app.add_resource(Windows::from_primary(primary.clone()));
    app.add_resource(primary);
    app.add_resource(WindowCommands::default());
    app.add_resource(acacia_input::InputResource::new());
    app.add_resource(thread.handle());
    app.add_resource(acacia_editor_ui::surfaces::EditorSurfaces::default());
    app.add_resource(acacia_editor_ui::workflow::EditorWorkflow::default());
    NativeScriptHost::expose_resource::<SessionHandle>(&mut app).unwrap();
    NativeScriptHost::expose_resource::<acacia_editor_ui::surfaces::EditorSurfaces>(&mut app)
        .unwrap();
    NativeScriptHost::expose_resource::<acacia_editor_ui::workflow::EditorWorkflow>(&mut app)
        .unwrap();
    NativeScriptHost::wire(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        UICanvas {
            document,
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [1280.0, 720.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    );
    let mut scripts = PendingScriptFields::default();
    scripts.insert_authored_fields_with_enabled(
        "acacia_editor_ui::EditorShell".to_owned(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
        true,
    );
    app.world.add_component(entity, scripts);
    NativeScriptHost::attach_authored(&mut app).unwrap();
    app.run_once();
    for _ in 0..3 {
        app.update();
    }
    (app, thread, entity)
}

#[test]
fn authored_editor_mounts_and_tracks_the_session() {
    let (mut app, thread, entity) = fixture();
    let snapshot = thread.handle().read();
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let title = document.element_handle("project-name").unwrap();
        assert_eq!(
            acacia_ui::presentation_text(document, title).unwrap(),
            snapshot.snapshot.project_name
        );
        assert!(document.element_handle("hierarchy").is_some());
    }
    let undo = app
        .world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle("undo")
        .unwrap();
    let stream = app.world.resource_mut::<acacia_ui::UiActionStream>();
    stream.begin_frame();
    assert!(stream.push(
        entity,
        acacia_ui::UiActionSource {
            node: 0,
            element: undo
        },
        0,
        acacia_ui_api::UiActionKind::Command,
        acacia_ui_api::UiActionModifiers::EMPTY,
        acacia_ui_api::UiActionPayload::new(acacia_ui_api::UiActionPayloadData::Command(
            acacia_ui_api::UiActionCommand {
                action: acacia_ui_api::UiActionId::from_name("undo"),
                argument: acacia_ui_api::UiOptionValue::none(),
            }
        )),
    ));
    app.update();
    app.update();
    assert_eq!(thread.handle().read().snapshot.active_tool.id(), "select");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn asynchronous_rebuild_prompt_updates_without_a_session_mutation() {
    let (mut app, thread, entity) = fixture();
    let version = thread.handle().version();
    app.world
        .resource_mut::<acacia_editor_ui::workflow::EditorWorkflow>()
        .rebuild = Some((
        "Rebuild Plugins".to_owned(),
        "A Rust script changed.".to_owned(),
    ));
    app.update();
    app.update();
    assert_eq!(thread.handle().version(), version);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let title = document.element_handle("rebuild-title").unwrap();
        assert_eq!(
            acacia_ui::presentation_text(document, title).unwrap(),
            "Rebuild Plugins"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
