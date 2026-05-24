//! TOML descriptor types for terrain assets.
//!
//! The runtime [`crate::TerrainData`] and [`crate::TerrainLayer`] carry
//! [`acacia_loader::Handle`] fields, which are not `serde`-able. Per the
//! `acacia-tilemap` convention, the on-disk representation lives in
//! parallel `Stored*` structs that hold [`AssetId`] references. The
//! loader (see `loader.rs`) deserialises the stored form, records each
//! `AssetId` as a load dependency, then wraps the ids in typed handles
//! to produce the runtime form.
//!
//! Format mirrors spec the design notes section 9.2 ("terrain.toml").
//! Fields that match the spec table headings (`grid_size`,
//! `tile_world_size`, `height_range`, etc.) keep the same spelling so a
//! human authoring `terrain.toml` by hand can rely on the spec as
//! documentation.
//!
//! Two encodings live side-by-side. [`StoredTerrainData`] is the
//! runtime form used by single-file `*.terrain` descriptors — each
//! layer carries a fully-resolved [`AssetId`] for its texture refs.
//! [`StoredDirectoryTerrainData`] is the authoring form used by the
//! directory composite (spec §9 "Asset Pipeline") — each layer
//! carries relative paths (e.g. `albedo = "layers/grass_albedo.png"`)
//! that the directory loader resolves to deterministic v5 UUIDs
//! against the parent directory's path.
//!
//! Every struct opts into `#[serde(deny_unknown_fields)]` so that a
//! typo in a `terrain.toml` (e.g. `albeo` instead of `albedo`) surfaces
//! as a deserialise error instead of silently zeroing the field.

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::data::HeightmapFormat;

/// Top-level `terrain.toml` document.
///
/// The spec writes this as two tables (`[terrain]` and `[[layers]]`). To
/// keep the `serde` mapping straightforward, [`StoredTerrainData`]
/// inlines the `[terrain]` fields at the top level and holds layers in
/// a `layers` array.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainData {
    /// `[terrain]` section flattened to the document root.
    pub terrain: StoredTerrainHeader,
    /// `[[layers]]` table array. Up to
    /// [`crate::data::TerrainData::MAX_LAYERS`] entries.
    #[serde(default)]
    pub layers: Vec<StoredTerrainLayer>,
    /// `[physics]` section (spec §7). Optional in TOML; missing
    /// `[physics]` deserialises to [`StoredPhysicsSection::default`]
    /// so older `terrain.toml` files predating the physics-material
    /// wiring keep parsing.
    #[serde(default)]
    pub physics: StoredPhysicsSection,
}

/// Contents of the spec's `[terrain]` TOML table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainHeader {
    /// `[grid_x, grid_y]` — number of tiles along each axis.
    pub grid_size: [u32; 2],
    /// World-space length of one tile edge in metres.
    pub tile_world_size: f32,
    /// `[min, max]` heightmap value range used by the
    /// [`HeightmapFormat::R16Unorm`] mapping.
    pub height_range: [f32; 2],
    /// Vertices per tile edge for the heightmap.
    pub heightmap_resolution: u32,
    /// Wire format used for the heightmap blob.
    pub heightmap_format: HeightmapFormat,
    /// Vertices per tile edge for the splatmap.
    pub splatmap_resolution: u32,
    /// Vertices per tile edge for the Rapier heightfield collider.
    /// `0` (the default) means "auto" — the physics layer resolves
    /// it to `heightmap_resolution / 2` per spec §7. Older terrain
    /// TOMLs that predate this field deserialise without touching it
    /// thanks to `#[serde(default)]`.
    #[serde(default)]
    pub collision_resolution: u32,
    /// Catalog-key prefix used by the streaming system to resolve
    /// each tile's `.terrain-tile` blob. See
    /// [`crate::TerrainData::tile_path_prefix`] for the full
    /// convention; the short version is that tile `(x, y)` resolves
    /// to `"{prefix}-x{x}-y{y}.terrain-tile"`.
    ///
    /// Optional in TOML — older descriptors that predate the
    /// streaming-IO wiring deserialise to an empty string, in which
    /// case the streaming system falls back to its legacy "synthetic
    /// handle, no async load" path used by the in-tree tests.
    #[serde(default)]
    pub tile_path_prefix: String,
}

/// Contents of the spec's `[physics]` TOML table.
///
/// Mirrors the spec §7 example:
/// ```toml
/// [physics]
/// friction = 0.6
/// restitution = 0.1
/// collision_groups_membership = 0xFFFFFFFF
/// collision_groups_filter = 0xFFFFFFFF
/// ```
///
/// `collision_resolution` deliberately lives on
/// [`StoredTerrainHeader`] (the `[terrain]` table) rather than here
/// for backward compatibility — moving it would break existing
/// `terrain.toml` files. Every field below uses `#[serde(default)]`
/// so omitting `[physics]` (or any subset of its fields) falls
/// through to the [`Default`] impl rather than failing the load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredPhysicsSection {
    /// Friction coefficient applied to terrain colliders via
    /// [`acacia_physics::ColliderProps`]. Default `1.0`.
    #[serde(default = "default_friction")]
    pub friction: f32,
    /// Restitution (bounciness) applied to terrain colliders. Default
    /// `0.0` (terrain absorbs all bounce energy by default).
    #[serde(default)]
    pub restitution: f32,
    /// Collision-group membership bitmask. Default `0xFFFFFFFF`
    /// (member of every layer).
    #[serde(default = "default_collision_groups_membership")]
    pub collision_groups_membership: u32,
    /// Collision-group filter bitmask. Default `0xFFFFFFFF` (collides
    /// with every layer).
    #[serde(default = "default_collision_groups_filter")]
    pub collision_groups_filter: u32,
}

