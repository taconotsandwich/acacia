//! Multi-source distance-driven streaming for terrain tiles.
//!
//! The system walks every [`TerrainTile`] entity child of a
//! [`Terrain3D`], computes its XZ-plane distance to the nearest
//! streaming source, and pushes it through the [`TileState`] machine:
//!
//! - Within `load_distance` and `Unloaded` → `Loading`. When an
//!   [`AssetServer`] is available and the parent [`TerrainData`] lists
//!   a tile [`AssetId`] for the coordinate, the system calls
//!   [`AssetServer::load`] to obtain a real [`Handle<TerrainTileData>`]
//!   that the asset runtime resolves asynchronously. Without an
//!   asset-managed entry, the system issues a synthetic [`Handle::new`]
//!   for programmatic test fixtures.
//!   Throttled by
//!   `StreamingConfig::max_concurrent_loads`: the system issues new
//!   `BeginLoading` transitions to the nearest candidates first and
//!   stops once the count of in-flight loads hits the cap. Remaining
//!   candidates stay `Unloaded` and are re-evaluated next tick.
//! - Past `load_distance + hysteresis_margin` → `Unloaded`
//!   (handle dropped). The asymmetric band prevents oscillation when
//!   the nearest source sits on the boundary.
//! - `Loading` whose handle reports `AssetState::Loaded` → `Loaded`
//!   (provided the tile's resolution and format match [`TerrainData`]).
//! - `Loading` whose handle reports `AssetState::Failed` or
//!   `AssetState::Missing` stays latched in `Loading` without consuming
//!   a `max_concurrent_loads` slot: the failed handle remains tracked by
//!   [`AssetServer`], so repairing and reimporting the broken
//!   `.terrain-tile` retries and loads the tile without moving any
//!   streaming source. Moving past `unload_distance` still unloads it.
//! - Absent cells (not listed in [`TerrainData::tiles`] when an
//!   [`AssetServer`] is present) stay `Unloaded`, issue no load, and log
//!   nothing.
//! - Script-created tiles (`TerrainTile::scripted`) are never evicted by
//!   streaming or by a [`TerrainData`] reload; if a reloaded
//!   `TerrainData` lists a cell a script already filled, the script's
//!   tile stays until released and logs one warning.
//! - `Loaded` with a non-empty asset → `Active`. The GPU upload slice
//!   later interposes its own check, but the bare CPU-side promotion
//!   is sufficient for the streaming-state invariant.
//!
//! Every state assignment goes through [`TileState::can_transition_to`]
//! so a future refactor cannot silently introduce an illegal edge.
//!
//! The system is split into a pure decision function
//! ([`evaluate_tile_transition`]) and a thin ECS shim
//! ([`terrain_streaming_system`]). The pure function takes the
//! source/tile geometry as scalars so it can be exhaustively unit-tested
//! (and proptested) without standing up a `World`.
//!
//! Tile entity lifecycle: the system spawns one [`TerrainTile`] child
//! per `(coord.x, coord.y)` in the parent terrain's `grid_size` the
//! first time it runs against a terrain that has no children yet
//! ([`spawn_tiles_for_terrain`]). When the parent [`Terrain3D`] entity
//! is despawned (or its `Terrain3D` component removed),
//! [`despawn_orphaned_terrain_tiles_system`] sweeps up the now-
//! orphaned `TerrainTile` children: it queues the tile's GPU slot for
//! release on [`TerrainGpuReleaseQueue`] (when the parent entity
//! itself is still alive) and despawns the tile entity. Despawning
//! the entity drops its [`crate::physics::TerrainCollider`] marker
//! plus [`acacia_physics3d::Collider3D`] so the physics-side cleanup
//! system removes the Rapier handle on the same frame.
//!
//! ## GPU slot release is deferred, not direct
//!
//! This module (`runtime`) has no dependency on `TerrainGpuStorage`
//! (`runtime-render`). When rendering is enabled, eviction records a
//! `(parent, coord)` pair on [`TerrainGpuReleaseQueue`] and
//! `gpu_storage::drain_terrain_gpu_release_queue_system` drains it every
//! `Phase::PreRender` tick. Runtime-only servers do not install the queue,
//! because they have no GPU slots to release.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, AssetState, Entity, HeightmapFormat};
use acacia_ecs::engine::spawn_child;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::world::World;
use acacia_ecs::{Active, IncludeInactive, Resource, With};
use acacia_loader::{AssetServer, Handle};
use glam::{UVec2, Vec3};

