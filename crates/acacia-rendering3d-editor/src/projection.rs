//! A 3D camera's projection, described for status lines.

use acacia_render3d::{Camera3D, ProjectionType};

pub(crate) fn status(camera: &Camera3D) -> String {
    let lens = camera.lens();
    if camera.projection_type() == ProjectionType::Orthographic {
        let height = camera.orthographic_size();
        format!(
            "Orthographic {:.2}x{:.2} near {:.2} far {:.0}",
            height * camera.aspect(),
            height,
            lens.near_clip,
            lens.far_clip
        )
    } else {
        format!(
            "Perspective fov {:.1} aspect {:.2} near {:.2} far {:.0}",
            lens.field_of_view.to_degrees(),
            camera.aspect(),
            lens.near_clip,
            lens.far_clip
        )
    }
}
