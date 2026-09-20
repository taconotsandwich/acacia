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

fn load_document(markup: &str) -> acacia_ui::CompiledUiDocument {
    let markup = markup.replace(
        "<link rel=\"stylesheet\" href=\"editor.css\">",
        &format!("<style>{}</style>", include_str!("../../../ui/editor.css")),
    );
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled =
        acacia_ui_compiler::compile_ui_document("assets/ui/editor.html", &markup, &manifest)
            .unwrap();
    CompiledUiDocumentLoader
        .load(
            &compiled.to_bytes(),
            &mut LoadContext::new(acacia_core::AssetId::new()),
        )
        .unwrap()
}

fn fixture() -> (App, SessionThread, acacia_core::Entity) {
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        session.activate_tool("move");
        session
    })
    .unwrap();
    fixture_from(thread)
}

fn service_fixture() -> (App, SessionThread, acacia_core::Entity) {
    let (_, session) = empty_editor().unwrap();
    service_fixture_with(session)
}

fn service_fixture_with(
    session: acacia_editor::session::EditorSession,
) -> (App, SessionThread, acacia_core::Entity) {
    use acacia_editor_host::{
        editor_services::{EditorServiceInputs, EditorServices},
        render_coordinator::VisibleRenderers,
        viewport_contract::ViewportRenderer,
    };
    let thread = SessionThread::spawn_services(move || {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            renderers: VisibleRenderers {
                viewport: ViewportRenderer::new(1, 1),
                asset_preview: ViewportRenderer::new(1, 1),
                game_view: ViewportRenderer::new(1, 1),
            },
            thumbnail_renderer: ViewportRenderer::new(1, 1),
            logs,
        })
    })
    .unwrap();
    fixture_from(thread)
}

fn fixture_from(thread: SessionThread) -> (App, SessionThread, acacia_core::Entity) {
    let loaded = load_document(include_str!("../../../ui/editor.html"));
    let id = acacia_core::AssetId::new();
    let document = Handle::new(id);
    assert!(document.set_loading());
    assert!(document.set_loaded(loaded));
    let mut app = App::new();
    app.world.register_event::<acacia_loader::AssetEvent>();
    app.add_plugin(UiPlugin);
    let primary = WindowState {
        width: 1280,
        height: 720,
        ..WindowState::default()
    };
    app.add_resource(Windows::from_primary(primary.clone()));
    app.add_resource(primary);
    app.add_resource(WindowCommands::default());
    app.add_resource(acacia_window::WindowMenus::default());
    NativeScriptHost::expose_resource::<acacia_window::WindowMenus>(&mut app).unwrap();
    NativeScriptHost::expose_resource::<Windows>(&mut app).unwrap();
    app.add_resource(acacia_window::WindowInputFrames::default());
    NativeScriptHost::expose_resource::<acacia_window::WindowInputFrames>(&mut app).unwrap();
    app.add_resource(acacia_input::InputResource::new());
    app.add_resource(thread.handle());
    app.add_resource(acacia_editor_ui::authoring::EditorAuthoring::default());
    NativeScriptHost::expose_resource::<acacia_editor_ui::authoring::EditorAuthoring>(&mut app)
        .unwrap();
    let mut dock = acacia_editor::dock::controller::DockState::new();
    dock.set_area(1280.0, 674.0);
    dock.resolve();
    let mut ui_dock = acacia_editor_ui::dock::EditorDock::default();
    ui_dock.frames.insert(
        0,
        acacia_editor_ui::dock::DockFrame {
            owner: acacia_editor::dock::controller::DockWindow::Main,
            leaves: dock
                .layout()
                .leaves
                .iter()
                .map(|leaf| dock.leaf(leaf))
                .collect(),
            splitters: dock.layout().splitters.clone(),
            menu: dock.window_menu_entries(),
            drop_rect: None,
        },
    );
    app.add_resource(ui_dock);
    NativeScriptHost::expose_resource::<acacia_editor_ui::dock::EditorDock>(&mut app).unwrap();
    app.add_resource(acacia_editor_ui::surfaces::EditorSurfaces::default());
    app.add_resource(acacia_editor_ui::thumbnails::EditorThumbnails::default());
    NativeScriptHost::expose_resource::<acacia_editor_ui::thumbnails::EditorThumbnails>(&mut app)
        .unwrap();
    app.add_resource(acacia_editor_ui::workflow::EditorWorkflow::default());
    app.add_resource(acacia_editor_ui::platform::EditorPlatform::default());
    app.add_resource(acacia_editor_ui::profiler::EditorProfiler::default());
    NativeScriptHost::expose_resource::<acacia_editor_ui::platform::EditorPlatform>(&mut app)
        .unwrap();
    NativeScriptHost::expose_resource::<acacia_editor_ui::profiler::EditorProfiler>(&mut app)
        .unwrap();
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
    let area = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui::presentation_element_rect(
            &app.world,
            document,
            document.element_handle("dock-area").unwrap(),
        )
        .unwrap()
    };
    dock.set_area(area.width.get(), area.height.get());
    dock.resolve();
    let frame = app
        .world
        .resource_mut::<acacia_editor_ui::dock::EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap();
    frame.leaves = dock
        .layout()
        .leaves
        .iter()
        .map(|leaf| dock.leaf(leaf))
        .collect();
    frame.splitters = dock.layout().splitters.clone();
    settle(&mut app);
    (app, thread, entity)
}