use crate::components::{StreamingConfig, Terrain3D, TerrainTile, TileState};
use crate::data::{TerrainData, TerrainTileData};

/// Crate-private streaming diagnostic deduplication state stored on [`World`].
#[derive(Default)]
pub(super) struct TerrainStreamingDiagnostics {
    /// `(terrain_entity, coord) -> listed tile AssetId` already warned for
    /// conflicting with a script-created tile.
    script_conflicts: HashMap<(Entity, UVec2), AssetId>,
    /// `(terrain_entity, coord) -> mismatched Arc<TerrainTileData>` already
    /// warned for failing [`TerrainData`] resolution/format compatibility.
    tile_mismatches: HashMap<(Entity, UVec2), Arc<TerrainTileData>>,
}

impl Resource for TerrainStreamingDiagnostics {}

/// Deferred-release queue for GPU texture-array slots freed by tile
/// eviction. See the module docs' "GPU slot release is deferred, not
/// direct" section for why this exists instead of a direct call into
/// `TerrainGpuStorage`.
///
/// Installed by the runtime-render plugin only. Runtime-only servers omit the
/// resource, and eviction simply skips GPU release bookkeeping.
#[derive(Debug, Default)]
pub struct TerrainGpuReleaseQueue(Vec<(Entity, UVec2)>);

impl Resource for TerrainGpuReleaseQueue {}

impl TerrainGpuReleaseQueue {
    /// True when no tile slots are waiting to be released.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Queue the GPU texture-array slot of the tile at `coord` under the
    /// terrain `parent` for release. Called by tile eviction, including the
    /// script tile release of the C ABI and of `Terrain3D::release_tile`.
    pub fn enqueue(&mut self, parent: Entity, coord: UVec2) {
        self.0.push((parent, coord));
    }

    /// Remove and return every queued release. Called by
    /// `runtime-render`'s drain system; exposed publicly so a custom
    /// render integration can drain the queue itself if it does not
    /// use `TerrainRenderPlugin3D`.
    pub fn drain(&mut self) -> Vec<(Entity, UVec2)> {
        std::mem::take(&mut self.0)
    }
}

/// A single state transition computed by [`evaluate_tile_transition`].
/// The streaming system applies these in two passes: first decide every
/// transition off an immutable read of the world, then apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileTransition {
    /// Begin an async load. The system follows up by issuing a fresh
    /// [`Handle`] and storing it on the [`TerrainTile`].
    BeginLoading,
    /// Asset is loaded in CPU memory; advance to `Loaded`. A subsequent
    /// streaming tick promotes the tile to `Active` while it remains in range.
    Promote(TileState),
    /// Camera moved beyond the unload band; drop the handle.
    Unload,
}

