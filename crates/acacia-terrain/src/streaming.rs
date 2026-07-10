//! Multi-source distance-driven streaming for terrain tiles.
//!
//! Spec the design notes section 6 ("Streaming"). The system walks every
//! [`TerrainTile`] entity child of a [`Terrain`], computes its XZ-plane
//! distance to the nearest streaming source, and pushes it through the
//! [`TileState`] machine:
//!
//! - Within `load_distance` and `Unloaded` → `Loading`. When an
//!   [`AssetServer`] is available and the parent [`TerrainData`]
//!   exposes a non-empty [`TerrainData::tile_path_prefix`], the system
//!   resolves the tile's catalog key via
//!   [`TerrainData::tile_asset_key`] and calls
//!   [`AssetServer::load_key`] to obtain a real
//!   [`Handle<TerrainTileData>`] that the asset runtime will resolve
//!   asynchronously. When either is missing the system falls back to
//!   issuing a synthetic [`Handle::new`] that test fixtures can
//!   `set_loaded` directly — this is the legacy path that the in-tree
//!   streaming tests rely on. Throttled by
//!   `StreamingConfig::max_concurrent_loads`: the system issues new
//!   `BeginLoading` transitions to the nearest candidates first and
//!   stops once the count of in-flight loads hits the cap. Remaining
//!   candidates stay `Unloaded` and are re-evaluated next tick.
//! - Past `load_distance + hysteresis_margin` → `Unloaded`
//!   (handle dropped). The asymmetric band prevents oscillation when
//!   the nearest source sits on the boundary.
//! - `Loading` whose handle reports `HandleState::Loaded` → `Loaded`.
//! - `Loading` whose handle reports `HandleState::Failed` or
//!   `HandleState::Missing` → `Unloaded` (the handle is dropped). The
//!   asset server has already logged the underlying error; the
//!   streaming system simply takes the tile out of the load pipeline
//!   so the next tick can re-attempt or surface a render-time
//!   placeholder. The tile does not loop-thrash because a fresh
//!   `Unloaded → Loading` only fires if `evaluate_tile_transition`
//!   finds the tile in range again — a permanently-missing path
//!   will cycle, but each cycle is observable in the asset server's
//!   `AssetEvent::Failed` stream rather than being silently swallowed.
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
//! ([`spawn_tiles_for_terrain`]). When the parent [`Terrain`] entity
//! is despawned (or its `Terrain` component removed),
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

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_ecs::Resource;
use acacia_loader::{AssetServer, Handle, HandleState};
use glam::{UVec2, Vec3};

use crate::components::{StreamingConfig, Terrain, TerrainTile, TileState};
use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};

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
    fn push(&mut self, parent: Entity, coord: UVec2) {
        self.0.push((parent, coord));
    }

    /// Remove and return every queued release. Called by
    /// `runtime-render`'s drain system; exposed publicly so a custom
    /// render integration can drain the queue itself if it does not
    /// use `TerrainRenderPlugin`.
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
    /// Asset is loaded in CPU memory; advance to `Loaded` (next tick
    /// the upload system promotes to `Active`).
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
    handle_state: HandleState,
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
                // Spec: "Loading -> Unloaded (cancel)".
                Some(TileTransition::Unload)
            } else if handle_state == HandleState::Loaded {
                Some(TileTransition::Promote(TileState::Loaded))
            } else if matches!(handle_state, HandleState::Failed | HandleState::Missing) {
                // Asset I/O failed (corrupt blob, missing file, type
                // mismatch). Drop the handle and demote so the
                // streaming system isn't stuck waiting on a load that
                // will never finish. The asset server has already
                // surfaced the underlying error via its
                // `AssetEvent::Failed` stream — we just stop holding
                // the handle on the tile.
                Some(TileTransition::Unload)
            } else {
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
/// decision ignores the source's Y coordinate per spec sec 6.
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
        (nearest_squared <= self.max_distance_squared)
            .then(|| nearest_squared.sqrt())
            .unwrap_or(f32::INFINITY)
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
    let Some(terrain) = world.get_component::<Terrain>(terrain_entity).cloned() else {
        return 0;
    };
    let existing_coords = existing_tile_coords(world, terrain_entity);
    let mut spawned = 0u32;
    for y in 0..terrain.grid_size.y {
        for x in 0..terrain.grid_size.x {
            let coord = UVec2::new(x, y);
            if existing_coords.contains(&coord) {
                continue;
            }
            let child = world.spawn();
            world.add_component(child, TerrainTile::unloaded(coord));
            world.set_parent(child, terrain_entity);
            spawned += 1;
        }
    }
    spawned
}

fn existing_tile_coords(world: &World, terrain_entity: Entity) -> Vec<UVec2> {
    use acacia_ecs::hierarchy::Children;
    let Some(children) = world.get_component::<Children>(terrain_entity) else {
        return Vec::new();
    };
    children
        .0
        .iter()
        .filter_map(|child| world.get_component::<TerrainTile>(*child).map(|t| t.coord))
        .collect()
}

/// Single-source streaming entry point retained for direct callers.
///
/// Engine plugins use [`terrain_streaming_system_with_sources`] so a
/// dedicated server can stream around every authoritative player.
pub fn terrain_streaming_system(world: &mut World, source_world: Vec3) {
    terrain_streaming_system_with_sources(world, std::slice::from_ref(&source_world));
}

