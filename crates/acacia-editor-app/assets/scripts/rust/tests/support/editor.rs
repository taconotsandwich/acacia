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

pub fn load_document(markup: &str) -> acacia_ui::CompiledUiDocument {
    let markup = markup.replace(
        "<link rel=\"stylesheet\" href=\"editor.css\">",
        &format!(
            "<style>{}</style>",
            include_str!("../../../../ui/editor.css")
        ),
    );
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/editor.html");
    let source = acacia_ui_compiler::source::resolve_ui_source(&entry, &markup).unwrap();
    let compiled =
        acacia_ui_compiler::compile_ui_source(entry.to_str().unwrap(), &source, &manifest).unwrap();
    CompiledUiDocumentLoader
        .load(
            &compiled.to_bytes(),
            &mut LoadContext::new(acacia_core::AssetId::new()),
        )
        .unwrap()
}

/// The editor document with one visible text changed, so a reload replaces the
/// mounted document instead of repeating it.
pub fn edited_document() -> acacia_ui::CompiledUiDocument {
    load_document(
        &include_str!("../../../../ui/editor.html")
            .replace("Drop panels here", "Drop panels there"),
    )
}

pub fn fixture() -> (App, SessionThread, acacia_core::Entity) {
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        session.activate_tool("move");
        session
    })
    .unwrap();
    fixture_from(thread)
}

pub fn service_fixture() -> (App, SessionThread, acacia_core::Entity) {
    let (_, session) = empty_editor().unwrap();
    service_fixture_with(session)
}

pub fn service_fixture_with(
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

pub fn fixture_from(thread: SessionThread) -> (App, SessionThread, acacia_core::Entity) {
    let loaded = load_document(include_str!("../../../../ui/editor.html"));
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
    NativeScriptHost::expose_resource::<WindowCommands>(&mut app).unwrap();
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
            avatar: None,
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
    for _ in 0..4 {
        app.update();
    }
    (app, thread, entity)
}
