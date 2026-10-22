//! Cell, tilemap-local and world coordinates of a [`Tilemap3D`].
//!
//! Cell `c` covers `[c, c + 1) * cell_size` in tilemap-local space, so the
//! tilemap origin is cell `(0, 0, 0)`'s min corner. The tile anchor moves
//! where tiles sit, not where cells are: [`Tilemap3D::tile_to_local`] is the
//! cell centre whatever the anchor, like `Tilemap2D` and Godot.

use acacia_ecs::transform3d::GlobalTransform3D;
use glam::{Affine3A, IVec3, Vec3};

use super::orientation::CellOrientation;
use super::tilemap::Tilemap3D;

pub(super) fn world_from_local(transform: &GlobalTransform3D) -> Affine3A {
    Affine3A::from_scale_rotation_translation(
        transform.scale,
        transform.rotation,
        transform.position,
    )
}

impl Tilemap3D {
    /// The tilemap-local centre of `cell`, `(cell + 0.5) * cell_size`. Pure
    /// math: `cell` may lie outside the bounds.
    pub fn tile_to_local(&self, cell: IVec3) -> Vec3 {
        (cell.as_vec3() + Vec3::splat(0.5)) * self.cell_size()
    }

    /// The cell that holds the tilemap-local point `local`.
    pub fn local_to_tile(&self, local: Vec3) -> IVec3 {
        (local / self.cell_size()).floor().as_ivec3()
    }

    /// The world centre of `cell` under the tilemap's world transform.
    pub fn tile_to_world(&self, cell: IVec3, transform: &GlobalTransform3D) -> Vec3 {
        world_from_local(transform).transform_point3(self.tile_to_local(cell))
    }

    /// The cell that holds the world point `world`, or `None` when the
    /// transform has no inverse (a zero scale) or the point is not finite.
    pub fn world_to_tile(&self, world: Vec3, transform: &GlobalTransform3D) -> Option<IVec3> {
        let affine = world_from_local(transform);
        if affine.matrix3.determinant() == 0.0 {
            return None;
        }
        let local = affine.inverse().transform_point3(world);
        local.is_finite().then(|| self.local_to_tile(local))
    }

    /// The tilemap-local transform of a tile at `cell` turned to
    /// `orientation`: `T((cell + tile_anchor) * cell_size) * R(orientation)`.
    /// A tile part's own transform goes on the right.
    pub fn tile_placement(&self, cell: IVec3, orientation: CellOrientation) -> Affine3A {
        let origin = (cell.as_vec3() + self.tile_anchor()) * self.cell_size();
        Affine3A::from_mat3_translation(orientation.to_mat3(), origin)
    }
}
