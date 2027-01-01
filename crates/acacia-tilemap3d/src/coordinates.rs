//! Cell, tilemap-local and world coordinates of a [`Tilemap3D`].
//!
//! On the square layout cell `c` covers `[c, c + 1) * cell_size` in
//! tilemap-local space, so the tilemap origin is cell `(0, 0, 0)`'s min
//! corner. On the hexagonal layout a cell is a hexagonal prism: its `y`
//! picks the layer `[y, y + 1) * cell_size.y`, and its `x` and `z` place the
//! hexagon in the X-Z plane the way a hexagonal `Tilemap2D` places cell
//! `(x, z)`, with 2D down as +Z, shifted so cell `(0, 0, 0)`'s bounding box
//! also starts at the origin. The tile anchor moves where tiles sit, not
//! where cells are: [`Tilemap3D::tile_to_local`] is the cell centre whatever
//! the anchor, like `Tilemap2D` and Godot.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector3, Vector3Int};
use acacia_ecs::transform3d::WorldTransform3D;
use glam::{Affine3A, IVec2, IVec3, Vec2, Vec3};

use super::orientation::CellOrientation;
use super::tilemap::{Tilemap3D, TilemapCellLayout};
use acacia_tilemap_core::engine::{GridKind, GridLayout, MAX_NEIGHBORS, Stagger};

/// At most this many cells surround one cell of a [`Tilemap3D`].
const MAX_NEIGHBORS_3D: usize = MAX_NEIGHBORS + 2;

pub(super) fn world_from_local(transform: &WorldTransform3D) -> Affine3A {
    Affine3A::from_scale_rotation_translation(
        transform.scale().to_glam(),
        transform.rotation().to_glam(),
        transform.position().to_glam(),
    )
}

/// Where [`Tilemap3D::tile_placement`] puts a tile, in tilemap-local space.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TilePlacement {
    /// Where the tile's origin sits.
    pub position: Vector3,
    /// How the tile is turned about its origin.
    pub orientation: CellOrientation,
}

impl Tilemap3D {
    /// The tilemap-local centre of `cell`: `(cell + 0.5) * cell_size` on
    /// the square layout. Pure math: `cell` may lie outside the bounds.
    pub fn tile_to_local(&self, cell: Vector3Int) -> Vector3 {
        let size = self.cell_size();
        match self.hexagons() {
            None => (cell.to_glam().as_vec3() + Vec3::splat(0.5)).to_script() * size,
            Some(layout) => {
                let flat = layout.center(IVec2::new(cell.x, cell.z));
                Vector3::new(
                    flat.x + size.x * 0.5,
                    (cell.y as f32 + 0.5) * size.y,
                    size.z * 0.5 - flat.y,
                )
            }
        }
    }

    /// The cell that holds the tilemap-local point `local`; a cell's centre
    /// maps back to that cell.
    pub fn local_to_tile(&self, local: Vector3) -> Vector3Int {
        let size = self.cell_size();
        match self.hexagons() {
            None => (local / size).to_glam().floor().as_ivec3().to_script(),
            Some(layout) => {
                let flat = layout.cell_at(Vec2::new(local.x - size.x * 0.5, size.z * 0.5 - local.z));
                Vector3Int::new(flat.x, (local.y / size.y).floor() as i32, flat.y)
            }
        }
    }

