//! Terrain ECS components and streaming inputs.
//!
//! - [`Terrain3D`]: root component carrying a [`Handle<TerrainData>`] and
//!   cached values pulled out of the asset for hot-path reads.
//! - [`TerrainTile`]: per-tile child component with [`TileState`],
//!   the tile-data asset handle, and an optional [`TexelRect`]
//!   `dirty_region` that the upload system reads to do partial
//!   GPU texture uploads when authoring edits modify a sub-rectangle.
//! - [`TexelRect`]: half-open `[x, x+width) × [y, y+height)` rectangle
//!   in vertex coordinates used to describe dirty regions and undo
//!   snapshots.
//! - [`TerrainStreamingSource`]: an enabled 3D entity whose world position
//!   contributes to terrain residency. Dedicated servers attach one to each
//!   authoritative player/pawn instead of relying on a render camera.
//! - [`StreamingConfig`]: load/unload distances, hysteresis margin, and GPU
//!   memory budget. Inputs to the streaming system.
//! - [`TileState`]: per-tile lifecycle enum, driven by
//!   [`crate::streaming::terrain_streaming_system`].

use acacia_ecs::{CollisionFilter, Component};
use acacia_loader::Handle;
use glam::UVec2;
use serde::{Deserialize, Serialize};

use crate::data::{TerrainData, TerrainTileData};

/// Marks a 3D entity as a terrain-streaming reference point.
///
/// Every enabled source contributes its world-space XZ position. A tile uses
/// the nearest source for load/unload transitions, mip selection, load
/// throttling, and residency-budget priority. Entity lifecycle owns source
/// lifecycle, so despawning a network player cannot leave stale streaming
/// state behind.
///
/// This module only compiles on the `runtime` feature, which is what brings
/// `acacia-node` into the graph, so the derive needs no condition of its own.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.terrain.TerrainStreamingSource",
    icon = acacia_node::EditorIcons::SIGNAL,
    category = Custom("terrain".to_string()),
    dimension = Requires3D
)]
#[component(enableable)]
pub struct TerrainStreamingSource {}

/// Root component placed on the terrain's parent entity. Tile children
/// are spawned dynamically by the streaming system.
///
/// `grid_size` and `tile_world_size` mirror fields from the referenced
/// [`TerrainData`] asset so streaming/distance code does not have to
/// dereference the handle on every tick.
///
/// The authored keys come from this field list. Fields whose Rust value spans
/// several keys name their node-file adapter explicitly, so the descriptor,
/// encoder and decoder cannot drift apart.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.terrain.Terrain3D",
    icon = acacia_node::EditorIcons::MAP,
    category = Rendering,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct Terrain3D {
    /// Asset handle resolved against the loader catalog.
    #[node_component(rename = "TerrainData")]
    pub(crate) terrain_data: Handle<TerrainData>,
    /// Cached copy of `TerrainData::grid_size`, populated only from the loaded
    /// asset.
    #[node_component(skip)]
    pub(crate) grid_size: UVec2,
    /// Cached copy of `TerrainData::tile_world_size`, populated only from the
    /// loaded asset.
    #[node_component(skip, default = 256.0)]
    pub(crate) tile_world_size: f32,
    /// World-space XZ offset for the `(0, 0)` tile corner.
    #[node_component(
        rename = "WorldOrigin",
        group = crate::node_descriptor::WorldOriginKeys
    )]
    pub(crate) world_origin_xz: glam::Vec2,
    /// Number of clipmap LOD rings (default: 6).
    #[node_component(rename = "ClipmapLevels", default = 6)]
    pub(crate) clipmap_levels: u32,
    /// Vertices per ring edge for the shared clipmap grid mesh (default: 64).
    #[node_component(rename = "ClipmapBaseResolution", default = 64)]
    pub(crate) clipmap_base_resolution: u32,
    /// Vertices per tile edge for the Rapier heightfield collider.
    #[node_component(rename = "CollisionResolution")]
    pub(crate) collision_resolution: u32,
    /// Streaming distances and memory budget.
    #[node_component(
        rename = "Streaming",
        group = crate::node_descriptor::StreamingConfigTable
    )]
    pub(crate) streaming_config: StreamingConfig,
}

impl Default for Terrain3D {
    fn default() -> Self {
        Self {
            terrain_data: Handle::new(acacia_core::AssetId::NIL),
            grid_size: UVec2::ZERO,
            tile_world_size: 256.0,
            world_origin_xz: glam::Vec2::ZERO,
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
            streaming_config: StreamingConfig::default(),
        }
    }
}

