//! Terrain asset and per-tile binary payload types.
//!
//! Spec the design notes section 3 ("Terrain Data Model"). [`TerrainData`]
//! describes the whole terrain (grid size, tile size, layers, height
//! range, formats). [`TerrainTileData`] is the per-tile binary payload
//! streamed from disk: a raw heightmap blob, up to four splatmaps, a
//! [`crate::HoleMask`], and the detail-density bytes consumed by the
//! future foliage system.
//!
//! The TOML loader (`loader.rs`) and the binary tile loader
//! (`tile_loader.rs`) land in the next slice; only the data types live
//! here on the foundation branch.

use acacia_core::{Asset, Resource};
use glam::UVec2;
use serde::{Deserialize, Serialize};

use crate::hole_mask::HoleMask;
use crate::layer::TerrainLayer;

/// On-disk encoding for the heightmap blob carried by each tile.
///
/// `Serialize`/`Deserialize` derives let this enum be reused by both the
/// runtime [`TerrainData`] (in-memory, no serde traffic) and the TOML
/// descriptor `StoredTerrainData` in `stored.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HeightmapFormat {
    /// 16-bit unsigned normalised. Mapped to
    /// [`TerrainData::height_range`] at sample time. Gives 65 536
    /// discrete height levels across the vertical range.
    R16Unorm,
    /// 32-bit float. Stores absolute heights and bypasses the
    /// `height_range` remap. Used for terrains with very large vertical
    /// extent or sub-centimetre precision needs.
    R32Float,
}

impl HeightmapFormat {
    /// Bytes per heightmap texel.
    pub fn bytes_per_texel(self) -> usize {
        match self {
            HeightmapFormat::R16Unorm => 2,
            HeightmapFormat::R32Float => 4,
        }
    }
}

