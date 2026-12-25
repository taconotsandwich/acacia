use acacia_app::{App, FrameDemand, FrameRenderMode, FrameUpdateMode, SortLayer, SortOrder, Time};
use acacia_editor_host::{
    project_init::empty_editor,
    session_thread::{SessionHandle, SessionThread},
    world_view::factory::create_headless_world_view,
};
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
    acacia_node::{NodeAsset, NodeAssetLoader},
    acacia_ui::UIPlugin,
    acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UIDocumentStore},
};

/// The most frames one wake of the editor may run. An editor that draws on
/// demand settles in a few; one that asks for a frame on every frame never
/// would, and that is a bug to report rather than a settle to wait out.
pub const FRAME_CAP: usize = 16;

/// How far the app's clock moves from one frame to the next. Something moving
/// on that clock asks for every frame until it is done, and a host paces those
/// frames by the display, so each frame here runs one refresh after the last.
pub const FRAME_SECS: f32 = 1.0 / 60.0;

/// Run the editor's frames after a wake the way a host that draws on demand
/// runs them: until nothing asks for another. The caller woke the editor, with
/// input or a change on the session thread, so one frame always runs.
///
/// A timer is not asking yet. Its deadline is on the wall clock and the app runs
/// on [`FRAME_SECS`] here, so a frame slow enough to outlast one says nothing
/// about the time the app sees. [`wait`] is what moves that time on to a timer.
///
/// Fails once [`FRAME_CAP`] frames still leave a frame asked for, naming what
/// the last of them left behind that asks for the next.
pub fn run_until_idle(app: &mut App) {
    let demand = app.world.resource::<FrameDemand>().clone();
    for _ in 1..FRAME_CAP {
        host_frame(app);
        if !demand.has_untimed_update_work() {
            return;
        }
    }
    let commands = host_frame(app);
    if !demand.has_untimed_update_work() {
        return;
    }
    let follow_ups = app
        .world
        .get_resource::<acacia_editor_ui::platform::EditorPlatform>()
        .map(|platform| platform.follow_ups.clone())
        .unwrap_or_default();
    panic!(
        "the editor still asks for a frame after {FRAME_CAP} frames; the last one asked \
         for the next frame for {follow_ups:?} and queued the window commands {commands:?}",
    );
}

/// Run one frame as the window backend runs it: take the demand it answers,
/// [`FRAME_SECS`] after the last frame, route the menu shortcuts of the keys it
/// holds, update, and carry out the window commands the update queued, which
/// the frame answers with.
///
/// The next input frame starts at once, so input a test adds afterwards lands
/// in the next frame, as input arriving between two frames does.
pub fn host_frame(app: &mut App) -> Vec<WindowCommand> {
    host_frame_after(app, FRAME_SECS)
}

/// [`host_frame`] for a frame `seconds` after the last, as a host runs the one
/// it woke for once nothing had asked for a frame meanwhile.
pub fn host_frame_after(app: &mut App, seconds: f32) -> Vec<WindowCommand> {
    app.world.resource::<FrameDemand>().take_work();
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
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

/// Run one frame with the pointer at `position`, the left button held or not.
pub fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let mut frames = app.world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, if pressed { &["LeftButton"] } else { &[] });
    host_frame(app);
}

/// Click at `position` and run the frames that follow.
pub fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    run_until_idle(app);
}

/// Let `seconds` pass with nothing happening, then run the frame a host wakes
/// for after them, a timer's or the next input's, and the frames it asks for.
pub fn wait(app: &mut App, seconds: f32) {
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    host_frame_after(app, seconds);
    if app.world.resource::<FrameDemand>().has_untimed_update_work() {
        run_until_idle(app);
    }
}

/// Activate the menu commands the frame's key presses are shortcuts of, before
/// the update that reads them, as a host without a native menu bar does: with
/// Control as the primary modifier. Every host routes them the same way here,
/// so a test of the shell gives one result on all of them.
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
    let mut menus = app.world.resource_mut::<WindowMenus>();
    for (input, text_focused) in inputs {
        menus.route_shortcut(&input, text_focused, false);
    }
}

