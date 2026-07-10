//! Terrain ECS components and streaming inputs.
//!
//! Spec the design notes sections 4 ("ECS Integration"), 6
//! ("Streaming"), and 8 ("Authoring").
//!
//! - [`Terrain`]: root component carrying a [`Handle<TerrainData>`] and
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

use acacia_ecs::Component;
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Component)]
pub struct TerrainStreamingSource {
    /// Disabled sources are ignored without requiring the component to be
    /// removed from an authored or network-spawned prefab.
    pub enabled: bool,
}

impl Default for TerrainStreamingSource {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// Root component placed on the terrain's parent entity. Tile children
/// are spawned dynamically by the streaming system in a later slice.
///
/// `grid_size` and `tile_world_size` mirror fields from the referenced
/// [`TerrainData`] asset so streaming/distance code does not have to
/// dereference the handle on every tick.
#[derive(Debug, Clone, Component)]
pub struct Terrain {
    /// Asset handle resolved against the loader catalog. Until the
    /// asset is loaded, cached fields default to placeholders supplied
    /// by the loader (next slice).
    pub terrain_data: Handle<TerrainData>,
    /// Cached copy of [`TerrainData::grid_size`].
    pub grid_size: UVec2,
    /// Cached copy of [`TerrainData::tile_world_size`].
    pub tile_world_size: f32,
    /// World-space XZ offset for the `(0, 0)` tile corner. Defaults
    /// to `Vec2::ZERO` so existing scenes keep their behaviour;
    /// authors can move a terrain anywhere on the world plane (e.g.
    /// place two terrains side-by-side or center a terrain on the
    /// origin) without touching the streaming / physics / sampling
    /// math — every world-coordinate consumer subtracts (for
    /// streaming + sampling) or adds (for physics + rendering) this
    /// offset internally.
    pub world_origin_xz: glam::Vec2,
    /// Streaming distances and memory budget.
    pub streaming_config: StreamingConfig,
    /// Number of clipmap LOD rings (spec default: 6).
    pub clipmap_levels: u32,
    /// Vertices per ring edge for the shared clipmap grid mesh
    /// (spec default: 64).
    pub clipmap_base_resolution: u32,
    /// Vertices per tile edge for the Rapier heightfield collider.
    ///
    /// Spec §7 ("Physics Integration") calls for a separately-sized
    /// physics heightfield (typically `heightmap_resolution / 2`) so
    /// the collider stays cheap to query and store without changing
    /// the visible mesh fidelity. A value of `0` (the default) means
    /// "auto" — [`crate::physics::create_terrain_collider`] resolves
    /// it to `heightmap_resolution / 2` (with `heightmap_resolution`
    /// itself as the floor when halving would underflow). A value
    /// greater than the source `heightmap_resolution` is clamped down
    /// to it so the collider never oversamples.
    pub collision_resolution: u32,
}

/// Inputs to the [`crate::TileState`] machine driven by the streaming
/// system.
///
/// Per spec section 6: tiles within `load_distance` are loaded; tiles
/// past `load_distance + hysteresis_margin` are unloaded. The asymmetric
/// band prevents oscillation when the camera sits near a boundary.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StreamingConfig {
    /// Distance (metres, XZ plane) inside which an `Unloaded` tile
    /// begins loading.
    pub load_distance: f32,
    /// Extra distance past `load_distance` a tile must travel before
    /// transitioning back to `Unloaded`. Drives the spec's hysteresis
    /// guarantee verified by the streaming-slice tests.
    pub hysteresis_margin: f32,
    /// Soft GPU memory budget in megabytes. The streaming system evicts
    /// the most-distant `Active` tiles when total tile residency would
    /// exceed this limit.
    pub memory_budget_mb: u32,
    /// Maximum number of tiles in the `Loading` state at any one time.
    /// Caps the number of concurrent async tile loads issued per tick;
    /// any further candidates wait (still `Unloaded`) until a slot frees
    /// up. Spec §6 default: 4. Setting to `0` disables the throttle
    /// (unbounded concurrency).
    ///
    /// `#[serde(default)]` keeps older TOML configs that predate this
    /// field deserialising — they fall through to
    /// [`default_max_concurrent_loads`].
    #[serde(default = "default_max_concurrent_loads")]
    pub max_concurrent_loads: u32,
    /// Toggle the per-tile mip-streaming policy. When `true` (the
    /// spec default), distant tiles upload a coarser mip first and
    /// refine to the base mip as the camera approaches — capping
    /// peak GPU memory and letting streaming finish sooner for
    /// far-away grid cells. When `false`, every tile uploads mip 0
    /// only, matching the legacy single-mip behaviour for users who
    /// disabled mip generation in their asset pipeline (or who
    /// want deterministic frame timing without the per-tick upload
    /// refinement).
    ///
    /// `#[serde(default = "...")]` keeps older TOML configs
    /// deserialising — they fall through to
    /// [`default_mip_streaming`] (`true`).
    #[serde(default = "default_mip_streaming")]
    pub mip_streaming: bool,
    /// Persist authoring edits to disk on stroke end.
    ///
    /// Spec the design notes §8 line ~838 ("modified tile data is
    /// written to disk"). When `true`, the
    /// [`crate::authoring::persistence::persist_tile_edits_system`]
    /// re-encodes a tile via
    /// [`crate::tile_loader::encode_tile`] and writes the bytes to
    /// the path implied by the parent terrain's
    /// [`crate::data::TerrainData::tile_path_prefix`] whenever a
    /// stroke ends on that tile. The save is fire-and-forget on a
    /// detached background thread — failures are logged but do not
    /// crash the editor.
    ///
    /// Default `false` (production / play-mode): edits stay in
    /// memory until the editor explicitly saves them. Editor builds
    /// (Tauri host) flip this to `true` so the brush tools feel
    /// like a normal paint app where mouse-up = persisted.
    ///
    /// `#[serde(default)]` keeps older TOML configs deserialising
    /// — they fall through to `default_auto_save` (`false`).
    ///
    /// Persistence is also OPT-IN at the data level: a terrain
    /// without a `tile_path_prefix` (synthetic / programmatic
    /// terrain not backed by disk) is always skipped, regardless
    /// of this flag.
    #[serde(default = "default_auto_save")]
    pub auto_save: bool,
}