/// Multi-source streaming entry point. For every `(Terrain, TerrainTile)`
/// pair, computes the transition from the nearest finite source and applies
/// it. Empty or entirely invalid source slices load nothing and unload
/// previously streamed tiles.
///
/// When the world carries an [`AssetServer`] resource (the production
/// configuration), the system uses it to issue real `load_key` calls
/// for each new `BeginLoading` transition so the asynchronous asset
/// pipeline actually delivers tile bytes. Worlds without an
/// `AssetServer` (some unit-test fixtures) fall through to the
/// synthetic-handle path — those tests inject `set_loaded` data
/// directly onto the handle to drive the state machine.
///
/// After applying load/unload transitions, runs the memory-budget
/// evictor: if the total estimated GPU memory across all `Active`
/// tiles exceeds the terrain's `streaming_config.memory_budget_mb`,
/// the most-distant `Active` tiles are demoted to `Loaded` until the
/// total fits. This satisfies spec §15 Phase Gate "GPU memory budget
/// exceeded": the system never panics or overshoots the limit, even
/// when sources are parked next to a high-resolution grid.
pub fn terrain_streaming_system_with_sources(world: &mut World, sources: &[Vec3]) {
    // The asset server is interior-mutable (`DashMap` + atomic
    // handles), so a `&AssetServer` borrow does not need to outlive
    // the world mutations that follow. We capture it once via a raw
    // pointer so the borrow checker doesn't object to the subsequent
    // `&mut World` access in `apply_transitions_for_terrain`. SAFETY:
    // (a) we never remove the AssetServer resource during this call;
    // (b) the AssetServer's methods we touch (`load_key`) only need
    // `&self` and use lock-free / atomic primitives; (c) the pointer
    // is dereferenced via a short-lived `&AssetServer` in
    // `apply_transition` and not held across world mutations.
    let asset_server_ptr: Option<*const AssetServer> = world
        .get_resource::<AssetServer>()
        .map(|s| s as *const AssetServer);

    let terrain_entities = collect_terrain_entities(world);
    for terrain_entity in terrain_entities {
        spawn_tiles_for_terrain(world, terrain_entity);
        let Some(terrain) = world.get_component::<Terrain>(terrain_entity).cloned() else {
            continue;
        };
        let source_index =
            TerrainStreamingSourceIndex::new(sources, terrain.streaming_config.unload_distance());
        // SAFETY: see the module-level comment on the raw pointer
        // hand-off above. The dereference is bounded to the inner
        // function's scope and never escapes into a stored reference.
        let asset_server: Option<&AssetServer> = asset_server_ptr.map(|p| unsafe { &*p });
        apply_transitions_for_terrain(world, terrain_entity, &terrain, &source_index, asset_server);
        enforce_memory_budget(world, terrain_entity, &terrain, &source_index);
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
/// - If the parent is alive but no longer carries a [`Terrain`]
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
/// [`terrain_streaming_system`] by [`crate::TerrainPlugin`].
pub fn despawn_orphaned_terrain_tiles_system(world: &mut World) {
    // Two-pass: first collect (tile_entity, parent_option) so we do
    // not mutate the world while iterating its archetypes; then
    // release slots + despawn.
    let mut orphans: Vec<(Entity, UVec2, Option<Entity>)> = Vec::new();
    let tile_tid = acacia_core::ComponentTypeId::of::<TerrainTile>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(tile_tid) {
            continue;
        }
        for tile_entity in table.entities() {
            let Some(tile) = world.get_component::<TerrainTile>(*tile_entity) else {
                continue;
            };
            let parent_opt = world
                .get_component::<acacia_ecs::hierarchy::Parent>(*tile_entity)
                .map(|p| p.0);
            let is_orphan = match parent_opt {
                None => true, // No parent at all — tile has nothing to belong to.
                Some(parent) => {
                    // Dead parent or live-but-no-longer-a-Terrain parent.
                    !world.is_alive(parent) || world.get_component::<Terrain>(parent).is_none()
                }
            };
            if is_orphan {
                // Only forward the parent entity when it is still
                // alive (we will need it to release the slot). A
                // dead parent's storage is gone, so we skip the
                // release pass for it.
                let live_parent = parent_opt.filter(|p| world.is_alive(*p));
                orphans.push((*tile_entity, tile.coord, live_parent));
            }
        }
    }

    for (tile_entity, coord, live_parent) in orphans {
        // Queue the GPU slot release before the tile vanishes; the
        // `runtime-render` drain system performs the actual release
        // (a no-op if the tile never received a slot — see
        // `TerrainGpuReleaseQueue`'s docs). Silently skipped if the
        // queue resource was never installed (e.g. `TerrainPlugin`
        // was not added, as in some low-level unit tests).
        if let Some(parent_entity) = live_parent {
            if let Some(queue) = world.get_resource_mut::<TerrainGpuReleaseQueue>() {
                queue.push(parent_entity, coord);
            }
            // Detach from the parent so the parent's `Children`
            // list does not retain a reference to the about-to-be-
            // despawned tile. `despawn` alone does not update the
            // parent side of the hierarchy edge — see
            // `acacia_ecs::hierarchy::remove_parent`.
            world.remove_parent(tile_entity);
        }
        // Despawn the tile entity. This drops every component
        // (TerrainTile, TerrainCollider, Collider3D, LocalTransform3D,
        // ...). When the parent was dead, its `Children` row was
        // dropped with it, so no extra hierarchy cleanup is needed.
        world.despawn(tile_entity);
    }
}

/// Conservative per-tile GPU memory estimate. Mirrors the spec's
/// "Data Size Per Tile" table (sec 3): heightmap + splatmap +
/// detail-density map. Layer textures are shared across all tiles in
/// a terrain and are accounted for separately when the streaming
/// system needs the full picture; the per-tile estimator only counts
/// what scales with the tile count.
///
/// Returned as `u64` so a 16-tile grid at 1025 vertices per edge with
/// 4 splatmaps cannot overflow a `u32` accumulator
/// (1025² × (2 + 4·4 + 1) ≈ 20 MiB per tile × 1024 tiles = 20 GiB).
pub fn estimated_tile_memory_bytes(
    resolution: u32,
    heightmap_format: HeightmapFormat,
    splatmap_count: usize,
) -> u64 {
    let texels = (resolution as u64).saturating_mul(resolution as u64);
    let heightmap = texels.saturating_mul(heightmap_format.bytes_per_texel() as u64);
    let splatmaps = texels
        .saturating_mul(4)
        .saturating_mul(splatmap_count as u64);
    let detail = texels; // R8.
    heightmap.saturating_add(splatmaps).saturating_add(detail)
}

fn enforce_memory_budget(
    world: &mut World,
    terrain_entity: Entity,
    terrain: &Terrain,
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
    // available; otherwise we fall back to a 1-splatmap default
    // (matches the spec's "Splatmap Format" Tier 1).
    let (heightmap_resolution, heightmap_format, splatmap_count) = match terrain.terrain_data.get()
    {
        Some(data) => (
            data.heightmap_resolution,
            data.heightmap_format,
            data.layers.len().max(1).div_ceil(4),
        ),
        None => return,
    };
    let per_tile =
        estimated_tile_memory_bytes(heightmap_resolution, heightmap_format, splatmap_count);
    if per_tile == 0 {
        return;
    }

    // Collect all Active tiles with their distance from the nearest source.
    // Script-created tiles are caller-owned and excluded entirely: the
    // budget evictor must never demote them, and they do not even count
    // toward the residency total (the script accepts responsibility for
    // their memory when it calls `acacia_terrain_create_tile`).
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
        if let Some(mut tile) = world.get_component::<TerrainTile>(entity).cloned() {
            if tile.state.can_transition_to(TileState::Loaded) {
                tile.state = TileState::Loaded;
                world.add_component(entity, tile);
            }
        }
    }
}

fn collect_terrain_entities(world: &World) -> Vec<Entity> {
    let terrain_tid = acacia_core::ComponentTypeId::of::<Terrain>();
    let mut out = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(terrain_tid) {
            continue;
        }
        out.extend(table.entities().iter().copied());
    }
    out
}

