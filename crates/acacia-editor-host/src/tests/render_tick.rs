use super::*;
use crate::render_coordinator::{VIEWPORT_SETTLE_FRAME_REQUESTS, VisibleRenderers};
use crate::test_support::world_view::TestWorldView;
use acacia_editor::panels::{ASSET_PREVIEW, GAME_VIEW, PROFILER};
use acacia_editor::presentation::GameViewSize;
use acacia_editor::test_play_backend::Backend;
use std::sync::atomic::Ordering;

fn session(
    backend: impl acacia_editor::play::PlayModeBackend + Send + 'static,
) -> acacia_editor::session::EditorSession {
    crate::initialize_editor_registry();
    acacia_editor::test_play_backend::session(backend)
}

fn render() -> RenderCoordinator {
    RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(TestWorldView::new(1, 1)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    )
}

fn metrics() -> EditorSurfaceMetrics {
    EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    }
}

/// One tick against the snapshot the session publishes just before it, as
/// the session thread's ticks are.
fn tick(render: &RenderCoordinator, session: &mut EditorSession, dock: &DockState) -> EditorFrameUpdate {
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        metrics(),
        Instant::now(),
    )
}

/// One tick with the Viewport shown at a size the frontend measured.
fn measure_viewport(render: &RenderCoordinator, session: &mut EditorSession, dock: &DockState) {
    assert!(dock.is_viewport_visible());
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            world: Some(RenderBufferMetrics::new(64, 64, 1.0)),
            ..metrics()
        },
        Instant::now(),
    );
}

/// One tick with the Game View at the size the frontend last reported for
/// it, or before it reported any.
fn tick_game_view(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
    game_view: Option<RenderBufferMetrics>,
) -> EditorFrameUpdate {
    assert!(dock.is_game_view_visible());
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics { game_view, ..metrics() },
        Instant::now(),
    )
}

/// A session whose Game View gives the game the view's own size.
fn free_size_session(backend: Backend) -> EditorSession {
    let mut session = session(backend);
    session.presentation_mut().game_view.profile_index = 0;
    session
}

/// The size of the Game View frame a tick handed the frontend, if any.
fn game_view_frame_size(update: &EditorFrameUpdate) -> Option<(u32, u32)> {
    update
        .surfaces
        .game_view_frame
        .as_ref()
        .map(|frame| (frame.width, frame.height))
}

#[test]
fn a_game_view_shown_before_it_is_measured_draws_nothing_until_it_is() {
    let render = render();
    let mut session = free_size_session(Backend::default());
    render.request_game_view(VIEWPORT_SETTLE_FRAME_REQUESTS);
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    let shown = tick_game_view(&render, &mut session, &dock, None);
    assert!(
        !shown.surfaces.renderer_advanced,
        "the Game View drew at {:?} before the frontend measured it",
        render.game_view_size()
    );
    assert_eq!(game_view_frame_size(&shown), None);
    let size = Some(RenderBufferMetrics::new(320, 180, 1.0));
    let measured = tick_game_view(&render, &mut session, &dock, size);
    assert!(measured.surfaces.renderer_advanced);
    assert_eq!(render.game_view_size(), (320, 180));
    assert_eq!(game_view_frame_size(&measured), Some((320, 180)));
    render.shutdown();
}

#[test]
fn a_game_view_shown_again_draws_the_world_replaced_while_it_was_hidden() {
    let render = render();
    let mut session = free_size_session(Backend::default());
    render.request_game_view(VIEWPORT_SETTLE_FRAME_REQUESTS);
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    let size = Some(RenderBufferMetrics::new(320, 180, 1.0));
    for _ in 0..=VIEWPORT_SETTLE_FRAME_REQUESTS {
        tick_game_view(&render, &mut session, &dock, size);
    }
    assert!(
        !tick_game_view(&render, &mut session, &dock, size)
            .surfaces
            .renderer_advanced,
        "a settled Game View stops drawing"
    );
    dock.select_panel(acacia_editor::panels::VIEWPORT);
    let replaced = session.new_world_with_root(None, acacia_editor::state::NodeDimension::D2);
    render.refresh_editor(&mut session, &replaced.refresh_hints);
    tick(&render, &mut session, &dock);
    dock.select_panel(GAME_VIEW);
    // The frontend reports the panel's size a layout after it is shown.
    let shown = tick_game_view(&render, &mut session, &dock, None);
    let measured = tick_game_view(&render, &mut session, &dock, size);
    assert!(shown.surfaces.renderer_advanced || measured.surfaces.renderer_advanced);
    assert_eq!(render.game_view_size(), (320, 180));
    render.shutdown();
}

