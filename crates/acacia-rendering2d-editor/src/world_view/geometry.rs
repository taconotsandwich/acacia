//! Where the World View's 2D picking finds sprites and world-space canvases.

use acacia_core::engine::ToGlam;
use acacia_ecs::WorldTransform2D;
use glam::Vec2;

/// Test whether `world_pt` lands inside a world-space UI canvas using the same
/// affine shape as the 2D guide path: local XY rectangle of `world_size`,
/// scaled and rotated by the node transform, centered at the node origin.
pub(super) fn canvas2d_world_hit(world_pt: Vec2, transform: &WorldTransform2D, world_size: [f32; 2]) -> bool {
    let half = Vec2::new(world_size[0], world_size[1]) * 0.5;
    if half.x <= f32::EPSILON || half.y <= f32::EPSILON {
        return false;
    }
    if transform.scale().x.abs() <= f32::EPSILON || transform.scale().y.abs() <= f32::EPSILON {
        return false;
    }

    let rel = world_pt - transform.position().to_glam();
    let cos_r = transform.rotation().cos();
    let sin_r = transform.rotation().sin();
    let local_scaled = Vec2::new(cos_r * rel.x + sin_r * rel.y, -sin_r * rel.x + cos_r * rel.y);
    let local = local_scaled / transform.scale().to_glam();
    (-half.x..=half.x).contains(&local.x) && (-half.y..=half.y).contains(&local.y)
}

/// Test whether world-space point `world_pt` lands inside a sprite quad placed
/// by the render path's affine `M = T(position) * R(rotation) * S(scale *
/// sprite_size_world)`, with the pivot subtracted in the unit-quad space
/// (`world = M * (corner - pivot)`, corners in `[0, 1]^2`).
///
/// Inverts the affine to recover the sprite-local `[0, 1]^2` coordinate of the
/// point and reports a hit when it falls in the unit square. Negative scale
/// (flips) is handled by the same inverse - the sign cancels in `det`.
/// Degenerate scale (`|det| < EPSILON`) is a miss.
pub(super) fn sprite_world_hit(
    world_pt: Vec2,
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    sprite_size_world: Vec2,
    pivot: Vec2,
) -> bool {
    let cos_r = rotation.cos();
    let sin_r = rotation.sin();
    let sx = scale.x * sprite_size_world.x;
    let sy = scale.y * sprite_size_world.y;
    let det = sx * sy;
    if det.abs() < f32::EPSILON {
        return false;
    }
    let rel = world_pt - position;
    // Inverse of M's linear part applied to `rel`, plus the pivot, recovers the
    // unit-quad coordinate `q`. M = [[cos*sx, -sin*sy], [sin*sx, cos*sy]].
    let q_x = (cos_r * sy * rel.x + sin_r * sy * rel.y) / det + pivot.x;
    let q_y = (-sin_r * sx * rel.x + cos_r * sx * rel.y) / det + pivot.y;
    (0.0..=1.0).contains(&q_x) && (0.0..=1.0).contains(&q_y)
}

/// A sprite quad as the render path places it: `transform` scales
/// `size`, the quad's world size, and `pivot` is the point of the unit quad
/// at the transform's position.
#[derive(Clone, Copy, Debug)]
pub(super) struct SpriteQuad {
    pub(super) transform: WorldTransform2D,
    pub(super) size: Vec2,
    pub(super) pivot: Vec2,
}

impl SpriteQuad {
    pub(super) fn contains(&self, world_pt: Vec2) -> bool {
        sprite_world_hit(
            world_pt,
            self.transform.position().to_glam(),
            self.transform.rotation(),
            self.transform.scale().to_glam(),
            self.size,
            self.pivot,
        )
    }

    /// The quad's world corners, counter-clockwise from the unit quad's
    /// origin.
    pub(super) fn corners(&self) -> [Vec2; 4] {
        let rotation = Vec2::from_angle(self.transform.rotation());
        let scale = self.transform.scale().to_glam() * self.size;
        [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y]
            .map(|corner| self.transform.position().to_glam() + rotation.rotate((corner - self.pivot) * scale))
    }
}

#[cfg(test)]
#[path = "../tests/world_view/geometry.rs"]
mod tests;