/// Pure decision function. Given a tile's current state, distance from
/// camera, and the loaded-ness of its asset handle, returns the
/// transition (if any) the streaming system should apply this tick.
///
/// This function is deliberately scalar so it can be exhaustively
/// tested without a `World`, asset server, or hierarchy. The Phase
/// Gate hysteresis property targets this function directly.
pub fn evaluate_tile_transition(
    state: TileState,
    distance_to_camera: f32,
    handle_state: AssetState,
    config: &StreamingConfig,
) -> Option<TileTransition> {
    let load_radius = config.load_distance;
    let unload_radius = config.unload_distance();
    match state {
        TileState::Unloaded => {
            if distance_to_camera <= load_radius {
                Some(TileTransition::BeginLoading)
            } else {
                None
            }
        }
        TileState::Loading => {
            if distance_to_camera > unload_radius {
                // Loading -> Unloaded (cancel).
                Some(TileTransition::Unload)
            } else if handle_state == AssetState::Loaded {
                Some(TileTransition::Promote(TileState::Loaded))
            } else {
                // Keep In-Flight and Failed/Missing handles latched so
                // broken tiles neither thrash every frame nor require walking
                // away: reimporting the fixed tile retries the same handle in
                // place and promotes automatically when it loads.
                None
            }
        }
        TileState::Loaded => {
            if distance_to_camera > unload_radius {
                Some(TileTransition::Unload)
            } else {
                // Once data is in CPU memory and the camera is in
                // range, advance to Active. The GPU upload slice
                // (next) refines this with texture-upload gating.
                Some(TileTransition::Promote(TileState::Active))
            }
        }
        TileState::Active => {
            if distance_to_camera > unload_radius {
                Some(TileTransition::Unload)
            } else {
                None
            }
        }
    }
}

/// XZ-plane distance from a source to a tile's centre. The streaming
/// decision ignores the source's Y coordinate.
pub fn camera_tile_xz_distance(camera: Vec3, tile_centre_xz: (f32, f32)) -> f32 {
    let dx = camera.x - tile_centre_xz.0;
    let dz = camera.z - tile_centre_xz.1;
    (dx * dx + dz * dz).sqrt()
}

/// Distance from a tile centre to the nearest finite streaming source.
///
/// Returns `None` when no valid source exists. Streaming maps that state to
/// infinity, keeping unloaded tiles inert and unloading streamed tiles instead
/// of silently treating the world origin as an authority source.
pub fn nearest_source_xz_distance(sources: &[Vec3], tile_centre_xz: (f32, f32)) -> Option<f32> {
    let mut nearest_squared = f32::INFINITY;
    for source in sources.iter().copied().filter(|source| source.is_finite()) {
        let dx = source.x - tile_centre_xz.0;
        let dz = source.z - tile_centre_xz.1;
        nearest_squared = nearest_squared.min(dx * dx + dz * dz);
    }
    nearest_squared.is_finite().then(|| nearest_squared.sqrt())
}

/// Per-terrain source index rebuilt once per streaming tick.
///
/// Cells match the terrain's unload radius. Therefore any source capable of
/// affecting a tile lies in the tile's own cell or one of its eight neighbors.
/// Sources farther away are intentionally indistinguishable from infinity: no
/// transition, mip, throttle, or budget decision needs their exact distance.
struct TerrainStreamingSourceIndex {
    cell_size: f32,
    max_distance_squared: f32,
    cells: HashMap<(i32, i32), Vec<(f32, f32)>>,
}

impl TerrainStreamingSourceIndex {
    fn new(sources: &[Vec3], max_distance: f32) -> Self {
        let max_distance = if max_distance.is_finite() && max_distance > 0.0 {
            max_distance
        } else {
            0.0
        };
        let cell_size = max_distance.max(1.0);
        let mut cells = HashMap::<(i32, i32), Vec<(f32, f32)>>::new();
        if max_distance > 0.0 {
            for source in sources.iter().copied().filter(|source| source.is_finite()) {
                cells
                    .entry(Self::cell_for((source.x, source.z), cell_size))
                    .or_default()
                    .push((source.x, source.z));
            }
        }
        Self {
            cell_size,
            max_distance_squared: max_distance * max_distance,
            cells,
        }
    }

    fn distance_or_infinity(&self, point: (f32, f32)) -> f32 {
        if !point.0.is_finite() || !point.1.is_finite() || self.cells.is_empty() {
            return f32::INFINITY;
        }
        let (cell_x, cell_z) = Self::cell_for(point, self.cell_size);
        let mut nearest_squared = f32::INFINITY;
        for z in cell_z.saturating_sub(1)..=cell_z.saturating_add(1) {
            for x in cell_x.saturating_sub(1)..=cell_x.saturating_add(1) {
                let Some(sources) = self.cells.get(&(x, z)) else {
                    continue;
                };
                for &(source_x, source_z) in sources {
                    let dx = source_x - point.0;
                    let dz = source_z - point.1;
                    nearest_squared = nearest_squared.min(dx * dx + dz * dz);
                }
            }
        }
        if nearest_squared <= self.max_distance_squared {
            nearest_squared.sqrt()
        } else {
            f32::INFINITY
        }
    }

