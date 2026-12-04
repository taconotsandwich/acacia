use glam::{Quat, Vec3};

/// Every source the walls of a box mirror and the fewest bounces to reach it,
/// found by mirroring across the wall planes one bounce at a time.
pub fn mirrored(center: Vec3, half_extents: Vec3, rotation: Quat, source: Vec3, max_order: u8) -> Vec<(Vec3, u32)> {
    let mut walls = Vec::new();
    for (axis, half) in [
        (Vec3::X, half_extents.x),
        (Vec3::Y, half_extents.y),
        (Vec3::Z, half_extents.z),
    ] {
        let normal = rotation * axis;
        walls.push((center + normal * half, normal));
        walls.push((center - normal * half, normal));
    }
    let mut found = vec![(source, 0)];
    let mut frontier = vec![source];
    for order in 1..=u32::from(max_order) {
        let mut next = Vec::new();
        for image in &frontier {
            for (point, normal) in &walls {
                let mirror = *image - 2.0 * (*image - *point).dot(*normal) * *normal;
                if !found.iter().any(|(known, _)| known.distance(mirror) < 1e-3) {
                    found.push((mirror, order));
                    next.push(mirror);
                }
            }
        }
        frontier = next;
    }
    found.remove(0);
    found
}

#[cfg(test)]
#[path = "tests/reflection_fixture.rs"]
mod tests;