#[test]
fn game_view_sizes_preserve_the_selected_windows_display_scale() {
    let main = RenderBufferMetrics::from_logical(800.0, 600.0, 1.0);
    let floating = RenderBufferMetrics::from_logical(600.0, 400.0, 2.0);
    let visible = game_view_surface_metrics(floating, main, GameViewSize::Free).unwrap();
    assert_eq!(visible.size(), (1200, 800));
    assert_eq!(visible.scale_factor, 2.0);
    let fallback = game_view_surface_metrics(None, main, GameViewSize::Free).unwrap();
    assert_eq!(fallback.size(), (800, 600));
    assert_eq!(fallback.scale_factor, 1.0);
    let player = GameViewSize::Player {
        width: 640,
        height: 360,
    };
    let fixed = game_view_surface_metrics(floating, main, player).unwrap();
    assert_eq!(fixed.size(), (1280, 720));
    assert_eq!(fixed.scale_factor, 2.0);
    let fixed = game_view_surface_metrics(None, main, player).unwrap();
    assert_eq!(fixed.size(), (640, 360));
    assert_eq!(fixed.scale_factor, 1.0);
    assert_eq!(game_view_surface_metrics(None, None, player), None);
}

#[test]
fn shared_tick_steps_only_visible_running_play_and_handles_floating_game_view() {
    let backend = Backend::default();
    let steps = backend.steps.clone();
    let mut session = session(backend);
    session.enter_play_mode().unwrap();
    let render = render();
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    assert!(!dock.is_game_view_visible() && !dock.is_viewport_visible());
    tick(&render, &mut session, &dock);
    assert_eq!(steps.load(Ordering::SeqCst), 0);
    assert!(dock.float_panel(GAME_VIEW));
    let running = tick(&render, &mut session, &dock);
    assert_eq!(running.play_state, PlaySessionState::Playing);
    assert_eq!(steps.load(Ordering::SeqCst), 1);
    session.pause_play_mode().unwrap();
    let paused = tick(&render, &mut session, &dock);
    assert_eq!(paused.play_state, PlaySessionState::Paused);
    assert_eq!(steps.load(Ordering::SeqCst), 1);
    session.resume_play_mode().unwrap();
    tick(&render, &mut session, &dock);
    assert_eq!(steps.load(Ordering::SeqCst), 2);
    session.exit_play_mode().unwrap();
    render.shutdown();
}

#[test]
fn a_running_game_view_gives_play_its_size_and_display_scale() {
    let backend = Backend::default();
    let viewports = backend.viewports.clone();
    let mut session = free_size_session(backend);
    session.enter_play_mode().unwrap();
    let render = render();
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    tick_game_view(
        &render,
        &mut session,
        &dock,
        Some(RenderBufferMetrics::new(640, 360, 2.0)),
    );
    let sent = viewports.lock().unwrap().last().copied().unwrap();
    assert_eq!((sent.width, sent.height, sent.scale_factor), (640, 360, 2.0));
    session.exit_play_mode().unwrap();
    render.shutdown();
}

#[test]
fn failed_runtime_step_publishes_stopped_state_and_error_in_the_same_tick() {
    let mut session = session(Backend {
        fail_step: true,
        ..Default::default()
    });
    session.enter_play_mode().unwrap();
    let render = render();
    let update = tick(&render, &mut session, &DockState::new());
    assert!(update.play_state.can_enter());
    assert!(!session.play_backend_active());
    assert!(update.surfaces.play_error.unwrap().contains("step callback failed"));
    render.shutdown();
}

