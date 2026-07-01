use std::cell::RefCell;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use acacia_console::{ConsoleTracingLayer, LogCollector};
use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::protocol;
use acacia_editor::recent::LauncherService;
use acacia_editor::service::EditorJobId;
#[cfg(test)]
use acacia_editor::service::{EditorCommandResult, EditorService};
#[cfg(test)]
use acacia_editor::state::AssetEntry;
use slint::ComponentHandle;
#[cfg(test)]
use slint::Model;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::dock::bind::DockState;
use crate::managed_editor::ManagedEditorDeclarations;
use crate::thumbnails::ThumbnailCache;
#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::ViewportRenderer;
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::ViewportRenderer;
use crate::*;
use acacia_editor_manifest::build_builtin_manifest;
use acacia_editor_runtime::RuntimePlayBackend;

mod app_state;
mod asset_actions;
mod build_actions;
mod build_jobs;
mod command_helpers;
mod console;
mod console_actions;
mod dock_actions;
mod floating_forwarders;
mod game_view;
mod inspector_actions;
mod inspector_helpers;
mod live_control;
mod live_response;
mod live_route;
mod managed_declarations;
mod model_helpers;
mod play_actions;
mod play_runtime;
mod play_session;
mod profiler_actions;
mod project_actions;
mod project_capabilities;
mod project_paths;
mod project_settings;
mod recent_projects;
mod refresh;
mod render_timer;
mod script_build;
mod selection_helpers;
mod shell_actions;
mod smoke_checks;
mod smoke_mode;
mod startup_host;
mod startup_packages;
mod surface_sync;
mod timeline_actions;
mod viewport_input;
mod viewport_preview;
mod viewport_reflect;
mod viewport_startup;
mod viewport_surfaces;
mod window_lifecycle;
mod world_actions;
mod world_lifecycle;

use self::app_state::*;
use self::asset_actions::wire_asset_actions;
use self::build_actions::wire_build_actions;
use self::build_jobs::{BuildScriptsCompletion, PlatformBuildMessage};
#[cfg(test)]
use self::command_helpers::note_settings_apply_on_next_play;
#[cfg(test)]
use self::command_helpers::parse_labels;
use self::console::{
    push_console_entry_synced, push_console_error, push_missing_runtime_data_notice,
};
use self::console_actions::wire_console_actions;
use self::dock_actions::{restore_floating_panels, wire_dock};
#[cfg(test)]
use self::game_view::{
    game_view_profile, game_view_profile_labels, panel_point_to_buffer_px, RenderBufferMetrics,
};
#[cfg(test)]
use self::game_view::{
    game_view_render_metrics, game_view_render_metrics_with_fallback, ViewportSurfaceMetrics,
};
use self::game_view::{seed_game_view_profiles, wire_game_view_actions};
use self::inspector_actions::wire_inspector_actions;
use self::live_control::control_dispatch_on_ui;
#[cfg(test)]
use self::live_response::encode_png;
#[cfg(test)]
use self::live_route::{parse_live_route, LiveRoute, LiveSurface, PlayAction};
use self::managed_declarations::{
    load_managed_editor_declarations, managed_menu_entries, managed_window_panels,
    node_create_menu_entries,
};
use self::play_actions::wire_play_actions;
#[cfg(test)]
use self::play_session::play_can_step_one_state;
use self::play_session::PlaySessionState;
#[cfg(test)]
use self::play_session::{play_should_step_state, viewport_should_consume_play_snapshot};
use self::profiler_actions::wire_profiler_actions;
use self::project_actions::wire_project_actions;
#[cfg(test)]
use self::project_capabilities::{
    build_target_for_project, editor_package_capabilities_for_project,
    enabled_build_targets_for_project, host_target_index, host_target_token,
    render_authoring_capabilities_for_project, sync_build_targets_for_project,
    EditorPackageCapabilities,
};
use self::project_capabilities::{
    panel_availability_for_project, sync_package_capabilities_for_project,
};
use self::project_paths::loaded_project_root;
#[cfg(test)]
use self::project_paths::{node_asset_stem, unique_asset_stem};
#[cfg(test)]
use self::project_paths::{
    project_path_matches_current, project_relative_path, save_world_as_filename_seed,
    unique_folder_name, world_open_argument,
};
#[cfg(test)]
use self::project_settings::project_settings_categories;
use self::recent_projects::refresh_recent_project_rows;
use self::refresh::apply_refresh;
use self::shell_actions::wire_shell_actions;
use self::startup_host::{build_startup_host, startup_project_path};
#[cfg(test)]
use self::startup_packages::missing_editor_packages_for_project;
use self::startup_packages::validate_startup_editor_package_support;
use self::surface_sync::sync_all_surfaces;
use self::timeline_actions::wire_timeline_actions;
#[cfg(test)]
use self::viewport_input::{play_key_name, play_text_input};
use self::viewport_input::{wire_viewport_input, ViewportInput};
#[cfg(test)]
use self::viewport_preview::ui_document_preview_world;
use self::viewport_preview::ViewportPreviewKey;
use self::viewport_startup::{configure_viewport_project_assets, load_initial_world, summarize};
use self::viewport_surfaces::{sync_viewport_context_from_dock, sync_viewport_view_mode};
use self::window_lifecycle::request_startup_maximize;
use self::world_actions::wire_world_actions;