/// Authoring-time description of a whole terrain.
///
/// Per the spec, a terrain is a rectangular `grid_size` array of tiles,
/// each `tile_world_size` metres on a side. The heightmap resolution is
/// expressed as vertices per tile edge (typically a power-of-two plus
/// one, e.g. 129/257/513/1025) so adjacent tiles share their edge
/// vertices and normals stay continuous across tile boundaries.
///
/// `Serialize`/`Deserialize` are omitted: [`TerrainLayer`] carries
/// non-serde [`acacia_loader::Handle`] fields. The loader slice
/// introduces a `StoredTerrainData` descriptor for the on-disk form.
#[derive(Debug, Clone)]
pub struct TerrainData {
    /// Number of tiles along each axis (e.g. `(4, 4)`).
    pub grid_size: UVec2,
    /// World-space length of one tile edge in metres (e.g. 256.0).
    pub tile_world_size: f32,
    /// `(min_height, max_height)` clamp for the [`HeightmapFormat::R16Unorm`]
    /// mapping. Ignored when [`heightmap_format`] is
    /// [`HeightmapFormat::R32Float`].
    ///
    /// [`heightmap_format`]: TerrainData::heightmap_format
    pub height_range: (f32, f32),
    /// Vertices per tile edge for the heightmap (e.g. 513). Includes the
    /// `+1` edge overlap with the neighbouring tile.
    pub heightmap_resolution: u32,
    /// Vertices per tile edge for the splatmap (may differ from
    /// [`heightmap_resolution`]).
    ///
    /// [`heightmap_resolution`]: TerrainData::heightmap_resolution
    pub splatmap_resolution: u32,
    /// Up to 16 material layers blended via the splatmaps. Validated by
    /// the loader (later slice).
    pub layers: Vec<TerrainLayer>,
    /// Wire format used for the heightmap blob.
    pub heightmap_format: HeightmapFormat,
    /// Vertices per tile edge for the Rapier heightfield collider.
    /// `0` means "auto" — the physics layer resolves it to
    /// `heightmap_resolution / 2` per spec §7 ("Physics Integration").
    pub collision_resolution: u32,
    /// Per-terrain friction coefficient written onto the
    /// [`acacia_physics3d::ColliderProps3D`] component when the
    /// streaming/physics sync system inserts the collider. Spec §7
    /// `[physics]` block; default `1.0` (higher than the generic
    /// physics-material default `0.5` because terrain surfaces grip
    /// more than the typical loose object).
    pub friction: f32,
    /// Per-terrain restitution (bounciness) coefficient. Spec §7
    /// `[physics]` block; default `0.0` (terrain is a sink; balls
    /// should not visibly bounce off a flat ground without
    /// explicit author opt-in).
    pub restitution: f32,
    /// Membership bitmask written onto the [`acacia_physics3d::Layers3D`]
    /// component when the collider is inserted. Each bit `i` flags
    /// terrain as a member of collision layer `i`; the
    /// project-wide [`acacia_physics3d::CollisionMatrix3D`] then
    /// determines which other layers can interact with terrain.
    /// Default `0xFFFFFFFF` (member of every layer — the spec's
    /// "everything collides" fallback used until a project sets
    /// up a `[physics.matrix]` block in `acacia.toml`).
    pub collision_groups_membership: u32,
    /// Filter bitmask companion to
    /// [`collision_groups_membership`]. Conceptually the set of
    /// layers terrain WILL collide with; persisted on the asset so
    /// tooling can round-trip the spec's `[physics]` table even when
    /// the runtime ultimately routes the filter through the
    /// project-wide [`acacia_physics3d::CollisionMatrix3D`]. Default
    /// `0xFFFFFFFF`.
    ///
    /// [`collision_groups_membership`]: TerrainData::collision_groups_membership
    pub collision_groups_filter: u32,
    /// Catalog-key prefix used to resolve a tile's `.terrain-tile` blob.
    ///
    /// Spec §6 ("Streaming") shows the runtime building each tile's
    /// asset path from the parent terrain via
    /// `terrain.tile_asset_path(coord)`. We materialise that as a
    /// per-`TerrainData` string so authors can colocate tiles
    /// alongside the `.terrain` descriptor without the runtime
    /// hard-coding a directory layout.
    ///
    /// Convention (matches `acacia-terrain-import --split`): for a
    /// prefix `"assets/terrain/world"`, tile `(x, y)` resolves to the
    /// asset key `"assets/terrain/world-x{x}-y{y}.terrain-tile"`. See
    /// [`TerrainData::tile_asset_key`] for the canonical builder.
    ///
    /// An empty prefix is the documented "no streaming path" mode —
    /// the streaming system then issues a synthetic `Handle` that
    /// never resolves through the asset server. Used by unit /
    /// integration tests that inject pre-loaded handles via the
    /// mock-asset-server fixture rather than disk I/O.
    pub tile_path_prefix: String,
}

impl TerrainData {
    /// Maximum number of material layers a terrain can carry.
    /// Four splatmaps x four RGBA channels each.
    pub const MAX_LAYERS: usize = 16;

    /// World-space XZ position of a tile's `(coord.x, coord.y)` corner
    /// (the `(0, 0)` corner of the tile, not its centre).
    pub fn tile_corner_xz(&self, coord: UVec2) -> (f32, f32) {
        (
            coord.x as f32 * self.tile_world_size,
            coord.y as f32 * self.tile_world_size,
        )
    }

    /// World-space XZ position of a tile centre. Used by the streaming
    /// system to compute camera-to-tile distance.
    ///
    /// # Examples
    ///
    /// ```
    /// use acacia_terrain::{HeightmapFormat, TerrainData};
    /// use glam::UVec2;
    ///
    /// let data = TerrainData {
    ///     grid_size: UVec2::new(4, 4),
    ///     tile_world_size: 256.0,
    ///     height_range: (-50.0, 500.0),
    ///     heightmap_resolution: 513,
    ///     splatmap_resolution: 513,
    ///     layers: Vec::new(),
    ///     heightmap_format: HeightmapFormat::R16Unorm,
    ///     collision_resolution: 0,
    ///     friction: 1.0,
    ///     restitution: 0.0,
    ///     collision_groups_membership: u32::MAX,
    ///     collision_groups_filter: u32::MAX,
    ///     tile_path_prefix: String::new(),
    /// };
    /// // Tile (2, 1) centre sits at (512 + 128, 256 + 128) world metres.
    /// assert_eq!(data.tile_centre_xz(UVec2::new(2, 1)), (640.0, 384.0));
    /// ```
    pub fn tile_centre_xz(&self, coord: UVec2) -> (f32, f32) {
        let (cx, cz) = self.tile_corner_xz(coord);
        let half = self.tile_world_size * 0.5;
        (cx + half, cz + half)
    }

