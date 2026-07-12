use super::*;

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Route engine `tracing` events into a channel the editor drains into the
    // console panel, AND into a plain-text stderr layer (dogfood finding E10):
    // the editor otherwise never writes a byte to its own stdout/stderr, so the
    // launcher's per-project log file (which redirects the child's stdout and
    // stderr) is always empty regardless of in-app Log panel activity.
    // `try_init` (not `init`) so a test harness or a second call can't panic on
    // an already-installed global subscriber.
    let (log_tx, log_rx) = LogCollector::channel();
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(ConsoleTracingLayer::new(log_tx))
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(false),
        )
        .try_init();

    let startup = create_startup_context()?;
    let smoke_mode = startup.smoke_mode;
    let host = startup.host;
    let managed_editor = startup.managed_editor;
    let snapshot = startup.snapshot;
    let project_root = startup.project_root;
    let launcher = startup.launcher;
    let window = startup.window;

    if smoke_mode {
        return smoke_mode::run_smoke_mode(
            &window,
            &host,
            &project_root,
            &managed_editor,
            &snapshot,
        );
    }

    // The live engine renderers are shared handles so action callbacks and the
    // per-frame timer can borrow them on the UI thread.
    let renderers = create_startup_renderers(&window, &host);
    let renderer = renderers.renderer;
    let asset_preview_renderer = renderers.asset_preview_renderer;
    let play_renderer = renderers.play_renderer;
    let thumbnail_renderer = renderers.thumbnail_renderer;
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
    let dock_state = acacia_paths::AcaciaPaths::discover()
        .map(DockState::with_paths)
        .unwrap_or_else(|err| {
            tracing::error!("failed to resolve global editor state paths: {err}");
            DockState::new()
        });
    let dock = Rc::new(RefCell::new(dock_state));
    {
        let mut dock_state = dock.borrow_mut();
        dock_state.set_panel_availability(panel_availability_for_project(project_root.as_ref()));
        dock_state.set_managed_panels(managed_window_panels(&managed_editor.borrow()));
    }

    // Seed the Build window from the open project's enabled platform packages.
    // `acacia-platform-build` alone contributes the window but no concrete
    // targets; concrete platform packages contribute the dropdown entries.
    {
        let bridge = window.global::<EditorBridge>();
        sync_package_capabilities_for_project(&bridge, project_root.as_ref());
        bridge.set_game_view_profile_index(1);
        seed_game_view_profiles(&bridge);
        seed_new_project_template_presets(&bridge);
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

    #[cfg(feature = "editor-package-acacia-graph")]
    let graph_surface_timer = graph_surface::start_graph_surface_renderer(&window, &dock, &host);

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

    // Click-to-select in the rendered UIDocument Asset Preview (editor-only).
    #[cfg(feature = "editor-package-acacia-ui")]
    viewport_preview::wire_asset_preview_input(&window, &asset_preview_renderer);

    // Background auto-import watcher for `<project>/assets`. Built after the
    // project is loaded so the importer set and import lock come from the open
    // service; `None` (logged) if the OS watch or importer set can't be
    // resolved, in which case the editor simply runs without auto-import. The
    // viewport timer owns and drives it (see the timer closure).
    let import_watcher = import_watcher::build_import_watcher(&host, project_root.as_path());

    let viewport_timer = render_timer::start_viewport_timer(
        &window,
        log_rx,
        &renderer,
        &asset_preview_renderer,
        &play_renderer,
        &thumbnail_renderer,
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
        &managed_editor,
        build_rx,
        platform_build_rx,
        import_watcher,
    );

    let _control_guard = live_server::start_live_control_server(
        &window,
        &host,
        &renderer,
        &play_renderer,
        &dock,
        &play_state,
        &playing,
        &paused,
        &play_backend,
        &viewport_frame_requests,
        &game_view_frame_requests,
        &project_root,
        &active_build,
        &build_tx,
    );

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
    #[cfg(feature = "editor-package-acacia-graph")]
    drop(graph_surface_timer);
    Ok(())
}
