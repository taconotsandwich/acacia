//! A 3D camera's projection, described for status lines.

use acacia_render3d::ProjectionType;

pub(crate) fn status(projection: &ProjectionType) -> String {
    match projection {
        ProjectionType::Perspective {
            fov_y,
            aspect,
            near,
            far,
        } => format!(
            "Perspective fov {:.1} aspect {:.2} near {:.2} far {:.0}",
            fov_y.to_degrees(),
            aspect,
            near,
            far
        ),
        ProjectionType::Orthographic {
            left,
            right,
            bottom,
            top,
            near,
            far,
        } => format!(
            "Orthographic {:.2}x{:.2} near {:.2} far {:.0}",
            right - left,
            top - bottom,
            near,
            far
        ),
    }
}