impl Terrain3D {
    pub fn terrain_data(&self) -> &Handle<TerrainData> {
        &self.terrain_data
    }

    pub fn set_terrain_data(&mut self, terrain_data: Handle<TerrainData>) {
        self.terrain_data = terrain_data;
        if let Some(data) = self.terrain_data.get() {
            self.grid_size = data.grid_size;
            self.tile_world_size = data.tile_world_size;
        } else {
            self.grid_size = UVec2::ZERO;
            self.tile_world_size = 256.0;
        }
    }

    pub fn with_terrain_data(mut self, terrain_data: Handle<TerrainData>) -> Self {
        self.set_terrain_data(terrain_data);
        self
    }

    /// Sync cached grid and tile size from the loaded [`TerrainData`] asset.
    /// Returns `true` when either cached value changed.
    pub(crate) fn sync_from_terrain_data(&mut self) -> bool {
        let Some(data) = self.terrain_data.get() else {
            return false;
        };
        if self.grid_size == data.grid_size && self.tile_world_size.to_bits() == data.tile_world_size.to_bits() {
            return false;
        }
        self.grid_size = data.grid_size;
        self.tile_world_size = data.tile_world_size;
        true
    }

    pub fn grid_size(&self) -> UVec2 {
        self.terrain_data.get().map_or(self.grid_size, |data| data.grid_size)
    }

    pub fn tile_world_size(&self) -> f32 {
        self.terrain_data
            .get()
            .map_or(self.tile_world_size, |data| data.tile_world_size)
    }

    pub fn world_origin_xz(&self) -> glam::Vec2 {
        self.world_origin_xz
    }

    pub fn set_world_origin_xz(&mut self, world_origin_xz: glam::Vec2) {
        self.world_origin_xz = world_origin_xz;
    }

    pub fn with_world_origin_xz(mut self, world_origin_xz: glam::Vec2) -> Self {
        self.world_origin_xz = world_origin_xz;
        self
    }

    pub fn clipmap_levels(&self) -> u32 {
        self.clipmap_levels
    }

    pub fn set_clipmap_levels(&mut self, clipmap_levels: u32) {
        self.clipmap_levels = clipmap_levels;
    }

    pub fn with_clipmap_levels(mut self, clipmap_levels: u32) -> Self {
        self.clipmap_levels = clipmap_levels;
        self
    }

    pub fn clipmap_base_resolution(&self) -> u32 {
        self.clipmap_base_resolution
    }

    pub fn set_clipmap_base_resolution(&mut self, clipmap_base_resolution: u32) {
        self.clipmap_base_resolution = clipmap_base_resolution;
    }

    pub fn with_clipmap_base_resolution(mut self, clipmap_base_resolution: u32) -> Self {
        self.clipmap_base_resolution = clipmap_base_resolution;
        self
    }

    pub fn collision_resolution(&self) -> u32 {
        self.collision_resolution
    }

    pub fn set_collision_resolution(&mut self, collision_resolution: u32) {
        self.collision_resolution = collision_resolution;
    }

    pub fn with_collision_resolution(mut self, collision_resolution: u32) -> Self {
        self.collision_resolution = collision_resolution;
        self
    }

    pub fn streaming_config(&self) -> StreamingConfig {
        self.streaming_config
    }

    /// Set the streaming distances, budget and load cap. Whether tile edits
    /// save to disk stays as the node file set it.
    pub fn set_streaming_config(&mut self, streaming_config: StreamingConfig) {
        self.streaming_config = StreamingConfig {
            auto_save: self.streaming_config.auto_save,
            ..streaming_config
        };
    }

    pub fn with_streaming_config(mut self, streaming_config: StreamingConfig) -> Self {
        self.set_streaming_config(streaming_config);
        self
    }

    // The collider material and collision filter come from the loaded
    // `TerrainData`, which the physics sync applies to every tile collider.
    // Each is `None` until the asset has loaded.

    /// Friction coefficient of the terrain's tile colliders.
    pub fn friction(&self) -> Option<f32> {
        self.terrain_data.get().map(|data| data.friction)
    }

    /// Restitution (bounciness) coefficient of the terrain's tile colliders.
    pub fn restitution(&self) -> Option<f32> {
        self.terrain_data.get().map(|data| data.restitution)
    }

    /// Collision filter of the terrain's tile colliders: the layers they
    /// belong to and the layers they collide with.
    pub fn collision_filter(&self) -> Option<CollisionFilter> {
        self.terrain_data.get().map(|data| data.collision_filter)
    }
}

