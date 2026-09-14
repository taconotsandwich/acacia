use super::action_context::ActionContext;
use super::viewport_surfaces::game_view_size_from_surfaces;
use crate::MainWindow;
use acacia_editor_host::game_view_metrics::ViewportSurfaceMetrics;
pub(super) use acacia_editor_host::live_routes::LiveSurface;
use acacia_editor_protocol::EditorHostResponse;
use slint::ComponentHandle;

pub(super) fn live_render_frame(
    window: &MainWindow,
    actions: &ActionContext,
    surface: LiveSurface,
    width: Option<u32>,
    height: Option<u32>,
) -> EditorHostResponse {
    let scale = window.window().scale_factor();
    let (game_width, game_height) =
        game_view_size_from_surfaces(window, actions.ui().floating_windows());
    let game_surface = ViewportSurfaceMetrics::from_logical(game_width, game_height, scale);
    acacia_editor_host::live_routes::render_frame(
        &mut actions.session().borrow_mut(),
        actions.render(),
        surface,
        game_surface,
        scale,
        width,
        height,
    )
}
