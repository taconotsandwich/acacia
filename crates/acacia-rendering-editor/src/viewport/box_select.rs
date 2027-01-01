//! Box selection in the scene view: the marquee the host drags over the
//! view, and the loaded nodes a screen rectangle meets.

use acacia_core::{Entity, Rect, Vector2};
use acacia_editor_host::world_view::geometry;
use acacia_editor_theme::viewport::{rgba_u8, with_alpha};
use glam::{Vec2, Vec3};

use super::ViewportRenderer;
use super::drawing::OverlayMarks;

/// Opacity of the accent the marquee is filled with.
pub(super) const MARQUEE_FILL_ALPHA: f32 = 0.12;

impl ViewportRenderer {
    /// Show the box selection marquee over `rect`, in buffer pixels, or
    /// hide it.
    pub fn set_marquee(&mut self, rect: Option<Rect>) {
        self.marquee = rect;
    }

    /// The loaded nodes the rectangle `rect`, in buffer pixels, meets, in
    /// entity order: by the screen bounds of their framing sphere or by
    /// their icon. Inactive nodes are left out.
    pub fn nodes_in_rect(&self, rect: Rect) -> Vec<String> {
        let half = Vec2::splat(self.icon_half_px());
        let icons = self.screen_icons();
        let mut entities: Vec<Entity> = self.entity_to_node.keys().copied().collect();
        entities.sort_unstable();
        entities
            .into_iter()
            .filter(|&entity| self.app.world.is_active_in_hierarchy(entity))
            .filter(|&entity| {
                let bounds = self
                    .framing_bounds(entity)
                    .and_then(|(center, radius)| self.screen_bounds(center, radius));
                bounds.is_some_and(|bounds| bounds.intersects(rect))
                    || icons.iter().any(|icon| {
                        icon.entity == entity
                            && acacia_core::engine::rect_between(icon.centre - half, icon.centre + half)
                                .intersects(rect)
                    })
            })
            .filter_map(|entity| self.entity_to_node.get(&entity).cloned())
            .collect()
    }

    /// The screen rectangle, in buffer pixels, around the sphere of `radius`
    /// at `center`: around its circle that faces the view. `None` when part
    /// of that circle is behind the view.
    fn screen_bounds(&self, center: Vec3, radius: f32) -> Option<Rect> {
        let (right, up) = if self.editor_2d_view_rect().is_some() {
            (Vec3::X, Vec3::Y)
        } else {
            geometry::screen_axes(self.gizmo_camera_view().view_proj, center)?
        };
        let [a, b, c, d] = [right, -right, up, -up].map(|side| self.screen_position(center + side * radius));
        let (a, b, c, d) = (a?, b?, c?, d?);
        Some(acacia_core::engine::rect_between(
            a.min(b).min(c).min(d),
            a.max(b).max(c).max(d),
        ))
    }

    /// Draw the marquee: the accent at [`MARQUEE_FILL_ALPHA`] over it,
    /// ringed in the accent.
    pub(super) fn draw_marquee(&self, marks: &mut OverlayMarks) {
        let Some(rect) = self.marquee else {
            return;
        };
        let accent = self.palette().accent;
        let corners = [
            rect.min(),
            Vector2::new(rect.max().x, rect.min().y),
            rect.max(),
            Vector2::new(rect.min().x, rect.max().y),
        ];
        let [a, b, c, d] = corners.map(|corner| corner.to_array());
        let fill = rgba_u8(with_alpha(accent, MARQUEE_FILL_ALPHA));
        marks.triangle([a, b, c], fill);
        marks.triangle([a, c, d], fill);
        let outline = corners.map(|corner| (corner.x.round() as i32, corner.y.round() as i32));
        marks.polyline(&outline, rgba_u8(accent));
    }
}
