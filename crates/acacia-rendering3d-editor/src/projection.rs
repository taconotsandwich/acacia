//! A 3D camera's projection, described for status lines.

use acacia_render3d::{Camera3D, ProjectionType};

pub(crate) fn status(camera: &Camera3D) -> String {
    let lens = camera.lens();
    match camera.projection_type() {
        ProjectionType::Perspective { aspect } => format!(
            "Perspective fov {:.1} aspect {:.2} near {:.2} far {:.0}",
            lens.field_of_view.to_degrees(),
            aspect,
            lens.near_clip,
            lens.far_clip
        ),
        ProjectionType::Orthographic {
            left,
            right,
            bottom,
            top,
        } => format!(
            "Orthographic {:.2}x{:.2} near {:.2} far {:.0}",
            right - left,
            top - bottom,
            lens.near_clip,
            lens.far_clip
        ),
    }
}