/// Inputs to the [`crate::TileState`] machine driven by the streaming
/// system.
///
/// Tiles within `load_distance` are loaded; tiles
/// past `load_distance + hysteresis_margin` are unloaded. The asymmetric
/// band prevents oscillation when the camera sits near a boundary.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StreamingConfig {
    /// Distance (metres, XZ plane) inside which an `Unloaded` tile
    /// begins loading.
    pub load_distance: f32,
    /// Extra distance past `load_distance` a tile must travel before
    /// transitioning back to `Unloaded`. Drives the hysteresis
    /// guarantee verified by the streaming-slice tests.
    pub hysteresis_margin: f32,
    /// Soft GPU memory budget in megabytes. The streaming system evicts
    /// the most-distant `Active` tiles when total tile residency would
    /// exceed this limit.
    pub memory_budget_mb: u32,
    /// Maximum number of tiles in the `Loading` state at any one time.
    /// Caps the number of concurrent async tile loads issued per tick;
    /// any further candidates wait (still `Unloaded`) until a slot frees
    /// up. Default: 4. Must be at least 1: script writes and node
    /// files that set `0` are refused.
    pub max_concurrent_loads: u32,
    /// Toggle the per-tile mip-streaming policy. When `true` (the
    /// default), distant tiles upload a coarser mip first and
    /// refine to the base mip as the camera approaches — capping
    /// peak GPU memory and letting streaming finish sooner for
    /// far-away grid cells. When `false`, every tile uploads mip 0
    /// only for deterministic frame timing without per-tick upload
    /// refinement.
    pub mip_streaming: bool,
    /// Persist authoring edits to disk on stroke end. Only the node file
    /// (`AutoSave`) sets it; scripts never see it.
    ///
    /// When `true`, the
    /// [`crate::authoring::persistence::persist_tile_edits_system`]
    /// re-encodes a tile via
    /// [`crate::tile_loader::payload::encode_tile`] and writes the bytes to
    /// the path implied by the parent terrain's
    /// [`crate::data::TerrainData::tile_path_prefix`] whenever a
    /// stroke ends on that tile. The save is fire-and-forget on a
    /// detached background thread — failures are logged but do not
    /// crash the editor.
    ///
    /// Default `false` (production / play-mode): edits stay in
    /// memory until the editor explicitly saves them. Editor builds
    /// (Slint shell) flip this to `true` so the brush tools feel
    /// like a normal paint app where mouse-up = persisted.
    /// Persistence is also OPT-IN at the data level: a terrain
    /// without a `tile_path_prefix` (synthetic / programmatic
    /// terrain not backed by disk) is always skipped, regardless
    /// of this flag.
    pub(crate) auto_save: bool,
}

/// Default for `StreamingConfig::max_concurrent_loads`: 4.
fn default_max_concurrent_loads() -> u32 {
    4
}

/// Default for `StreamingConfig::mip_streaming`: enabled.
fn default_mip_streaming() -> bool {
    true
}

/// Default for `StreamingConfig::auto_save`: opt-in.
fn default_auto_save() -> bool {
    false
}

impl Default for StreamingConfig {
    fn default() -> Self {
        // Defaults: 1 km load radius,
        // 128 m hysteresis margin, 512 MB GPU residency budget,
        // 4 concurrent loads, mip streaming enabled, auto-save off.
        Self {
            load_distance: 1_000.0,
            hysteresis_margin: 128.0,
            memory_budget_mb: 512,
            max_concurrent_loads: default_max_concurrent_loads(),
            mip_streaming: default_mip_streaming(),
            auto_save: default_auto_save(),
        }
    }
}

impl StreamingConfig {
    /// Distance at which a loaded tile transitions back to `Unloaded`.
    /// Always `load_distance + hysteresis_margin`.
    pub fn unload_distance(&self) -> f32 {
        self.load_distance + self.hysteresis_margin
    }

    /// Map a tile's camera distance to the target mip level for its
    /// heightmap texture.
    ///
    /// Staircase derived from `load_distance` so projects with very
    /// different play areas get a consistent residency curve:
    /// - `distance <= load_distance / 2` → mip 0 (full resolution)
    /// - `distance <= load_distance`     → mip 1 (half-res)
    /// - `distance >  load_distance`     → mip 2 (quarter-res)
    ///
    /// When `mip_streaming` is `false` the function returns `0`
    /// unconditionally so callers that want the legacy "always
    /// upload the full tile" behaviour can opt out without
    /// branching themselves.
    pub(crate) fn target_mip_for_distance(&self, distance: f32) -> u32 {
        if !self.mip_streaming {
            return 0;
        }
        let half = self.load_distance * 0.5;
        if distance <= half {
            0
        } else if distance <= self.load_distance {
            1
        } else {
            2
        }
    }
}