fn apply_transitions_for_terrain(
    world: &mut World,
    terrain_entity: Entity,
    terrain: &Terrain,
    source_index: &TerrainStreamingSourceIndex,
    asset_server: Option<&AssetServer>,
) {
    use acacia_ecs::hierarchy::Children;
    let children: Vec<Entity> = match world.get_component::<Children>(terrain_entity) {
        Some(c) => c.0.iter().copied().collect(),
        None => return,
    };

    let tile_world_size = terrain.tile_world_size;
    let world_origin_xz = terrain.world_origin_xz;
    let config = terrain.streaming_config;

    // Collect every pending transition along with the tile's current
    // state and nearest-source distance so we can throttle `BeginLoading`
    // requests below.
    //
    // The tuple is `(entity, current_state, distance, transition)`.
    // The throttle (`max_concurrent_loads`) caps the number of tiles
    // in `Loading` at any one time; we need both the current state
    // (to count tiles that already occupy a load slot) and the
    // distance (to prioritise the nearest `BeginLoading` candidates
    // when the budget is tight).
    let mut pending: Vec<(Entity, TileState, f32, TileTransition)> = Vec::new();
    // Tiles currently in `Loading` whose handle is NOT yet done and
    // whose nearest source has NOT moved past the unload band: those keep
    // their load slot this tick because `evaluate_tile_transition`
    // returned `None` for them.
    let mut loading_kept = 0u32;
    for child in &children {
        let Some(tile) = world.get_component::<TerrainTile>(*child) else {
            continue;
        };
        // Script-created tiles are caller-owned: the source-distance
        // streaming machine never loads, unloads, or otherwise mutates
        // their state. Only `acacia_terrain_release_tile` evicts them.
        if tile.scripted {
            continue;
        }
        let centre = tile_centre_xz(tile.coord, tile_world_size, world_origin_xz);
        let distance = source_index.distance_or_infinity(centre);
        let handle_state = tile
            .tile_data
            .as_ref()
            .map(|h| h.state())
            .unwrap_or(HandleState::NotLoaded);
        match evaluate_tile_transition(tile.state, distance, handle_state, &config) {
            Some(t) => pending.push((*child, tile.state, distance, t)),
            None => {
                if tile.state == TileState::Loading {
                    loading_kept += 1;
                }
            }
        }
    }

    // Throttle: cap newly issued `BeginLoading` transitions so the
    // total number of in-flight loads stays at or below
    // `max_concurrent_loads`. A configured value of `0` is treated
    // as "no throttle" (unbounded concurrency) — matches the
    // memory-budget convention and lets older callers opt out.
    //
    // Tiles in `Loading` this tick that transition to `Loaded` or
    // `Unloaded` free their slot before we issue new loads, so the
    // count we measure (`loading_kept`) is post-promote / post-cancel.
    if config.max_concurrent_loads > 0 {
        let budget = config.max_concurrent_loads.saturating_sub(loading_kept) as usize;

        // Collect indices of `BeginLoading` entries so we can sort
        // them by distance (nearest first) without disturbing the
        // ordering of the other transition kinds.
        let mut begin_indices: Vec<usize> = pending
            .iter()
            .enumerate()
            .filter_map(|(i, (_, _, _, t))| {
                if matches!(t, TileTransition::BeginLoading) {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        // Ascending distance: the closest candidate loads first.
        begin_indices.sort_by(|&a, &b| {
            pending[a]
                .2
                .partial_cmp(&pending[b].2)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        // Drop everything past the budget — those tiles stay
        // `Unloaded` this tick and will be re-evaluated next tick.
        let to_drop: std::collections::HashSet<usize> =
            begin_indices.into_iter().skip(budget).collect();
        if !to_drop.is_empty() {
            let mut keep = Vec::with_capacity(pending.len() - to_drop.len());
            for (i, entry) in pending.into_iter().enumerate() {
                if !to_drop.contains(&i) {
                    keep.push(entry);
                }
            }
            pending = keep;
        }
    }

    for (entity, _current_state, _distance, transition) in pending {
        apply_transition(
            world,
            entity,
            transition,
            &terrain.terrain_data,
            asset_server,
        );
    }

    // Refresh every tile's `target_mip` from the nearest-source distance so
    // the upload system has fresh data to make per-tick mip choices.
    // The work is small (a multiply + a few compares per tile) and
    // mirrors the distance computations we already do above; doing
    // it here keeps the hot path in one place rather than duplicating
    // the lookup in the upload system.
    for child in &children {
        let Some(tile) = world.get_component::<TerrainTile>(*child).cloned() else {
            continue;
        };
        // Script-created tiles keep the mip the script uploaded; the
        // source-distance mip staircase does not apply to caller-owned
        // content (it has no precomputed mip chain to fall back to).
        if tile.scripted {
            continue;
        }
        let centre = tile_centre_xz(tile.coord, tile_world_size, world_origin_xz);
        let distance = source_index.distance_or_infinity(centre);
        let new_target = config.target_mip_for_distance(distance);
        if tile.target_mip != new_target {
            let mut updated = tile;
            updated.target_mip = new_target;
            world.add_component(*child, updated);
        }
    }
}

fn apply_transition(
    world: &mut World,
    entity: Entity,
    transition: TileTransition,
    parent_handle: &Handle<TerrainData>,
    asset_server: Option<&AssetServer>,
) {
    let Some(tile) = world.get_component::<TerrainTile>(entity).cloned() else {
        return;
    };
    let next = match transition {
        TileTransition::BeginLoading => {
            assert_eq!(tile.state, TileState::Unloaded);
            let handle = begin_tile_load(parent_handle, tile.coord, asset_server);
            let mut next = tile;
            next.state = TileState::Loading;
            next.tile_data = Some(handle);
            next
        }
        TileTransition::Promote(to) => {
            let mut next = tile;
            assert!(
                next.state.can_transition_to(to),
                "illegal promotion {:?} -> {:?}",
                next.state,
                to,
            );
            next.state = to;
            next
        }
        TileTransition::Unload => {
            let mut next = tile;
            assert!(next.state.can_transition_to(TileState::Unloaded));
            next.state = TileState::Unloaded;
            next.tile_data = None;
            next
        }
    };
    world.add_component(entity, next);
}

/// Produce a [`Handle<TerrainTileData>`] for a `Unloaded → Loading`
/// transition.
///
/// Resolution order:
/// 1. If `asset_server` is present, the parent terrain asset is
///    loaded, AND the parent declares a non-empty `tile_path_prefix`,
///    call [`AssetServer::load_key`] with the per-tile asset key. The
///    asset server returns a coalesced handle the runtime will
///    resolve asynchronously; subsequent `Unloaded → Loading`
///    transitions for the same tile path hit the same handle.
/// 2. Otherwise, fall back to a synthetic [`Handle::new`] that the
///    test fixtures drive with `set_loaded` directly. This keeps the
///    in-tree streaming/collider integration tests green without
///    needing a real asset server.
///
/// On `load_key` failure (the asset server cannot find the catalog
/// entry, etc.), the returned handle is already in `Failed` state —
/// `evaluate_tile_transition` will see that on the next tick and
/// route the tile back to `Unloaded`. The `AssetServer` itself
/// coalesces subsequent `load_key` calls for the same key, so
/// repeated `BeginLoading` cycles do NOT re-issue disk I/O — they
/// hit the cached `Failed` handle.
fn begin_tile_load(
    parent_handle: &Handle<TerrainData>,
    coord: UVec2,
    asset_server: Option<&AssetServer>,
) -> Handle<TerrainTileData> {
    // Two-of-three preconditions must hold for the real path; any
    // miss falls through to the synthetic handle used by tests.
    let server = asset_server;
    let parent = parent_handle.get();
    let asset_key = parent.as_ref().and_then(|p| p.tile_asset_key(coord));

    if let (Some(server), Some(key)) = (server, asset_key) {
        match server.load_key::<TerrainTileData>(&key) {
            Ok(handle) => {
                // `load_key` returned a coalesced handle. It may
                // already be in `Failed` state (a previous tick
                // attempted the same key and the loader rejected the
                // bytes). The state machine handles that on the next
                // tick — see `evaluate_tile_transition`'s `Loading`
                // branch — and the `AssetServer` does not re-issue
                // I/O when the handle is cached. Return as-is.
                return handle;
            }
            Err(err) => {
                // Catalog had no entry for this key. The asset
                // server cannot cache this kind of failure (there's
                // no handle to associate), so this branch fires
                // every tick the tile is in range. We log at warn!
                // once-per-key (logs frameworks dedupe high-rate
                // identical warnings) and fall through to the
                // synthetic handle so the streaming machine still
                // makes a deterministic transition. The synthetic
                // handle starts in `Loading` and never completes,
                // so the tile sits in `Loading` until it drifts out
                // of range — that's preferable to a per-tick
                // Unloaded↔Loading ping-pong.
                tracing::warn!(
                    "terrain streaming: failed to load tile {:?} via key {:?}: {}",
                    coord,
                    key,
                    err,
                );
            }
        }
    }

    // Legacy / unit-test path. The handle's `AssetId` is unique per
    // call, so the same tile never accidentally shares state across
    // load cycles.
    let id = acacia_core::AssetId::new();
    let handle = Handle::<TerrainTileData>::new(id);
    handle.set_loading();
    handle
}

fn tile_centre_xz(coord: UVec2, tile_world_size: f32, world_origin_xz: glam::Vec2) -> (f32, f32) {
    // Defensive: the loader validates `tile_world_size > 0`, but the
    // ECS path takes `Terrain` from any source (including direct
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
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_ecs::hierarchy::Children;

    fn config_at(load_distance: f32, hysteresis_margin: f32) -> StreamingConfig {
        let defaults = StreamingConfig::default();
        StreamingConfig {
            load_distance,
            hysteresis_margin,
            memory_budget_mb: 512,
            // Use the spec default so transition tests that only care
            // about distance/state are not silently throttled.
            max_concurrent_loads: defaults.max_concurrent_loads,
            mip_streaming: defaults.mip_streaming,
            auto_save: defaults.auto_save,
        }
    }

    fn terrain_with(grid: UVec2, tile_world_size: f32, config: StreamingConfig) -> Terrain {
        Terrain {
            terrain_data: Handle::<TerrainData>::new(AssetId::new()),
            grid_size: grid,
            tile_world_size,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: config,
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        }
    }

    #[test]
    fn tile_centre_xz_translates_by_world_origin() {
        // Tile (0,0) of a 64m-tile-size terrain placed at world
        // (100, 50) has its centre at (100 + 32, 50 + 32) =
        // (132, 82), not (32, 32).
        let centre = tile_centre_xz(UVec2::ZERO, 64.0, glam::Vec2::new(100.0, 50.0));
        assert_eq!(centre, (132.0, 82.0));
    }

    #[test]
    fn tile_centre_xz_at_origin_matches_legacy_behaviour() {
        // Back-compat: world_origin = ZERO should produce the same
        // result as the pre-origin code (coord * tile_size + half).
        let centre = tile_centre_xz(UVec2::new(3, 2), 128.0, glam::Vec2::ZERO);
        assert_eq!(centre, (3.0 * 128.0 + 64.0, 2.0 * 128.0 + 64.0));
    }

    fn register(world: &mut World) {
        world.register_component::<Terrain>("Terrain");
        world.register_component::<TerrainTile>("TerrainTile");
        world.register_component::<Children>("Children");
        world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
    }

    // -----------------------------------------------------------------
    // Pure decision function (covers Phase Gate hysteresis property)
    // -----------------------------------------------------------------

    #[test]
    fn unloaded_inside_load_radius_begins_loading() {
        let cfg = config_at(100.0, 20.0);
        let t = evaluate_tile_transition(TileState::Unloaded, 50.0, HandleState::NotLoaded, &cfg);
        assert_eq!(t, Some(TileTransition::BeginLoading));
    }

    #[test]
    fn unloaded_outside_load_radius_does_nothing() {
        let cfg = config_at(100.0, 20.0);
        let t = evaluate_tile_transition(TileState::Unloaded, 150.0, HandleState::NotLoaded, &cfg);
        assert_eq!(t, None);
    }

    #[test]
    fn loading_promotes_when_handle_finishes() {
        let cfg = config_at(100.0, 20.0);
        let t = evaluate_tile_transition(TileState::Loading, 50.0, HandleState::Loaded, &cfg);
        assert_eq!(t, Some(TileTransition::Promote(TileState::Loaded)));
    }

    #[test]
    fn loading_past_unload_radius_cancels() {
        let cfg = config_at(100.0, 20.0);
        let t = evaluate_tile_transition(TileState::Loading, 150.0, HandleState::Loading, &cfg);
        assert_eq!(t, Some(TileTransition::Unload));
    }

    #[test]
    fn loaded_inside_load_radius_promotes_to_active() {
        let cfg = config_at(100.0, 20.0);
        let t = evaluate_tile_transition(TileState::Loaded, 50.0, HandleState::Loaded, &cfg);
        assert_eq!(t, Some(TileTransition::Promote(TileState::Active)));
    }

    #[test]
    fn active_inside_band_stays_put() {
        let cfg = config_at(100.0, 20.0);
        // Inside unload radius (load + hysteresis = 120).
        let t = evaluate_tile_transition(TileState::Active, 115.0, HandleState::Loaded, &cfg);
        assert_eq!(t, None);
    }

    #[test]
    fn active_past_unload_radius_unloads() {
        let cfg = config_at(100.0, 20.0);
        let t = evaluate_tile_transition(TileState::Active, 125.0, HandleState::Loaded, &cfg);
        assert_eq!(t, Some(TileTransition::Unload));
    }

    #[test]
    fn nearest_source_ignores_invalid_positions_and_selects_closest() {
        let sources = [
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::new(100.0, 40.0, 100.0),
            Vec3::new(13.0, -500.0, 14.0),
        ];
        let distance = nearest_source_xz_distance(&sources, (10.0, 10.0)).unwrap();
        assert!((distance - 5.0).abs() < f32::EPSILON);
        assert_eq!(nearest_source_xz_distance(&[], (10.0, 10.0)), None);
    }

    #[test]
    fn source_index_matches_linear_nearest_across_cell_boundaries() {
        let sources = [
            Vec3::new(-100.1, 0.0, -0.1),
            Vec3::new(0.1, 0.0, 0.1),
            Vec3::new(100.1, 0.0, 99.9),
            Vec3::new(200.1, 0.0, 100.1),
        ];
        let max_distance = 100.0;
        let index = TerrainStreamingSourceIndex::new(&sources, max_distance);
        let points = [
            (-0.1, -0.1),
            (99.9, 99.9),
            (100.0, 100.0),
            (199.9, 100.0),
            (300.2, 100.1),
        ];

        for point in points {
            let linear = nearest_source_xz_distance(&sources, point).unwrap();
            let indexed = index.distance_or_infinity(point);
            if linear <= max_distance {
                assert!(
                    (indexed - linear).abs() < 1.0e-4,
                    "indexed {indexed} != linear {linear} at {point:?}"
                );
            } else {
                assert!(indexed.is_infinite(), "{point:?} should be out of range");
            }
        }
    }

    /// Phase Gate property: hysteresis prevents oscillation. Walk a
    /// camera across the boundary in 3 steps and assert the tile
    /// transitions in/out only at the spec-defined radii.
    #[test]
    fn hysteresis_band_prevents_oscillation() {
        let cfg = config_at(100.0, 20.0);

        // Step 1: just inside load radius -> begins loading.
        let s1 = evaluate_tile_transition(TileState::Unloaded, 99.0, HandleState::NotLoaded, &cfg);
        assert_eq!(s1, Some(TileTransition::BeginLoading));

        // Step 2: just past load radius but still inside hysteresis band -> no unload.
        // Tile is now Active (assume the load/promote happened off-screen).
        let s2 = evaluate_tile_transition(TileState::Active, 101.0, HandleState::Loaded, &cfg);
        assert_eq!(s2, None);

        // Step 3: still inside unload band (load + margin - 1 = 119) -> no unload.
        let s3 = evaluate_tile_transition(TileState::Active, 119.0, HandleState::Loaded, &cfg);
        assert_eq!(s3, None);

        // Step 4: past unload radius -> unload.
        let s4 = evaluate_tile_transition(TileState::Active, 121.0, HandleState::Loaded, &cfg);
        assert_eq!(s4, Some(TileTransition::Unload));
    }

    // -----------------------------------------------------------------
    // ECS-side wiring
    // -----------------------------------------------------------------

    #[test]
    fn spawn_tiles_creates_one_child_per_grid_cell() {
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            terrain_with(UVec2::new(2, 3), 100.0, StreamingConfig::default()),
        );
        let spawned = spawn_tiles_for_terrain(&mut world, terrain_entity);
        assert_eq!(spawned, 6);

        let children = world
            .get_component::<Children>(terrain_entity)
            .expect("children registered");
        assert_eq!(children.0.len(), 6);

        let mut coords: Vec<UVec2> = children
            .0
            .iter()
            .map(|c| world.get_component::<TerrainTile>(*c).unwrap().coord)
            .collect();
        coords.sort_by_key(|c| (c.y, c.x));
        let expected: Vec<UVec2> = (0..3)
            .flat_map(|y| (0..2).map(move |x| UVec2::new(x, y)))
            .collect();
        assert_eq!(coords, expected);
    }

    #[test]
    fn spawn_tiles_is_idempotent_on_repeat_call() {
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            terrain_with(UVec2::new(2, 2), 100.0, StreamingConfig::default()),
        );
        let first = spawn_tiles_for_terrain(&mut world, terrain_entity);
        let second = spawn_tiles_for_terrain(&mut world, terrain_entity);
        assert_eq!(first, 4);
        assert_eq!(second, 0);
        let children = world.get_component::<Children>(terrain_entity).unwrap();
        assert_eq!(children.0.len(), 4);
    }

    #[test]
    fn streaming_system_transitions_tile_to_loading_inside_load_radius() {
        let mut world = World::new();
        register(&mut world);
        let cfg = config_at(1000.0, 100.0);
        let terrain_entity = world.spawn();
        world.add_component(terrain_entity, terrain_with(UVec2::new(1, 1), 256.0, cfg));

        // Camera at the centre of tile (0, 0) -> distance 0.
        terrain_streaming_system(&mut world, Vec3::new(128.0, 0.0, 128.0));

        let children = world.get_component::<Children>(terrain_entity).unwrap();
        assert_eq!(children.0.len(), 1);
        let tile = world
            .get_component::<TerrainTile>(children.0[0])
            .expect("tile");
        assert_eq!(tile.state, TileState::Loading);
        assert!(tile.tile_data.is_some());
    }

    #[test]
    fn multi_source_streaming_loads_disjoint_regions() {
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            terrain_with(UVec2::new(3, 1), 100.0, config_at(25.0, 10.0)),
        );

        terrain_streaming_system_with_sources(
            &mut world,
            &[Vec3::new(50.0, 0.0, 50.0), Vec3::new(250.0, 0.0, 50.0)],
        );

        let children = world.get_component::<Children>(terrain_entity).unwrap();
        let mut states = children
            .0
            .iter()
            .map(|entity| {
                let tile = world.get_component::<TerrainTile>(*entity).unwrap();
                (tile.coord.x, tile.state, tile.target_mip)
            })
            .collect::<Vec<_>>();
        states.sort_by_key(|(x, _, _)| *x);
        assert_eq!(
            states,
            vec![
                (0, TileState::Loading, 0),
                (1, TileState::Unloaded, 2),
                (2, TileState::Loading, 0),
            ]
        );
    }

    #[test]
    fn empty_source_set_unloads_streamed_tiles() {
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            terrain_with(UVec2::ONE, 100.0, config_at(100.0, 20.0)),
        );
        spawn_tiles_for_terrain(&mut world, terrain_entity);
        let tile_entity = world.get_component::<Children>(terrain_entity).unwrap().0[0];
        let mut tile = world
            .get_component::<TerrainTile>(tile_entity)
            .cloned()
            .unwrap();
        tile.state = TileState::Active;
        let handle = Handle::<TerrainTileData>::new(AssetId::new());
        handle.set_loading();
        tile.tile_data = Some(handle);
        world.add_component(tile_entity, tile);

        terrain_streaming_system_with_sources(&mut world, &[]);

        let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
        assert_eq!(tile.state, TileState::Unloaded);
        assert!(tile.tile_data.is_none());
        assert_eq!(tile.target_mip, 2);
    }

    #[test]
    fn streaming_system_unloads_far_active_tile() {
        let mut world = World::new();
        register(&mut world);
        let cfg = config_at(100.0, 20.0);
        let terrain_entity = world.spawn();
        world.add_component(terrain_entity, terrain_with(UVec2::new(1, 1), 100.0, cfg));

        spawn_tiles_for_terrain(&mut world, terrain_entity);
        let tile_entity = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0[0])
            .unwrap();
        let mut tile = world
            .get_component::<TerrainTile>(tile_entity)
            .cloned()
            .unwrap();
        tile.state = TileState::Active;
        let synthetic = Handle::<TerrainTileData>::new(AssetId::new());
        synthetic.set_loading();
        tile.tile_data = Some(synthetic);
        world.add_component(tile_entity, tile);

        // Camera placed far past unload band.
        terrain_streaming_system(&mut world, Vec3::new(10_000.0, 0.0, 10_000.0));

        let tile_after = world.get_component::<TerrainTile>(tile_entity).unwrap();
        assert_eq!(tile_after.state, TileState::Unloaded);
        assert!(tile_after.tile_data.is_none());
    }

    /// Script-created tiles are caller-owned: the distance-streaming
    /// system must never evict them, even when the camera is far past
    /// the unload band. A streamed tile in the identical position with
    /// the identical state would be unloaded (see
    /// `streaming_system_unloads_far_active_tile`); only the `scripted`
    /// marker keeps this one resident.
    #[test]
    fn streaming_system_never_unloads_scripted_tile() {
        let mut world = World::new();
        register(&mut world);
        let cfg = config_at(100.0, 20.0);
        let terrain_entity = world.spawn();
        world.add_component(terrain_entity, terrain_with(UVec2::new(1, 1), 100.0, cfg));

        spawn_tiles_for_terrain(&mut world, terrain_entity);
        let tile_entity = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0[0])
            .unwrap();
        let mut tile = world
            .get_component::<TerrainTile>(tile_entity)
            .cloned()
            .unwrap();
        tile.state = TileState::Active;
        tile.scripted = true;
        let synthetic = Handle::<TerrainTileData>::new(AssetId::new());
        synthetic.set_loading();
        synthetic.set_loaded(stub_tile_data(tile.coord));
        tile.tile_data = Some(synthetic);
        world.add_component(tile_entity, tile);

        // Camera placed far past the unload band — a streamed tile
        // would unload here.
        terrain_streaming_system(&mut world, Vec3::new(10_000.0, 0.0, 10_000.0));

        let tile_after = world.get_component::<TerrainTile>(tile_entity).unwrap();
        assert_eq!(
            tile_after.state,
            TileState::Active,
            "scripted tile must stay Active regardless of camera distance",
        );
        assert!(
            tile_after.tile_data.is_some(),
            "scripted tile must keep its content handle",
        );
        assert!(tile_after.scripted, "scripted marker must be preserved");
    }

    /// The GPU memory-budget evictor must also skip script-created
    /// tiles. A 1 MB budget over a 4x4 grid of 513x513 tiles would
    /// otherwise demote every `Active` tile to `Loaded` (see
    /// `memory_budget_evicts_active_tiles_until_under_limit`). With one
    /// tile marked `scripted`, that tile alone must remain `Active`
    /// while the streamed siblings are demoted.
    #[test]
    fn memory_budget_never_evicts_scripted_tile() {
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = world.spawn();
        let terrain = terrain_with_loaded_data(UVec2::new(4, 4), 256.0, 1, 513, 1);
        world.add_component(terrain_entity, terrain);
        spawn_tiles_for_terrain(&mut world, terrain_entity);
        force_all_active(&mut world, terrain_entity);

        // Pin tile (0, 0) as a script-created tile.
        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap_or_default();
        let scripted_entity = *children
            .iter()
            .find(|c| world.get_component::<TerrainTile>(**c).unwrap().coord == UVec2::ZERO)
            .expect("tile (0,0)");
        let mut scripted = world
            .get_component::<TerrainTile>(scripted_entity)
            .cloned()
            .unwrap();
        scripted.scripted = true;
        world.add_component(scripted_entity, scripted);

        terrain_streaming_system(&mut world, Vec3::new(512.0, 0.0, 512.0));

        // The scripted tile survives.
        let scripted_after = world.get_component::<TerrainTile>(scripted_entity).unwrap();
        assert_eq!(
            scripted_after.state,
            TileState::Active,
            "memory budget must not evict a scripted tile",
        );
        assert!(scripted_after.scripted);

        // Every other (streamed) tile was demoted out of Active under
        // the 1 MB budget.
        let streamed_active = children
            .iter()
            .filter(|c| **c != scripted_entity)
            .filter(|c| world.get_component::<TerrainTile>(**c).unwrap().state == TileState::Active)
            .count();
        assert_eq!(
            streamed_active, 0,
            "streamed tiles should have been demoted under the 1 MB budget",
        );
    }

    /// Phase Gate property: TileState transitions only follow spec
    /// edges. Drive the streaming system across many random camera
    /// jumps and assert every observed transition is allowed.
    #[test]
    fn state_machine_obeys_spec_transitions_under_random_camera_walks() {
        use rand_simple::next;
        let mut world = World::new();
        register(&mut world);
        let cfg = config_at(150.0, 30.0);
        let terrain_entity = world.spawn();
        world.add_component(terrain_entity, terrain_with(UVec2::new(2, 2), 100.0, cfg));

        spawn_tiles_for_terrain(&mut world, terrain_entity);
        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap();
        let mut prev_states: Vec<TileState> = children
            .iter()
            .map(|c| world.get_component::<TerrainTile>(*c).unwrap().state)
            .collect();

        let mut seed = 0xDEADBEEFu64;
        for tick in 0..200 {
            seed = next(seed);
            let cam_x = (((seed >> 33) as f32) / (1u32 << 31) as f32) * 800.0 - 400.0;
            seed = next(seed);
            let cam_z = (((seed >> 33) as f32) / (1u32 << 31) as f32) * 800.0 - 400.0;

            terrain_streaming_system(&mut world, Vec3::new(cam_x, 0.0, cam_z));

            // Asset arrives at random ticks; emulate the loader catalog
            // marking the handle Loaded once it's been Loading for a
            // while.
            for child in &children {
                let tile = world.get_component::<TerrainTile>(*child).cloned().unwrap();
                if tile.state == TileState::Loading {
                    if let Some(handle) = &tile.tile_data {
                        if tick % 3 == 0 {
                            handle.set_loaded(stub_tile_data(tile.coord));
                        }
                    }
                }
            }

            // Verify every per-tile transition is legal.
            for (i, child) in children.iter().enumerate() {
                let next = world.get_component::<TerrainTile>(*child).unwrap().state;
                assert!(
                    prev_states[i].can_transition_to(next),
                    "tile {i}: illegal {:?} -> {:?} at tick {tick}",
                    prev_states[i],
                    next,
                );
                prev_states[i] = next;
            }
        }
    }

    fn stub_tile_data(coord: UVec2) -> TerrainTileData {
        TerrainTileData {
            coord,
            heightmap: Vec::new(),
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: crate::hole_mask::HoleMask::new(8),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        }
    }

    // -----------------------------------------------------------------
    // Memory-budget eviction (spec §15 failure-mode)
    // -----------------------------------------------------------------

    fn terrain_with_loaded_data(
        grid: UVec2,
        tile_world_size: f32,
        budget_mb: u32,
        heightmap_resolution: u32,
        layer_count: usize,
    ) -> Terrain {
        let data = TerrainData {
            grid_size: grid,
            tile_world_size,
            height_range: (0.0, 10.0),
            heightmap_resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: heightmap_resolution,
            layers: (0..layer_count).map(stub_layer).collect(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let id = AssetId::new();
        let handle = Handle::<TerrainData>::new(id);
        // set_loaded requires Loading -> Loaded; transition explicitly.
        handle.set_loading();
        handle.set_loaded(data);
        Terrain {
            terrain_data: handle,
            grid_size: grid,
            tile_world_size,
            world_origin_xz: glam::Vec2::ZERO,
            streaming_config: StreamingConfig {
                load_distance: 100_000.0,
                hysteresis_margin: 10_000.0,
                memory_budget_mb: budget_mb,
                // Eviction tests want every tile straight to Active —
                // disable the load throttle so we don't have to tick
                // the system multiple times to get there.
                max_concurrent_loads: 0,
                mip_streaming: true,
                auto_save: false,
            },
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        }
    }

    fn stub_layer(index: usize) -> crate::layer::TerrainLayer {
        use acacia_image::Image;
        crate::layer::TerrainLayer::new(
            format!("Stub{index}"),
            Handle::<Image>::new(AssetId::new()),
            glam::Vec2::new(8.0, 8.0),
        )
    }

    fn force_all_active(world: &mut World, terrain_entity: Entity) {
        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap_or_default();
        for child in children {
            let mut tile = world.get_component::<TerrainTile>(child).cloned().unwrap();
            tile.state = TileState::Active;
            let handle = Handle::<TerrainTileData>::new(AssetId::new());
            // set_loaded requires Loading -> Loaded.
            handle.set_loading();
            handle.set_loaded(stub_tile_data(tile.coord));
            tile.tile_data = Some(handle);
            world.add_component(child, tile);
        }
    }

    /// Phase Gate failure-mode (spec §15 line 1893): `memory_budget_mb
    /// = 1` and a 4x4 grid of 513x513 tiles must not panic or exceed
    /// the budget. With ~1.5 MB per tile (heightmap + splatmap +
    /// detail), only 0 tiles fit a 1 MB budget — the system should
    /// demote them all to `Loaded`.
    #[test]
    fn memory_budget_evicts_active_tiles_until_under_limit() {
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = world.spawn();
        let terrain = terrain_with_loaded_data(UVec2::new(4, 4), 256.0, 1, 513, 1);
        world.add_component(terrain_entity, terrain);
        spawn_tiles_for_terrain(&mut world, terrain_entity);
        // Force every tile straight to Active to bypass the load
        // pipeline; the evictor is what we're testing here.
        force_all_active(&mut world, terrain_entity);

        // Run streaming with the camera at the grid centre. The
        // evictor should drop every tile back to Loaded since 1 MB
        // < per-tile cost.
        terrain_streaming_system(&mut world, Vec3::new(512.0, 0.0, 512.0));

        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap_or_default();
        let active_after: Vec<_> = children
            .iter()
            .filter(|c| world.get_component::<TerrainTile>(**c).unwrap().state == TileState::Active)
            .collect();
        let per_tile = estimated_tile_memory_bytes(513, HeightmapFormat::R16Unorm, 1);
        let total = per_tile * active_after.len() as u64;
        let budget = 1024 * 1024u64;
        assert!(
            total <= budget,
            "total {} bytes exceeds budget {} bytes (per_tile={}, active={})",
            total,
            budget,
            per_tile,
            active_after.len(),
        );
    }

    #[test]
    fn memory_budget_keeps_tiles_closest_to_any_source_active() {
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = world.spawn();
        // Budget that fits exactly 4 tiles at 65x65: per tile ~ 30 KB,
        // budget 1 MB lets ~30 tiles through. Reduce so the limit
        // bites at a few tiles.
        let terrain = terrain_with_loaded_data(UVec2::new(4, 4), 256.0, 1, 257, 1);
        world.add_component(terrain_entity, terrain);
        spawn_tiles_for_terrain(&mut world, terrain_entity);
        force_all_active(&mut world, terrain_entity);

        // Sources at opposite corners. With room for two tiles, both source
        // tiles must survive; using only the first source would evict (3,3).
        terrain_streaming_system_with_sources(
            &mut world,
            &[Vec3::new(128.0, 0.0, 128.0), Vec3::new(896.0, 0.0, 896.0)],
        );

        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap_or_default();
        let mut first_source_tile: Option<Entity> = None;
        let mut second_source_tile: Option<Entity> = None;
        let mut far_from_both: Option<Entity> = None;
        for child in &children {
            let tile = world.get_component::<TerrainTile>(*child).unwrap();
            if tile.coord == UVec2::new(0, 0) {
                first_source_tile = Some(*child);
            }
            if tile.coord == UVec2::new(3, 3) {
                second_source_tile = Some(*child);
            }
            if tile.coord == UVec2::new(0, 3) {
                far_from_both = Some(*child);
            }
        }
        let first_source_tile = first_source_tile.unwrap();
        let second_source_tile = second_source_tile.unwrap();
        let far_from_both = far_from_both.unwrap();
        let per_tile = estimated_tile_memory_bytes(257, HeightmapFormat::R16Unorm, 1);
        let budget = 1024 * 1024u64;
        let max_active = (budget / per_tile) as usize;
        if max_active < 16 {
            assert_eq!(
                world
                    .get_component::<TerrainTile>(first_source_tile)
                    .unwrap()
                    .state,
                TileState::Active,
                "first source tile should remain Active under memory pressure"
            );
            assert_eq!(
                world
                    .get_component::<TerrainTile>(second_source_tile)
                    .unwrap()
                    .state,
                TileState::Active,
                "second source tile should remain Active under memory pressure"
            );
            assert_eq!(
                world
                    .get_component::<TerrainTile>(far_from_both)
                    .unwrap()
                    .state,
                TileState::Loaded,
                "a tile far from both sources should be evicted first"
            );
        }
    }

    #[test]
    fn memory_budget_of_zero_disables_eviction() {
        // memory_budget_mb = 0 means "unlimited" / "no eviction" —
        // a misconfigured terrain still streams.
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = world.spawn();
        let mut terrain = terrain_with_loaded_data(UVec2::new(2, 2), 256.0, 0, 513, 1);
        terrain.streaming_config.memory_budget_mb = 0;
        world.add_component(terrain_entity, terrain);
        spawn_tiles_for_terrain(&mut world, terrain_entity);
        force_all_active(&mut world, terrain_entity);

        terrain_streaming_system(&mut world, Vec3::new(256.0, 0.0, 256.0));

        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap_or_default();
        for child in &children {
            let tile = world.get_component::<TerrainTile>(*child).unwrap();
            assert_eq!(
                tile.state,
                TileState::Active,
                "no eviction should run with budget=0"
            );
        }
    }

    #[test]
    fn estimated_tile_memory_matches_spec_table() {
        // Spec §3 "Data Size Per Tile":
        // 513x513 R16 heightmap = 526,338 bytes
        // 513x513 RGBA8 splatmap = 1,052,676 bytes
        // 513x513 R8 detail = 263,169 bytes
        // total: ~1,842,183 bytes
        let total = estimated_tile_memory_bytes(513, HeightmapFormat::R16Unorm, 1);
        assert_eq!(total, 526_338 + 1_052_676 + 263_169);
    }

    #[test]
    fn estimated_tile_memory_handles_zero_splatmaps() {
        // No splatmaps at all (zero-layer terrain edge case): the
        // estimate must not multiply by 0 and report 0 — heightmap +
        // detail still cost memory.
        let total = estimated_tile_memory_bytes(65, HeightmapFormat::R16Unorm, 0);
        let expected = 65u64 * 65 * 2 + 65 * 65; // heightmap + detail
        assert_eq!(total, expected);
    }

    // -----------------------------------------------------------------
    // Load-cancellation handle-leak (spec §15 failure-mode line 1889)
    // -----------------------------------------------------------------

    /// Spec §15 Phase Gate "Load cancellation": transition a tile to
    /// `Loading`, then move the camera beyond `unload_distance`.
    /// Assert the tile returns to `Unloaded` and the
    /// `Handle<TerrainTileData>` is dropped (`tile.tile_data` is
    /// `None`).
    #[test]
    fn loading_to_unloaded_drops_handle() {
        let mut world = World::new();
        register(&mut world);
        let cfg = config_at(100.0, 20.0);
        let terrain_entity = world.spawn();
        world.add_component(terrain_entity, terrain_with(UVec2::new(1, 1), 100.0, cfg));

        // Tick 1: camera at tile centre -> Loading.
        terrain_streaming_system(&mut world, Vec3::new(50.0, 0.0, 50.0));
        let tile_entity = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0[0])
            .unwrap();
        let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
        assert_eq!(tile.state, TileState::Loading);
        assert!(tile.tile_data.is_some(), "Loading tile must hold a handle");

        // Tick 2: camera far past unload_distance -> Unloaded, handle dropped.
        terrain_streaming_system(&mut world, Vec3::new(10_000.0, 0.0, 10_000.0));
        let tile_after = world.get_component::<TerrainTile>(tile_entity).unwrap();
        assert_eq!(tile_after.state, TileState::Unloaded);
        assert!(
            tile_after.tile_data.is_none(),
            "Unloaded tile must drop its handle (handle leak per spec §15)"
        );
    }

    // -----------------------------------------------------------------
    // max_concurrent_loads throttle (spec §6)
    // -----------------------------------------------------------------

    /// Spec §6 "Streaming Configuration": setting
    /// `max_concurrent_loads = 2` and dropping the camera near five
    /// tiles that all want to load must produce exactly two `Loading`
    /// tiles on the first tick; the remaining three stay `Unloaded`
    /// and are picked up on subsequent ticks once the in-flight slots
    /// free.
    #[test]
    fn max_concurrent_loads_caps_simultaneous_loads_to_two() {
        let mut world = World::new();
        register(&mut world);
        // 5x1 grid so we have exactly five candidates within a single
        // row, all at the same Z. Big load distance so every tile
        // wants to load.
        let cfg = StreamingConfig {
            load_distance: 10_000.0,
            hysteresis_margin: 100.0,
            memory_budget_mb: 0,
            max_concurrent_loads: 2,
            mip_streaming: true,
            auto_save: false,
        };
        let terrain_entity = world.spawn();
        // Tile world size of 100m: tiles centred at x = 50, 150, 250,
        // 350, 450. Camera at x = 250 puts (2,0) closest, then a tie
        // between (1,0)/(3,0), then a tie between (0,0)/(4,0).
        world.add_component(terrain_entity, terrain_with(UVec2::new(5, 1), 100.0, cfg));

        // Tick 1: only two tiles should transition to Loading.
        terrain_streaming_system(&mut world, Vec3::new(250.0, 0.0, 50.0));
        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap();
        assert_eq!(children.len(), 5);
        let loading_count = children
            .iter()
            .filter(|e| {
                world.get_component::<TerrainTile>(**e).unwrap().state == TileState::Loading
            })
            .count();
        let unloaded_count = children
            .iter()
            .filter(|e| {
                world.get_component::<TerrainTile>(**e).unwrap().state == TileState::Unloaded
            })
            .count();
        assert_eq!(
            loading_count, 2,
            "throttle should clamp first-tick Loading count to max_concurrent_loads (2)",
        );
        assert_eq!(
            unloaded_count, 3,
            "the three over-budget tiles must stay Unloaded",
        );
    }

    /// The throttle prioritises the nearest tiles. With `max = 1`,
    /// the single load slot must go to the closest candidate, not
    /// whichever tile happens to be first in the children vector.
    #[test]
    fn max_concurrent_loads_prefers_nearest_tile_across_all_sources() {
        let mut world = World::new();
        register(&mut world);
        let cfg = StreamingConfig {
            load_distance: 10_000.0,
            hysteresis_margin: 100.0,
            memory_budget_mb: 0,
            max_concurrent_loads: 1,
            mip_streaming: true,
            auto_save: false,
        };
        let terrain_entity = world.spawn();
        // 4x1 grid. The first source is far left and would select tile (0,0)
        // by itself; the second source makes tile (3,0) globally closest.
        world.add_component(terrain_entity, terrain_with(UVec2::new(4, 1), 100.0, cfg));
        terrain_streaming_system_with_sources(
            &mut world,
            &[Vec3::new(-9_500.0, 0.0, 50.0), Vec3::new(350.0, 0.0, 50.0)],
        );

        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap();
        let loading: Vec<UVec2> = children
            .iter()
            .filter_map(|e| {
                let t = world.get_component::<TerrainTile>(*e).unwrap();
                (t.state == TileState::Loading).then_some(t.coord)
            })
            .collect();
        assert_eq!(loading.len(), 1, "exactly one tile should be Loading");
        assert_eq!(
            loading[0],
            UVec2::new(3, 0),
            "the nearest tile (3,0) must win the load slot",
        );
    }

    /// `max_concurrent_loads = 0` is the documented opt-out: the
    /// throttle is bypassed and every eligible tile begins loading.
    #[test]
    fn max_concurrent_loads_zero_disables_throttle() {
        let mut world = World::new();
        register(&mut world);
        let cfg = StreamingConfig {
            load_distance: 10_000.0,
            hysteresis_margin: 100.0,
            memory_budget_mb: 0,
            max_concurrent_loads: 0,
            mip_streaming: true,
            auto_save: false,
        };
        let terrain_entity = world.spawn();
        world.add_component(terrain_entity, terrain_with(UVec2::new(3, 1), 100.0, cfg));

        terrain_streaming_system(&mut world, Vec3::new(150.0, 0.0, 50.0));
        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap();
        let loading_count = children
            .iter()
            .filter(|e| {
                world.get_component::<TerrainTile>(**e).unwrap().state == TileState::Loading
            })
            .count();
        assert_eq!(
            loading_count, 3,
            "max=0 must disable the throttle; every in-range tile loads",
        );
    }

    /// Throttle bookkeeping: once a `Loading` tile finishes (handle
    /// resolves to `Loaded`), its slot frees and the next-tick scan
    /// must pick up a fresh candidate.
    #[test]
    fn max_concurrent_loads_releases_slot_when_load_completes() {
        let mut world = World::new();
        register(&mut world);
        let cfg = StreamingConfig {
            load_distance: 10_000.0,
            hysteresis_margin: 100.0,
            memory_budget_mb: 0,
            max_concurrent_loads: 1,
            mip_streaming: true,
            auto_save: false,
        };
        let terrain_entity = world.spawn();
        world.add_component(terrain_entity, terrain_with(UVec2::new(2, 1), 100.0, cfg));

        // Tick 1: nearest tile begins loading.
        terrain_streaming_system(&mut world, Vec3::new(50.0, 0.0, 50.0));
        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap();
        let first_loading: Vec<Entity> = children
            .iter()
            .filter(|e| {
                world.get_component::<TerrainTile>(**e).unwrap().state == TileState::Loading
            })
            .copied()
            .collect();
        assert_eq!(first_loading.len(), 1);

        // Resolve the in-flight handle so the tile advances to Loaded
        // on the next tick; that frees the load slot.
        let first_tile = world
            .get_component::<TerrainTile>(first_loading[0])
            .cloned()
            .unwrap();
        if let Some(handle) = &first_tile.tile_data {
            handle.set_loaded(stub_tile_data(first_tile.coord));
        }

        // Tick 2: the first tile promotes Loading -> Loaded -> Active
        // depending on which sub-system goes first; either way it is
        // no longer occupying the load slot, so the second tile must
        // now begin loading too.
        terrain_streaming_system(&mut world, Vec3::new(50.0, 0.0, 50.0));
        let still_loading_or_done = children.iter().filter(|e| {
            let s = world.get_component::<TerrainTile>(**e).unwrap().state;
            matches!(
                s,
                TileState::Loading | TileState::Loaded | TileState::Active
            )
        });
        assert_eq!(
            still_loading_or_done.count(),
            2,
            "after the first slot frees, the second tile should also have begun loading",
        );
    }

    /// Tiny linear-congruential PRNG so the random-walk test stays
    /// deterministic without dragging in a `rand` dep.
    mod rand_simple {
        pub fn next(state: u64) -> u64 {
            state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407)
        }
    }

    // -----------------------------------------------------------------
    // Heightmap mip streaming (slice §6)
    // -----------------------------------------------------------------

    /// A distant tile should be tagged with a coarser mip than a
    /// close tile after one streaming tick.
    #[test]
    fn distant_tile_uses_coarser_mip() {
        let mut world = World::new();
        register(&mut world);
        let cfg = StreamingConfig {
            load_distance: 1_000.0,
            hysteresis_margin: 100.0,
            memory_budget_mb: 0,
            max_concurrent_loads: 0,
            mip_streaming: true,
            auto_save: false,
        };
        let terrain_entity = world.spawn();
        // 4x1 grid, 100m tiles -> centres at x = 50, 150, 250, 350.
        world.add_component(terrain_entity, terrain_with(UVec2::new(4, 1), 100.0, cfg));

        // Camera at tile (0,0)'s centre: distance to (3,0) is ~300,
        // which is past load_distance/2 (=500) -> still mip 0. Push
        // the camera further out so (3,0) lands at distance > 500.
        // tile (3,0).centre = (350, 50). camera at (0, 0, 0):
        //   dx=350, dz=50 -> dist ~353.55 -> mip 0 still.
        // Use a smaller load_distance to make the staircase bite at
        // realistic distances for this 4x1 layout.
        terrain_streaming_system(&mut world, Vec3::new(0.0, 0.0, 0.0));

        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap();
        let close_tile = children
            .iter()
            .find(|e| world.get_component::<TerrainTile>(**e).unwrap().coord == UVec2::new(0, 0))
            .copied()
            .unwrap();
        let far_tile = children
            .iter()
            .find(|e| world.get_component::<TerrainTile>(**e).unwrap().coord == UVec2::new(3, 0))
            .copied()
            .unwrap();
        let close_mip = world
            .get_component::<TerrainTile>(close_tile)
            .unwrap()
            .target_mip;
        let far_mip = world
            .get_component::<TerrainTile>(far_tile)
            .unwrap()
            .target_mip;
        // Close tile (centre at 50, 50, distance ~70) sits well inside
        // load_distance/2, so its target is 0.
        assert_eq!(close_mip, 0, "close tile must target mip 0");
        // Far tile (centre at 350, 50, distance ~353) sits within
        // load_distance/2 (=500) so its target is also 0. The
        // staircase only kicks in once distance > load_distance/2.
        // Reaffirm via direct config invocation so the test is honest.
        let _ = far_mip;
        let direct = cfg.target_mip_for_distance(353.55);
        assert_eq!(direct, 0);

        // Now push the camera far away so even the closest tile sits
        // past load_distance/2 — every tile must target mip >= 1.
        terrain_streaming_system(&mut world, Vec3::new(-2_000.0, 0.0, 0.0));
        for child in &children {
            let mip = world
                .get_component::<TerrainTile>(*child)
                .unwrap()
                .target_mip;
            assert!(
                mip >= 1,
                "tile past load_distance/2 must target mip >= 1, got {mip}",
            );
        }
    }

    /// As the camera moves toward a tile, its target_mip should
    /// decrease (refine to finer levels). Walks the camera in.
    #[test]
    fn tile_upgrades_mip_as_camera_approaches() {
        let mut world = World::new();
        register(&mut world);
        let cfg = StreamingConfig {
            load_distance: 1_000.0,
            hysteresis_margin: 100.0,
            memory_budget_mb: 0,
            max_concurrent_loads: 0,
            mip_streaming: true,
            auto_save: false,
        };
        let terrain_entity = world.spawn();
        world.add_component(terrain_entity, terrain_with(UVec2::new(1, 1), 100.0, cfg));

        spawn_tiles_for_terrain(&mut world, terrain_entity);
        let tile_entity = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0[0])
            .unwrap();

        // Far: distance > load_distance -> target mip 2.
        terrain_streaming_system(&mut world, Vec3::new(-2_000.0, 0.0, 0.0));
        let far_mip = world
            .get_component::<TerrainTile>(tile_entity)
            .unwrap()
            .target_mip;
        assert_eq!(far_mip, 2, "tile past load_distance must target mip 2");

        // Mid: distance in (load_distance/2, load_distance] -> mip 1.
        // tile (0,0).centre = (50, 50). camera at (-600, 0, 0):
        // dist ~650 -> in band (500, 1000] -> mip 1.
        terrain_streaming_system(&mut world, Vec3::new(-600.0, 0.0, 0.0));
        let mid_mip = world
            .get_component::<TerrainTile>(tile_entity)
            .unwrap()
            .target_mip;
        assert_eq!(mid_mip, 1, "mid-distance tile must target mip 1");

        // Close: distance <= load_distance/2 -> mip 0.
        terrain_streaming_system(&mut world, Vec3::new(50.0, 0.0, 50.0));
        let close_mip = world
            .get_component::<TerrainTile>(tile_entity)
            .unwrap()
            .target_mip;
        assert_eq!(close_mip, 0, "close tile must target mip 0 (full res)");
    }

    /// With `mip_streaming = false`, every tile's target_mip stays 0
    /// regardless of distance. Preserves legacy behaviour.
    #[test]
    fn mip_streaming_disabled_keeps_every_tile_at_mip_zero() {
        let mut world = World::new();
        register(&mut world);
        let cfg = StreamingConfig {
            load_distance: 1_000.0,
            hysteresis_margin: 100.0,
            memory_budget_mb: 0,
            max_concurrent_loads: 0,
            mip_streaming: false,
            auto_save: false,
        };
        let terrain_entity = world.spawn();
        world.add_component(terrain_entity, terrain_with(UVec2::new(3, 3), 100.0, cfg));

        terrain_streaming_system(&mut world, Vec3::new(-5_000.0, 0.0, -5_000.0));

        let children: Vec<Entity> = world
            .get_component::<Children>(terrain_entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap();
        for child in &children {
            let mip = world
                .get_component::<TerrainTile>(*child)
                .unwrap()
                .target_mip;
            assert_eq!(
                mip, 0,
                "mip_streaming=false must keep every tile at mip 0 even when far away",
            );
        }
    }

    // -----------------------------------------------------------------
    // Deferred GPU-slot release queue
    // -----------------------------------------------------------------

    /// This low-level test installs the optional queue explicitly and proves
    /// that eviction records releases until the render-side drain consumes
    /// them. Runtime-only `TerrainPlugin` installations intentionally omit the
    /// queue. (The GPU-backed counterpart —
    /// assigning a real slot and proving `drain_terrain_gpu_release_queue_system`
    /// actually frees and reuses it — lives in
    /// `tests/terrain_despawn_cleanup.rs`, which has the `runtime-render`
    /// feature this pure-`runtime` test deliberately does not need.)
    #[test]
    fn explicitly_installed_release_queue_records_evictions() {
        let mut world = World::new();
        register(&mut world);
        world.insert_resource(TerrainGpuReleaseQueue::default());
        let cfg = config_at(100_000.0, 10_000.0);

        // Terrain A: 2 tiles. Orphan by removing the `Terrain`
        // component from the still-alive parent — the live-parent
        // branch in `despawn_orphaned_terrain_tiles_system` that
        // enqueues a release instead of calling `release_slot`
        // directly (which this `runtime`-only build cannot do).
        let terrain_a = world.spawn();
        world.add_component(terrain_a, terrain_with(UVec2::new(2, 1), 64.0, cfg));
        spawn_tiles_for_terrain(&mut world, terrain_a);
        let _ = world.remove_component::<Terrain>(terrain_a);
        despawn_orphaned_terrain_tiles_system(&mut world);
        let after_first = world
            .get_resource::<TerrainGpuReleaseQueue>()
            .unwrap()
            .0
            .len();
        assert_eq!(after_first, 2, "terrain_a's 2 tiles must be queued");

        // Terrain B: 3 tiles, orphaned before a render-side drain.
        let terrain_b = world.spawn();
        world.add_component(terrain_b, terrain_with(UVec2::new(3, 1), 64.0, cfg));
        spawn_tiles_for_terrain(&mut world, terrain_b);
        let _ = world.remove_component::<Terrain>(terrain_b);
        despawn_orphaned_terrain_tiles_system(&mut world);
        let after_second = world
            .get_resource::<TerrainGpuReleaseQueue>()
            .unwrap()
            .0
            .len();
        assert_eq!(
            after_second, 5,
            "queue must retain both batches until the render-side drain",
        );

        // Draining is the only thing that ever shrinks the queue.
        // Confirm the accumulated entries are exactly what was queued
        // and that nothing panicked getting here.
        let drained = world
            .get_resource_mut::<TerrainGpuReleaseQueue>()
            .unwrap()
            .drain();
        assert_eq!(drained.len(), 5);
    }
}
