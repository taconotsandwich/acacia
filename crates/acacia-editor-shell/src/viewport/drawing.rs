#[cfg(feature = "editor-package-acacia-rendering2d")]
#[path = "drawing_grid2d.rs"]
mod grid2d;
#[path = "drawing_pixels.rs"]
mod pixels;
#[path = "drawing_projection.rs"]
mod projection;

#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(super) use grid2d::draw_editor_2d_grid;
pub(super) use pixels::{clear_rgba_rect, draw_line, restore_rgba_rect};
#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(super) use pixels::{draw_cross, draw_polyline};
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) use pixels::{draw_projected_polyline, draw_screen_rect};
pub(super) use projection::project_world_point;
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) use projection::scale_screen_rect;
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
pub(super) use projection::screen_rect_from_world_rect;
#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(super) use projection::world_point_to_screen_2d;

#[cfg(test)]
#[path = "../tests/viewport/drawing/mod.rs"]
mod tests;
