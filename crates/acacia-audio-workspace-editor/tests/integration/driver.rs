use acacia_app::{App, FrameDemand, FrameRenderMode, FrameUpdateMode, Time};
use acacia_editor_host::session_thread::{SessionHandle, SessionThread};
use acacia_editor_host::world_view::factory::create_headless_world_view;
use acacia_loader::{
    Handle,
    loader::{AssetLoader, LoadContext},
};
use acacia_runtime::NativeScriptHost;
use acacia_script_fields::PendingScriptFields;
use acacia_window::{
    PRIMARY_WINDOW_ID, WindowClipboardOutcome, WindowClipboardResult, WindowCommand, WindowCommands, WindowEvent,
    WindowEventKind, WindowId, WindowInputFrames, WindowMenus, WindowState, Windows,
};
use {
    acacia_ui::UIPlugin,
    acacia_ui_core::CompiledUIDocumentLoader,
    acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UIDocumentStore},
};

const FRAME_CAP: usize = 16;
const FRAME_SECS: f32 = 1.0 / 60.0;

pub(crate) fn run_until_idle(app: &mut App) {
    let demand = app.world.resource::<FrameDemand>().clone();
    for _ in 1..FRAME_CAP {
        host_frame(app);
        if !demand.has_untimed_update_work() {
            return;
        }
    }
    let published = published_documents(app);
    let commands = host_frame(app);
    if !demand.has_untimed_update_work() {
        return;
    }
    let news = published != published_documents(app)
        || app
            .world
            .get_resource::<acacia_ui_script::UIPresentationSnapshot>()
            .is_some_and(|snapshot| !snapshot.command_results().is_empty());
    let follow_ups = app
        .world
        .get_resource::<acacia_editor_ui::platform::EditorPlatform>()
        .map(|platform| platform.follow_ups.clone())
        .unwrap_or_default();
    panic!(
        "the editor still asks for a frame after {FRAME_CAP} frames; the last one {}, {}, asked \
         for the next frame for {follow_ups:?} and queued the window commands {commands:?}",
        if news {
            "published snapshot news"
        } else {
            "published no snapshot news"
        },
        if unread_actions(app) {
            "left actions unread"
        } else {
            "left no action unread"
        },
    );
}

pub(crate) fn host_frame(app: &mut App) -> Vec<WindowCommand> {
    host_frame_after(app, FRAME_SECS)
}

fn host_frame_after(app: &mut App, seconds: f32) -> Vec<WindowCommand> {
    app.world.resource::<FrameDemand>().take_work();
    app.world
        .resource_mut::<Time>()
        .advance_seconds_before_schedule(seconds);
    route_menu_shortcuts(app);
    app.update();
    let commands = std::mem::take(&mut app.world.resource_mut::<WindowCommands>().queue);
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    for command in &commands {
        apply_window_command(app, command);
    }
    commands
}

fn route_menu_shortcuts(app: &mut App) {
    let inputs: Vec<_> = app
        .world
        .resource::<WindowInputFrames>()
        .iter()
        .filter(|(_, input)| input.focused() && !input.key_presses().is_empty())
        .map(|(id, input)| {
            let text_focused = app
                .world
                .resource::<Windows>()
                .get(id)
                .is_some_and(|state| state.text_input_enabled);
            (input.clone(), text_focused)
        })
        .collect();
    let menus = app.world.resource_mut::<WindowMenus>();
    for (input, text_focused) in inputs {
        menus.route_shortcut(&input, text_focused, false);
    }
}

fn apply_window_command(app: &mut App, command: &WindowCommand) {
    match command {
        WindowCommand::SetCursorVisible { id, visible } => {
            update_window(app, *id, |state| state.cursor_visible = *visible)
        }
        WindowCommand::SetCursorGrab { id, mode } => update_window(app, *id, |state| state.cursor_grab = *mode),
        WindowCommand::SetCursorIcon { id, .. } | WindowCommand::SetCursorImage { id, .. } => {
            update_window(app, *id, |state| state.record_pointer_command(command))
        }
        WindowCommand::SetTextInputPurpose { id, purpose } => {
            update_window(app, *id, |state| state.text_input_purpose = *purpose)
        }
        WindowCommand::SetTextInputEnabled { id, enabled } => {
            update_window(app, *id, |state| state.text_input_enabled = *enabled)
        }
        WindowCommand::SetImeCandidateArea { id, area } => {
            update_window(app, *id, |state| state.ime_candidate_area = *area)
        }
        WindowCommand::ReadClipboardText { id, request } | WindowCommand::WriteClipboardText { id, request, .. } => {
            app.world.resource_mut::<WindowInputFrames>().ingest(&WindowEvent {
                id: *id,
                kind: WindowEventKind::Clipboard(WindowClipboardResult {
                    request: *request,
                    outcome: WindowClipboardOutcome::Unavailable,
                }),
            });
            app.world.resource::<FrameDemand>().request_frame();
        }
        other => panic!("the editor queued {other:?}, which a headless window cannot carry out"),
    }
}

