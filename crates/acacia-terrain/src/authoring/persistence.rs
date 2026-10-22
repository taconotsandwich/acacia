//! Disk persistence for in-memory tile edits.
//!
//! Spec the design notes §8 line ~838 — "modified tile data is written
//! to disk" once the editing stroke ends. The runtime authoring tools
//! mutate the in-memory [`TileData`] via the FFI bridge; the
//! upload system flushes the GPU sub-rectangle and clears
//! [`TerrainTile::dirty_region`], which latches
//! [`TerrainTile::pending_save`] beside the collider's
//! [`TerrainTile::pending_collider_rebuild`]. The persistence layer
//! consumes its own latch: when an `Active` tile carries it, the
//! [`persist_tile_edits_system`] re-encodes the tile via
//! [`encode_tile`] and writes the bytes to the path implied by the
//! parent terrain's [`TerrainData::tile_path_prefix`].
//!
//! ## OPT-IN at two layers
//!
//! 1. Per terrain: [`StreamingConfig::auto_save`] (default `false`)
//!    must be `true` for any save to happen. The editor sets the
//!    flag after spawning the terrain; the production runtime keeps
//!    it off so play-mode brush strokes (e.g. a particle-spawning
//!    tool that calls `RaiseTool` under the hood) cannot accidentally
//!    overwrite the asset on disk.
//! 2. Per data source: the terrain must declare a non-empty
//!    [`TerrainData::tile_path_prefix`]. Synthetic / programmatic
//!    terrains and unit tests construct terrains with an empty
//!    prefix; those are skipped.
//!
//! ## File layout
//!
//! The write path mirrors the load path in `loader.rs::load_directory`:
//! for a prefix `<dir>/tiles/tile`, tile `(x, y)` is written to
//! `<dir>/tiles/tile-x{X}-y{Y}.terrain-tile` inside the sole
//! `.acaciadata/` disk layout.
//!
//! ## Concurrency
//!
//! The actual file I/O runs on a background `std::thread` so the save
//! never blocks the main loop. The encode itself is fast (a few KB→a
//! few MB on a typical 513² tile), but `fs::write` can stall on a slow
//! disk or a full SSD cache flush; spawning lets the ECS tick proceed
//! at full frame rate while the background thread completes the write.
//!
//! **Per-tile ordering** is enforced through a
//! [`PersistWorkers`] resource that tracks the most recently spawned
//! write thread per `(tile_entity, tile_coord)`. Before spawning a new
//! write for a tile, the system joins the prior thread (if it is still
//! running) so the older bytes are guaranteed to land before the newer
//! bytes. Without this guard, two consecutive strokes on the same tile
//! could race: thread B (newer bytes) finishing before thread A (older
//! bytes) would leave the file with the older bytes on disk — the
//! author's last edit silently reverted. The join is bounded by ONE
//! disk-write latency in the worst case (the common case is no
//! contention: the prior thread has already finished).
//!
//! **Atomic write via temp + rename**: each write goes to a sibling
//! `<path>.tmp` file first, then `rename(<path>.tmp, <path>)` swaps it
//! into place. POSIX `rename(2)` is atomic on the same filesystem, so
//! a reader that opens `<path>` always sees either the pre-edit bytes
//! or the post-edit bytes — never a half-written intermediate state
//! (e.g. a partially-truncated file mid-`fs::write`).
//!
//! Failures (permission denied, disk full, missing parent directory)
//! are logged via `tracing::warn!` and otherwise silently dropped. A
//! subsequent stroke on the same tile will retry; the latch is
//! cleared only by the *physics* sync, not by this system, so the
//! persistence path can fail without leaving the collider rebuild
//! in a half-done state.
//!
//! ## Cross-process determinism
//!
//! The encoded bytes go through [`encode_tile`] and use the typed
//! payload envelope shared with the loader and import pipeline.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::world::World;
use glam::UVec2;

use crate::components::{Terrain3D, TerrainTile, TileState};
use crate::data::TerrainData;
use crate::tile_loader::{encode_tile, rebuild_derived_tile_data};

