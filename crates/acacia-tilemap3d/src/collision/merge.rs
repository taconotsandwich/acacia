//! One chunk's triangles, for collision and navigation: every box tile's 12
//! triangles under its cell placement and every mesh tile's triangles. On
//! the square layout a box that fills its cell drops the face it shares with
//! a neighbour that fills its own cell too; no box fills a hexagonal prism.
//! Corners that meet weld into one vertex, so the chunk is one connected
//! trimesh.

use acacia_core::engine::ToGlam;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, AssetState};
use acacia_loader::AssetServer;
use acacia_mesh::Mesh;
use glam::{Affine3A, IVec3, Vec3};

use crate::cells::{Chunk3D, chunk_cell};
use crate::meshes::{mesh_handle, transformed_box};
use crate::tilemap::{Tilemap3D, TilemapCellLayout};
use crate::tileset::{TileCollision3D, TileDef3D, Tileset3D};

/// The six box faces as (outward normal, corners). Bit 0 of a corner index
/// picks the max x, bit 1 the max y and bit 2 the max z; the corners run
/// counter-clockwise seen from outside.
pub(super) const FACES: [(IVec3, [usize; 4]); 6] = [
    (IVec3::X, [1, 3, 7, 5]),
    (IVec3::NEG_X, [0, 4, 6, 2]),
    (IVec3::Y, [2, 6, 7, 3]),
    (IVec3::NEG_Y, [0, 1, 5, 4]),
    (IVec3::Z, [4, 5, 7, 6]),
    (IVec3::NEG_Z, [0, 2, 3, 1]),
];

/// Corners closer than this weld into one vertex.
const WELD: f32 = 1e-4;

#[derive(Debug, Default)]
pub(crate) struct ChunkMesh {
    pub(crate) vertices: Vec<Vec3>,
    pub(crate) indices: Vec<[u32; 3]>,
    welded: HashMap<[i64; 3], u32>,
}

impl ChunkMesh {
    pub(crate) fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// The box `min..max` without the faces whose `skip` flag is set, in
    /// [`FACES`] order.
    pub(super) fn add_box(&mut self, min: Vec3, max: Vec3, skip: [bool; 6]) {
        let corner = |index: usize| {
            Vec3::new(
                if index & 1 == 0 { min.x } else { max.x },
                if index & 2 == 0 { min.y } else { max.y },
                if index & 4 == 0 { min.z } else { max.z },
            )
        };
        for ((_, [a, b, c, d]), skip) in FACES.iter().zip(skip) {
            if skip {
                continue;
            }
            let [a, b, c, d] = [*a, *b, *c, *d].map(corner);
            self.triangle([a, b, c]);
            self.triangle([a, c, d]);
        }
    }

    /// Every triangle of `mesh` under `transform`. A mirroring transform
    /// swaps the winding back so the faces keep pointing out.
    pub(super) fn add_mesh(&mut self, mesh: &Mesh, transform: Affine3A) {
        let mirrored = transform.matrix3.determinant() < 0.0;
        let positions = acacia_mesh::engine::positions(mesh);
        let indices = acacia_mesh::engine::indices(mesh);
        let point = |index: u32| {
            positions
                .get(index as usize)
                .map(|position| transform.transform_point3(Vec3::from_array(*position)))
        };
        let count = if indices.is_empty() {
            positions.len()
        } else {
            indices.len()
        };
        for first in (0..count - count % 3).step_by(3) {
            let index = |offset: usize| {
                let at = first + offset;
                indices.get(at).copied().unwrap_or(at as u32)
            };
            let (Some(a), Some(b), Some(c)) = (point(index(0)), point(index(1)), point(index(2))) else {
                continue;
            };
            self.triangle(if mirrored { [a, c, b] } else { [a, b, c] });
        }
    }

