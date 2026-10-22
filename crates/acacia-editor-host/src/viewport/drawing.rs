#[cfg(feature = "editor-package-acacia-rendering2d")]
#[path = "drawing_grid2d.rs"]
mod grid2d;
#[path = "drawing_marks.rs"]
mod marks;
#[path = "drawing_pixels.rs"]
mod pixels;
#[path = "drawing_projection.rs"]
mod projection;

#[cfg(all(test, feature = "editor-package-acacia-rendering2d"))]
pub(super) use grid2d::draw_editor_2d_grid;
pub(super) use marks::OverlayMarks;
#[cfg(test)]
pub(super) use pixels::restore_rgba_rect;
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) use projection::scale_screen_rect;
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui"
))]
pub(super) use projection::screen_rect_from_world_rect;
#[cfg(feature = "editor-package-acacia-rendering2d")]
pub(super) use projection::world_point_to_screen_2d;
pub(super) use projection::{project_world_point, project_world_point_exact};

#[cfg(test)]
#[path = "../tests/viewport/drawing/mod.rs"]
mod tests;
