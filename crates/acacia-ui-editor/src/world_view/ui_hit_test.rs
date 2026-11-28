use acacia_editor_host::viewport_contract::game_ui_hooks;
use acacia_editor_host::world_view::extensions::WorldViewContext;

pub(super) fn ui_document_element_at_normalized(
    context: &WorldViewContext<'_>,
    normalized: [f32; 2],
) -> Option<String> {
    let [nx, ny] = normalized;
    if !(0.0..=1.0).contains(&nx) || !(0.0..=1.0).contains(&ny) {
        return None;
    }
    let scale = (context.info.scale_factor as f32).max(0.0001);
    let window_width = (context.info.width as f32 / scale).max(1.0);
    let window_height = (context.info.height as f32 / scale).max(1.0);
    let window_position = [nx * window_width, ny * window_height];
    (game_ui_hooks()?.element_at)(context.world, window_position)
}
