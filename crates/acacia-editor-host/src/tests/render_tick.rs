use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::test_play_backend::{session, Backend};
use crate::viewport_contract::ViewportRenderer;
use acacia_editor::panels::{ASSET_PREVIEW, GAME_VIEW, PROFILER};
use std::sync::atomic::Ordering;

fn render() -> RenderCoordinator {
    RenderCoordinator::new(
        VisibleRenderers {
            viewport: ViewportRenderer::new(1, 1),
            asset_preview: ViewportRenderer::new(1, 1),
            game_view: ViewportRenderer::new(1, 1),
        },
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

#[test]
fn game_view_profiles_preserve_the_selected_windows_display_scale() {
    let main = RenderBufferMetrics::from_logical(800.0, 600.0, 1.0);
    let floating = RenderBufferMetrics::from_logical(600.0, 400.0, 2.0);
    let visible = game_view_surface_metrics(floating, main, 0).unwrap();
    assert_eq!(visible.size(), (1200, 800));
    assert_eq!(visible.scale_factor, 2.0);
    let fallback = game_view_surface_metrics(None, main, 0).unwrap();
    assert_eq!(fallback.size(), (800, 600));
    assert_eq!(fallback.scale_factor, 1.0);
    let fixed = game_view_surface_metrics(floating, main, 3).unwrap();
    assert_eq!(fixed.size(), (960, 448));
    assert_eq!(fixed.scale_factor, 1.0);
}

#[test]
fn shared_tick_steps_only_visible_running_play_and_handles_floating_game_view() {
    let backend = Backend::default();
    let steps = backend.steps.clone();
    let mut session = session(backend);
    session.enter_play_mode().unwrap();
    let render = render();
    let mut dock = DockState::new();
    let input = ViewportInput::default();
    dock.select_panel(ASSET_PREVIEW);
    assert!(!dock.is_game_view_visible() && !dock.is_viewport_visible());
    render.tick_visible(&mut session, &dock, &input, metrics(), Instant::now());
    assert_eq!(steps.load(Ordering::SeqCst), 0);
    assert!(dock.float_panel(GAME_VIEW));
    let running = render.tick_visible(&mut session, &dock, &input, metrics(), Instant::now());
    assert_eq!(running.play_state, PlaySessionState::Playing);
    assert_eq!(steps.load(Ordering::SeqCst), 1);
    session.pause_play_mode().unwrap();
    let paused = render.tick_visible(&mut session, &dock, &input, metrics(), Instant::now());
    assert_eq!(paused.play_state, PlaySessionState::Paused);
    assert_eq!(steps.load(Ordering::SeqCst), 1);
    session.resume_play_mode().unwrap();
    render.tick_visible(&mut session, &dock, &input, metrics(), Instant::now());
    assert_eq!(steps.load(Ordering::SeqCst), 2);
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
    let update = render.tick_visible(
        &mut session,
        &DockState::new(),
        &ViewportInput::default(),
        metrics(),
        Instant::now(),
    );
    assert!(update.play_state.can_enter());
    assert!(!session.play_backend_active());
    assert!(update
        .surfaces
        .play_error
        .unwrap()
        .contains("step callback failed"));
    render.shutdown();
}

#[test]
fn visible_live_profiler_drives_frames_after_request_budget_is_empty() {
    let render = render();
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    dock.open_or_select_panel(PROFILER);
    let input = ViewportInput::default();
    let update = render.tick_visible(&mut session, &dock, &input, metrics(), Instant::now());
    assert!(update.surfaces.renderer_advanced);
    let profiler = update.profiler.unwrap();
    assert!(profiler.enabled && profiler.follow_live);
    render.shutdown();
}

#[test]
fn paused_profiler_refreshes_selection_without_advancing_the_renderer() {
    let render = render();
    let mut session = session(Backend::default());
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    dock.open_or_select_panel(PROFILER);
    session.presentation_mut().profiler.enabled = false;
    session
        .presentation_mut()
        .profiler
        .select_frame(u64::MAX - 1);
    let input = ViewportInput::default();
    for _ in 0..8 {
        render.tick_visible(&mut session, &dock, &input, metrics(), Instant::now());
    }
    let update = render.tick_visible(&mut session, &dock, &input, metrics(), Instant::now());
    assert!(!update.surfaces.renderer_advanced);
    let profiler = update
        .profiler
        .expect("paused capture still publishes its selected detail");
    assert!(!profiler.enabled && !profiler.follow_live);
    render.shutdown();
}

#[test]
fn game_view_profile_is_shared_session_state_and_drives_render_size() {
    let render = render();
    let mut session = session(Backend::default());
    assert_eq!(session.snapshot().presentation.game_view.profile_index, 1);
    assert!(!render.set_game_view_profile(&mut session, -1));
    assert!(render.set_game_view_profile(&mut session, 3));
    assert_eq!(session.snapshot().presentation.game_view.profile_index, 3);
    let mut dock = DockState::new();
    dock.select_panel(GAME_VIEW);
    render.tick_visible(
        &mut session,
        &dock,
        &ViewportInput::default(),
        metrics(),
        Instant::now(),
    );
    assert_eq!(render.game_view_size(), (960, 448));
    assert!(!render.set_game_view_profile(&mut session, i32::MAX));
    assert_eq!(session.snapshot().presentation.game_view.profile_index, 3);
    render.shutdown();
}
