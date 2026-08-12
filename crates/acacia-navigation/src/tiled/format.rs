use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use glam::Vec3;
use hashbrown::{HashMap, HashSet};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::area::MAX_AREAS;
use crate::navmesh::{NavMesh, NavMeshPolygon};
use crate::path::NavPath3D;
use crate::pathfind::astar::polygon_centroid;
use crate::serialize::{read_navmesh, write_navmesh, NavMeshDeserializeError, MAGIC};
use crate::tiled_streaming::{
    sphere_overlaps_tile_xz, StreamingTickResult, TileRetryPolicy, TileSource, TileSourceError,
    TileStreamingPolicy,
};

mod partition;
mod tile_bvh;

use partition::partition_navmesh_into_tile;
use tile_bvh::TileBvh;

/// Tolerance used when matching portal edges across tile boundaries. Picked
/// to absorb f32 quantization in the per-tile rebake (which clamps polygon
/// vertices onto tile edges) while still distinguishing distinct edges on a
/// dense mesh.
pub const PORTAL_EDGE_EPS: f32 = 1e-3;

/// Integer (x, z) coordinate identifying a tile in the global tile grid.
/// Negative indices are supported; the origin tile occupies the world AABB
/// `[0, tile_size)^2` in the XZ plane.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct TileCoord {
    /// X-axis tile index.
    pub x: i32,
    /// Z-axis tile index.
    pub z: i32,
}

impl TileCoord {
    /// Construct a tile coordinate.
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// Tile coord containing world position `(x, z)` for the given tile
    /// size. Uses floor semantics so negative coordinates round toward
    /// negative infinity.
    pub fn from_world(x: f32, z: f32, tile_size: f32) -> Self {
        let size = tile_size.max(f32::MIN_POSITIVE);
        Self {
            x: (x / size).floor() as i32,
            z: (z / size).floor() as i32,
        }
    }

    /// Lower-left world corner of this tile for the given tile size.
    pub fn world_origin(self, tile_size: f32) -> Vec3 {
        Vec3::new(self.x as f32 * tile_size, 0.0, self.z as f32 * tile_size)
    }
}

/// A portal record on a tile boundary. Each portal references a polygon
/// owned by the tile that holds the record; the matching polygon on the
/// neighbor tile is resolved when the neighbor is loaded by matching
/// `(edge_a, edge_b)` to within [`PORTAL_EDGE_EPS`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TilePortal {
    /// Polygon index inside the owning tile.
    pub from_poly: u32,
    /// Neighboring tile coordinate this portal connects to.
    pub to_tile: TileCoord,
    /// First endpoint of the shared edge (world space).
    pub edge_a: Vec3,
    /// Second endpoint of the shared edge (world space).
    pub edge_b: Vec3,
}

/// A self-contained piece of the world navmesh. Stores its own vertices,
/// polygons, per-tile BVH, and the portal records that connect it to its
/// neighbors. Identical in internal shape to [`NavMesh`] but carries the
/// portal table and tile metadata.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavMeshTile {
    /// The polygon mesh for this tile. Functionally equivalent to a
    /// standalone [`NavMesh`]: it can be queried, serialized, and rebuilt
    /// independently.
    pub(crate) mesh: NavMesh,
    /// Tile coordinate this blob represents.
    pub(crate) coord: TileCoord,
    /// World-space AABB of the tile region (not the mesh AABB; the mesh may
    /// not fill the whole tile, but the tile's footprint is fixed by the
    /// tile size).
    pub(crate) tile_aabb: (Vec3, Vec3),
    /// Portals owned by this tile, addressing neighbors by [`TileCoord`].
    pub(crate) portals: Vec<TilePortal>,
}

impl NavMeshTile {
    /// Construct an empty tile at the given coordinate covering the given
    /// world AABB. Used as the starting point for hand-authored test
    /// fixtures.
    pub fn empty(coord: TileCoord, tile_aabb: (Vec3, Vec3)) -> Self {
        Self {
            mesh: NavMesh::new(0),
            coord,
            tile_aabb,
            portals: Vec::new(),
        }
    }

    /// The polygon mesh for this tile. Exposed so callers can use existing
    /// [`NavMesh`] accessors against tile contents.
    pub fn mesh(&self) -> &NavMesh {
        &self.mesh
    }