    /// The cells around `cell`: first the ones sharing a face with it (the
    /// ones beside it in its layer, counter-clockwise seen from above from
    /// +X, then the one above and the one below), then the ones in its layer
    /// sharing only an edge, counter-clockwise the same way. Square cells
    /// have four beside them and four at their edges; hexagonal cells have
    /// six beside them and none at their edges.
    pub fn neighbors(&self, cell: Vector3Int) -> impl Iterator<Item = Vector3Int> + use<> {
        let at = |dx: i32, dy: i32, dz: i32| cell.to_glam().wrapping_add(IVec3::new(dx, dy, dz));
        let mut cells = [cell; MAX_NEIGHBORS_3D];
        let count = match self.cell_layout() {
            TilemapCellLayout::Square => {
                cells = [
                    at(1, 0, 0).to_script(),
                    at(0, 0, -1).to_script(),
                    at(-1, 0, 0).to_script(),
                    at(0, 0, 1).to_script(),
                    at(0, 1, 0).to_script(),
                    at(0, -1, 0).to_script(),
                    at(1, 0, -1).to_script(),
                    at(-1, 0, -1).to_script(),
                    at(-1, 0, 1).to_script(),
                    at(1, 0, 1).to_script(),
                ];
                MAX_NEIGHBORS_3D
            }
            TilemapCellLayout::Hexagonal => {
                let (ring, sides) = GridKind::Hexagonal(self.stagger()).neighbors(IVec2::new(cell.x, cell.z));
                for (slot, flat) in cells.iter_mut().zip(&ring[..sides]) {
                    *slot = Vector3Int::new(flat.x, cell.y, flat.y);
                }
                cells[sides] = at(0, 1, 0).to_script();
                cells[sides + 1] = at(0, -1, 0).to_script();
                sides + 2
            }
        };
        cells.into_iter().take(count)
    }

    /// The world centre of `cell` under the tilemap's world transform.
    pub(crate) fn cell_to_world(&self, cell: IVec3, transform: &WorldTransform3D) -> Vec3 {
        world_from_local(transform).transform_point3(self.tile_to_local(cell.to_script()).to_glam())
    }

    /// The cell that holds the world point `world`, or `None` when the
    /// transform has no inverse (a zero scale) or the point is not finite.
    pub(crate) fn world_to_cell(&self, world: Vec3, transform: &WorldTransform3D) -> Option<IVec3> {
        let affine = world_from_local(transform);
        if affine.matrix3.determinant() == 0.0 {
            return None;
        }
        let local = affine.inverse().transform_point3(world);
        local
            .is_finite()
            .then(|| self.local_to_tile(local.to_script()))
            .to_glam()
    }

    /// Where a tile at `cell` turned to `orientation` sits in tilemap-local
    /// space: turned first, then moved to the position, which lies at
    /// `(cell + tile_anchor) * cell_size` on the square layout and at
    /// `tile_to_local(cell) + (tile_anchor - 0.5) * cell_size` on the
    /// hexagonal one. A tile part's own transform applies before both.
    pub fn tile_placement(&self, cell: Vector3Int, orientation: CellOrientation) -> TilePlacement {
        TilePlacement {
            position: self.tile_origin(cell.to_glam()).to_script(),
            orientation,
        }
    }

    /// [`Self::tile_placement`] as the affine transform the baking code composes.
    pub(crate) fn tile_affine(&self, cell: IVec3, orientation: CellOrientation) -> Affine3A {
        Affine3A::from_mat3_translation(orientation.to_mat3(), self.tile_origin(cell))
    }

    fn tile_origin(&self, cell: IVec3) -> Vec3 {
        match self.cell_layout() {
            TilemapCellLayout::Square => (cell.as_vec3() + self.tile_anchor().to_glam()) * self.cell_size().to_glam(),
            TilemapCellLayout::Hexagonal => {
                self.tile_to_local(cell.to_script()).to_glam()
                    + (self.tile_anchor().to_glam() - Vec3::splat(0.5)) * self.cell_size().to_glam()
            }
        }
    }

    /// The stagger of the hexagonal layout.
    pub(crate) fn stagger(&self) -> Stagger {
        Stagger {
            axis: self.stagger_axis(),
            index: self.stagger_index(),
        }
    }

    /// The hexagons of the X-Z plane, in the 2D layout's space (X right,
    /// rows down along -Y), or `None` on the square layout.
    pub(crate) fn hexagons(&self) -> Option<GridLayout> {
        match self.cell_layout() {
            TilemapCellLayout::Square => None,
            TilemapCellLayout::Hexagonal => Some(GridLayout::new(
                GridKind::Hexagonal(self.stagger()),
                Vec2::new(self.cell_size().x, self.cell_size().z),
                self.hex_side_length(),
            )),
        }
    }
}