#[test]
fn visible_live_profiler_drives_frames_after_request_budget_is_empty() {
    let render = render();
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    render.set_profiling_enabled(true);
    measure_viewport(&render, &mut session, &dock);
    assert!(dock.float_panel(PROFILER));
    for _ in 0..128 {
        let update = tick(&render, &mut session, &dock);
        if update.surfaces.renderer_advanced && !render.test_views().viewport.needs_more_frames() {
            break;
        }
    }
    assert!(
        !render.test_views().viewport.needs_more_frames(),
        "profiling continues after temporal work has converged"
    );
    let update = tick(&render, &mut session, &dock);
    assert!(update.surfaces.renderer_advanced);
    let profiler = update.profiler.unwrap();
    assert!(profiler.enabled && profiler.follow_live);
    render.shutdown();
}

#[test]
fn a_live_profiler_does_not_render_a_hidden_viewport() {
    let render = render();
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    render.set_profiling_enabled(true);
    measure_viewport(&render, &mut session, &dock);
    dock.select_panel(ASSET_PREVIEW);
    dock.open_or_select_panel(PROFILER);
    assert!(!dock.is_viewport_visible() && dock.is_profiler_visible());
    let update = tick(&render, &mut session, &dock);
    assert!(
        !update.surfaces.renderer_advanced,
        "a scene view nobody sees has no frames worth profiling"
    );
    let profiler = update.profiler.unwrap();
    assert!(profiler.enabled && profiler.follow_live);
    render.shutdown();
}

#[test]
fn a_default_profiler_tab_does_not_drive_the_viewport() {
    let render = render();
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    measure_viewport(&render, &mut session, &dock);
    assert!(dock.float_panel(PROFILER));
    assert!(dock.is_viewport_visible() && dock.is_profiler_visible());
    for _ in 0..128 {
        if !tick(&render, &mut session, &dock).surfaces.renderer_advanced {
            break;
        }
    }
    let update = tick(&render, &mut session, &dock);
    assert!(
        !update.surfaces.renderer_advanced,
        "a profiler that records nothing has no frames to follow"
    );
    assert!(!update.profiler.unwrap().enabled);
    render.shutdown();
}

#[test]
fn profiler_view_and_engine_config_agree_by_default() {
    let render = render();
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    dock.open_or_select_panel(PROFILER);
    let update = tick(&render, &mut session, &dock);
    assert_eq!(
        update.profiler.unwrap().enabled,
        acacia_profiler::ProfilerConfig::default().enabled
    );
    render.shutdown();
}

#[test]
fn the_profiler_does_not_draw_a_viewport_the_frontend_never_measured() {
    let render = render();
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    dock.open_or_select_panel(PROFILER);
    assert!(!tick(&render, &mut session, &dock).surfaces.renderer_advanced);
    assert_eq!(render.viewport_size(), (1, 1));
    render.shutdown();
}

#[test]
fn paused_profiler_refreshes_selection_without_advancing_the_renderer() {
    let render = render();
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    dock.open_or_select_panel(PROFILER);
    render.set_profiling_enabled(false);
    session.presentation_mut().profiler.select_frame(u64::MAX - 1);
    for _ in 0..8 {
        tick(&render, &mut session, &dock);
    }
    let update = tick(&render, &mut session, &dock);
    assert!(!update.surfaces.renderer_advanced);
    let profiler = update
        .profiler
        .expect("paused capture still publishes its selected detail");
    assert!(!profiler.enabled && !profiler.follow_live);
    render.shutdown();
}

