//! Disk persistence for in-memory tile edits.
//!
//! Spec the design notes §8 line ~838 — "modified tile data is written
//! to disk" once the editing stroke ends. The runtime authoring tools
//! mutate the in-memory [`TerrainTileData`] via the FFI bridge; the
//! upload system flushes the GPU sub-rectangle and clears
//! [`TerrainTile::dirty_region`], which latches
//! [`TerrainTile::pending_collider_rebuild`]. The persistence layer
//! piggybacks on the *same* latch transition: when an `Active` tile
//! observes a non-empty `dirty_region` going to `None`, the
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
//! `<dir>/tiles/tile-x{X}-y{Y}.terrain-tile`. Both the single-file
//! `.terrain` and the directory composite `.acaciadata/` layouts
//! work — the `tile_path_prefix` already abstracts over the two.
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
//! The encoded bytes go through [`encode_tile`] without LZ4 wrapping.
//! The loader transparently consumes both wrapped and unwrapped tile
//! blobs (see `decompress_tile_if_wrapped`), so this matches the
//! authoring/import pipeline that emits uncompressed blobs by
//! default. Compression is a follow-up wired through a separate
//! `auto_save_compress` knob once the editor exposes the
//! configuration UI.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::world::World;
use glam::UVec2;

use crate::components::{Terrain, TerrainTile, TileState};
use crate::data::TerrainData;
use crate::tile_loader::encode_tile;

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
/// Walks every `Active` [`TerrainTile`] whose
/// `pending_collider_rebuild` latch is set. For each, looks up the
/// parent [`Terrain`], checks
/// [`StreamingConfig::auto_save`](crate::components::StreamingConfig::auto_save)
/// and the parent [`TerrainData::tile_path_prefix`]; when both
/// permit, encodes the tile via [`encode_tile`] and writes the bytes
/// to disk on a background thread.
///
/// Runs in `Phase::EarlyUpdate` alongside the physics sync (insertion
/// order is preserved by the schedule). The system does NOT clear the
/// latch — that's the physics sync's job. Both systems read the same
/// latch in the same phase; the order is irrelevant because they
/// touch disjoint state (this writes disk; the physics sync writes
/// components).
///
/// Safe to invoke from a headless test (the spawn happens on a
/// `std::thread` rather than a runtime executor, so no async runtime
/// is required). The [`PersistWorkers`] resource is installed on
/// first use; tests can drain the in-flight writes via
/// [`PersistWorkers::join_all`].
pub fn persist_tile_edits_system(world: &mut World) {
    let jobs = collect_persist_jobs(world);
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
        // a moment ago via `collect_persist_jobs`, so the bytes we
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
    /// most recent `TerrainTileData` even if the write is still in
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

fn collect_persist_jobs(world: &World) -> Vec<PersistJob> {
    let mut jobs = Vec::new();
    let tile_tid = ComponentTypeId::of::<TerrainTile>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(tile_tid) {
            continue;
        }
        for entity in table.entities() {
            let Some(tile) = world.get_component::<TerrainTile>(*entity) else {
                continue;
            };
            if tile.state != TileState::Active {
                continue;
            }
            if !tile.pending_collider_rebuild {
                continue;
            }
            if let Some(job) = build_persist_job(world, *entity, tile) {
                jobs.push(job);
            }
        }
    }
    jobs
}