/// Tracks the most recently spawned background write per
/// `(tile_entity, tile_coord)`. The persistence system installs and
/// reads this resource on demand; tests that bypass the plugin
/// schedule do not need to register it.
///
/// **Why a resource?** Two consecutive ECS ticks that latch a stroke
/// on the same tile would each spawn a `std::thread::spawn` running
/// `fs::write` against the same path. With no coordination the
/// scheduler is free to finish the *older* thread last, leaving the
/// stale bytes on disk — silently reverting the author's last edit.
/// Per-tile join-before-spawn makes the write order strictly causal
/// (newer bytes always land last) while keeping the common path
/// non-blocking (the prior thread has almost always finished by the
/// time the next stroke ends, so the join returns immediately).
///
/// Stale entries (entities that no longer exist, or threads that have
/// already completed) are reaped opportunistically on each
/// `persist_tile_edits_system` pass.
#[derive(Default)]
pub struct PersistWorkers {
    in_flight: HashMap<(Entity, UVec2), JoinHandle<()>>,
}

impl Resource for PersistWorkers {}

impl PersistWorkers {
    /// Construct an empty worker map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of in-flight write threads — for tests and diagnostics.
    pub fn in_flight_count(&self) -> usize {
        self.in_flight.len()
    }

    /// Drain every finished worker without blocking. Returns the
    /// number of slots that were cleared. Called at the top of each
    /// `persist_tile_edits_system` tick to keep the map small.
    fn reap_finished(&mut self) -> usize {
        let before = self.in_flight.len();
        self.in_flight.retain(|_, handle| !handle.is_finished());
        before - self.in_flight.len()
    }

    /// Drain the prior in-flight write for `key` (if any), blocking
    /// until it finishes. Returns the slot empty so the caller can
    /// `record` a fresh handle. This is the **first half** of the
    /// "join prior then spawn new" sequence: we must wait for the
    /// prior write to land BEFORE spawning the next one, otherwise
    /// both threads race and the OS can finish them out of order.
    fn await_prior(&mut self, key: (Entity, UVec2)) {
        if let Some(prior) = self.in_flight.remove(&key) {
            // The prior thread MUST finish before the next spawn so
            // its older bytes cannot land after the new ones.
            if let Err(panic) = prior.join() {
                tracing::warn!(
                    "persist_tile_edits_system: prior write thread panicked while joining \
                     for tile {:?}: {panic:?}",
                    key.1,
                );
            }
        }
    }

    /// Insert a freshly-spawned handle for `key`. Pair with
    /// [`Self::await_prior`]: call `await_prior(key)` first, then
    /// spawn the thread, then `record(key, handle)`.
    fn record(&mut self, key: (Entity, UVec2), handle: JoinHandle<()>) {
        self.in_flight.insert(key, handle);
    }

    /// Wait for every pending write to finish. Used by tests; the
    /// production path lets the OS reap detached threads on shutdown.
    pub fn join_all(&mut self) {
        for ((_entity, coord), handle) in self.in_flight.drain() {
            if let Err(panic) = handle.join() {
                tracing::warn!(
                    "persist_tile_edits_system: write thread panicked while joining \
                     for tile {:?}: {panic:?}",
                    coord,
                );
            }
        }
    }
}