    /// Tile coordinate.
    pub fn coord(&self) -> TileCoord {
        self.coord
    }

    /// World-space AABB of the tile region.
    pub fn tile_aabb(&self) -> (Vec3, Vec3) {
        self.tile_aabb
    }

    /// Portal records owned by this tile.
    pub fn portals(&self) -> &[TilePortal] {
        &self.portals
    }

    /// Number of polygons in this tile's mesh.
    pub fn polygon_count(&self) -> usize {
        self.mesh.polygons().len()
    }

    /// Partition `source` into a single tile at `coord` whose footprint is
    /// the rectangle `tile_aabb` (only the XZ extents matter; the Y range
    /// is ignored when classifying polygons). Vertices wholly inside the
    /// tile carry over; polygons straddling the boundary are kept entirely
    /// on the side of the boundary their centroid lies, with the shared
    /// edge becoming a [`TilePortal`] toward the neighbor tile.
    ///
    /// Used for testing and tooling: real tile baking would feed Recast
    /// per-tile-region directly. This helper lets us bake one big mesh and
    /// then slice it.
    pub fn from_navmesh(source: &NavMesh, coord: TileCoord, tile_size: f32) -> Self {
        let tile_aabb = (
            coord.world_origin(tile_size),
            coord.world_origin(tile_size) + Vec3::new(tile_size, 0.0, tile_size),
        );
        partition_navmesh_into_tile(source, coord, tile_size, tile_aabb)
    }
}

/// Wire envelope for a tile blob. The tile's [`NavMesh`] is serialized using
/// the standard ANAV format; the envelope adds a small fixed-size prefix
/// recording the tile coordinate and footprint AABB.
///
/// Layout:
///
/// ```text
///   magic              [u8; 4] = b"ATIL"   (4)
///   version            u32 = 1               (4)
///   coord_x            i32                   (4)
///   coord_z            i32                   (4)
///   tile_min           [f32; 3]              (12)
///   tile_max           [f32; 3]              (12)
///   portal_count       u32                   (4)
///   portals            [TilePortalRecord; portal_count]  (32 bytes each)
///     from_poly        u32                   (4)
///     to_x             i32                   (4)
///     to_z             i32                   (4)
///     edge_a           [f32; 3]              (12)
///     edge_b           [f32; 3]              (12)
///                                            -- minus padding; see writer
///   mesh_bytes_len     u32                   (4)
///   mesh_bytes         [u8; mesh_bytes_len]  (ANAV v1 blob)
/// ```
const TILE_MAGIC: [u8; 4] = *b"ATIL";
const TILED_NAVIGATION_V1: u32 = 1;

/// Serialize a tile to its envelope bytes.
pub fn write_tile(tile: &NavMeshTile) -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice(&TILE_MAGIC);
    buf.extend_from_slice(&TILED_NAVIGATION_V1.to_le_bytes());
    buf.extend_from_slice(&tile.coord.x.to_le_bytes());
    buf.extend_from_slice(&tile.coord.z.to_le_bytes());
    write_vec3(&mut buf, tile.tile_aabb.0);
    write_vec3(&mut buf, tile.tile_aabb.1);
    buf.extend_from_slice(&(tile.portals.len() as u32).to_le_bytes());
    for p in &tile.portals {
        buf.extend_from_slice(&p.from_poly.to_le_bytes());
        buf.extend_from_slice(&p.to_tile.x.to_le_bytes());
        buf.extend_from_slice(&p.to_tile.z.to_le_bytes());
        write_vec3(&mut buf, p.edge_a);
        write_vec3(&mut buf, p.edge_b);
    }
    let mesh_bytes = write_navmesh(&tile.mesh);
    buf.extend_from_slice(&(mesh_bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(&mesh_bytes);
    buf
}

/// Errors produced when decoding a tile envelope.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum TileDeserializeError {
    /// Envelope magic did not match `b"ATIL"`.
    #[error("invalid tile envelope magic")]
    BadMagic,
    /// Envelope version is not the sole supported v1 contract.
    #[error("unsupported tile envelope version: {0}; expected v1")]
    UnsupportedVersion(u32),
    /// Envelope is truncated.
    #[error("truncated tile envelope")]
    Truncated,
    /// Envelope contains bytes after the declared mesh payload.
    #[error("tile envelope contains trailing bytes")]
    TrailingData,
    /// Embedded ANAV blob is malformed.
    #[error(transparent)]
    Mesh(NavMeshDeserializeError),
}