thread_local! {
    /// Shell-side thumbnail cache for the asset browser. Lives on the UI thread
    /// (it holds non-`Send` `slint::Image`s) and is consulted by the panel sink
    /// layer while building the asset grid; threading it explicitly through every
    /// action closure would be noise, so the single-threaded shell reaches it
    /// here at each sync seam.
    static THUMBS: ThumbnailCache = ThumbnailCache::default();
}

thread_local! {
    /// Handles the inspector->viewport reflect loop reaches at the `run_command`
    /// seam: after an edit produces an `EditorRefreshHint::World`, the edited
    /// world is re-serialized and reloaded into the live renderer so the viewport
    /// reflects the change. Set once at startup; like THUMBS, threading the
    /// renderer through every action closure would be noise on the single-threaded
    /// shell. `playing` suppresses authoring reflect while Game View owns runtime
    /// output.
    static REFLECT: RefCell<Option<ReflectHandles>> = RefCell::new(None);
}

fn request_viewport_frames(requests: &Rc<RefCell<u8>>, frames: u8) {
    let mut pending = requests.borrow_mut();
    *pending = (*pending).max(frames);
}

fn editor_surface_should_render(
    drive_continuously: bool,
    visible: bool,
    requested_frames: u8,
    size_changed: bool,
    live_frame_available: bool,
) -> bool {
    drive_continuously
        || (visible && (requested_frames > 0 || size_changed || live_frame_available))
}

