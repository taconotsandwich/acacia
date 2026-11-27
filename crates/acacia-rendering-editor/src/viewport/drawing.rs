#[cfg(feature = "rendering2d")]
#[path = "drawing_grid2d.rs"]
mod grid2d;
#[path = "drawing_marks.rs"]
mod marks;
#[path = "drawing_pixels.rs"]
mod pixels;
#[path = "drawing_projection.rs"]
mod projection;
#[cfg(test)]
#[path = "../tests/viewport/drawing/mod.rs"]
mod tests;

macro_rules! world_view_visibility {
    ($test_visibility:vis) => {





#[cfg(all(any(test, feature = "test-support"), feature = "rendering2d"))]
#[doc(hidden)]
$test_visibility use grid2d::draw_editor_2d_grid;
#[doc(hidden)]
$test_visibility use marks::OverlayMarks;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
$test_visibility use pixels::restore_rgba_rect;
#[doc(hidden)]
$test_visibility use projection::scale_screen_rect;
#[cfg(feature = "rendering2d")]
#[doc(hidden)]
$test_visibility use projection::screen_rect_from_world_rect;
#[cfg(feature = "rendering2d")]
#[doc(hidden)]
$test_visibility use projection::world_point_to_screen_2d;
#[doc(hidden)]
$test_visibility use projection::{project_world_point, project_world_point_exact};


    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
