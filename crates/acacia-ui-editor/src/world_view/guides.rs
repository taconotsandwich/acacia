use acacia_ecs::Active;
use acacia_editor_host::world_view::extensions::{WorldViewContext, WorldViewGuidePainter};
const EDITOR_GUIDE_CANVAS: [u8; 4] = [54, 230, 190, 185];
const EDITOR_GUIDE_CANVAS_SELECTED: [u8; 4] = [110, 255, 218, 255];
const EDITOR_GUIDE_SCREEN_CANVAS: [u8; 4] = [54, 230, 190, 130];

pub(super) fn draw_canvas_guides(
    context: &WorldViewContext<'_>,
    painter: &mut dyn WorldViewGuidePainter,
) {
    let selected = context.info.selected;
    context
        .world
        .for_each_instance::<acacia_ui_mount::UICanvas>(Active, |entity, canvas| {
            let selected_canvas = Some(entity) == selected;
            match canvas.mode {
                acacia_ui_mount::RenderMode::WorldSpace => {
                    let color = if selected_canvas {
                        EDITOR_GUIDE_CANVAS_SELECTED
                    } else {
                        EDITOR_GUIDE_CANVAS
                    };
                    #[cfg(feature = "rendering2d")]
                    if let Some(rect) = context.projection.rect_2d() {
                        if let Some(transform) = canvas.world_placement.and_then(|entity| {
                            context
                                .world
                                .get_component::<acacia_ecs::GlobalTransform2D>(entity)
                        }) {
                            painter.rectangle_2d(
                                rect,
                                &transform,
                                glam::Vec2::from_array(canvas.world_size),
                                color,
                            );
                        }
                        return;
                    }
                    if let Some(transform) = canvas.world_placement.and_then(|entity| {
                        context
                            .world
                            .get_component::<acacia_ecs::GlobalTransform3D>(entity)
                    }) {
                        painter.rectangle_3d(
                            &transform,
                            glam::Vec2::from_array(canvas.world_size),
                            context.projection.view_projection_3d(),
                            color,
                        );
                    }
                }
                acacia_ui_mount::RenderMode::ScreenSpaceOverlay
                | acacia_ui_mount::RenderMode::ScreenSpaceCamera => {
                    let color = if selected_canvas {
                        EDITOR_GUIDE_CANVAS_SELECTED
                    } else {
                        EDITOR_GUIDE_SCREEN_CANVAS
                    };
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
    match canvas.mode {
        acacia_ui_mount::RenderMode::ScreenSpaceOverlay => context
            .projection
            .screen_camera_preview_rect()
            .map(|(_, rect)| rect)
            .or_else(|| context.projection.viewport_frame_rect()),
        acacia_ui_mount::RenderMode::ScreenSpaceCamera => canvas
            .target_camera
            .and_then(|camera| context.projection.screen_camera_rect(camera)),
        acacia_ui_mount::RenderMode::WorldSpace => None,
    }
}