fn update_window(app: &mut App, id: WindowId, change: impl Fn(&mut WindowState)) {
    let windows = app.world.resource_mut::<Windows>();
    let primary = windows.primary;
    if let Some(state) = windows.get_mut(id) {
        change(state);
    }
    if id == primary {
        change(app.world.resource_mut::<WindowState>());
    }
}

fn published_documents(app: &App) -> Option<(Vec<acacia_ui_script::UIDocumentSnapshot>, Vec<u8>)> {
    app.world
        .get_resource::<acacia_ui_script::UIPresentationSnapshot>()
        .map(|snapshot| (snapshot.documents().to_vec(), snapshot.arena().to_vec()))
}

fn unread_actions(app: &App) -> bool {
    let (Some(queue), Some(cursor)) = (
        app.world.get_resource::<acacia_events::EngineEventQueue>(),
        app.world.get_resource::<acacia_ui_script::UIScriptActionCursor>(),
    ) else {
        return false;
    };
    queue
        .iter_from(acacia_events::EventBlock::UI_MASK, cursor.cursor().value())
        .next()
        .is_some()
}

fn compiled_document_bytes(markup: &str) -> Vec<u8> {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "editor UI source must be compiled before benchmark execution"
    );
    let markup = [
        (
            "theme.css",
            include_str!("../../../acacia-editor-app/assets/ui/theme.css"),
        ),
        (
            "editor.css",
            include_str!("../../../acacia-editor-app/assets/ui/editor.css"),
        ),
        (
            "animation.css",
            include_str!("../../../acacia-editor-app/assets/ui/animation.css"),
        ),
        (
            "icons.css",
            include_str!("../../../acacia-editor-app/assets/ui/icons.css"),
        ),
    ]
    .into_iter()
    .fold(markup.to_owned(), |markup, (name, css)| {
        markup.replace(
            &format!("<link rel=\"stylesheet\" href=\"{name}\">"),
            &format!("<style>{css}</style>"),
        )
    });
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|root| root.join("crates/acacia-editor-app/assets/ui/editor.html"))
        .find(|entry| entry.is_file())
        .expect("editor UI source in the workspace");
    let source = acacia_ui_compiler::source::resolve_ui_source(&entry, &markup).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_source(entry.to_str().unwrap(), &source, &manifest).unwrap();
    compiled.to_bytes()
}

fn load_compiled_document(bytes: &[u8]) -> acacia_ui_core::CompiledUIDocument {
    CompiledUIDocumentLoader
        .load(bytes, &mut LoadContext::new(acacia_core::AssetId::new()))
        .unwrap()
}

fn load_document(markup: &str) -> acacia_ui_core::CompiledUIDocument {
    load_compiled_document(&compiled_document_bytes(markup))
}

pub(crate) fn prepare_document(destination: &std::path::Path) -> Result<(), String> {
    let bytes = compiled_document_bytes(include_str!("../../../acacia-editor-app/assets/ui/editor.html"));
    std::fs::write(destination.join("editor.acaciaui"), bytes).map_err(|error| error.to_string())
}

pub(crate) fn fixture_from(thread: SessionThread) -> (App, SessionThread, acacia_core::Entity) {
    fixture_with(thread, |app| {
        app.add_plugin(UIPlugin);
    })
}

pub(crate) fn service_fixture_with(
    session: acacia_editor::session::EditorSession,
) -> (App, SessionThread, acacia_core::Entity) {
    service_fixture_in(session, acacia_editor::dock::controller::DockState::new())
}

fn service_fixture_in(
    session: acacia_editor::session::EditorSession,
    dock: acacia_editor::dock::controller::DockState,
) -> (App, SessionThread, acacia_core::Entity) {
    fixture_from(service_thread(session, dock))
}

fn service_thread(
    session: acacia_editor::session::EditorSession,
    dock: acacia_editor::dock::controller::DockState,
) -> SessionThread {
    use acacia_editor_host::editor_services::{EditorServiceInputs, EditorServices};
    SessionThread::spawn_services(move || {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
            managed_editor: Default::default(),
            dock,
            world_views: Some(acacia_editor_host::world_view::WorldViews {
                viewport: create_headless_world_view(1, 1),
                asset_preview: create_headless_world_view(1, 1),
                game_view: create_headless_world_view(1, 1),
                thumbnails: create_headless_world_view(1, 1),
            }),
            logs,
        })
        .map_err(Into::into)
    })
    .unwrap()
}