    fn cell_for(point: (f32, f32), cell_size: f32) -> (i32, i32) {
        (
            (point.0 / cell_size).floor() as i32,
            (point.1 / cell_size).floor() as i32,
        )
    }
}

/// Spawn one [`TerrainTile`] child for every coordinate in the parent
/// terrain's `grid_size`. Idempotent: a second call against the same
/// terrain spawns nothing (it walks the existing children and skips
/// already-covered coords).
///
/// Returns the count of newly spawned tile entities.
pub fn spawn_tiles_for_terrain(world: &mut World, terrain_entity: Entity) -> u32 {
    let Some(terrain) = world
        .get_component::<Terrain3D>(terrain_entity)
        .map(|terrain| terrain.clone())
    else {
        return 0;
    };
    let covered = covered_cells(world, terrain_entity, terrain.grid_size);
    let mut spawned = 0u32;
    for y in 0..terrain.grid_size.y {
        for x in 0..terrain.grid_size.x {
            let coord = UVec2::new(x, y);
            if covered[cell_index(coord, terrain.grid_size)] {
                continue;
            }
            spawn_child(world, terrain_entity, (TerrainTile::unloaded(coord),));
            spawned += 1;
        }
    }
    spawned
}

/// Which cells of the grid have a tile, row by row.
fn covered_cells(world: &World, terrain_entity: Entity, grid_size: UVec2) -> Vec<bool> {
    use acacia_ecs::hierarchy::Children;
    let mut covered = vec![false; grid_size.x as usize * grid_size.y as usize];
    let Some(children) = world.get_component::<Children>(terrain_entity) else {
        return covered;
    };
    for &child in &children.0 {
        // A tile past a shrunken grid covers no cell of it.
        if let Some(tile) = world.get_component::<TerrainTile>(child)
            && tile.coord.cmplt(grid_size).all()
        {
            covered[cell_index(tile.coord, grid_size)] = true;
        }
    }
    covered
}

fn cell_index(coord: UVec2, grid_size: UVec2) -> usize {
    coord.y as usize * grid_size.x as usize + coord.x as usize
}

/// Single-source streaming entry point retained for direct callers.
///
/// Engine plugins use [`terrain_streaming_system_with_sources`] so a
/// dedicated server can stream around every authoritative player.
pub fn terrain_streaming_system(world: &mut World, source_world: Vec3) {
    terrain_streaming_system_with_sources(world, std::slice::from_ref(&source_world));
}

/// Multi-source streaming entry point. For every `(Terrain3D, TerrainTile)`
/// pair, computes the transition from the nearest finite source and applies
/// it. Empty or entirely invalid source slices load nothing and unload
/// previously streamed tiles.
///
/// A terrain is passed over while nothing a pass reads has changed since the
/// last one: the sources, the terrain, its tiles and their assets.
///
/// When the world carries an [`AssetServer`] resource (the production
/// configuration), the system uses it to issue real [`AssetServer::load`]
/// calls for each new `BeginLoading` transition so the asynchronous asset
/// pipeline actually delivers tile bytes. Worlds without an
/// `AssetServer` (some unit-test fixtures) fall through to the
/// synthetic-handle path — those tests inject `set_loaded` data
/// directly onto the handle to drive the state machine.
///
/// After applying load/unload transitions, runs the memory-budget
/// evictor: if the total estimated GPU memory across all `Active`
/// tiles exceeds the terrain's `streaming_config.memory_budget_mb`,
/// the most-distant `Active` tiles are demoted to `Loaded` until the
/// total fits. This covers the "GPU memory budget exceeded" failure
/// mode: the system never panics or overshoots the limit, even
/// when sources are parked next to a high-resolution grid.
pub fn terrain_streaming_system_with_sources(world: &mut World, sources: &[Vec3]) {
    settled::forget_dead_terrains(world);
    let terrain_entities = collect_terrain_entities(world);
    for terrain_entity in terrain_entities {
        if settled::is_settled(world, terrain_entity, sources) {
            continue;
        }
        settled::remember_inputs(world, terrain_entity, sources);
        sync_terrain_from_data(world, terrain_entity);
        spawn_tiles_for_terrain(world, terrain_entity);
        let Some(terrain) = world
            .get_component::<Terrain3D>(terrain_entity)
            .map(|terrain| terrain.clone())
        else {
            continue;
        };
        let source_index = TerrainStreamingSourceIndex::new(sources, terrain.streaming_config.unload_distance());
        apply_transitions_for_terrain(world, terrain_entity, &terrain, &source_index);
        enforce_memory_budget(world, terrain_entity, &terrain, &source_index);
    }
}