/// Carry out one window command as the window backend does after the frame
/// that queued it, recording what it changes in the window's state. A headless
/// window has no clipboard, so a clipboard exchange is answered unavailable,
/// in the next frame, which the answer asks for.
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
    let mut windows = app.world.resource_mut::<Windows>();
    let primary = windows.primary;
    if let Some(state) = windows.get_mut(id) {
        change(state);
    }
    if id == primary {
        change(&mut app.world.resource_mut::<WindowState>());
    }
}

pub fn compiled_document_bytes(markup: &str) -> Vec<u8> {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "editor UI source must be compiled before benchmark execution"
    );
    let markup = [
        ("theme.css", include_str!("../../assets/ui/theme.css")),
        ("editor.css", include_str!("../../assets/ui/editor.css")),
        ("animation.css", include_str!("../../assets/ui/animation.css")),
        ("icons.css", include_str!("../../assets/ui/icons.css")),
    ]
    .into_iter()
    .fold(markup.to_owned(), |markup, (name, css)| {
        markup.replace(
            &format!("<link rel=\"stylesheet\" href=\"{name}\">"),
            &format!("<style>{css}</style>"),
        )
    });
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let entry = acacia_paths::engine_source_root().join("crates/acacia-editor-app/assets/ui/editor.html");
    let source = acacia_ui_compiler::source::resolve_ui_source(&entry, &markup).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_source(entry.to_str().unwrap(), &source, &manifest).unwrap();
    acacia_node::binary::write::write_binary(&compiled.0).unwrap()
}

pub fn prepare_document(destination: &std::path::Path) -> Result<(), String> {
    let bytes = compiled_document_bytes(include_str!("../../assets/ui/editor.html"));
    std::fs::write(destination.join("editor.acaciaui"), bytes).map_err(|error| error.to_string())
}

pub fn load_compiled_document(bytes: &[u8]) -> NodeAsset {
    NodeAssetLoader
        .load(bytes, &mut LoadContext::new(acacia_core::AssetId::new()))
        .unwrap()
}

pub fn load_document(markup: &str) -> NodeAsset {
    load_compiled_document(&compiled_document_bytes(markup))
}

/// The editor document with one visible text changed, so a reload replaces the
/// mounted document instead of repeating it.
pub fn edited_document() -> NodeAsset {
    load_document(&include_str!("../../assets/ui/editor.html").replace("Drop panels here", "Drop panels there"))
}

pub fn fixture() -> (App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        session.activate_tool("move");
        session
    })
    .unwrap();
    fixture_from(thread)
}

pub fn service_fixture() -> (App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let (_, session) = empty_editor().unwrap();
    service_fixture_with(session)
}

pub fn service_fixture_with(
    session: acacia_editor::session::EditorSession,
) -> (App, SessionThread, acacia_core::Entity) {
    service_fixture_in(session, acacia_editor::dock::controller::DockState::new())
}

/// The editor over live services whose dock is `dock`, as the shell builds
/// it, with the user's directories it was given.
pub fn service_fixture_in(
    session: acacia_editor::session::EditorSession,
    dock: acacia_editor::dock::controller::DockState,
) -> (App, SessionThread, acacia_core::Entity) {
    fixture_from(service_thread(session, dock))
}

/// [`service_fixture_with`] whose services can run the package editors this
/// binary links, in the editor's process as the shell's services do.
pub fn linked_service_fixture_with(
    session: acacia_editor::session::EditorSession,
) -> (App, SessionThread, acacia_core::Entity) {
    fixture_from(spawn_service_thread(
        session,
        acacia_editor::dock::controller::DockState::new(),
        true,
    ))
}