#[test]
fn document_reload_rebinds_surfaces_and_session_presentation() {
    let (mut app, thread, entity) = fixture();
    let (instance, generation, old_surface) = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        (
            document.document_instance(),
            document.generation(),
            document.element_handle("world-surface").unwrap(),
        )
    };
    let handle = app
        .world
        .get_component::<UICanvas>(entity)
        .unwrap()
        .document
        .clone();
    let markup = include_str!("../../../ui/editor.html").replace("Save All", "Save Everything");
    assert!(handle.reload_with(load_document(&markup)));
    app.world
        .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
    for _ in 0..6 {
        app.update();
    }
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(document.document_instance(), instance);
        assert_ne!(document.generation(), generation);
        let surface = document.element_handle("world-surface").unwrap();
        assert_ne!(surface, old_surface);
        let surfaces = app
            .world
            .resource::<acacia_editor_ui::surfaces::EditorSurfaces>();
        assert!(surfaces
            .targets
            .iter()
            .any(|target| target.element == surface));
        assert!(!surfaces
            .targets
            .iter()
            .any(|target| target.element == old_surface));
        let title = document.element_handle("project-name").unwrap();
        assert_eq!(
            acacia_ui::presentation_text(document, title).unwrap(),
            thread.handle().read().snapshot.project_name
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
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
            element: undo,
            ..Default::default()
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

fn settle(app: &mut App) {
    for _ in 0..4 {
        app.update();
    }
}

fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(
        PRIMARY_WINDOW_ID,
        position,
        if pressed { &["LeftButton"] } else { &[] },
    );
    app.update();
}

fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    settle(app);
}

fn position_source(
    app: &App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
) -> acacia_ui::UiActionSource {
    let snapshot = thread.handle().read();
    let structure =
        acacia_editor::presentation::asset_structure::AssetStructurePanel::from_snapshot(
            &snapshot.snapshot,
        );
    let panel = acacia_editor::presentation::inspector::InspectorPanel::from_snapshot(
        &snapshot.snapshot,
        &structure,
    );
    let row = panel
        .rows
        .iter()
        .find(|row| row.field_key == "position")
        .unwrap_or_else(|| panic!("position field missing: {:?}", panel.rows));
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let view = document.element_handle("inspector-fields").unwrap();
    let field = document
        .collection_item_handle(
            view,
            &acacia_ui::UiSelectionKey::Text(row.stamp.clone()),
            "field-channel-0",
        )
        .unwrap();
    acacia_ui::UiActionSource::new(document, document.resolve(field).unwrap())
}

fn type_field(
    app: &mut App,
    entity: acacia_core::Entity,
    source: &acacia_ui::UiActionSource,
    value: &str,
) {
    let store = app.world.resource_mut::<UiDocumentStore>();
    acacia_ui::set_presentation_text(store.get_mut(entity).unwrap(), source.element, value)
        .unwrap();
    let stream = app.world.resource_mut::<acacia_ui::UiActionStream>();
    stream.begin_frame();
    let value = stream.push_text(value).unwrap();
    assert!(stream.push(
        entity,
        source.clone(),
        0,
        acacia_ui_api::UiActionKind::TextChanged,
        acacia_ui_api::UiActionModifiers::EMPTY,
        acacia_ui_api::UiActionPayload::new(acacia_ui_api::UiActionPayloadData::Text(value))
    ));
    settle(app);
}

fn submit_field(app: &mut App, entity: acacia_core::Entity, source: acacia_ui::UiActionSource) {
    finish_field(app, entity, source, acacia_ui_api::UiActionKind::Submit);
}

fn finish_field(
    app: &mut App,
    entity: acacia_core::Entity,
    source: acacia_ui::UiActionSource,
    kind: acacia_ui_api::UiActionKind,
) {
    let stream = app.world.resource_mut::<acacia_ui::UiActionStream>();
    stream.begin_frame();
    assert!(stream.push(
        entity,
        source,
        0,
        kind,
        acacia_ui_api::UiActionModifiers::EMPTY,
        acacia_ui_api::UiActionPayload::new(acacia_ui_api::UiActionPayloadData::Command(
            acacia_ui_api::UiActionCommand {
                action: acacia_ui_api::UiActionId::from_name("submit"),
                argument: acacia_ui_api::UiOptionValue::none()
            }
        ))
    ));
    settle(app);
}