fn build_persist_job(world: &World, tile_entity: Entity, tile: &TerrainTile) -> Option<PersistJob> {
    let parent_entity = world.get_component::<Parent>(tile_entity).map(|p| p.0)?;
    let terrain = world.get_component::<Terrain>(parent_entity)?;
    if !terrain.streaming_config.auto_save {
        return None;
    }
    let terrain_data = terrain.terrain_data.get()?;
    let tile_data = tile.tile_data.as_ref().and_then(|h| h.get())?;
    let path = persist_path(&terrain_data, tile.coord)?;
    let bytes = match encode_tile(&tile_data, terrain_data.heightmap_format) {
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
/// prefix is already absolute (set by `loader::load_directory`); for
/// single-file `.terrain` assets it is whatever the author wrote in
/// the TOML (must be a real filesystem path for the save to happen).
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
mod tests {
    use super::*;
    use crate::components::StreamingConfig;
    use crate::data::{HeightmapFormat, TerrainTileData};
    use crate::hole_mask::HoleMask;
    use crate::tile_loader::decode_tile;
    use acacia_core::AssetId;
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_loader::Handle;

    fn register(world: &mut World) {
        world.register_component::<Terrain>("Terrain");
        world.register_component::<TerrainTile>("TerrainTile");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
    }

    fn small_terrain_data(prefix: String) -> TerrainData {
        TerrainData {
            grid_size: UVec2::new(2, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: 4,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: 4,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: prefix,
        }
    }

    fn small_tile(coord: UVec2, fill: u16) -> TerrainTileData {
        let resolution: u32 = 4;
        let mut heightmap = Vec::with_capacity((resolution * resolution) as usize * 2);
        for _ in 0..(resolution * resolution) {
            heightmap.extend_from_slice(&fill.to_le_bytes());
        }
        TerrainTileData {
            coord,
            heightmap,
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            // `encode_tile` checks `detail_density.len() == res*res`.
            // Build a matching-length zero buffer so the encode
            // succeeds — synthesised tiles in the runtime always have
            // a populated density buffer; the empty `Vec::new()` is
            // an artefact of incomplete test fixtures elsewhere.
            detail_density: vec![0u8; (resolution * resolution) as usize],
            normal_map: Vec::new(),
        }
    }

    fn spawn_active_tile(
        world: &mut World,
        parent: Entity,
        coord: UVec2,
        tile_data: TerrainTileData,
        latched: bool,
    ) -> Entity {
        let child = world.spawn();
        let handle = Handle::<TerrainTileData>::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(tile_data);
        world.add_component(
            child,
            TerrainTile {
                coord,
                state: TileState::Active,
                tile_data: Some(handle),
                dirty_region: None,
                pending_collider_rebuild: latched,
                target_mip: 0,
                scripted: false,
            },
        );
        world.add_component(child, Parent(parent));
        child
    }

    fn spawn_terrain(world: &mut World, prefix: String, auto_save: bool) -> Entity {
        let entity = world.spawn();
        let data_handle = Handle::<TerrainData>::new(AssetId::new());
        data_handle.set_loading();
        data_handle.set_loaded(small_terrain_data(prefix));
        let config = StreamingConfig {
            auto_save,
            ..StreamingConfig::default()
        };
        world.add_component(
            entity,
            Terrain {
                terrain_data: data_handle,
                grid_size: UVec2::new(2, 1),
                tile_world_size: 64.0,
                world_origin_xz: glam::Vec2::ZERO,
                streaming_config: config,
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );
        entity
    }

    /// Wait for at most `timeout_ms` for `path` to exist on disk.
    /// Used by tests that observe a fire-and-forget background write.
    fn wait_for_path(path: &Path, timeout_ms: u64) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
        loop {
            if path.exists() {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Drain every in-flight background write so the test can read
    /// the final disk state without sleeping. No-op when the
    /// `PersistWorkers` resource has not been installed yet (no
    /// stroke ever fired).
    fn join_all_writes(world: &mut World) {
        if let Some(workers) = world.get_resource_mut::<PersistWorkers>() {
            workers.join_all();
        }
    }

    #[test]
    fn persist_path_returns_none_for_empty_prefix() {
        let terrain = small_terrain_data(String::new());
        assert!(persist_path(&terrain, UVec2::new(2, 3)).is_none());
    }

    #[test]
    fn persist_path_returns_none_when_parent_missing() {
        let terrain = small_terrain_data("/definitely/does/not/exist/abc-123-xyz/tile".to_string());
        // Parent path does not exist on disk — refuse to save.
        assert!(persist_path(&terrain, UVec2::new(0, 0)).is_none());
    }

    #[test]
    fn persist_path_formats_x_y_suffix() {
        let dir = tempfile::tempdir().expect("tempdir");
        let prefix = dir.path().join("tile").to_string_lossy().into_owned();
        let terrain = small_terrain_data(prefix.clone());
        let path = persist_path(&terrain, UVec2::new(2, 3)).expect("save path");
        assert!(path.to_string_lossy().ends_with("tile-x2-y3.terrain-tile"));
    }

    #[test]
    fn auto_save_off_skips_persist_even_with_dirty_tile() {
        let dir = tempfile::tempdir().expect("tempdir");
        let prefix = dir.path().join("tile").to_string_lossy().into_owned();
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ false);
        spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(0, 0),
            small_tile(UVec2::new(0, 0), u16::MAX / 2),
            /* latched */ true,
        );

        persist_tile_edits_system(&mut world);
        // Even after a brief wait there should be no file — the
        // system bailed before spawning the write.
        let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
        assert!(
            !wait_for_path(&path, 100),
            "auto_save = false should not touch disk",
        );
    }

    #[test]
    fn unlatched_tile_is_not_persisted() {
        let dir = tempfile::tempdir().expect("tempdir");
        let prefix = dir.path().join("tile").to_string_lossy().into_owned();
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
        spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(0, 0),
            small_tile(UVec2::new(0, 0), u16::MAX / 2),
            /* latched */ false,
        );

        persist_tile_edits_system(&mut world);
        let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
        assert!(
            !wait_for_path(&path, 100),
            "a tile without pending_collider_rebuild should not be saved",
        );
    }

    #[test]
    fn latched_tile_with_auto_save_writes_to_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        let prefix = dir.path().join("tile").to_string_lossy().into_owned();
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
        let original = small_tile(UVec2::new(0, 0), u16::MAX / 2);
        spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(0, 0),
            original.clone(),
            /* latched */ true,
        );

        persist_tile_edits_system(&mut world);

        let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
        assert!(
            wait_for_path(&path, 2_000),
            "expected {path:?} to be created by the background write",
        );
        let bytes = std::fs::read(&path).expect("read back");
        let decoded = decode_tile(&bytes).expect("decode round-trip");
        assert_eq!(
            decoded, original,
            "round-trip through encode_tile/decode_tile must be lossless",
        );
    }

    /// A second stroke writes the post-edit data, not a stale snapshot.
    #[test]
    fn second_stroke_overwrites_first_save() {
        let dir = tempfile::tempdir().expect("tempdir");
        let prefix = dir.path().join("tile").to_string_lossy().into_owned();
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
        let first = small_tile(UVec2::new(0, 0), u16::MAX / 4);
        let tile_entity = spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(0, 0),
            first.clone(),
            /* latched */ true,
        );

        persist_tile_edits_system(&mut world);
        let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
        assert!(wait_for_path(&path, 2_000));
        let first_bytes = std::fs::read(&path).expect("first read");

        // Mutate: a fresh stroke replaces the handle's data and
        // re-latches the tile. Simulates what
        // upload_active_tiles_system does after a second edit.
        let tile = world
            .get_component::<TerrainTile>(tile_entity)
            .cloned()
            .unwrap();
        let handle = tile.tile_data.as_ref().unwrap();
        let second = small_tile(UVec2::new(0, 0), u16::MAX);
        handle.reload_with(second.clone());
        let mut tile = world
            .get_component::<TerrainTile>(tile_entity)
            .cloned()
            .unwrap();
        tile.pending_collider_rebuild = true;
        world.add_component(tile_entity, tile);

        persist_tile_edits_system(&mut world);
        // Give the second write enough time to land — file size /
        // contents should match `second`.
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(2_000);
        loop {
            if let Ok(bytes) = std::fs::read(&path) {
                if bytes != first_bytes {
                    let decoded = decode_tile(&bytes).expect("decode");
                    assert_eq!(decoded, second);
                    return;
                }
            }
            if std::time::Instant::now() >= deadline {
                panic!("second write did not land within 2 s");
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Multi-tile stroke: every dirty tile lands on disk independently.
    #[test]
    fn multiple_latched_tiles_all_written() {
        let dir = tempfile::tempdir().expect("tempdir");
        let prefix = dir.path().join("tile").to_string_lossy().into_owned();
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
        let tile_a = small_tile(UVec2::new(0, 0), u16::MAX / 4);
        let tile_b = small_tile(UVec2::new(1, 0), u16::MAX / 2);
        spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(0, 0),
            tile_a.clone(),
            /* latched */ true,
        );
        spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(1, 0),
            tile_b.clone(),
            /* latched */ true,
        );

        persist_tile_edits_system(&mut world);

        for (coord, expected) in [(UVec2::new(0, 0), &tile_a), (UVec2::new(1, 0), &tile_b)] {
            let path = PathBuf::from(format!("{prefix}-x{}-y{}.terrain-tile", coord.x, coord.y));
            assert!(
                wait_for_path(&path, 2_000),
                "expected {path:?} for tile {coord:?}",
            );
            let bytes = std::fs::read(&path).expect("read");
            let decoded = decode_tile(&bytes).expect("decode");
            assert_eq!(&decoded, expected);
        }
    }

    /// An empty `tile_path_prefix` (synthetic terrain) skips the save
    /// even with `auto_save = true` — opt-in at the data level.
    #[test]
    fn empty_prefix_skips_persist_even_with_auto_save() {
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = spawn_terrain(&mut world, String::new(), /* auto_save */ true);
        spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(0, 0),
            small_tile(UVec2::new(0, 0), u16::MAX / 2),
            /* latched */ true,
        );

        // Nothing to assert against the filesystem (there's no path),
        // but the system must not panic and must not spawn any
        // background thread doing harmful work.
        persist_tile_edits_system(&mut world);
    }

    // -----------------------------------------------------------------
    // Bug #2 regression: write-race serialisation + atomic write
    // -----------------------------------------------------------------
    //
    // Two consecutive ECS ticks that latch a stroke on the same tile
    // each spawned `std::thread::spawn` running `fs::write`. With no
    // coordination the scheduler is free to finish the *older* thread
    // last — the file on disk then carries the stale bytes,
    // silently reverting the author's most recent edit. The fix is
    // [`PersistWorkers`]: a resource that joins the prior write
    // thread for each `(entity, coord)` before spawning a new one,
    // so the on-disk bytes are guaranteed to reflect the order in
    // which the strokes were emitted.

    /// Five rapid consecutive strokes on the same tile must leave
    /// the on-disk bytes equal to the LAST stroke's encoded payload.
    /// Without the per-tile join the test was flaky / could fail
    /// when the older write finished after the newer one.
    #[test]
    fn five_consecutive_strokes_leave_last_stroke_on_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        let prefix = dir.path().join("tile").to_string_lossy().into_owned();
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);

        // Initial tile state — value gets overwritten 5 times below.
        let initial = small_tile(UVec2::new(0, 0), 0);
        let tile_entity = spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(0, 0),
            initial,
            /* latched */ true,
        );

        // Five strokes, each with a distinct fill value. The LAST one
        // is what should end up on disk after all background writes
        // settle.
        let mut last_data = small_tile(UVec2::new(0, 0), 0);
        for i in 1..=5u16 {
            let stroke = small_tile(UVec2::new(0, 0), (u16::MAX / 6) * i);
            let tile = world
                .get_component::<TerrainTile>(tile_entity)
                .cloned()
                .unwrap();
            let handle = tile.tile_data.as_ref().unwrap();
            handle.reload_with(stroke.clone());
            let mut tile = world
                .get_component::<TerrainTile>(tile_entity)
                .cloned()
                .unwrap();
            tile.pending_collider_rebuild = true;
            world.add_component(tile_entity, tile);
            persist_tile_edits_system(&mut world);
            last_data = stroke;
        }
        // Wait for every queued background write to finish before
        // asserting — without this drain, the read could race the
        // last write thread.
        join_all_writes(&mut world);

        let path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
        let bytes = std::fs::read(&path).expect("expected final file on disk");
        let decoded = decode_tile(&bytes).expect("decode last-stroke bytes");
        assert_eq!(
            decoded, last_data,
            "after 5 quick strokes the on-disk bytes must match the LAST stroke — \
             otherwise an older write thread overwrote a newer one (Bug #2)",
        );
    }

    /// `PersistWorkers` reaps already-finished writes on each tick so
    /// the map does not grow unbounded across long editing sessions.
    /// We drain explicitly to remove the timing dependency.
    #[test]
    fn persist_workers_drain_finished_handles() {
        let dir = tempfile::tempdir().expect("tempdir");
        let prefix = dir.path().join("tile").to_string_lossy().into_owned();
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
        spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(0, 0),
            small_tile(UVec2::new(0, 0), u16::MAX / 2),
            /* latched */ true,
        );

        persist_tile_edits_system(&mut world);
        join_all_writes(&mut world);

        // After the explicit drain the in-flight count is zero —
        // every spawned write was awaited.
        let workers = world.get_resource::<PersistWorkers>().expect("workers");
        assert_eq!(workers.in_flight_count(), 0);
    }

    /// Atomic-write smoke test: a single write lands the EXACT
    /// encoded bytes (no truncation, no leftover `.tmp` file). The
    /// rename + cleanup logic is exercised end-to-end via the public
    /// system path.
    #[test]
    fn atomic_write_leaves_no_leftover_tmp_and_full_payload() {
        let dir = tempfile::tempdir().expect("tempdir");
        let prefix = dir.path().join("tile").to_string_lossy().into_owned();
        let mut world = World::new();
        register(&mut world);
        let terrain_entity = spawn_terrain(&mut world, prefix.clone(), /* auto_save */ true);
        let original = small_tile(UVec2::new(0, 0), u16::MAX / 3);
        spawn_active_tile(
            &mut world,
            terrain_entity,
            UVec2::new(0, 0),
            original.clone(),
            /* latched */ true,
        );

        persist_tile_edits_system(&mut world);
        join_all_writes(&mut world);

        let final_path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile"));
        let tmp_path = PathBuf::from(format!("{prefix}-x0-y0.terrain-tile.tmp"));

        // The final path must exist and decode losslessly.
        let bytes = std::fs::read(&final_path).expect("final file");
        let decoded = decode_tile(&bytes).expect("decode");
        assert_eq!(decoded, original);

        // The `.tmp` sibling must NOT exist — `atomic_write` either
        // succeeded (rename consumed the tmp) or failed and cleaned
        // up the tmp explicitly.
        assert!(
            !tmp_path.exists(),
            "leftover .tmp file present at {tmp_path:?} after successful write",
        );
    }
}