    /// Add one triangle unless it has no area.
    fn triangle(&mut self, corners: [Vec3; 3]) {
        let keys = corners.map(weld_key);
        if keys[0] == keys[1] || keys[1] == keys[2] || keys[0] == keys[2] {
            return;
        }
        if (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .length_squared()
            == 0.0
        {
            return;
        }
        let mut triangle = [0; 3];
        for (slot, (key, position)) in triangle.iter_mut().zip(keys.into_iter().zip(corners)) {
            *slot = self.vertex(key, position);
        }
        self.indices.push(triangle);
    }

    fn vertex(&mut self, key: [i64; 3], position: Vec3) -> u32 {
        *self.welded.entry(key).or_insert_with(|| {
            self.vertices.push(position);
            (self.vertices.len() - 1) as u32
        })
    }
}

fn weld_key(position: Vec3) -> [i64; 3] {
    (position / WELD).round().to_array().map(|axis| axis as i64)
}

/// A mesh the chunk collides with is still loading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pending;

/// What one tile collides with, in tile space.
enum TileShape {
    None,
    Box(Vec3, Vec3),
    Meshes(Vec<(Arc<Mesh>, Affine3A)>),
}

/// A box tile placed in its cell, in tilemap-local space.
struct PlacedBox {
    cell: IVec3,
    min: Vec3,
    max: Vec3,
    fills_cell: bool,
}

/// The triangles of chunk `key` in tilemap-local space times `scale`, since
/// physics ignores the scale of a body. `select` picks the shape each tile
/// adds, `None` leaving the tile out. Only neighbours in the same chunk drop
/// shared faces, so an edit never changes another chunk's triangles. A tile
/// id the tileset lacks and a mesh that failed to load add nothing.
pub(crate) fn build_chunk(
    tilemap: &Tilemap3D,
    tileset: &Tileset3D,
    server: Option<&AssetServer>,
    scale: Vec3,
    key: IVec3,
    chunk: &Chunk3D,
    select: impl Fn(&TileDef3D) -> Option<&TileCollision3D>,
) -> Result<ChunkMesh, Pending> {
    let cell_size = tilemap.cell_size();
    let square = tilemap.cell_layout() == TilemapCellLayout::Square;
    let tolerance = 1e-4 * cell_size.abs().to_glam().max_element();
    let scaled = Affine3A::from_scale(scale);
    let mut shapes: HashMap<u32, TileShape> = HashMap::new();
    let mut boxes = Vec::new();
    let mut mesh = ChunkMesh::default();
    for &(local, value) in chunk.cells() {
        let Some(tile) = value.tile_id().and_then(|id| tileset.tile_by_id(id)) else {
            continue;
        };
        let Some(collision) = select(tile) else {
            continue;
        };
        let shape = match shapes.entry(tile.id) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(tile_shape(tile, collision, server)?),
        };
        let cell = chunk_cell(key, local);
        let placement = tilemap.tile_affine(cell, value.orientation());
        match shape {
            TileShape::None => {}
            TileShape::Box(min, max) => {
                let (min, max) = transformed_box(*min, *max, placement);
                let cell_min = cell.as_vec3() * cell_size.to_glam();
                let fills_cell = square
                    && (min - cell_min).abs().max_element() <= tolerance
                    && (max - cell_min - cell_size.to_glam()).abs().max_element() <= tolerance;
                boxes.push(PlacedBox {
                    cell,
                    min,
                    max,
                    fills_cell,
                });
            }
            TileShape::Meshes(meshes) => {
                for (part, transform) in meshes.iter() {
                    mesh.add_mesh(part, scaled * placement * *transform);
                }
            }
        }
    }

    let full: HashSet<IVec3> = boxes
        .iter()
        .filter(|placed| placed.fills_cell)
        .map(|placed| placed.cell)
        .collect();
    for placed in &boxes {
        let mut skip = [false; 6];
        if placed.fills_cell {
            for (flag, (normal, _)) in skip.iter_mut().zip(FACES) {
                *flag = full.contains(&placed.cell.wrapping_add(normal));
            }
        }
        // A mirroring scale turns each axis' faces around.
        for axis in 0..3 {
            if scale[axis] < 0.0 {
                skip.swap(2 * axis, 2 * axis + 1);
            }
        }
        let (a, b) = (placed.min * scale, placed.max * scale);
        mesh.add_box(a.min(b), a.max(b), skip);
    }
    Ok(mesh)
}

/// The shape `collision` gives `tile`, which holds the part meshes.
fn tile_shape(
    tile: &TileDef3D,
    collision: &TileCollision3D,
    server: Option<&AssetServer>,
) -> Result<TileShape, Pending> {
    Ok(match collision {
        TileCollision3D::None => TileShape::None,
        TileCollision3D::Box(Some(shape)) => {
            let half = (shape.size * 0.5).abs();
            TileShape::Box(shape.center - half, shape.center + half)
        }
        TileCollision3D::Box(None) => {
            let mut bounds: Option<(Vec3, Vec3)> = None;
            for part in &tile.parts {
                let Some(mesh) = loaded_mesh(server, part.mesh)? else {
                    continue;
                };
                let mesh_bounds = mesh.bounds();
                let (min, max) =
                    transformed_box(mesh_bounds.min().to_glam(), mesh_bounds.max().to_glam(), part.transform);
                bounds = Some(bounds.map_or((min, max), |(lo, hi)| (lo.min(min), hi.max(max))));
            }
            bounds.map_or(TileShape::None, |(min, max)| TileShape::Box(min, max))
        }
        TileCollision3D::Mesh(Some(id)) => {
            let meshes = loaded_mesh(server, *id)?.map(|mesh| (mesh, Affine3A::IDENTITY));
            TileShape::Meshes(meshes.into_iter().collect())
        }
        TileCollision3D::Mesh(None) => {
            let mut meshes = Vec::new();
            for part in &tile.parts {
                if let Some(mesh) = loaded_mesh(server, part.mesh)? {
                    meshes.push((mesh, part.transform));
                }
            }
            TileShape::Meshes(meshes)
        }
    })
}

/// The loaded mesh `id`, `None` when it failed or is missing, and
/// [`Pending`] while it loads.
fn loaded_mesh(server: Option<&AssetServer>, id: AssetId) -> Result<Option<Arc<Mesh>>, Pending> {
    let handle = mesh_handle(server, id);
    match handle.get() {
        Some(mesh) => Ok(Some(mesh)),
        None if matches!(handle.state(), AssetState::Failed | AssetState::Missing) => Ok(None),
        None => Err(Pending),
    }
}