    /// Build the catalog key the streaming system passes to
    /// [`acacia_loader::AssetServer::load_key`] when it begins loading
    /// the tile at `coord`.
    ///
    /// Convention (matches `acacia-terrain-import --split`): given a
    /// non-empty [`tile_path_prefix`], tile `(x, y)` resolves to
    /// `"{prefix}-x{x}-y{y}.terrain-tile"`. Returns `None` when the
    /// prefix is empty — i.e. the terrain is not configured for
    /// streaming asset I/O and tests / authoring tools manage tile
    /// data manually.
    ///
    /// [`tile_path_prefix`]: TerrainData::tile_path_prefix
    pub fn tile_asset_key(&self, coord: UVec2) -> Option<String> {
        if self.tile_path_prefix.is_empty() {
            return None;
        }
        Some(format!(
            "{}-x{}-y{}.terrain-tile",
            self.tile_path_prefix, coord.x, coord.y,
        ))
    }

    /// Heightmap blob length in bytes for one tile given the current
    /// resolution and format. Matches the per-tile sizes in spec
    /// section "Data Size Per Tile".
    pub fn heightmap_blob_len(&self) -> usize {
        let texels =
            (self.heightmap_resolution as usize).saturating_mul(self.heightmap_resolution as usize);
        texels.saturating_mul(self.heightmap_format.bytes_per_texel())
    }

    /// Splatmap blob length in bytes for one splatmap on one tile
    /// (always RGBA8 per the spec).
    pub fn splatmap_blob_len(&self) -> usize {
        let texels =
            (self.splatmap_resolution as usize).saturating_mul(self.splatmap_resolution as usize);
        texels.saturating_mul(4)
    }
}

impl Resource for TerrainData {}
impl Asset for TerrainData {}

/// Per-tile binary payload loaded by the streaming system.
///
/// The four blob fields (heightmap, splatmaps, hole mask, detail
/// density) correspond 1:1 with the `THGT` / `TSPL` / `THOL` / `TDTL`
/// chunks defined in the spec's runtime binary format. The blobs are
/// stored as raw byte vectors so the binary loader can shovel them
/// straight onto the GPU without an intermediate parse step.
///
/// The optional `heightmap_mips` field carries a precomputed mip chain
/// for the heightmap (levels 1, 2, ...) in addition to the base level 0
/// in `heightmap`. The encoder may emit it (via the `TMIP` chunk) so
/// distant tiles can be uploaded at a coarser mip first and progressively
/// refined as the camera approaches. Empty when the asset pipeline did
/// not produce mips — the GPU pipeline then runs at full resolution
/// only (backward compatible with single-mip blobs).
///
/// The optional `normal_map` field carries a per-vertex world-space
/// normal baked at import time (spec §5 "Normal Computation" + §11
/// `TERRAIN_PRECOMPUTED_NORMALS`). Bytes are RGBA8 with the world-space
/// XYZ packed in the RGB channels (`(rgb / 255) * 2 - 1` decodes to the
/// `-1..=1` unit vector). Empty when the asset pipeline did not produce
/// one — the runtime falls back to a central-difference gradient sampled
/// in the fragment shader (backward compatible with `TNRM`-less blobs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerrainTileData {
    /// Tile grid coordinate (column, row) into the parent terrain.
    pub coord: UVec2,
    /// Raw heightmap bytes (mip level 0). Interpretation depends on the
    /// parent [`TerrainData::heightmap_format`].
    pub heightmap: Vec<u8>,
    /// Optional precomputed heightmap mip levels (level 1, 2, ...).
    /// `heightmap_mips[i]` is mip level `i + 1`, with resolution
    /// `base_res >> (i + 1)`. Empty when the asset pipeline did not
    /// produce mips.
    pub heightmap_mips: Vec<Vec<u8>>,
    /// 0..=4 splatmaps, each RGBA8 of length
    /// [`TerrainData::splatmap_blob_len`].
    pub splatmaps: Vec<Vec<u8>>,
    /// Per-vertex hole flags.
    pub hole_mask: HoleMask,
    /// Per-vertex R8 density used by the future foliage system.
    pub detail_density: Vec<u8>,
    /// Optional precomputed per-vertex world-space normal map. RGBA8
    /// of length `heightmap_resolution * heightmap_resolution * 4` —
    /// world XYZ packed into RGB (alpha unused, written as `0xff` by
    /// the encoder). Empty when the import tool did not bake one.
    pub normal_map: Vec<u8>,
}