/// Default for `StreamingConfig::max_concurrent_loads` (spec §6: 4).
/// Exposed as a free function so `#[serde(default = "...")]` can refer
/// to it; a const can't be used in that position.
fn default_max_concurrent_loads() -> u32 {
    4
}

/// Default for `StreamingConfig::mip_streaming` (spec §6: enabled).
/// Free function so `#[serde(default = "...")]` can reference it.
fn default_mip_streaming() -> bool {
    true
}

/// Default for `StreamingConfig::auto_save` (spec §8: opt-in). Free
/// function so `#[serde(default = "...")]` can reference it. The
/// editor sets this to `true` after constructing the config; the
/// production runtime keeps the `false` default so play-mode brush
/// strokes never leak to disk.
fn default_auto_save() -> bool {
    false
}

impl Default for StreamingConfig {
    fn default() -> Self {
        // Spec "Streaming Configuration" defaults: 1 km load radius,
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
    pub fn target_mip_for_distance(&self, distance: f32) -> u32 {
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
/// The spec's [§6 state diagram] is enforced by
/// [`TileState::can_transition_to`]; the streaming system invokes it
/// before every state assignment.
///
/// [§6 state diagram]: https://example.invalid/spec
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
    /// Spec §6 transition gate. Returns true when `to` is reachable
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
#[derive(Debug, Clone, Component)]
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
    /// Stroke-end latch. Set by the upload system when it clears a
    /// non-empty `dirty_region`; consumed by
    /// [`crate::physics::sync_terrain_colliders_system`] which
    /// rebuilds the heightfield collider so the Rapier collider
    /// reflects post-edit heights. Spec §7 ("Physics Integration")
    /// — line ~717 calls for the collider to be "rebuilt from the
    /// modified heightmap on mouse-up". Cleared by the physics sync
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
    /// Mip level the streaming system wants uploaded for this tile.
    /// Set per-tick by `terrain_streaming_system` from
    /// [`StreamingConfig::target_mip_for_distance`]; the upload
    /// system uses this to decide which mip to write. `0` means
    /// "no opinion / upload base mip" (the default).
    pub target_mip: u32,
    /// Provenance marker: `true` when the tile's content was supplied
    /// by a script through the terrain tile content API
    /// (`acacia_terrain_create_tile`) rather than streamed from disk
    /// by the camera-distance streaming system.
    ///
    /// Script-created tiles are caller-owned: the camera-distance
    /// streaming system ([`crate::streaming::terrain_streaming_system`])
    /// and the GPU memory-budget evictor both skip them, so they stay
    /// resident regardless of camera position until the script calls
    /// `acacia_terrain_release_tile`. They are the only tiles a script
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
        Self {
            x,
            y,
            width,
            height,
        }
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
mod tests {
    use super::*;

    #[test]
    fn streaming_config_defaults_satisfy_hysteresis_invariant() {
        let config = StreamingConfig::default();
        assert!(config.hysteresis_margin > 0.0);
        assert!(config.unload_distance() > config.load_distance);
        assert_eq!(
            config.unload_distance(),
            config.load_distance + config.hysteresis_margin,
        );
    }

    #[test]
    fn tile_transition_gate_allows_only_spec_edges() {
        use TileState::*;
        // Spec-defined edges.
        for (from, to) in [
            (Unloaded, Loading),
            (Loading, Loaded),
            (Loading, Unloaded),
            (Loaded, Active),
            (Loaded, Unloaded),
            (Active, Loaded),
            (Active, Unloaded),
        ] {
            assert!(
                from.can_transition_to(to),
                "spec-allowed edge {from:?} -> {to:?} was rejected",
            );
        }
        // Forbidden edges (any not listed above and not a self-loop).
        for (from, to) in [(Unloaded, Loaded), (Unloaded, Active), (Loading, Active)] {
            assert!(
                !from.can_transition_to(to),
                "forbidden edge {from:?} -> {to:?} was allowed",
            );
        }
    }

    #[test]
    fn self_loop_transitions_are_idempotently_allowed() {
        for state in [
            TileState::Unloaded,
            TileState::Loading,
            TileState::Loaded,
            TileState::Active,
        ] {
            assert!(state.can_transition_to(state));
        }
    }

    #[test]
    fn terrain_tile_unloaded_constructor_starts_at_unloaded() {
        let tile = TerrainTile::unloaded(UVec2::new(3, 4));
        assert_eq!(tile.coord, UVec2::new(3, 4));
        assert_eq!(tile.state, TileState::Unloaded);
        assert!(tile.tile_data.is_none());
        assert!(tile.dirty_region.is_none());
    }

    // -----------------------------------------------------------------
    // TexelRect
    // -----------------------------------------------------------------

    #[test]
    fn texel_rect_empty_constants() {
        assert!(TexelRect::EMPTY.is_empty());
        assert_eq!(TexelRect::EMPTY.width, 0);
        assert_eq!(TexelRect::EMPTY.height, 0);
        assert!(!TexelRect::single(3, 4).is_empty());
        assert_eq!(TexelRect::single(3, 4).width, 1);
        assert_eq!(TexelRect::single(3, 4).height, 1);
    }

    #[test]
    fn texel_rect_full_covers_resolution() {
        let r = TexelRect::full(65);
        assert_eq!(r.x, 0);
        assert_eq!(r.y, 0);
        assert_eq!(r.width, 65);
        assert_eq!(r.height, 65);
        assert_eq!(r.x_end(), 65);
        assert_eq!(r.y_end(), 65);
    }

    #[test]
    fn texel_rect_union_with_empty_returns_other() {
        let r = TexelRect::new(3, 4, 5, 6);
        assert_eq!(r.union(TexelRect::EMPTY), r);
        assert_eq!(TexelRect::EMPTY.union(r), r);
        assert_eq!(TexelRect::EMPTY.union(TexelRect::EMPTY), TexelRect::EMPTY);
    }

    #[test]
    fn texel_rect_union_grows_bounding_box() {
        let a = TexelRect::new(2, 2, 3, 3); // [2,5) x [2,5)
        let b = TexelRect::new(4, 1, 2, 2); // [4,6) x [1,3)
        let u = a.union(b);
        // Union: [2,6) x [1,5)
        assert_eq!(u, TexelRect::new(2, 1, 4, 4));
    }

    #[test]
    fn texel_rect_union_is_commutative() {
        let a = TexelRect::new(1, 1, 4, 2);
        let b = TexelRect::new(3, 4, 2, 3);
        assert_eq!(a.union(b), b.union(a));
    }

    #[test]
    fn texel_rect_clip_to_resolution() {
        // Rect fits entirely inside -> unchanged.
        let r = TexelRect::new(2, 2, 3, 3);
        assert_eq!(r.clip_to(10), r);
        // Right edge exceeds resolution -> width clipped.
        let r = TexelRect::new(8, 8, 5, 5);
        let clipped = r.clip_to(10);
        assert_eq!(clipped, TexelRect::new(8, 8, 2, 2));
        // Rect entirely outside -> empty (x clamps to res-1,
        // x_end clamps to res, width becomes 0/positive).
        let r = TexelRect::new(20, 20, 5, 5);
        let clipped = r.clip_to(10);
        assert!(clipped.is_empty());
    }

    #[test]
    fn texel_rect_clip_to_zero_resolution_is_empty() {
        let r = TexelRect::new(2, 2, 3, 3);
        assert!(r.clip_to(0).is_empty());
    }

    #[test]
    fn texel_rect_saturates_on_overflow() {
        // Overflow guard: width = u32::MAX with x = 100 should not
        // panic on `x + width`; x_end clamps to u32::MAX.
        let r = TexelRect::new(100, 0, u32::MAX, 1);
        assert_eq!(r.x_end(), u32::MAX);
    }

    #[test]
    fn mark_dirty_replaces_none_with_rect() {
        let mut tile = TerrainTile::unloaded(UVec2::ZERO);
        let rect = TexelRect::new(2, 3, 4, 5);
        tile.mark_dirty(rect);
        assert_eq!(tile.dirty_region, Some(rect));
    }

    #[test]
    fn mark_dirty_unions_with_existing_rect() {
        let mut tile = TerrainTile::unloaded(UVec2::ZERO);
        tile.mark_dirty(TexelRect::new(2, 2, 3, 3));
        tile.mark_dirty(TexelRect::new(4, 1, 2, 2));
        // Same as a/b in texel_rect_union_grows_bounding_box.
        assert_eq!(tile.dirty_region, Some(TexelRect::new(2, 1, 4, 4)));
    }
}