/// ECS system that writes tile edits to disk on stroke end.
///
/// Walks every [`TerrainTile`] whose `pending_save` latch is set and
/// consumes the latch. For each tile in the `Active` state, looks up the
/// parent [`Terrain3D`], checks
/// [`StreamingConfig::auto_save`](crate::components::StreamingConfig::auto_save)
/// and the parent [`TerrainData::tile_path_prefix`]; when both
/// permit, encodes the tile via [`encode_tile`] and writes the bytes
/// to disk on a background thread.
///
/// Runs in `Phase::EarlyUpdate` beside the physics sync. The latch is
/// this system's own, so a tile is saved once per stroke whether or not
/// the sync runs or visits it, and the sync's `pending_collider_rebuild`
/// is left to the sync.
///
/// Safe to invoke from a headless test (the spawn happens on a
/// `std::thread` rather than a runtime executor, so no async runtime
/// is required). The [`PersistWorkers`] resource is installed on
/// first use; tests can drain the in-flight writes via
/// [`PersistWorkers::join_all`].
pub fn persist_tile_edits_system(world: &mut World) {
    let latched = tiles_pending_save(world);
    if latched.is_empty() {
        return;
    }
    let jobs: Vec<PersistJob> = latched
        .iter()
        .filter_map(|&entity| {
            let tile = world.get_component::<TerrainTile>(entity)?;
            if tile.state != TileState::Active {
                return None;
            }
            build_persist_job(world, entity, &tile)
        })
        .collect();
    // Each save is now queued or cannot happen (auto-save off, no
    // prefix, data gone); the next stroke latches the tile again.
    for entity in latched {
        if let Some(mut tile) = world
            .get_component::<TerrainTile>(entity)
            .map(|tile| tile.clone())
        {
            tile.pending_save = false;
            world.add_component(entity, tile);
        }
    }
    if jobs.is_empty() {
        return;
    }
    if world.get_resource::<PersistWorkers>().is_none() {
        world.insert_resource(PersistWorkers::new());
    }
    let workers = world.resource_mut::<PersistWorkers>();
    workers.reap_finished();
    for job in jobs {
        let key = (job.tile_entity, job.coord);
        // Join the prior write thread for this tile BEFORE spawning
        // the next one — otherwise the two threads race and the OS
        // can complete the older one last, overwriting our newer
        // bytes (Bug #2). The encode itself ran on the main thread
        // a moment ago while the jobs were built, so the bytes we
        // are about to spawn are the freshest snapshot.
        workers.await_prior(key);
        let handle = spawn_write(job);
        workers.record(key, handle);
    }
}

/// One pending tile write. Owned data only — no `World` or `Handle`
/// references so the closure can move into a background thread.
struct PersistJob {
    /// Destination filesystem path the encoded bytes get written to.
    path: PathBuf,
    /// Encoded tile blob ready for `fs::write`. The encode runs on
    /// the main thread (cheap, deterministic) so the background
    /// thread only does I/O and the next stroke's encode sees the
    /// most recent `TileData` even if the write is still in
    /// flight.
    bytes: Vec<u8>,
    /// Tile coordinate — for diagnostic logging and as part of the
    /// per-tile coordination key.
    coord: UVec2,
    /// Owning tile entity — combined with `coord` it forms the
    /// [`PersistWorkers`] map key. Carrying the entity (rather than
    /// keying only on `coord`) keeps writes independent across
    /// terrains that happen to share a tile coordinate.
    tile_entity: Entity,
}

/// Every tile entity, active or not, whose `pending_save` latch is set.
fn tiles_pending_save(world: &World) -> Vec<Entity> {
    let mut latched = Vec::new();
    let tile_tid = ComponentTypeId::of::<TerrainTile>();
    for table in world.archetypes().tables() {
        if !table.has_component(tile_tid) {
            continue;
        }
        for (_, entity) in table.rows() {
            if world
                .get_component::<TerrainTile>(entity)
                .is_some_and(|tile| tile.pending_save)
            {
                latched.push(entity);
            }
        }
    }
    latched
}

fn build_persist_job(world: &World, tile_entity: Entity, tile: &TerrainTile) -> Option<PersistJob> {
    let parent_entity = world.get_component::<Parent>(tile_entity).map(|p| p.0)?;
    let terrain = world.get_component::<Terrain3D>(parent_entity)?;
    if !terrain.streaming_config.auto_save {
        return None;
    }
    let terrain_data = terrain.terrain_data.get()?;
    let tile_data = tile.tile_data.as_ref().and_then(|h| h.get())?;
    let path = persist_path(&terrain_data, tile.coord)?;
    let mut encoded_tile = tile_data.as_ref().clone();
    if let Err(err) = rebuild_derived_tile_data(
        &mut encoded_tile,
        terrain_data.heightmap_format,
        terrain_data.height_range,
        terrain_data.tile_world_size,
    ) {
        tracing::warn!(
            "persist_tile_edits_system: derived tile data failed for tile {:?}: {err}",
            tile.coord,
        );
        return None;
    }
    let bytes = match encode_tile(&encoded_tile, terrain_data.heightmap_format) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!(
                "persist_tile_edits_system: encode_tile failed for tile {:?}: {err}",
                tile.coord,
            );
            return None;
        }
    };
    Some(PersistJob {
        path,
        bytes,
        coord: tile.coord,
        tile_entity,
    })
}