#[test]
fn an_idle_viewport_collects_no_debug_stats() {
    use crate::test_support::world_view::DEBUG_STATS_CALLS;

    let render = render();
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    measure_viewport(&render, &mut session, &dock);
    assert!(dock.float_panel(GAME_VIEW) && dock.float_panel(ASSET_PREVIEW));
    assert!(dock.is_viewport_visible() && dock.is_game_view_visible() && dock.is_asset_preview_visible());
    let walks = DEBUG_STATS_CALLS.with(std::cell::Cell::get);
    for _ in 0..4 {
        tick(&render, &mut session, &dock);
    }
    assert_eq!(
        DEBUG_STATS_CALLS.with(std::cell::Cell::get),
        walks,
        "whether a surface still waits on its content needs no full walk of its world"
    );
    render.shutdown();
}

/// Author the player window `size` in the project at `root`.
fn author_player_size(root: &std::path::Path, (width, height): (u32, u32)) {
    let settings = root.join("settings/player");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(
        settings.join("player.acaciadata"),
        format!("default_width = {width}\ndefault_height = {height}\n"),
    )
    .unwrap();
}

/// A session on the project at `root`, whose player window is `size`.
fn player_session(root: &std::path::Path, size: (u32, u32)) -> EditorSession {
    crate::initialize_editor_registry();
    author_player_size(root, size);
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Player", root.display().to_string(), "Loaded");
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(Backend::default()).unwrap();
    session
}

#[test]
fn the_game_view_offers_the_players_window_size_and_a_free_size() {
    let temp = tempfile::tempdir().unwrap();
    let render = render();
    let mut session = player_session(temp.path(), (640, 360));
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    let view = Some(RenderBufferMetrics::new(1000, 800, 1.0));
    assert_eq!(session.snapshot().presentation.game_view.profile_index, 0);
    assert!(render.set_game_view_profile(&mut session, 1));
    tick_game_view(&render, &mut session, &dock, view);
    assert_eq!(
        render.game_view_size(),
        (640, 360),
        "the game opens at the player's window size"
    );
    assert!(render.set_game_view_profile(&mut session, 0));
    tick_game_view(&render, &mut session, &dock, view);
    assert_eq!(render.game_view_size(), (1000, 800), "a free size is the view's own");
    assert!(!render.set_game_view_profile(&mut session, -1));
    assert!(
        !render.set_game_view_profile(&mut session, 12),
        "nothing is offered past the player's size"
    );
    assert_eq!(session.snapshot().presentation.game_view.profile_index, 0);
    assert!(render.set_game_view_profile(&mut session, 1));
    author_player_size(temp.path(), (1280, 720));
    assert!(session.reread_player_settings());
    tick_game_view(&render, &mut session, &dock, view);
    assert_eq!(
        render.game_view_size(),
        (1280, 720),
        "the Game View follows the player settings"
    );
    render.shutdown();
}

#[test]
fn a_tick_reads_the_published_snapshot_instead_of_building_its_own() {
    let render = render();
    let mut session = session(Backend::default());
    let snapshots = session.snapshot_handle();
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    assert!(dock.is_asset_preview_visible());
    let version = snapshots.version();
    render.tick_visible(
        &mut session,
        &snapshots.read().snapshot,
        &dock,
        &ViewportInput::default(),
        metrics(),
        Instant::now(),
    );
    assert_eq!(
        snapshots.version(),
        version,
        "the session thread publishes once per tick, and the surfaces read that"
    );
    render.shutdown();
}

/// A 2D scene whose sprites all loaded, none of which the view draws: the
/// moment the idle fixture opens, where the startup frames never ended.
fn loaded_but_undrawn() -> crate::viewport_contract::ViewportDebugStats {
    crate::viewport_contract::ViewportDebugStats {
        cameras_2d: 2,
        sprite_renderers: 133,
        sprite_loaded: 133,
        asset_preload_sprites: 14,
        sprite_prepared_frame: true,
        ..Default::default()
    }
}

#[test]
fn startup_frames_stop_once_loaded_content_has_nothing_to_draw() {
    assert!(!crate::render_coordinator::viewport_needs_startup_render(
        &loaded_but_undrawn()
    ));
}