/// Per-tile lifecycle. The streaming system walks tiles through these
/// states based on camera distance and GPU residency budget.
///
/// State transitions (driven by
/// [`crate::streaming::terrain_streaming_system`]):
///
/// ```text
/// Unloaded -> Loading -> Loaded -> Active
///                            ^----------+ (GPU memory pressure)
/// Active   -> Loaded
/// Active   -> Unloaded
/// Loaded   -> Unloaded
/// Loading  -> Unloaded (cancel)
/// ```
///
/// The state diagram is enforced by
/// [`TileState::can_transition_to`]; the streaming system invokes it
/// before every state assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TileState {
    /// No data in memory. Default state for newly spawned tile entities.
    Unloaded,
    /// Async asset load in progress; the handle has been issued to
    /// [`acacia_loader`] but the data has not yet arrived.
    Loading,
    /// Tile bytes are in CPU memory, not yet uploaded to GPU textures.
    Loaded,
    /// Tile has GPU textures and (where applicable) a physics collider.
    /// Eligible for rendering and physics queries.
    Active,
}

impl TileState {
    /// Transition gate. Returns true when `to` is reachable
    /// from `self` according to the state diagram. The streaming
    /// system invokes this before every assignment so a future
    /// refactor cannot silently introduce an illegal edge.
    pub fn can_transition_to(self, to: TileState) -> bool {
        use TileState::*;
        // Self-loops are always allowed (a tick that observes the
        // current state and decides "no change" is normal).
        if self == to {
            return true;
        }
        matches!(
            (self, to),
            (Unloaded, Loading)
                | (Loading, Loaded)
                | (Loading, Unloaded)
                | (Loaded, Active)
                | (Loaded, Unloaded)
                | (Active, Loaded)
                | (Active, Unloaded)
        )
    }
}

/// Per-tile component. One entity per tile in the parent terrain's
/// grid; entities are spawned and despawned dynamically by
/// [`crate::streaming::terrain_streaming_system`] based on camera
/// distance.
///
/// The `dirty_region` field is set by authoring tools whenever they
/// modify the tile's heightmap, splatmap, or hole-mask. The upload
/// system reads it to do a partial `write_texture` covering only the
/// affected sub-rectangle, then clears the field. `None` means no
/// pending GPU upload.
///
/// A clone of the terrain leaves its tile entities out; the copy's streaming
/// spawns its own.
#[derive(Debug, Clone, Component)]
#[component(clone = skip_entity)]
pub struct TerrainTile {
    /// Tile grid coordinate `(col, row)` into the parent terrain.
    pub coord: UVec2,
    /// Current lifecycle state. The streaming system is the only
    /// writer.
    pub state: TileState,
    /// Asset handle issued when the tile entered `Loading`. `None`
    /// while the tile is `Unloaded`.
    pub tile_data: Option<Handle<TerrainTileData>>,
    /// Region of the tile's textures that the authoring tools have
    /// modified since the last GPU upload. The upload system reads
    /// this and clears it after the partial `write_texture` completes.
    pub dirty_region: Option<TexelRect>,
    /// Stroke-end latch for the collider. Set by the upload system when
    /// it clears a non-empty `dirty_region`, together with
    /// [`Self::pending_save`]; consumed by
    /// [`crate::physics::sync_terrain_colliders_system`] which
    /// rebuilds the heightfield collider so the Rapier collider
    /// reflects post-edit heights: the collider is rebuilt from the
    /// modified heightmap on mouse-up. Cleared by the physics sync
    /// once the rebuild is queued.
    ///
    /// Distinct from `dirty_region`: `dirty_region` is the
    /// upload-side signal ("GPU needs this rect") and clears
    /// per-frame; `pending_collider_rebuild` is the physics-side
    /// signal ("the heightmap changed at all this stroke") and
    /// survives across the frame boundary so the EarlyUpdate
    /// physics sync sees the transition driven by the PreRender
    /// upload system on the previous frame.
    pub pending_collider_rebuild: bool,
    /// Stroke-end latch for the disk, set together with
    /// `pending_collider_rebuild` and consumed by the authoring
    /// persistence system (`persist_tile_edits_system`), which saves the
    /// tile once per stroke when its terrain auto-saves. It is a latch of
    /// its own because the collider sync visits active tiles only and
    /// does not run at all without physics: on the collider latch, an
    /// inactive or physics-less tile would be saved again every tick.
    pub pending_save: bool,
    /// Mip level the streaming system wants uploaded for this tile.
    /// Set per-tick by `terrain_streaming_system` from
    /// [`StreamingConfig::target_mip_for_distance`]; the upload
    /// system uses this to decide which mip to write. `0` means
    /// "no opinion / upload base mip" (the default).
    pub target_mip: u32,
    /// Provenance marker: `true` when the tile's content was supplied
    /// by a script through the terrain tile content API
    /// (`acacia_terrain3d_create_tile`) rather than streamed from disk
    /// by the camera-distance streaming system.
    ///
    /// Script-created tiles are caller-owned: the camera-distance
    /// streaming system ([`crate::streaming::terrain_streaming_system`])
    /// and the GPU memory-budget evictor both skip them, so they stay
    /// resident regardless of camera position until the script calls
    /// `acacia_terrain3d_release_tile`. They are the only tiles a script
    /// may evict. Defaults to `false` for streamed tiles spawned by
    /// [`TerrainTile::unloaded`].
    pub scripted: bool,
}