fn sync_terrain_from_data(world: &mut World, terrain_entity: Entity) {
    let needs_sync = world.get_component::<Terrain3D>(terrain_entity).is_some_and(|terrain| {
        terrain.terrain_data.get().is_some_and(|data| {
            terrain.grid_size != data.grid_size || terrain.tile_world_size.to_bits() != data.tile_world_size.to_bits()
        })
    });
    if needs_sync && let Some(mut terrain) = world.get_component_mut::<Terrain3D>(terrain_entity) {
        terrain.sync_from_terrain_data();
    }
}

/// Despawn [`TerrainTile`] entities whose parent terrain no longer
/// exists.
///
/// Detection is diff-based against the live archetype state — no
/// `RemovedComponents`-style event queue exists in `acacia-ecs`, so
/// the system scans every `TerrainTile` entity and inspects its
/// [`acacia_ecs::hierarchy::Parent`]:
///
/// - If the parent entity is **dead** (`!world.is_alive(parent)`),
///   the tile is orphaned because the parent was despawned in the
///   gap since the last streaming tick.
/// - If the parent is alive but no longer carries a [`Terrain3D`]
///   component (e.g. the embedder called
///   [`World::remove_component`]), the tile is likewise orphaned.
/// - If the tile has no [`acacia_ecs::hierarchy::Parent`] at all
///   (manual misuse), the tile is also despawned to avoid stale
///   `TerrainTile` rows in the archetype.
///
/// For orphaned tiles whose parent is still alive, the tile's GPU
/// slot is queued on [`TerrainGpuReleaseQueue`] so a `runtime-render`
/// drain can release it, freeing the texture-array layer for reuse
/// by a subsequent terrain (or by the allocation system after a
/// hot-reload). When the parent is dead the storage went with it, so
/// no release is needed — the slot map's lifetime is bounded by the
/// parent entity.
///
/// Despawning the tile drops its [`crate::physics::TerrainCollider`]
/// marker and any [`acacia_physics3d::Collider3D`] in the same step;
/// `acacia-physics`'s own cleanup system removes the Rapier handle
/// on the same frame by observing the missing `Rigidbody`/`Collider3D`.
///
/// Scheduled in `Phase::EarlyUpdate` ahead of
/// [`terrain_streaming_system`] by [`crate::TerrainPlugin3D`].
pub fn despawn_orphaned_terrain_tiles_system(world: &mut World) {
    // Two-pass: first collect (tile_entity, parent_option) so we do
    // not mutate the world while iterating its archetypes; then
    // release slots + despawn.
    let mut orphans: Vec<(Entity, UVec2, Option<Entity>)> = Vec::new();
    // Tiles of one terrain are stored side by side, so the answer for a parent
    // serves the tiles that follow.
    let mut last_terrain = None;
    world.query_each::<(Entity, &TerrainTile, Option<&Parent>), IncludeInactive, ()>(|(_, (entity, tile, parent))| {
        let parent = parent.map(|parent| parent.0);
        if parent.is_some() && parent == last_terrain {
            return;
        }
        // Without a parent the tile has nothing to belong to. A dead parent
        // and a live one that is no longer a terrain have no `Terrain3D`.
        if parent.is_some_and(|parent| world.get_component::<Terrain3D>(parent).is_some()) {
            last_terrain = parent;
            return;
        }
        // Only forward the parent entity when it is still alive (we will need
        // it to release the slot). A dead parent's storage is gone, so we
        // skip the release pass for it.
        orphans.push((entity, tile.coord, parent.filter(|parent| world.is_alive(*parent))));
    });

    for (tile_entity, coord, live_parent) in orphans {
        // Queue the GPU slot release before the tile vanishes; the
        // `runtime-render` drain system performs the actual release
        // (a no-op if the tile never received a slot — see
        // `TerrainGpuReleaseQueue`'s docs). Silently skipped if the
        // queue resource was never installed (e.g. `TerrainPlugin3D`
        // was not added, as in some low-level unit tests).
        if let Some(parent_entity) = live_parent {
            if let Some(mut queue) = world.get_resource_mut::<TerrainGpuReleaseQueue>() {
                queue.enqueue(parent_entity, coord);
            }
            // Detach from the parent so the parent's `Children`
            // list does not retain a reference to the about-to-be-
            // despawned tile. `despawn` alone does not update the
            // parent side of the hierarchy edge — see
            // `acacia_ecs::hierarchy::remove_parent`.
            world.remove_parent(tile_entity);
        }
        // Despawn the tile entity. This drops every component
        // (TerrainTile, TerrainCollider, Collider3D, Transform3D,
        // ...). When the parent was dead, its `Children` row was
        // dropped with it, so no extra hierarchy cleanup is needed.
        world.despawn(tile_entity);
    }
    let dead_entities: Vec<Entity> = world
        .get_resource::<TerrainStreamingDiagnostics>()
        .map(|diagnostics| {
            diagnostics
                .script_conflicts
                .keys()
                .chain(diagnostics.tile_mismatches.keys())
                .map(|(terrain_entity, _)| *terrain_entity)
                .filter(|terrain_entity| !world.is_alive(*terrain_entity))
                .collect()
        })
        .unwrap_or_default();
    if !dead_entities.is_empty()
        && let Some(mut diagnostics) = world.get_resource_mut::<TerrainStreamingDiagnostics>()
    {
        let diagnostics = &mut *diagnostics;
        diagnostics
            .script_conflicts
            .retain(|(terrain_entity, _), _| !dead_entities.contains(terrain_entity));
        diagnostics
            .tile_mismatches
            .retain(|(terrain_entity, _), _| !dead_entities.contains(terrain_entity));
    }
}