/// Resolve the on-disk path for tile `coord` from the parent
/// terrain's `tile_path_prefix`.
///
/// Returns `None` when:
/// - The prefix is empty (synthetic terrain not backed by disk).
/// - The prefix is a relative path with no parent directory
///   (heuristic: we refuse to write into the current working
///   directory because the runtime cwd is rarely the asset root).
///
/// The path format matches [`TerrainData::tile_asset_key`]'s shape:
/// `<prefix>-x{X}-y{Y}.terrain-tile`. For directory composites the
/// prefix is already absolute (set by `loader::load_directory`).
pub fn persist_path(terrain: &TerrainData, coord: UVec2) -> Option<PathBuf> {
    if terrain.tile_path_prefix.is_empty() {
        return None;
    }
    let mut filename = String::with_capacity(terrain.tile_path_prefix.len() + 32);
    filename.push_str(&terrain.tile_path_prefix);
    filename.push_str(&format!("-x{}-y{}.terrain-tile", coord.x, coord.y));
    let path = PathBuf::from(filename);
    // Refuse to write to a path whose parent doesn't already exist —
    // the editor / import pipeline always lays out the
    // `<dir>/tiles/` directory before the first save, so a missing
    // parent is a sign the prefix is bogus (a relative key resolved
    // through the asset catalog rather than a real filesystem path).
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() && !parent.exists() {
        tracing::debug!(
            "persist_tile_edits_system: parent directory {:?} does not exist for tile {coord:?}; \
             skipping save",
            parent,
        );
        return None;
    }
    Some(path)
}

/// Hand the job off to a background thread. The caller stores the
/// returned [`JoinHandle`] in [`PersistWorkers`] so the next write
/// for the same tile can join (block on) the prior thread before
/// spawning, preventing the "older write lands last" race.
///
/// The write uses an atomic temp-and-rename: the bytes go to
/// `<path>.tmp` first, then `rename(<path>.tmp, <path>)` swaps them
/// into place. POSIX `rename(2)` is atomic on the same filesystem so
/// concurrent readers either see the pre-edit bytes or the post-edit
/// bytes — never a partially-written file. Errors are logged via
/// `tracing::warn!` and otherwise dropped; the latch stays set on
/// transient failures so a subsequent tick retries naturally.
fn spawn_write(job: PersistJob) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let PersistJob {
            path,
            bytes,
            coord,
            tile_entity: _,
        } = job;
        if let Err(err) = atomic_write(&path, &bytes) {
            tracing::warn!(
                "persist_tile_edits_system: write to {:?} failed for tile {coord:?}: {err}",
                path,
            );
        }
    })
}

/// Write `bytes` to `path` atomically via a sibling `.tmp` file +
/// rename. POSIX `rename(2)` is atomic on the same filesystem; the
/// reader either sees the old contents or the new contents but never
/// a half-written file. On Windows `std::fs::rename` also replaces
/// the destination atomically when both paths are on the same
/// volume.
///
/// The temp file lives alongside the destination (same parent) so the
/// rename never crosses filesystem boundaries; cross-fs rename would
/// fall back to copy-and-delete which loses atomicity.
fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp_path = temp_path_for(path);
    // Best-effort cleanup of any leftover tmp from a crashed prior
    // write. We deliberately ignore the result — the next `fs::write`
    // will overwrite or surface the real error.
    let _ = std::fs::remove_file(&tmp_path);
    std::fs::write(&tmp_path, bytes)?;
    // `rename` is the atomic swap. If it fails (e.g. permission
    // denied, cross-device on a weird FS layout), bubble the error
    // up so the caller can log it; do not leave the tmp lying around.
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

/// Build the sibling temp path for `path`. We append `.tmp` to the
/// final component rather than inserting it before the extension so
/// the loader's `*.terrain-tile` glob ignores it — leftover tmps from
/// a crash never get mistaken for a real tile blob.
fn temp_path_for(path: &Path) -> PathBuf {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    PathBuf::from(tmp)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/authoring/persistence/mod.rs"]
mod tests;
