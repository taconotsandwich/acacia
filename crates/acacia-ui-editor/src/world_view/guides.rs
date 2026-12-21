use acacia_ecs::Active;
use acacia_editor_host::world_view::extensions::{WorldViewContext, WorldViewGuidePainter};
use acacia_editor_theme::viewport::rgba_u8;

pub(super) fn draw_canvas_guides(context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
    let palette = context.info.palette;
    context
        .world
        .for_each_instance::<acacia_ui_mount::UICanvas>(Active, |entity, canvas| {
            let color = rgba_u8(palette.guide(context.is_selected(entity)));
            match canvas.mode() {
                acacia_ui_mount::RenderMode::WorldSpace => {
                    #[cfg(feature = "rendering2d")]
                    if let Some(rect) = context.projection.rect_2d() {
                        if let Some(transform) = canvas
                            .world_placement()
                            .and_then(|entity| context.world.get_component::<acacia_ecs::WorldTransform2D>(entity))
                        {
                            painter.rectangle_2d(rect, &transform, glam::Vec2::from_array(canvas.world_size()), color);
                        }
                        return;
                    }
                    if let Some(transform) = canvas
                        .world_placement()
                        .and_then(|entity| context.world.get_component::<acacia_ecs::WorldTransform3D>(entity))
                    {
                        painter.rectangle_3d(
                            &transform,
                            glam::Vec2::from_array(canvas.world_size()),
                            context.projection.view_projection_3d(),
                            color,
                        );
                    }
                }
                acacia_ui_mount::RenderMode::ScreenSpaceOverlay | acacia_ui_mount::RenderMode::ScreenSpaceCamera => {
                    if let Some([x, y, w, h]) = screen_canvas_authoring_rect(context, canvas) {
                        painter.screen_rectangle([x, y, w, h], color);
                    }
                }
            }
        });
}

pub(super) fn screen_canvas_authoring_rect(
    context: &WorldViewContext<'_>,
    canvas: &acacia_ui_mount::UICanvas,
) -> Option<[u32; 4]> {
    match canvas.mode() {
        acacia_ui_mount::RenderMode::ScreenSpaceOverlay => context
            .projection
            .screen_camera_preview_rect()
            .map(|(_, rect)| rect)
            .or_else(|| context.projection.viewport_frame_rect()),
        acacia_ui_mount::RenderMode::ScreenSpaceCamera => canvas
            .target_camera()
            .and_then(|camera| context.projection.screen_camera_rect(camera)),
        acacia_ui_mount::RenderMode::WorldSpace => None,
    }
}
