use acacia_editor_host::game_view_metrics::RenderBufferMetrics;
use acacia_editor_host::play_presentation::PlayPresentation;

use super::super::floating_windows::FloatingWindows;
use super::super::play_session::sync_play_session_state;
use super::super::viewport_surfaces::surface_metrics;
use crate::MainWindow;
use acacia_editor_host::game_view_metrics::game_view_surface_metrics;

/// Measure native surfaces, run the shared host action, and project its result
/// even when the action failed and the session has already cleaned up Play.
pub(in crate::app) fn present<T>(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    presentation: &PlayPresentation,
    action: impl FnOnce(&PlayPresentation, Option<RenderBufferMetrics>) -> T,
) -> T {
    let surface = game_view_surface_metrics(
        surface_metrics(window, floating_windows, acacia_editor::panels::GAME_VIEW),
        surface_metrics(window, floating_windows, acacia_editor::panels::VIEWPORT),
        presentation.game_view_profile_index(),
    );
    let result = action(presentation, surface);
    sync_play_session_state(window, floating_windows, presentation.status().state);
    crate::dock::bind::push_models(&mut presentation.dock().borrow_mut(), window);
    result
}