#[test]
fn startup_frames_run_while_drawn_content_waits_on_its_atlas() {
    use crate::render_coordinator::viewport_needs_startup_render;
    use crate::viewport_contract::ViewportDebugStats;

    let sprites = ViewportDebugStats {
        collected_sprites: 3,
        ..loaded_but_undrawn()
    };
    assert!(viewport_needs_startup_render(&sprites));
    let sprites_ready = ViewportDebugStats {
        prepared_viewable_atlases: 1,
        ..sprites
    };
    assert!(!viewport_needs_startup_render(&sprites_ready));
    let tiles = ViewportDebugStats {
        asset_preload_tilesets: 1,
        tilemaps: 1,
        ..Default::default()
    };
    assert!(viewport_needs_startup_render(&tiles));
    let tiles_ready = ViewportDebugStats {
        prepared_tile_viewable_atlases: 1,
        ..tiles
    };
    assert!(!viewport_needs_startup_render(&tiles_ready));
    let loading = ViewportDebugStats {
        asset_loading: 1,
        ..Default::default()
    };
    assert!(viewport_needs_startup_render(&loading));
}

#[test]
fn profiler_frames_returns_empty_when_unpopulated_or_range_inverted() {
    let render = RenderCoordinator::new(None, 0);
    assert!(render.profiler_frames(0, 10).is_empty());
    assert!(render.profiler_frames(10, 0).is_empty());
}

#[test]
fn request_background_capture_drives_unmeasured_world_viewport_surface() {
    let render = render();
    let mut session = free_size_session(Backend::default());
    let dock = DockState::new();
    let idle = tick(&render, &mut session, &dock);
    assert!(!idle.surfaces.renderer_advanced);
    assert!(idle.surfaces.viewport_view_mode.is_none());

    render.request_background_capture();
    let captured = tick(&render, &mut session, &dock);
    assert!(captured.surfaces.renderer_advanced);
    assert!(captured.surfaces.viewport_view_mode.is_some());
}

#[test]
fn frames_asked_since_the_last_drive_are_told_until_a_drive_has_seen_them() {
    let render = render();
    let mut session = free_size_session(Backend::default());
    let dock = DockState::new();
    assert!(!render.frames_asked_since_drive(), "nobody asked for a frame");

    render.request_viewport(1);
    assert!(render.frames_asked_since_drive());
    // The viewport is not measured, so the drive leaves the frame asked for.
    let unmeasured = tick(&render, &mut session, &dock);
    assert!(!unmeasured.surfaces.renderer_advanced);
    assert!(!render.frames_asked_since_drive(), "the drive saw what was asked");

    render.request_background_capture();
    assert!(render.frames_asked_since_drive());
    let captured = tick(&render, &mut session, &dock);
    assert!(captured.surfaces.renderer_advanced);
    assert!(!render.frames_asked_since_drive());
}

#[test]
fn a_coordinator_without_renderers_still_takes_note_of_the_frames_asked() {
    let render = RenderCoordinator::new(None, VIEWPORT_SETTLE_FRAME_REQUESTS);
    let mut session = free_size_session(Backend::default());
    let dock = DockState::new();
    assert!(render.frames_asked_since_drive(), "its first frames are asked for");

    tick(&render, &mut session, &dock);

    assert!(!render.frames_asked_since_drive());
}

#[test]
fn set_viewport_gizmo_pivot_forwards_pivot_mode_to_the_viewport() {
    use acacia_core::GizmoPivotMode;
    use std::rc::Rc;

    let viewport = TestWorldView::new(1, 1);
    let gizmo_pivot = Rc::clone(&viewport.gizmo_pivot);
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    assert_eq!(gizmo_pivot.get(), None);

    render.set_viewport_gizmo_pivot(GizmoPivotMode::Center);
    assert_eq!(gizmo_pivot.get(), Some(GizmoPivotMode::Center));

    render.set_viewport_gizmo_pivot(GizmoPivotMode::Pivot);
    assert_eq!(gizmo_pivot.get(), Some(GizmoPivotMode::Pivot));
    render.shutdown();
}

