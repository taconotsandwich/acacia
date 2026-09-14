use acacia_editor_host::game_view_metrics::RenderBufferMetrics;
use acacia_editor_host::play_presentation::PlayPresentation;
use slint::ComponentHandle;

use super::super::floating_windows::FloatingWindows;
use super::super::game_view_metrics::{
    game_view_render_metrics_with_fallback, ViewportSurfaceMetrics,
};
use super::super::play_session::sync_play_session_state;
use super::super::viewport_surfaces::{game_view_size_from_surfaces, viewport_size_from_surfaces};
use crate::{GameViewContract, MainWindow};

/// Measure native surfaces, run the shared host action, and project its result
/// even when the action failed and the session has already cleaned up Play.
pub(in crate::app) fn present<T>(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    presentation: &PlayPresentation,
    action: impl FnOnce(&PlayPresentation, Option<RenderBufferMetrics>) -> T,
) -> T {
    let scale = window.window().scale_factor();
    let (world_width, world_height) = viewport_size_from_surfaces(window, floating_windows);
    let (play_width, play_height) = game_view_size_from_surfaces(window, floating_windows);
    let surface = game_view_render_metrics_with_fallback(
        ViewportSurfaceMetrics::from_logical(play_width, play_height, scale),
        ViewportSurfaceMetrics::from_logical(world_width, world_height, scale),
        window
            .global::<GameViewContract>()
            .get_game_view_profile_index(),
        scale,
    );
    let result = action(presentation, surface);
    sync_play_session_state(window, floating_windows, presentation.status().state);
    crate::dock::bind::push_models(&mut presentation.dock().borrow_mut(), window);
    result
}
