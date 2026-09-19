use super::action_context::ActionContext;
use super::viewport_surfaces::surface_metrics;
use crate::MainWindow;
pub(super) use acacia_editor_host::live_routes::LiveSurface;
use acacia_editor_protocol::EditorHostResponse;

pub(super) fn live_render_frame(
    window: &MainWindow,
    actions: &ActionContext,
    surface: LiveSurface,
    width: Option<u32>,
    height: Option<u32>,
) -> EditorHostResponse {
    let measured = surface_metrics(
        window,
        actions.ui().floating_windows(),
        acacia_editor::panels::GAME_VIEW,
    );
    let game_surface = measured.map(|m| m.surface);
    let scale = measured.map_or(1.0, |m| m.scale_factor as f32);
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