#[test]
fn inspector_channel_edit_commits_once_and_rejects_invalid_input() {
    let (mut app, thread, entity) = fixture();
    assert!(thread
        .handle()
        .command(|session| session.new_world(None))
        .unwrap()
        .is_success());
    assert!(thread
        .handle()
        .command(|session| session.create_node())
        .unwrap()
        .is_success());
    settle(&mut app);
    let before = thread
        .handle()
        .read()
        .snapshot
        .selected_node_position
        .clone();
    let source = position_source(&app, &thread, entity);
    type_field(&mut app, entity, &source, "12.5");
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        before,
        "typing must not create partial edits"
    );
    submit_field(&mut app, entity, source);
    let after = thread
        .handle()
        .read()
        .snapshot
        .selected_node_position
        .clone();
    assert_ne!(after, before);
    assert!(after.contains("12.5"), "{after}");
    let source = position_source(&app, &thread, entity);
    let displayed = acacia_ui::presentation_text(
        app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
        source.element,
    )
    .unwrap();
    type_field(&mut app, entity, &source, "not a number");
    submit_field(&mut app, entity, source.clone());
    assert_eq!(
        acacia_ui::presentation_text(
            app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
            source.element
        )
        .unwrap(),
        displayed
    );
    type_field(&mut app, entity, &source, "99");
    finish_field(
        &mut app,
        entity,
        source.clone(),
        acacia_ui_api::UiActionKind::Cancel,
    );
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        after
    );
    assert_eq!(
        acacia_ui::presentation_text(
            app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
            source.element
        )
        .unwrap(),
        displayed
    );
    let snapshot = thread.handle().read();
    assert_eq!(snapshot.snapshot.selected_node_position, after);
    assert!(!snapshot
        .snapshot
        .presentation
        .inspector
        .field_feedback
        .message
        .is_empty());
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        before,
        "one undo must restore the entire field edit"
    );
    settle(&mut app);
    assert_eq!(
        acacia_ui::presentation_binding(
            app.world.resource::<UiDocumentStore>().get(entity).unwrap(),
            acacia_ui_api::UiBindingId::from_name("inspector-error"),
        )
        .unwrap(),
        Some(acacia_ui::UiBindingValue::Text(String::new())),
        "undo must hide feedback for the rejected value's obsolete edit stamp"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn inspector_draft_cannot_edit_a_new_selection() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .command(|session| session.new_world(None))
        .unwrap();
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    settle(&mut app);
    let original_node = thread.handle().read().snapshot.selected_node_id.clone();
    let source = position_source(&app, &thread, entity);
    type_field(&mut app, entity, &source, "77");
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    settle(&mut app);
    let selected = thread.handle().read();
    assert_ne!(selected.snapshot.selected_node_id, original_node);
    let before = selected.snapshot.selected_node_position.clone();
    submit_field(&mut app, entity, source);
    assert_eq!(
        thread.handle().read().snapshot.selected_node_position,
        before
    );
    assert!(!thread
        .handle()
        .read()
        .snapshot
        .presentation
        .inspector
        .field_feedback
        .message
        .is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[path = "editor/dock.rs"]
mod dock;

#[path = "editor/activity.rs"]
mod activity;

#[path = "editor/profiler.rs"]
mod profiler;

#[path = "editor/asset_actions.rs"]
mod asset_actions;
#[path = "editor/asset_browser.rs"]
mod asset_browser;
#[path = "editor/browser.rs"]
mod browser;

#[path = "editor/notifications.rs"]
mod notifications;

#[path = "editor/menus.rs"]
mod menus;

#[path = "editor/projects.rs"]
mod projects;

#[path = "editor/authoring.rs"]
mod authoring;

#[path = "editor/modal.rs"]
mod modal;

#[path = "editor/viewport.rs"]
mod viewport;

#[path = "editor/asset_preview.rs"]
mod asset_preview;

#[path = "editor/ui_documents.rs"]
mod ui_documents;

#[path = "editor/structure_editing.rs"]
mod structure_editing;

#[path = "editor/tree_drag.rs"]
mod tree_drag;

#[path = "editor/asset_drag.rs"]
mod asset_drag;

#[path = "editor/hierarchy.rs"]
mod hierarchy;

#[path = "editor/pickers.rs"]
mod pickers;

#[path = "editor/fields.rs"]
mod fields;