fn editor_surface_can_poll_pending_readback(
    drive_continuously: bool,
    live_frame_available: bool,
) -> bool {
    !drive_continuously && !live_frame_available
}

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Route engine `tracing` events into a channel the editor drains into the
    // console panel. `try_init` (not `init`) so a test harness or a second call
    // can't panic on an already-installed global subscriber.
    let (log_tx, log_rx) = LogCollector::channel();
    let _ = tracing_subscriber::registry()
        .with(ConsoleTracingLayer::new(log_tx))
        .try_init();

    // Build the editor host from the configured startup project so the panels
    // show real project data. The host lives behind a shared handle so every
    // action callback can borrow it on the UI thread.
    let startup_project_root = startup_project_path();
    validate_startup_editor_package_support(&startup_project_root).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("editor package check failed: {err}"),
        )
    })?;
    let smoke_mode =
        std::env::var_os("ACACIA_EDITOR_SHELL_SMOKE").is_some_and(|value| value == "1");
    let host = Rc::new(RefCell::new(build_startup_host(
        &startup_project_root,
        smoke_mode,
    )?));
    let managed_editor = Rc::new(load_managed_editor_declarations().map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("managed editor startup failed: {err}"),
        )
    })?);
    let snapshot = host.borrow().service().snapshot();

    // Project root for the native file dialog. Asset paths are project-relative,
    // so import/move closures rebase the dialog's absolute pick against this.
    let project_root = Rc::new(startup_project_root);

    // Recent-projects launcher backing the File menu's Open Project / Recent
    // Projects section. Persists to `~/Library/Application Support/acacia/
    // editor-recents.toml`; the startup project is registered into the list so
    // the editor it was launched from is itself a recent. Shared into the action
    // closures via an `Rc`.
    let launcher = Rc::new(LauncherService::new());
    if let Err(err) = launcher.register_existing_project(project_root.as_path()) {
        // A recents failure must never abort startup -- the editor opens fine
        // without a populated Recent Projects list.
        eprintln!("acacia-editor-shell: could not register startup project in recents: {err}");
    }

    let window = MainWindow::new()?;
    window.window().set_maximized(true);
    {
        let bridge = window.global::<EditorBridge>();
        let manifest = host
            .borrow()
            .service()
            .component_manifest()
            .cloned()
            .unwrap_or_else(build_builtin_manifest);
        bridge.set_node_create_menu_entries(node_create_menu_entries(&managed_editor, &manifest));
        bridge.set_managed_menu_items(managed_menu_entries(&managed_editor));
        sync_package_capabilities_for_project(&bridge, project_root.as_path());
    }
    sync_all_surfaces(&window, &snapshot);

    if smoke_mode {
        return smoke_mode::run_smoke_mode(
            &window,
            &host,
            &project_root,
            &managed_editor,
            &snapshot,
        );
    }

    // The live engine renderer and profiler UI state are shared handles so both
    // the action callbacks and the per-frame timer can borrow them on the UI
    // thread (mirrors the host handle). The renderer drives the viewport image and
    // is the source of the profiler panel's live telemetry.
    let renderer = Rc::new(RefCell::new(ViewportRenderer::new(
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT,
    )));
    let asset_preview_renderer = Rc::new(RefCell::new(ViewportRenderer::new(
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT,
    )));
    let play_renderer = Rc::new(RefCell::new(ViewportRenderer::new(
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT,
    )));
    // Point the viewport at the project's mesh import cache so worlds render real
    // imported geometry. Missing meshes remain missing rather than being replaced
    // with editor stand-ins.
    {
        let mut r = renderer.borrow_mut();
        if let Some(open_project_root) = loaded_project_root(&host) {
            r.set_mesh_cache_dir(open_project_root.join(".acacia-cache/imports/desktop"));
            r.set_project_root(open_project_root.clone());
            if let Err(err) = configure_viewport_project_assets(&mut r, &open_project_root) {
                push_missing_runtime_data_notice(&window, &host, err, "viewport");
            }
        }
    }
    {
        let mut r = play_renderer.borrow_mut();
        if let Some(open_project_root) = loaded_project_root(&host) {
            r.set_mesh_cache_dir(open_project_root.join(".acacia-cache/imports/desktop"));
            r.set_project_root(open_project_root.clone());
            if let Err(err) = configure_viewport_project_assets(&mut r, &open_project_root) {
                push_missing_runtime_data_notice(&window, &host, err, "game view");
            }
        }
    }
    {
        let mut r = asset_preview_renderer.borrow_mut();
        if let Some(open_project_root) = loaded_project_root(&host) {
            r.set_mesh_cache_dir(open_project_root.join(".acacia-cache/imports/desktop"));
            r.set_project_root(open_project_root.clone());
            if let Err(err) = configure_viewport_project_assets(&mut r, &open_project_root) {
                push_missing_runtime_data_notice(&window, &host, err, "asset preview");
            }
        }
    }
    match load_initial_world(&host) {
        Ok(Some(world)) => {
            let loaded_viewport_mode = {
                let mut renderer = renderer.borrow_mut();
                match renderer.set_world(&world) {
                    Ok(()) => Some(renderer.view_mode()),
                    Err(err) => {
                        push_console_error(
                            &window,
                            &host,
                            format!("viewport world load failed: {err}"),
                            "viewport",
                        );
                        None
                    }
                }
            };
            if let Some(mode) = loaded_viewport_mode {
                sync_viewport_view_mode(&window, mode);
            }
            if let Err(err) = play_renderer.borrow_mut().reload_runtime_world(&world) {
                push_console_error(
                    &window,
                    &host,
                    format!("game view world load failed: {err}"),
                    "game view",
                );
            }
        }
        Ok(None) => {}
        Err(err) => {
            push_console_error(
                &window,
                &host,
                format!("viewport world load failed: {err}"),
                "viewport",
            );
        }
    }
    let profiler_ui = Rc::new(RefCell::new(ProfilerUiState::default()));

    // Shared play-mode flag: false in edit mode. Play mode flips it; the reflect
    // loop and the render timer both read it. The play backend owns its own
    // headless runtime world (separate from the viewport's preview world).
    let playing = Rc::new(RefCell::new(false));
    // Shared scrub flag: true only while the user drags the timeline playhead (the
    // edit-time scrub preview, M4). It suppresses the two paths that would re-load
    // the authoring scene over the previewed pose -- `reflect_world_to_viewport`
    // and the Game View's edit-mode authored reload -- so the sampled transforms
    // stay on screen until the scrub ends. Cleared on pointer-up, which then
    // re-reflects the untouched authoring scene.
    let scrubbing = Rc::new(RefCell::new(false));
    // Shared pause flag: only meaningful while `playing`. The render timer reads it
    // and skips `backend.step(1)` while paused (the backend has no pause concept --
    // not stepping IS pausing). The Step button advances exactly one frame. Reset
    // to false whenever play mode is entered, exited, or the session dies.
    let paused = Rc::new(RefCell::new(false));
    let play_state = Rc::new(RefCell::new(PlaySessionState::Stopped));
    let play_backend = Rc::new(RefCell::new(RuntimePlayBackend::new()));
    let viewport_frame_requests = Rc::new(RefCell::new(VIEWPORT_SETTLE_FRAME_REQUESTS));
    let asset_preview_frame_requests = Rc::new(RefCell::new(VIEWPORT_SETTLE_FRAME_REQUESTS));
    let game_view_frame_requests = Rc::new(RefCell::new(VIEWPORT_SETTLE_FRAME_REQUESTS));
    let active_viewport_preview_key: Rc<RefCell<Option<ViewportPreviewKey>>> =
        Rc::new(RefCell::new(None));
    let active_asset_preview_key: Rc<RefCell<Option<ViewportPreviewKey>>> =
        Rc::new(RefCell::new(None));

    // Register the reflect handles so `run_command` can push edited worlds into
    // the live viewport (the inspector->viewport reflect loop).
    REFLECT.with(|cell| {
        *cell.borrow_mut() = Some(ReflectHandles {
            renderer: Rc::clone(&renderer),
            play_renderer: Rc::clone(&play_renderer),
            playing: Rc::clone(&playing),
            scrubbing: Rc::clone(&scrubbing),
            viewport_frame_requests: Rc::clone(&viewport_frame_requests),
            asset_preview_frame_requests: Rc::clone(&asset_preview_frame_requests),
            game_view_frame_requests: Rc::clone(&game_view_frame_requests),
            active_viewport_preview_key: Rc::clone(&active_viewport_preview_key),
            active_asset_preview_key: Rc::clone(&active_asset_preview_key),
        });
    });

    // Build-scripts completion channel: the on_build_scripts handler spawns a
    // thread that sends its result here; the viewport timer drains the receiver
    // each tick and applies the outcome on the UI thread (see the timer closure).
    let (build_tx, build_rx) = std::sync::mpsc::channel::<BuildScriptsCompletion>();

    // Platform-build (File > Build...) streaming channel: the on_start_build handler
    // spawns a thread that sends each output line + the terminal result here; the
    // viewport timer drains it each tick, appending lines to the Console and
    // resolving the Tasks job on the UI thread (see the timer closure).
    let (platform_build_tx, platform_build_rx) = std::sync::mpsc::channel::<PlatformBuildMessage>();

    // The currently-running build (Build Scripts OR a platform Build) and its
    // cancel handle, or `None` when no build is in flight. This single slot is
    // the source of truth for the one-build-at-a-time invariant: both start
    // handlers reject when it is occupied, the cancel handler reads it to kill
    // the live child, the shutdown sweep kills it on exit, and the timer drain
    // clears it once the build settles.
    let active_build: Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>> =
        Rc::new(RefCell::new(None));
    let pending_play_after_build: Rc<RefCell<Option<EditorJobId>>> = Rc::new(RefCell::new(None));

    // Dock layout state, kept in its own cell so a dock mutation never needs the
    // host borrow. Seed an initial solve so the first frame has positioned
    // panels; the dock area's `changed` callbacks correct it to the real size on
    // the first layout pass.
    let dock = Rc::new(RefCell::new(DockState::new()));
    {
        let mut dock_state = dock.borrow_mut();
        dock_state.set_panel_availability(panel_availability_for_project(project_root.as_ref()));
        dock_state.set_managed_panels(managed_window_panels(&managed_editor));
    }

    // Seed the Build window from the open project's enabled platform packages.
    // `acacia-platform-build` alone contributes the window but no concrete
    // targets; concrete platform packages contribute the dropdown entries.
    {
        let bridge = window.global::<EditorBridge>();
        sync_package_capabilities_for_project(&bridge, project_root.as_ref());
        bridge.set_game_view_profile_index(1);
        seed_game_view_profiles(&bridge);
    }

    wire_actions(
        &window,
        &host,
        &project_root,
        &launcher,
        &renderer,
        &play_renderer,
        &dock,
        &profiler_ui,
        &play_backend,
        &play_state,
        &playing,
        &paused,
        &managed_editor,
        &viewport_frame_requests,
        &asset_preview_frame_requests,
        &game_view_frame_requests,
        build_tx.clone(),
        platform_build_tx,
        &active_build,
        &pending_play_after_build,
    );

    // Seed the File menu's Recent Projects rows from the persisted list (the
    // startup project was just registered above, so it appears first).
    refresh_recent_project_rows(&window, &launcher);

    wire_dock(
        &window,
        &dock,
        &host,
        &managed_editor,
        &viewport_frame_requests,
    );
    {
        let mut state = dock.borrow_mut();
        // Restore any saved layout for this project before the first solve.
        if let Some(open_project_root) = loaded_project_root(&host) {
            state.set_panel_availability(panel_availability_for_project(&open_project_root));
            state.bind_project(open_project_root);
        }
        state.set_area(INITIAL_DOCK_W, INITIAL_DOCK_H);
        state.push_models(&window);
    }
    sync_viewport_context_from_dock(&window, &dock, &host, &viewport_frame_requests);

    // Live path: drive the headless engine renderer on a repeating timer. Each
    // tick resizes the offscreen target to the on-screen panel (reported via the
    // bridge), applies the editor camera (driven by the viewport input callbacks),
    // renders, and pushes the frame into the bridge's viewport-frame property. It
    // also pulls the profiler snapshot from the same engine ring buffer and syncs
    // the Profiler panel.
    let input = Rc::new(RefCell::new(ViewportInput::default()));
    wire_viewport_input(
        &window,
        &host,
        &renderer,
        &input,
        &playing,
        &play_backend,
        &viewport_frame_requests,
    );

    let viewport_timer = render_timer::start_viewport_timer(
        &window,
        log_rx,
        &renderer,
        &asset_preview_renderer,
        &play_renderer,
        &dock,
        &input,
        &profiler_ui,
        &play_state,
        &playing,
        &paused,
        &scrubbing,
        &play_backend,
        &host,
        &viewport_frame_requests,
        &asset_preview_frame_requests,
        &game_view_frame_requests,
        &active_viewport_preview_key,
        &active_asset_preview_key,
        &active_build,
        &pending_play_after_build,
        &project_root,
        build_rx,
        platform_build_rx,
    );

    // Optional live-control server: when `ACACIA_EDITOR_SHELL_SERVE=<socket>` is
    // set, expose the RUNNING editor over a Unix socket so an external MCP/agent
    // drives this window live (edits repaint here, not on a separate headless
    // host). Off by default -- a normal launch starts no thread and binds no
    // socket. The guard outlives `run()` so the socket is served for the window's
    // lifetime and removed on exit.
    let _control_guard = control::socket_path_from_env().and_then(|socket_path| {
        LIVE.with(|cell| {
            *cell.borrow_mut() = Some(LiveHandles {
                host: Rc::clone(&host),
                renderer: Rc::clone(&renderer),
                play_renderer: Rc::clone(&play_renderer),
                dock: Rc::clone(&dock),
                play_state: Rc::clone(&play_state),
                playing: Rc::clone(&playing),
                paused: Rc::clone(&paused),
                play_backend: Rc::clone(&play_backend),
                viewport_frame_requests: Rc::clone(&viewport_frame_requests),
                game_view_frame_requests: Rc::clone(&game_view_frame_requests),
                project_root: Rc::clone(&project_root),
                active_build: Rc::clone(&active_build),
                build_tx: build_tx.clone(),
            });
        });
        let weak = window.as_weak();
        let handler = move |line: &str| -> String {
            let line = line.to_owned();
            let weak = weak.clone();
            // Buffer of 1 so the posted reply never blocks the UI thread, even if
            // this request already timed out and dropped the receiver.
            let (tx, rx) = std::sync::mpsc::sync_channel::<String>(1);
            let posted = slint::invoke_from_event_loop(move || {
                let reply = match weak.upgrade() {
                    Some(window) => control_dispatch_on_ui(&window, &line),
                    None => protocol::session_error_json("editor window is gone"),
                };
                let _ = tx.send(reply);
            });
            if posted.is_err() {
                return protocol::session_error_json("editor event loop is not running");
            }
            rx.recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| protocol::session_error_json("editor did not respond in time"))
        };
        match control::spawn(socket_path.clone(), handler) {
            Ok(guard) => {
                eprintln!(
                    "acacia-editor-shell: live control server listening on {}",
                    socket_path.display()
                );
                Some(guard)
            }
            Err(err) => {
                eprintln!(
                    "acacia-editor-shell: failed to start live control server on {}: {err}",
                    socket_path.display()
                );
                None
            }
        }
    });

    window.show()?;
    request_startup_maximize(&window);
    // Recreate a real, fully-wired OS window for every panel restored as floating
    // from the saved layout. Done AFTER the main window is shown so each float
    // appears without stealing key focus from it; without this a panel saved
    // floating restored as a windowless ghost (open in the Window menu, no
    // window), recoverable only by toggling it off/on.
    restore_floating_panels(&window, &dock, &host);
    window.run()?;
    // Closing the editor mid-build must not orphan the `acacia` CLI / `dotnet`
    // (and their gradle/emulator/xcodebuild grandchildren). Both build kinds park
    // their child in this shared slot; cancel() kills it. Killing the direct child
    // is best-effort -- a SIGKILLed `acacia` can still leave reparented
    // grandchildren running -- but it reaps the heavy direct process the editor
    // spawned. (Full process-group reaping is tracked separately.)
    if let Some((_, handle)) = active_build.borrow_mut().take() {
        handle.cancel();
    }
    drop(viewport_timer);
    Ok(())
}