impl TerrainTile {
    /// Construct a freshly-spawned tile in the `Unloaded` state.
    pub fn unloaded(coord: UVec2) -> Self {
        Self {
            coord,
            state: TileState::Unloaded,
            tile_data: None,
            dirty_region: None,
            pending_collider_rebuild: false,
            pending_save: false,
            target_mip: 0,
            scripted: false,
        }
    }

    /// Merge the given rectangle into this tile's `dirty_region`. If
    /// the field is currently `None`, it is set to `rect`; otherwise
    /// the union of the two is stored. Use this from authoring tools
    /// when batching multiple writes per frame.
    pub fn mark_dirty(&mut self, rect: TexelRect) {
        self.dirty_region = Some(match self.dirty_region {
            Some(existing) => existing.union(rect),
            None => rect,
        });
    }
}

/// Half-open texel rectangle `[x, x+width) × [y, y+height)` used to
/// describe dirty regions and undo-snapshot extents. Coordinates are
/// vertex indices (the same space `TerrainTileData::heightmap` is
/// indexed in).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TexelRect {
    /// Inclusive minimum x coordinate.
    pub x: u32,
    /// Inclusive minimum y coordinate.
    pub y: u32,
    /// Rectangle width in texels.
    pub width: u32,
    /// Rectangle height in texels.
    pub height: u32,
}

impl TexelRect {
    /// Construct an empty rectangle at `(0, 0)`.
    pub const EMPTY: Self = Self {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };

    /// Construct a rectangle from corner + size. `width` or `height`
    /// of zero produces an empty rectangle.
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self { x, y, width, height }
    }

    /// Construct a rectangle covering the cell `(x, y)` only (1×1).
    pub const fn single(x: u32, y: u32) -> Self {
        Self::new(x, y, 1, 1)
    }

    /// Construct a rectangle covering the entire `resolution × resolution`
    /// texel grid.
    pub const fn full(resolution: u32) -> Self {
        Self::new(0, 0, resolution, resolution)
    }

    /// Returns `true` when `width == 0` or `height == 0`.
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Exclusive maximum x coordinate (`x + width`). Saturating, so
    /// it cannot overflow.
    pub const fn x_end(&self) -> u32 {
        self.x.saturating_add(self.width)
    }

    /// Exclusive maximum y coordinate (`y + height`). Saturating.
    pub const fn y_end(&self) -> u32 {
        self.y.saturating_add(self.height)
    }

    /// Smallest rectangle containing both `self` and `other`. An
    /// empty operand returns the other rectangle unchanged.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.x_end().max(other.x_end());
        let y1 = self.y_end().max(other.y_end());
        Self {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        }
    }

    /// Clip this rectangle to the `resolution × resolution` texel
    /// grid. Useful before passing the rect to GPU `write_texture`
    /// where out-of-bounds coordinates would panic.
    ///
    /// Returns [`Self::EMPTY`] when the input rectangle does not
    /// intersect the grid at all (e.g. its origin is already past
    /// `resolution`).
    pub fn clip_to(self, resolution: u32) -> Self {
        if self.is_empty() || resolution == 0 {
            return Self::EMPTY;
        }
        // Reject entirely-OOB rects up front so we don't accidentally
        // clamp them into a 1x1 sliver at `(resolution-1, resolution-1)`.
        if self.x >= resolution || self.y >= resolution {
            return Self::EMPTY;
        }
        let x_end = self.x_end().min(resolution);
        let y_end = self.y_end().min(resolution);
        Self {
            x: self.x,
            y: self.y,
            width: x_end.saturating_sub(self.x),
            height: y_end.saturating_sub(self.y),
        }
    }
}

#[cfg(test)]
#[path = "tests/components/mod.rs"]
mod tests;
