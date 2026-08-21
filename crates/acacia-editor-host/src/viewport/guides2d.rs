#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
use acacia_ecs::GlobalTransform2D;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use glam::Vec2;

#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::drawing::draw_polyline;
use super::ViewportRenderer;

impl ViewportRenderer {
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(super) fn draw_world_rect_2d(
        &self,
        frame: &mut [u8],
        view_rect: acacia_render2d::Rect2,
        rect: acacia_render2d::Rect2,
        color: [u8; 4],
    ) {
        let corners = [
            Vec2::new(rect.min.x, rect.min.y),
            Vec2::new(rect.max.x, rect.min.y),
            Vec2::new(rect.max.x, rect.max.y),
            Vec2::new(rect.min.x, rect.max.y),
        ];
        self.draw_polyline_2d(frame, view_rect, &corners, color);
    }

    #[cfg(all(
        feature = "editor-package-acacia-rendering2d",
        feature = "editor-package-acacia-ui"
    ))]
    pub(super) fn draw_canvas2d_rect(
        &self,
        frame: &mut [u8],
        view_rect: acacia_render2d::Rect2,
        transform: &GlobalTransform2D,
        world_size: [f32; 2],
        color: [u8; 4],
    ) {
        let half = Vec2::new(world_size[0].max(0.0001), world_size[1].max(0.0001)) * 0.5;
        let local = [
            Vec2::new(-half.x, -half.y),
            Vec2::new(half.x, -half.y),
            Vec2::new(half.x, half.y),
            Vec2::new(-half.x, half.y),
        ];
        let cos_r = transform.rotation.cos();
        let sin_r = transform.rotation.sin();
        let corners = local.map(|point| {
            let scaled = point * transform.scale;
            Vec2::new(
                transform.position.x + scaled.x * cos_r - scaled.y * sin_r,
                transform.position.y + scaled.x * sin_r + scaled.y * cos_r,
            )
        });
        self.draw_polyline_2d(frame, view_rect, &corners, color);
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub(super) fn draw_polyline_2d(
        &self,
        frame: &mut [u8],
        view_rect: acacia_render2d::Rect2,
        points: &[Vec2; 4],
        color: [u8; 4],
    ) {
        let projected = points.map(|point| {
            let x = ((point.x - view_rect.min.x) / view_rect.width() * self.width.max(1) as f32)
                .round() as i32;
            let y = ((view_rect.max.y - point.y) / view_rect.height() * self.height.max(1) as f32)
                .round() as i32;
            (x, y)
        });
        draw_polyline(frame, self.width, self.height, &projected, color);
    }
}