/// Install handlers for every action callback declared on the [`EditorBridge`]
/// global. Each editor handler upgrades the weak window, then routes through
/// [`run_command`] so the read-after-write and panel refresh happen in one
/// place. The profiler callbacks are the exception: they mutate shell-local UI
/// state (`profiler_ui`) or the live engine's profiler config (`renderer`) only,
/// and the per-frame timer re-syncs the panel, so they deliberately bypass
/// [`run_command`]. The pending reparent source is held here (UI-thread only) so
/// "Mark" / "Move Into" can be a deterministic two-step without drag-and-drop.
/// `project_root` is the project directory the asset import/move file dialogs
/// open in and rebase against.
fn wire_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    launcher: &Rc<LauncherService>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    dock: &Rc<RefCell<DockState>>,
    profiler_ui: &Rc<RefCell<ProfilerUiState>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    managed_editor: &Rc<ManagedEditorDeclarations>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    asset_preview_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
    build_tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
    platform_build_tx: std::sync::mpsc::Sender<PlatformBuildMessage>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    pending_play_after_build: &Rc<RefCell<Option<EditorJobId>>>,
) {
    wire_world_actions(
        window,
        host,
        play_backend,
        managed_editor,
        viewport_frame_requests,
        asset_preview_frame_requests,
    );

    wire_inspector_actions(
        window,
        host,
        play_backend,
        playing,
        asset_preview_frame_requests,
    );

    wire_project_actions(window, host, project_root, launcher);
    wire_shell_actions(window, host);

    wire_play_actions(
        window,
        host,
        project_root,
        renderer,
        play_renderer,
        dock,
        play_backend,
        play_state,
        playing,
        paused,
        viewport_frame_requests,
        game_view_frame_requests,
        active_build,
        pending_play_after_build,
        &build_tx,
    );

    wire_build_actions(
        window,
        host,
        project_root,
        dock,
        active_build,
        &build_tx,
        &platform_build_tx,
    );

    wire_game_view_actions(window);

    wire_timeline_actions(window, host);
    wire_asset_actions(window, host, project_root, renderer);

    wire_console_actions(window, host, renderer);
    wire_profiler_actions(window, profiler_ui, renderer);
}

#[cfg(test)]
mod tests;

/// Headless visual-review harness: renders the full editor chrome through Slint's
/// software renderer and writes a PNG, so the Material-on-Unity restyle can be
/// eyeballed without a display server. Ignored by default because it installs the
/// process-global Slint platform; run it explicitly:
///   cargo test -p acacia-editor-shell -- --ignored --test-threads=1 render_editor_screenshot
#[cfg(test)]
mod screenshot_harness;