/// A session thread over live services for `session` whose dock is `dock`,
/// as the shell starts it, apart from the package editors it links: these
/// services run none.
pub fn service_thread(
    session: acacia_editor::session::EditorSession,
    dock: acacia_editor::dock::controller::DockState,
) -> SessionThread {
    spawn_service_thread(session, dock, false)
}

fn spawn_service_thread(
    session: acacia_editor::session::EditorSession,
    dock: acacia_editor::dock::controller::DockState,
    linked: bool,
) -> SessionThread {
    crate::initialize_editor_registry();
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
        .map(|services| {
            if linked {
                services.with_linked_editors(std::rc::Rc::new(acacia_editor_rs::LinkedEditorSession::default()))
            } else {
                services
            }
        })
        .map_err(Into::into)
    })
    .unwrap()
}

/// Take this test's turn at the managed editor session. The process holds one
/// C# startup session, and a test that stops its editor retires it, so a test
/// that loads C# editor code holds the turn until its session thread stops.
pub fn managed_session_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn fixture_from(thread: SessionThread) -> (App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    fixture_with(thread, |app| {
        app.add_plugin(UIPlugin);
    })
}

/// [`fixture_from`] with the UI plugins `install_ui` adds in place of the
/// headless [`UIPlugin`], such as a renderer drawing the shell offscreen.
pub fn fixture_with(
    thread: SessionThread,
    install_ui: impl FnOnce(&mut App),
) -> (App, SessionThread, acacia_core::Entity) {
    let loaded = if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        let directory = std::path::PathBuf::from(
            std::env::var_os("ACACIA_BENCH_FIXTURE")
                .expect("the benchmark registry must provide the prepared editor fixture"),
        );
        let bytes = std::fs::read(directory.join("editor.acaciaui"))
            .expect("the benchmark build must compile the editor UI fixture");
        load_compiled_document(&bytes)
    } else {
        load_document(include_str!("../../assets/ui/editor.html"))
    };
    fixture_with_document(thread, install_ui, loaded)
}

pub fn fixture_with_document(
    thread: SessionThread,
    install_ui: impl FnOnce(&mut App),
    loaded: NodeAsset,
) -> (App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    acacia_runtime::retain_managed_pinvoke_exports();
    let id = acacia_core::AssetId::new();
    let document = Handle::new(id);
    assert!(acacia_loader::engine::handle_set_loading(&document));
    assert!(acacia_loader::engine::handle_set_loaded(&document, loaded));
    let mut app = App::new();
    // The editor draws only when something changed
    // (`settings/player/player.acaciadata`), and so do its tests.
    {
        let demand = app.world.resource::<FrameDemand>();
        demand.set_update_mode(FrameUpdateMode::OnDemand);
        demand.set_render_mode(FrameRenderMode::OnDemand);
    }
    // The app's clock, which only the frames move: one refresh each.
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
        UICanvas::default()
            .with_document_id(document)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution([1280.0, 720.0])
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size([1.0, 1.0])
            .with_depth_test(false)
            .with_face_camera(false),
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
        acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "dock-area").unwrap(),
        )
        .unwrap()
    };
    dock.set_area(area.width.get(), area.height.get());
    dock.resolve();
    let mut editor_dock = app.world.resource_mut::<acacia_editor_ui::dock::EditorDock>();
    let frame = editor_dock.frames.get_mut(&0).unwrap();
    frame.leaves = dock.layout().leaves.iter().map(|leaf| dock.leaf(leaf)).collect();
    frame.splitters = dock.layout().splitters.clone();
    run_until_idle(&mut app);
    (app, thread, entity)
}

/// Receive the ordinary transport before layout, as the app's surfaces
/// receiver does. Tests supply the dock and declaration views themselves;
/// the rendering payloads require no consumer in this headless fixture.
fn receive_session_presentation(world: &mut acacia_ecs::World) {
    let frame = world.resource::<SessionHandle>().take_frame();
    if let Some(frame) = frame {
        acacia_editor_host::presentation::apply_editor_dom_ops(world, &frame.presentation);
    }
}