impl Default for StoredPhysicsSection {
    fn default() -> Self {
        Self {
            friction: default_friction(),
            restitution: 0.0,
            collision_groups_membership: default_collision_groups_membership(),
            collision_groups_filter: default_collision_groups_filter(),
        }
    }
}

fn default_friction() -> f32 {
    1.0
}

fn default_collision_groups_membership() -> u32 {
    u32::MAX
}

fn default_collision_groups_filter() -> u32 {
    u32::MAX
}

/// Contents of one `[[layers]]` entry.
///
/// Texture references use [`AssetId`] rather than file paths so the
/// import pipeline has already resolved them by the time the loader
/// runs. This matches `acacia-tilemap`'s `StoredTileset` convention.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainLayer {
    /// Human-readable identifier shown in the editor inspector.
    pub name: String,
    /// Asset id for the base colour texture.
    pub albedo: AssetId,
    /// Optional asset id for the tangent-space normal map.
    #[serde(default)]
    pub normal: Option<AssetId>,
    /// Default roughness, used when [`roughness_map`] is absent.
    ///
    /// [`roughness_map`]: StoredTerrainLayer::roughness_map
    pub roughness: f32,
    /// Optional per-texel roughness map.
    #[serde(default)]
    pub roughness_map: Option<AssetId>,
    /// `[tile_x, tile_y]` UV tiling scale in world units per repeat.
    pub tiling: [f32; 2],
    /// Height bias for the height-weighted splat blend, in `[0.0, 1.0]`.
    pub height_scale: f32,
    /// Optional per-texel height map (e.g. cracks in rock).
    #[serde(default)]
    pub height_map: Option<AssetId>,
}

/// Top-level `terrain.toml` document for the directory composite form
/// (spec §9 "Asset Pipeline").
///
/// The directory layout is:
///
/// ```text
/// MyTerrain.acacia-terrain/
/// |-- terrain.toml
/// |-- tiles/
/// |   |-- tile-x0-y0.terrain-tile
/// |   `-- ...
/// `-- layers/
///     |-- grass/{albedo,normal,...}.png
///     `-- ...
/// ```
///
/// Mirrors [`StoredTerrainData`] but the `layers` array holds path-
/// based [`StoredDirectoryTerrainLayer`] entries instead of resolved
/// [`AssetId`]s — the directory loader walks each path relative to
/// the parent directory and synthesises a deterministic v5 UUID for
/// each texture so the runtime [`TerrainLayer`] carries stable
/// handles across reloads.
///
/// [`TerrainLayer`]: crate::layer::TerrainLayer
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredDirectoryTerrainData {
    /// `[terrain]` section flattened to the document root.
    pub terrain: StoredTerrainHeader,
    /// `[[layers]]` table array with path-based texture references.
    #[serde(default)]
    pub layers: Vec<StoredDirectoryTerrainLayer>,
    /// `[physics]` section (spec §7). Optional in TOML; missing
    /// `[physics]` deserialises to [`StoredPhysicsSection::default`].
    #[serde(default)]
    pub physics: StoredPhysicsSection,
}

/// Path-based variant of [`StoredTerrainLayer`] used by the directory
/// composite form. Each texture field carries a relative path (forward
/// slashes, resolved against the parent `.acacia-terrain/` directory)
/// rather than a pre-resolved [`AssetId`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredDirectoryTerrainLayer {
    /// Human-readable identifier shown in the editor inspector.
    pub name: String,
    /// Relative path to the base colour texture (e.g.
    /// `"layers/grass/albedo.png"`).
    pub albedo: String,
    /// Optional relative path to the tangent-space normal map.
    #[serde(default)]
    pub normal: Option<String>,
    /// Default roughness, used when [`roughness_map`] is absent.
    ///
    /// [`roughness_map`]: StoredDirectoryTerrainLayer::roughness_map
    pub roughness: f32,
    /// Optional relative path to a per-texel roughness map.
    #[serde(default)]
    pub roughness_map: Option<String>,
    /// `[tile_x, tile_y]` UV tiling scale in world units per repeat.
    pub tiling: [f32; 2],
    /// Height bias for the height-weighted splat blend, in `[0.0, 1.0]`.
    pub height_scale: f32,
    /// Optional relative path to a per-texel height map.
    #[serde(default)]
    pub height_map: Option<String>,
}