impl TerrainTileData {
    /// Look up the raw heightmap bytes for a specific mip level.
    /// `level == 0` returns the base [`Self::heightmap`]; levels
    /// `1..=heightmap_mips.len()` return slices of the precomputed
    /// chain. Out-of-range returns `None`.
    pub fn heightmap_mip(&self, level: u32) -> Option<&[u8]> {
        if level == 0 {
            return Some(&self.heightmap);
        }
        let idx = (level as usize).checked_sub(1)?;
        self.heightmap_mips.get(idx).map(|v| v.as_slice())
    }

    /// Total number of mip levels this tile can supply
    /// (`1 + heightmap_mips.len()`).
    pub fn heightmap_mip_count(&self) -> u32 {
        1 + self.heightmap_mips.len() as u32
    }
}

impl Resource for TerrainTileData {}
impl Asset for TerrainTileData {}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(format: HeightmapFormat) -> TerrainData {
        TerrainData {
            grid_size: UVec2::new(4, 4),
            tile_world_size: 256.0,
            height_range: (-50.0, 500.0),
            heightmap_resolution: 513,
            splatmap_resolution: 513,
            layers: Vec::new(),
            heightmap_format: format,
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        }
    }

    #[test]
    fn tile_asset_key_returns_none_for_empty_prefix() {
        let data = fixture(HeightmapFormat::R16Unorm);
        assert!(data.tile_path_prefix.is_empty());
        assert!(data.tile_asset_key(UVec2::new(2, 3)).is_none());
    }

    #[test]
    fn tile_asset_key_formats_x_y_suffix() {
        let mut data = fixture(HeightmapFormat::R16Unorm);
        data.tile_path_prefix = "assets/terrain/world".to_string();
        assert_eq!(
            data.tile_asset_key(UVec2::new(0, 0)).as_deref(),
            Some("assets/terrain/world-x0-y0.terrain-tile"),
        );
        assert_eq!(
            data.tile_asset_key(UVec2::new(3, 7)).as_deref(),
            Some("assets/terrain/world-x3-y7.terrain-tile"),
        );
    }

    #[test]
    fn tile_corner_and_centre_agree_with_tile_size() {
        let data = fixture(HeightmapFormat::R16Unorm);
        let (cx, cz) = data.tile_corner_xz(UVec2::new(2, 1));
        assert_eq!(cx, 512.0);
        assert_eq!(cz, 256.0);
        let (mx, mz) = data.tile_centre_xz(UVec2::new(2, 1));
        assert_eq!(mx, 512.0 + 128.0);
        assert_eq!(mz, 256.0 + 128.0);
    }

    #[test]
    fn blob_lengths_match_spec_table() {
        // Spec "Data Size Per Tile": 513x513 R16 heightmap = 514.1 KB.
        // Our value is the exact byte count: 513 * 513 * 2 = 526 338.
        let data = fixture(HeightmapFormat::R16Unorm);
        assert_eq!(data.heightmap_blob_len(), 513 * 513 * 2);
        assert_eq!(data.splatmap_blob_len(), 513 * 513 * 4);

        let data_f32 = fixture(HeightmapFormat::R32Float);
        assert_eq!(data_f32.heightmap_blob_len(), 513 * 513 * 4);
    }

    #[test]
    fn heightmap_format_bytes_per_texel() {
        assert_eq!(HeightmapFormat::R16Unorm.bytes_per_texel(), 2);
        assert_eq!(HeightmapFormat::R32Float.bytes_per_texel(), 4);
    }
}