#[test]
fn export_trace_range_returns_snapshot_empty_inverted_or_ranged_chrome_trace() {
    use crate::world_view::WorldView;

    let mut viewport = TestWorldView::new(1, 1);
    let world_file = acacia_node::NodeFile {
        header: acacia_node::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "World".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::NodeSettings::default(),
        },
        nodes: vec![acacia_node::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "World".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(acacia_node::TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    viewport.reload_world(&world_file).unwrap();
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_app::ProfilerPlugin);
    app.world
        .resource_mut::<acacia_app::ProfilerStateRes>()
        .0
        .push(acacia_profiler::ProfilerFrame {
            frame_number: 1,
            total_us: 1_250.0,
            dropped_spans: 0,
            phases: acacia_profiler::PhaseTimings::default(),
            systems: vec![],
            spans: vec![],
            counters: vec![],
            gauges: vec![],
            gpu_passes: vec![],
        });
    if let Some(world) = viewport.world_mut() {
        let config = app.world.remove_resource::<acacia_app::ProfilerConfigRes>().unwrap();
        let state = app.world.remove_resource::<acacia_app::ProfilerStateRes>().unwrap();
        world.insert_resource(config);
        world.insert_resource(state);
    }

    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    assert_eq!(render.export_trace_range(0, u64::MAX), "[]");
    assert_eq!(render.export_trace_range(5, 1), "[]");
    let ranged = render.export_trace_range(1, 1);
    let parsed: serde_json::Value = serde_json::from_str(&ranged).expect("ranged chrome trace must be valid json");
    assert!(parsed.get("traceEvents").is_some() || parsed.is_array(), "{ranged}");
    render.shutdown();
}

#[test]
fn game_view_pipelines_needing_a_frame_drive_continuous_rendering_when_idle() {
    let game_view = TestWorldView::new(1, 1);
    let pipelines_need_frame = std::rc::Rc::clone(&game_view.pipelines_need_frame);
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(TestWorldView::new(1, 1)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(game_view),
        }),
        0,
    );
    let mut session = free_size_session(Backend::default());
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    let size = Some(RenderBufferMetrics::new(320, 180, 1.0));

    let measured = tick_game_view(&render, &mut session, &dock, size);
    assert_eq!(game_view_frame_size(&measured), Some((320, 180)));

    let idle = tick_game_view(&render, &mut session, &dock, size);
    assert_eq!(game_view_frame_size(&idle), None);

    pipelines_need_frame.set(true);
    let driven = tick_game_view(&render, &mut session, &dock, size);
    assert_eq!(game_view_frame_size(&driven), Some((320, 180)));
    assert!(driven.surfaces.renderer_advanced);
    render.shutdown();
}

#[test]
fn render_pipeline_fallback_diagnostics_surface_as_console_warnings_once() {
    let viewport = TestWorldView::new(1, 1);
    let diagnostics = std::rc::Rc::clone(&viewport.render_pipeline_diagnostics);
    diagnostics
        .borrow_mut()
        .push("custom render pipeline panicked: boom; fell back to default render_cameras".to_owned());
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    let mut session = free_size_session(Backend::default());
    let dock = DockState::new();

    tick(&render, &mut session, &dock);
    let first = session.publish_snapshot();
    assert!(
        first.console_entries.iter().any(|entry| {
            entry.source == "rendering"
                && entry.level == acacia_editor::state::ConsoleLevel::Warn
                && entry.message.contains("fell back to default render_cameras")
        }),
        "render pipeline fallback diagnostic must appear as a rendering warning"
    );

    let count_after_first = first.console_entries.len();
    tick(&render, &mut session, &dock);
    let second = session.publish_snapshot();
    assert_eq!(
        second.console_entries.len(),
        count_after_first,
        "drained diagnostics must not repeat on subsequent ticks"
    );
    render.shutdown();
}
