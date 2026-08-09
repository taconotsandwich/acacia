use super::drawing::{draw_cross, draw_line, world_point_to_screen_2d};
use super::ViewportRenderer;

pub(super) const EDITOR_GIZMO_2D_X: [u8; 4] = [245, 74, 70, 255];
pub(super) const EDITOR_GIZMO_2D_Y: [u8; 4] = [70, 225, 96, 255];
const EDITOR_GIZMO_2D_ORIGIN: [u8; 4] = [255, 232, 96, 255];
const EDITOR_GIZMO_2D_LENGTH_PX: f32 = 58.0;
const EDITOR_GIZMO_2D_TIP_PX: f32 = 6.0;

impl ViewportRenderer {
    pub(super) fn draw_2d_gizmo(&self, frame: &mut [u8], rect: acacia_render2d::Rect2) {
        if !self.gizmo_visible {
            return;
        }
        let Some(origin) = self.selected_world_position() else {
            return;
        };
        let Some((x, y)) = world_point_to_screen_2d(
            rect,
            glam::Vec2::new(origin.x, origin.y),
            self.width,
            self.height,
        ) else {
            return;
        };
        let x_end = (x as f32 + EDITOR_GIZMO_2D_LENGTH_PX).round() as i32;
        let y_end = (y as f32 - EDITOR_GIZMO_2D_LENGTH_PX).round() as i32;
        let tip = EDITOR_GIZMO_2D_TIP_PX.round() as i32;
        draw_line(
            frame,
            self.width,
            self.height,
            (x, y),
            (x_end, y),
            EDITOR_GIZMO_2D_X,
        );
        draw_line(
            frame,
            self.width,
            self.height,
            (x_end, y),
            (x_end - tip, y - tip),
            EDITOR_GIZMO_2D_X,
        );
        draw_line(
            frame,
            self.width,
            self.height,
            (x_end, y),
            (x_end - tip, y + tip),
            EDITOR_GIZMO_2D_X,
        );
        draw_line(
            frame,
            self.width,
            self.height,
            (x, y),
            (x, y_end),
            EDITOR_GIZMO_2D_Y,
        );
        draw_line(
            frame,
            self.width,
            self.height,
            (x, y_end),
            (x - tip, y_end + tip),
            EDITOR_GIZMO_2D_Y,
        );
        draw_line(
            frame,
            self.width,
            self.height,
            (x, y_end),
            (x + tip, y_end + tip),
            EDITOR_GIZMO_2D_Y,
        );
        draw_cross(
            frame,
            self.width,
            self.height,
            x,
            y,
            4,
            EDITOR_GIZMO_2D_ORIGIN,
        );
    }
}
