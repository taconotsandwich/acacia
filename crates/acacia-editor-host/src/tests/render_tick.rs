use super::*;
use crate::render_coordinator::{VIEWPORT_SETTLE_FRAME_REQUESTS, VisibleRenderers};
use crate::test_play_backend::{Backend, session};
use crate::viewport_contract::ViewportRenderer;
use acacia_editor::panels::{ASSET_PREVIEW, GAME_VIEW, PROFILER};
use acacia_editor::presentation::GameViewSize;
use std::sync::atomic::Ordering;

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[path = "game_view_child.rs"]
mod child_sizes;

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn game_view_sizes_resize_the_compiled_child_and_scale_keeps_its_present_target() {
    let render = render();
    if crate::viewport::gpu_ready_or_skip(render.test_views().game_view.gpu_ready()) {
        child_sizes::resizes(&render);
    }
    render.shutdown();
}

fn render() -> RenderCoordinator {
    RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(ViewportRenderer::new(1, 1)),
            asset_preview: Box::new(ViewportRenderer::new(1, 1)),
            game_view: Box::new(ViewportRenderer::new(1, 1)),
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
fn tick(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
) -> EditorFrameUpdate {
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
        EditorSurfaceMetrics {
            game_view,
            ..metrics()
        },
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

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn a_drawn_game_view_reaches_the_frontend_without_a_readback() {
    let render = render();
    if !crate::viewport::gpu_ready_or_skip(render.test_views().game_view.gpu_ready()) {
        return;
    }
    let mut session = session(Backend::default());
    render.request_game_view(VIEWPORT_SETTLE_FRAME_REQUESTS);
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    let size = Some(RenderBufferMetrics::new(32, 16, 1.0));
    let shown = (0..=VIEWPORT_SETTLE_FRAME_REQUESTS)
        .filter(|_| {
            tick_game_view(&render, &mut session, &dock, size)
                .surfaces
                .game_view_frame
                .is_some()
        })
        .count();
    let stats = render.test_views().game_view.debug_stats();
    assert_eq!(
        (stats.readback_pending, stats.completed_readbacks),
        (false, 0),
        "the Game View read its frames back"
    );
    assert!(shown > 0, "the Game View showed no frame");
    render.shutdown();
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn a_frame_skipped_while_every_texture_is_in_use_is_drawn_on_the_next_tick() {
    let (render, published) = crate::play_tick_workload::render_showing_game_view();
    if !crate::viewport::gpu_ready_or_skip(render.test_views().game_view.gpu_ready()) {
        return;
    }
    let gpu = crate::viewport_world::shared_test_gpu().expect("the renderers run on a GPU");
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    let size = Some(RenderBufferMetrics::new(32, 16, 1.0));
    for _ in 0..=VIEWPORT_SETTLE_FRAME_REQUESTS {
        tick_game_view(&render, &mut session, &dock, size);
    }
    // The UI holds every frame it is handed and has not drawn one yet.
    let mut sampled = None;
    for _ in 0..acacia_gpu::MAX_TEXTURE_EXCHANGE_SLOTS {
        render.request_game_view(crate::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST);
        assert!(
            tick_game_view(&render, &mut session, &dock, size)
                .surfaces
                .game_view_frame
                .is_some(),
            "a requested frame is drawn while a texture is free"
        );
        let frames = published
            .consumer()
            .expect("the Game View published its frames");
        let shown = frames.latest().expect("the drawn frame is shown");
        sampled = Some((frames, shown));
    }
    let (frames, last) = sampled.expect("frames were sampled");

    render.request_game_view(crate::render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST);
    let skipped = tick_game_view(&render, &mut session, &dock, size);
    assert!(
        skipped.surfaces.game_view_frame.is_none(),
        "a frame was drawn into a texture the UI samples"
    );
    let drawn = gpu
        .poll_wait()
        .expect("wait for the device")
        .latest_completed
        .expect("the UI's frames completed");
    frames.mark_sampled(last.generation, drawn);

    let next = tick_game_view(&render, &mut session, &dock, size);
    assert!(
        next.surfaces.game_view_frame.is_some(),
        "the skipped frame was drawn once a texture was free"
    );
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
    assert_eq!(
        (sent.width, sent.height, sent.scale_factor),
        (640, 360, 2.0)
    );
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
    assert!(
        update
            .surfaces
            .play_error
            .unwrap()
            .contains("step callback failed")
    );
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
        if !tick(&render, &mut session, &dock)
            .surfaces
            .renderer_advanced
        {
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
    assert!(
        !tick(&render, &mut session, &dock)
            .surfaces
            .renderer_advanced
    );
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
    session
        .presentation_mut()
        .profiler
        .select_frame(u64::MAX - 1);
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

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn an_idle_viewport_collects_no_debug_stats() {
    let render = render();
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    measure_viewport(&render, &mut session, &dock);
    assert!(dock.float_panel(GAME_VIEW) && dock.float_panel(ASSET_PREVIEW));
    assert!(
        dock.is_viewport_visible()
            && dock.is_game_view_visible()
            && dock.is_asset_preview_visible()
    );
    let walks = ViewportRenderer::debug_stats_walks();
    for _ in 0..4 {
        tick(&render, &mut session, &dock);
    }
    assert_eq!(
        ViewportRenderer::debug_stats_walks(),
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
    assert_eq!(
        render.game_view_size(),
        (1000, 800),
        "a free size is the view's own"
    );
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

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[path = "render_tick/convergence.rs"]
mod convergence;