impl From<NavMeshDeserializeError> for TileDeserializeError {
    fn from(err: NavMeshDeserializeError) -> Self {
        Self::Mesh(err)
    }
}

/// Deserialize a tile from its envelope bytes.
pub fn read_tile(bytes: &[u8]) -> Result<NavMeshTile, TileDeserializeError> {
    if bytes.len() < 4 + 4 + 4 + 4 + 12 + 12 + 4 + 4 {
        return Err(TileDeserializeError::Truncated);
    }
    let mut cursor = EnvelopeCursor::new(bytes);
    let magic = cursor.read_bytes(4)?;
    if magic != TILE_MAGIC {
        return Err(TileDeserializeError::BadMagic);
    }
    let version = cursor.read_u32()?;
    if version != TILED_NAVIGATION_V1 {
        return Err(TileDeserializeError::UnsupportedVersion(version));
    }
    let coord_x = cursor.read_i32()?;
    let coord_z = cursor.read_i32()?;
    let tile_min = cursor.read_vec3()?;
    let tile_max = cursor.read_vec3()?;
    let portal_count = cursor.read_u32()? as usize;
    let mut portals = Vec::with_capacity(portal_count);
    for _ in 0..portal_count {
        let from_poly = cursor.read_u32()?;
        let to_x = cursor.read_i32()?;
        let to_z = cursor.read_i32()?;
        let edge_a = cursor.read_vec3()?;
        let edge_b = cursor.read_vec3()?;
        portals.push(TilePortal {
            from_poly,
            to_tile: TileCoord { x: to_x, z: to_z },
            edge_a,
            edge_b,
        });
    }
    let mesh_len = cursor.read_u32()? as usize;
    let mesh_slice = cursor.read_bytes(mesh_len)?;
    // Ensure the embedded blob actually carries the standard ANAV magic so we
    // produce a coherent error on truncation/corruption.
    if mesh_slice.len() < 4 || mesh_slice[..4] != MAGIC {
        return Err(TileDeserializeError::Mesh(
            NavMeshDeserializeError::BadMagic,
        ));
    }
    let mesh = read_navmesh(mesh_slice)?;
    cursor.finish()?;
    Ok(NavMeshTile {
        mesh,
        coord: TileCoord {
            x: coord_x,
            z: coord_z,
        },
        tile_aabb: (tile_min, tile_max),
        portals,
    })
}

struct EnvelopeCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> EnvelopeCursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }
    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], TileDeserializeError> {
        if self.pos + n > self.bytes.len() {
            return Err(TileDeserializeError::Truncated);
        }
        let slice = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn finish(&self) -> Result<(), TileDeserializeError> {
        if self.pos != self.bytes.len() {
            return Err(TileDeserializeError::TrailingData);
        }
        Ok(())
    }
    fn read_u32(&mut self) -> Result<u32, TileDeserializeError> {
        let bytes = self.read_bytes(4)?;
        Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
    }
    fn read_i32(&mut self) -> Result<i32, TileDeserializeError> {
        let bytes = self.read_bytes(4)?;
        Ok(i32::from_le_bytes(bytes.try_into().unwrap()))
    }
    fn read_f32(&mut self) -> Result<f32, TileDeserializeError> {
        let bytes = self.read_bytes(4)?;
        Ok(f32::from_le_bytes(bytes.try_into().unwrap()))
    }
    fn read_vec3(&mut self) -> Result<Vec3, TileDeserializeError> {
        let x = self.read_f32()?;
        let y = self.read_f32()?;
        let z = self.read_f32()?;
        Ok(Vec3::new(x, y, z))
    }
}

fn write_vec3(buf: &mut Vec<u8>, v: Vec3) {
    buf.extend_from_slice(&v.x.to_le_bytes());
    buf.extend_from_slice(&v.y.to_le_bytes());
    buf.extend_from_slice(&v.z.to_le_bytes());
}
