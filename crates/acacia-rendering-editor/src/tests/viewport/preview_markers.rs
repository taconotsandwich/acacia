use super::*;
use acacia_editor::package::{PreviewMarker, PreviewMarkers};

/// Two bone cubes and the link between them, coloured `color`, as a pose
/// preview draws a two-bone chain.
pub fn chain(from: Vec3, to: Vec3, color: usize) -> PreviewMarkers {
    let thickness = (Vec3::new(1.0, 1.0, 0.0).length() * 0.006).max(0.001);
    let cube = |position: Vec3| PreviewMarker {
        position: position.to_array(),
        rotation: Quat::IDENTITY.to_array(),
        scale: [thickness * 2.0; 3],
        color,
    };
    let link = PreviewMarker {
        position: ((from + to) * 0.5).to_array(),
        rotation: Quat::from_rotation_arc(Vec3::Y, (to - from).normalize()).to_array(),
        scale: [thickness, (to - from).length(), thickness],
        color,
    };
    PreviewMarkers {
        markers: vec![cube(from), cube(to), link],
        bounds_min: [0.0; 3],
        bounds_max: [1.0, 1.0, 0.0],
    }
}
