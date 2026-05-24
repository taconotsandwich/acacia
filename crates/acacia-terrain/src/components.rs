//! Terrain ECS components and streaming inputs.
//!
//! Spec the design notes sections 4 ("ECS Integration") and 6
//! ("Streaming").
//!
//! - [`Terrain`]: root component carrying a [`Handle<TerrainData>`] and
//!   cached values pulled out of the asset for hot-path reads.
//! - [`TerrainTile`]: per-tile child component with [`TileState`] and
//!   the tile-data asset handle. GPU-handle fields (heightmap texture,
//!   splatmap textures, hole-mask buffer) are deferred to the GPU
//!   upload slice; this slice carries the CPU-side state machine only.
//! - [`StreamingConfig`]: load/unload distances, hysteresis margin, and
//!   GPU memory budget. Inputs to the streaming system.
//! - [`TileState`]: per-tile lifecycle enum, driven by
//!   [`crate::streaming::terrain_streaming_system`].
//!
//! `TerrainCollider` is still deferred — it references a Rapier handle
//! whose dependency does not belong here until the physics slice lands.

use acacia_ecs::Component;
use acacia_loader::Handle;
use glam::UVec2;
use serde::{Deserialize, Serialize};

use crate::data::{TerrainData, TerrainTileData};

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
    /// Streaming distances and memory budget.
    pub streaming_config: StreamingConfig,
    /// Number of clipmap LOD rings (spec default: 6).
    pub clipmap_levels: u32,
    /// Vertices per ring edge for the shared clipmap grid mesh
    /// (spec default: 64).
    pub clipmap_base_resolution: u32,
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
}

impl Default for StreamingConfig {
    fn default() -> Self {
        // Spec "Streaming Configuration" defaults: 1 km load radius,
        // 128 m hysteresis margin, 512 MB GPU residency budget.
        Self {
            load_distance: 1_000.0,
            hysteresis_margin: 128.0,
            memory_budget_mb: 512,
        }
    }
}

impl StreamingConfig {
    /// Distance at which a loaded tile transitions back to `Unloaded`.
    /// Always `load_distance + hysteresis_margin`.
    pub fn unload_distance(&self) -> f32 {
        self.load_distance + self.hysteresis_margin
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
/// GPU resource handles (heightmap texture, splatmap textures, hole
/// mask buffer, dirty region) land with the GPU upload slice. This
/// slice carries the CPU-side state machine only — enough to drive
/// the streaming hysteresis and tile lifecycle without depending on
/// `acacia-gpu`.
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
}

impl TerrainTile {
    /// Construct a freshly-spawned tile in the `Unloaded` state.
    pub fn unloaded(coord: UVec2) -> Self {
        Self {
            coord,
            state: TileState::Unloaded,
            tile_data: None,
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
    }
}
