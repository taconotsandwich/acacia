//! Terrain ECS components and streaming inputs.
//!
//! Spec the design notes sections 4 ("ECS Integration") and 6
//! ("Streaming"). Only the foundation slice lands here:
//!
//! - [`Terrain`]: root component carrying a [`Handle<TerrainData>`] and
//!   cached values pulled out of the asset for hot-path reads.
//! - [`StreamingConfig`]: load/unload distances, hysteresis margin, and
//!   GPU memory budget. Inputs to the streaming system.
//! - [`TileState`]: per-tile lifecycle enum. The transition graph lands
//!   with the streaming-system slice.
//!
//! `TerrainTile` and `TerrainCollider` are deferred — they reference GPU
//! and Rapier handles whose dependencies do not belong in the foundation
//! crate. They land with the GPU-upload and physics slices.

use acacia_ecs::Component;
use acacia_loader::Handle;
use glam::UVec2;
use serde::{Deserialize, Serialize};

use crate::data::TerrainData;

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
/// State transitions (driven by the streaming system in a later slice):
///
/// ```text
/// Unloaded -> Loading -> Loaded -> Active
///                            ^----------+ (GPU memory pressure)
/// Active   -> Loaded
/// Active   -> Unloaded
/// Loaded   -> Unloaded
/// Loading  -> Unloaded (cancel)
/// ```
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
}