/// Conservative per-tile GPU memory estimate: heightmap + splatmap +
/// detail-density map. Layer textures are shared across all tiles in
/// a terrain and are accounted for separately when the streaming
/// system needs the full picture; the per-tile estimator only counts
/// what scales with the tile count.
///
/// Returned as `u64` so a 16-tile grid at 1025 vertices per edge with
/// 4 splatmaps cannot overflow a `u32` accumulator
/// (1025² × (2 + 4·4 + 1) ≈ 20 MiB per tile × 1024 tiles = 20 GiB).
pub fn estimated_tile_memory_bytes(resolution: u32, heightmap_format: HeightmapFormat, splatmap_count: usize) -> u64 {
    let texels = (resolution as u64).saturating_mul(resolution as u64);
    let heightmap = texels.saturating_mul(heightmap_format.bytes_per_texel() as u64);
    let splatmaps = texels.saturating_mul(4).saturating_mul(splatmap_count as u64);
    let detail = texels; // R8.
    heightmap.saturating_add(splatmaps).saturating_add(detail)
}

fn enforce_memory_budget(
    world: &mut World,
    terrain_entity: Entity,
    terrain: &Terrain3D,
    source_index: &TerrainStreamingSourceIndex,
) {
    use acacia_ecs::hierarchy::Children;

    let budget_bytes = (terrain.streaming_config.memory_budget_mb as u64) * 1024 * 1024;
    if budget_bytes == 0 {
        // 0 means "no budget configured"; skip eviction entirely so a
        // misconfigured terrain still renders.
        return;
    }

    let children: Vec<Entity> = match world.get_component::<Children>(terrain_entity) {
        Some(c) => c.0.iter().copied().collect(),
        None => return,
    };

    // Per-tile residency estimate. Without a loaded `TerrainTileData`
    // we can't read the exact splatmap count, so we use a conservative
    // estimate derived from the parent `TerrainData` once it's
    // available; otherwise we fall back to a 1-splatmap default.
    let (heightmap_resolution, heightmap_format, splatmap_count) = match terrain.terrain_data.get() {
        Some(data) => (
            data.heightmap_resolution,
            data.heightmap_format,
            data.layers.len().max(1).div_ceil(4),
        ),
        None => return,
    };
    let per_tile = estimated_tile_memory_bytes(heightmap_resolution, heightmap_format, splatmap_count);
    if per_tile == 0 {
        return;
    }

    // Collect all Active tiles with their distance from the nearest source.
    // Script-created tiles are caller-owned and excluded entirely: the
    // budget evictor must never demote them, and they do not even count
    // toward the residency total (the script accepts responsibility for
    // their memory when it calls `acacia_terrain3d_create_tile`).
    let mut active: Vec<(Entity, f32)> = Vec::new();
    for child in &children {
        let Some(tile) = world.get_component::<TerrainTile>(*child) else {
            continue;
        };
        if tile.state != TileState::Active || tile.scripted {
            continue;
        }
        let centre = tile_centre_xz(tile.coord, terrain.tile_world_size, terrain.world_origin_xz);
        let distance = source_index.distance_or_infinity(centre);
        active.push((*child, distance));
    }

    let total = per_tile.saturating_mul(active.len() as u64);
    if total <= budget_bytes {
        return;
    }

    // Evict the most-distant tiles until we're under budget. Sorting
    // by descending distance puts the eviction candidates first.
    active.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let max_active = (budget_bytes / per_tile) as usize;
    let to_evict = active.len().saturating_sub(max_active);
    for (entity, _) in active.into_iter().take(to_evict) {
        // Active -> Loaded keeps the asset in CPU memory; the next
        // tick can re-promote when a source moves closer.
        if let Some(mut tile) = world.get_component::<TerrainTile>(entity).map(|tile| tile.clone())
            && tile.state.can_transition_to(TileState::Loaded)
        {
            tile.state = TileState::Loaded;
            world.add_component(entity, tile);
        }
    }
}

fn collect_terrain_entities(world: &World) -> Vec<Entity> {
    let mut out = Vec::new();
    world.query_each::<Entity, Active, With<Terrain3D>>(|entity| out.push(entity));
    out
}

mod settled;
mod transitions;

use transitions::apply_transitions_for_terrain;

fn tile_centre_xz(coord: UVec2, tile_world_size: f32, world_origin_xz: glam::Vec2) -> (f32, f32) {
    // Defensive: the loader validates `tile_world_size > 0`, but the
    // ECS path takes `Terrain3D` from any source (including direct
    // construction in tests / runtime code that bypasses the loader).
    // A non-positive or non-finite size would push every tile to the
    // origin and trigger spurious load/unload churn.
    let safe_size = if tile_world_size.is_finite() && tile_world_size > 0.0 {
        tile_world_size
    } else {
        debug_assert!(
            false,
            "tile_world_size must be finite and positive, got {tile_world_size}"
        );
        1.0
    };
    let half = safe_size * 0.5;
    (
        world_origin_xz.x + coord.x as f32 * safe_size + half,
        world_origin_xz.y + coord.y as f32 * safe_size + half,
    )
}

#[cfg(test)]
#[path = "tests/streaming/mod.rs"]
mod tests;