pub(crate) fn managed_session_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn fixture_with(thread: SessionThread, install_ui: impl FnOnce(&mut App)) -> (App, SessionThread, acacia_core::Entity) {
    let loaded = if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        let directory = std::path::PathBuf::from(
            std::env::var_os("ACACIA_BENCH_FIXTURE")
                .expect("the benchmark registry must provide the prepared editor fixture"),
        );
        let bytes = std::fs::read(directory.join("editor.acaciaui"))
            .expect("the benchmark build must compile the editor UI fixture");
        load_compiled_document(&bytes)
    } else {
        load_document(include_str!("../../../acacia-editor-app/assets/ui/editor.html"))
    };
    fixture_with_document(thread, install_ui, loaded)
}

fn fixture_with_document(
    thread: SessionThread,
    install_ui: impl FnOnce(&mut App),
    loaded: acacia_ui_core::CompiledUIDocument,
) -> (App, SessionThread, acacia_core::Entity) {
    acacia_runtime::retain_managed_pinvoke_exports();
    let id = acacia_core::AssetId::new();
    let document = Handle::new(id);
    assert!(document.set_loading());
    assert!(document.set_loaded(loaded));
    let mut app = App::new();
    {
        let demand = app.world.resource::<FrameDemand>();
        demand.set_update_mode(FrameUpdateMode::OnDemand);
        demand.set_render_mode(FrameRenderMode::OnDemand);
    }
    app.add_resource(Time::new());
    app.world.register_event::<acacia_loader::AssetEvent>();
    install_ui(&mut app);
    app.add_exclusive_system(acacia_ecs::Phase::EarlyUpdate, receive_session_presentation);
    acacia_editor_ui::managed_windows::install(&mut app);
    acacia_editor_ui::game_text::install(&mut app);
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
    NativeScriptHost::expose_resource::<acacia_window::TextInputClaims>(&mut app).unwrap();
    NativeScriptHost::expose_resource::<acacia_editor_ui::game_text::GameTextInput>(&mut app).unwrap();
    app.add_plugin(acacia_input::InputPlugin);
    app.add_resource(thread.handle());
    app.add_resource(acacia_editor_ui::authoring::EditorAuthoring::default());
    NativeScriptHost::expose_resource::<acacia_editor_ui::authoring::EditorAuthoring>(&mut app).unwrap();
    let mut dock = acacia_editor::dock::controller::DockState::new();
    dock.set_area(1280.0, 674.0);
    dock.resolve();
    let mut ui_dock = acacia_editor_ui::dock::EditorDock::default();
    ui_dock.frames.insert(
        0,
        acacia_editor_ui::dock::DockFrame {
            owner: acacia_editor::dock::controller::DockWindow::Main,
            leaves: dock.layout().leaves.iter().map(|leaf| dock.leaf(leaf)).collect(),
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
    NativeScriptHost::expose_resource::<acacia_editor_ui::thumbnails::EditorThumbnails>(&mut app).unwrap();
    app.add_resource(acacia_editor_ui::workflow::EditorWorkflow::default());
    app.add_resource(acacia_editor_ui::platform::EditorPlatform::default());
    app.add_resource(acacia_editor_ui::profiler::EditorProfiler::default());
    NativeScriptHost::expose_resource::<acacia_editor_ui::platform::EditorPlatform>(&mut app).unwrap();
    NativeScriptHost::expose_resource::<acacia_editor_ui::profiler::EditorProfiler>(&mut app).unwrap();
    NativeScriptHost::expose_resource::<SessionHandle>(&mut app).unwrap();
    NativeScriptHost::expose_resource::<acacia_editor_ui::surfaces::EditorSurfaces>(&mut app).unwrap();
    NativeScriptHost::expose_resource::<acacia_editor_ui::workflow::EditorWorkflow>(&mut app).unwrap();
    NativeScriptHost::wire(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        UICanvas {
            document_id: document,
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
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
            clock: None,
        },
    );
    let mut scripts = PendingScriptFields::default();
    scripts.insert_authored_fields_with_enabled(
        "acacia_editor_ui::EditorShell".to_owned(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        true,
    );
    app.world.add_component(entity, scripts);
    NativeScriptHost::attach_authored(&mut app).unwrap();
    app.run_once();
    run_until_idle(&mut app);
    let area = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::presentation_element_rect(&app.world, document, document.element_handle("dock-area").unwrap())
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
    frame.leaves = dock.layout().leaves.iter().map(|leaf| dock.leaf(leaf)).collect();
    frame.splitters = dock.layout().splitters.clone();
    run_until_idle(&mut app);
    (app, thread, entity)
}

fn receive_session_presentation(world: &mut acacia_ecs::World) {
    if let Some(frame) = world.resource::<SessionHandle>().take_frame() {
        acacia_ui_script::apply_presentation_messages(world, &frame.presentation);
    }
}
