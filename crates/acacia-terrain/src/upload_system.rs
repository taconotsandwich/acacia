//! ECS system that uploads `Active` tile bytes into the per-terrain
//! [`TerrainGpuStorage`] texture array slots.
//!
//! The render feature reads
//! `(slot in heightmap array, slot in splatmap array)` for every
//! visible tile. This system fills those slots:
//!
//! 1. Walk every `Active` tile entity whose
//!    [`TerrainTile::tile_data`] handle is loaded.
//! 2. Look up the parent terrain's [`TerrainGpuStorage`]; skip when
//!    it has not been built yet (the allocation system runs first).
//! 3. Reserve a slot for the tile via
//!    [`TerrainGpuStorage::assign_slot`]; reuse if one is already
//!    assigned.
//! 4. Upload heightmap + splatmap bytes via the queue. If the tile
//!    has a `dirty_region` from an authoring stroke, the upload is
//!    a partial `write_texture` over just that rectangle; otherwise
//!    the full tile uploads on the slot's first frame.
//! 5. Clear the tile's `dirty_region` on success.
//!
//! `Active -> Loaded` or `Active -> Unloaded` transitions release
//! the slot so subsequent activations of a different tile can
//! reuse it. The system batches the release pass at the end so the
//! slot bookkeeping is consistent with the texture-array state.

use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::world::World;
use acacia_gpu::GpuDevice;
use glam::UVec2;

use crate::components::{Terrain3D, TerrainTile, TexelRect, TileState};
use crate::data::TerrainTileData;
use crate::gpu_storage::TerrainGpuStorage;
use crate::upload::{
    SPLATMAP_CHUNKS_PER_TILE, upload_tile_heightmap_mip, upload_tile_heightmap_rect, upload_tile_normal_map,
    upload_tile_splatmap_chunk, upload_tile_splatmap_chunk_rect,
};

/// ECS system that brings tile texture-array slots in sync with
/// the [`TileState`] machine.
///
/// Runs in `Phase::PreRender` after the streaming system has
/// transitioned tiles and [`crate::gpu_storage::allocate_terrain_gpu_storage_system`]
/// has built the storage. No-op without a [`GpuDevice`].
pub fn upload_active_tiles_system(world: &mut World) {
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    let mut plan = build_upload_plan(world);
    if plan.is_empty() {
        return;
    }
    apply_upload_plan(world, &mut plan);
}

#[derive(Debug, Default)]
struct UploadPlan {
    /// (terrain_entity, tile_entity, tile_coord, dirty_region)
    /// tuples for tiles that need a partial or full upload.
    uploads: Vec<UploadJob>,
    /// (terrain_entity, tile_coord) pairs for tiles whose slot
    /// should be released because they are no longer Active.
    releases: Vec<(Entity, UVec2)>,
}

impl UploadPlan {
    fn is_empty(&self) -> bool {
        self.uploads.is_empty() && self.releases.is_empty()
    }
}

#[derive(Debug)]
struct UploadJob {
    terrain_entity: Entity,
    tile_entity: Entity,
    coord: UVec2,
    slot: u32,
    new_slot: bool,
    tile_reloaded: bool,
    tile_data_arc: Arc<TerrainTileData>,
    dirty_region: Option<TexelRect>,
    heightmap: Vec<u8>,
    /// Complete precomputed mip chain. `heightmap_mips[i]` is mip
    /// level `i + 1`.
    heightmap_mips: Vec<Vec<u8>>,
    /// Mip level the streaming system wants uploaded for this tile.
    /// Clamped at apply-time against the asset's mip availability and
    /// the GPU allocation's `heightmap_mip_count`.
    target_mip: u32,
    splatmaps: Vec<Vec<u8>>,
    /// Packed per-vertex hole bits from `TerrainTileData::hole_mask`.
    /// Cloned out during planning so the apply pass does not need to
    /// re-borrow the tile asset while holding mutable GPU storage.
    hole_bits: Vec<u32>,
    /// Required precomputed RGBA8 normal map. The apply pass writes it into the
    /// `terrain_normal` texture array slot the first time the slot
    /// activates and skips re-issuing the upload on subsequent ticks
    /// (the per-slot bit in `TerrainGpuStorage::normal_map_slots`
    /// tracks this).
    normal_map: Vec<u8>,
}

fn build_upload_plan(world: &mut World) -> UploadPlan {
    let mut plan = UploadPlan::default();
    let tile_tid = ComponentTypeId::of::<TerrainTile>();

    // Collect (tile_entity, parent_entity, tile_clone) pairs.
    let mut tile_entries: Vec<(Entity, Entity, TerrainTile)> = Vec::new();
    for table in world.archetypes().tables() {
        if !table.has_component(tile_tid) {
            continue;
        }
        for (_, entity) in table.rows() {
            let Some(tile) = world.get_component::<TerrainTile>(entity).map(|tile| tile.clone()) else {
                continue;
            };
            let Some(parent) = world.get_component::<Parent>(entity) else {
                continue;
            };
            tile_entries.push((entity, parent.0, tile));
        }
    }

    for (tile_entity, terrain_entity, tile) in tile_entries {
        match tile.state {
            TileState::Active => {
                schedule_upload(world, &mut plan, terrain_entity, tile_entity, &tile);
            }
            TileState::Loaded | TileState::Loading | TileState::Unloaded => {
                // Tile is no longer eligible to occupy a GPU slot —
                // schedule a release if it still has one.
                if let Some(storage) = world.get_component::<TerrainGpuStorage>(terrain_entity)
                    && storage.slot_for(tile.coord).is_some()
                {
                    plan.releases.push((terrain_entity, tile.coord));
                }
            }
        }
    }

    plan
}

fn schedule_upload(
    world: &mut World,
    plan: &mut UploadPlan,
    terrain_entity: Entity,
    tile_entity: Entity,
    tile: &TerrainTile,
) {
    let Some(terrain_data) = world
        .get_component::<Terrain3D>(terrain_entity)
        .and_then(|terrain| terrain.terrain_data.get())
    else {
        return;
    };
    let Some(tile_data_handle) = tile.tile_data.as_ref() else {
        return;
    };
    let Some(tile_data) = tile_data_handle.get() else {
        return;
    };
    let Some(storage) = world.get_component::<TerrainGpuStorage>(terrain_entity) else {
        // Allocation system hasn't run; defer.
        return;
    };
    if !storage.is_allocated() {
        return;
    }

    // Decide whether to upload at all this frame. Four independent
    // reasons trigger a write:
    // - No slot yet: first-time upload (full tile, target mip).
    // - `dirty_region.is_some()`: authoring sub-rect upload.
    // - The streaming system's target mip changed: refine/coarsen.
    // - The tile's `Arc<TerrainTileData>` reloaded in place: full re-upload.
    let existing_slot = storage.slot_for(tile.coord);
    let dirty = tile.dirty_region;
    let tile_reloaded = existing_slot.is_some_and(|s| !storage.uploaded_tile_data_matches(s, &tile_data));
    let already_uploaded_mip = existing_slot.and_then(|s| storage.uploaded_heightmap_mip(s));
    let max_gpu_mip = storage
        .textures()
        .map_or(0, |textures| textures.heightmap_mip_count.saturating_sub(1));
    let max_asset_mip = tile_data.heightmap_mips.len() as u32;
    let desired_mip = tile.target_mip.min(max_gpu_mip).min(max_asset_mip);
    let mip_needs_refresh = match (existing_slot, already_uploaded_mip) {
        (None, _) => true,
        (Some(_), None) => true,
        (Some(_), Some(uploaded)) => uploaded != desired_mip,
    };
    let needs_upload = existing_slot.is_none() || dirty.is_some() || mip_needs_refresh || tile_reloaded;
    if !needs_upload {
        return;
    }
    drop(storage);

    let (upload_tile, uploaded_arc) = if dirty.is_some() {
        let mut refreshed = tile_data.as_ref().clone();
        if let Err(err) = crate::tile_loader::derived::rebuild_derived_tile_data(
            &mut refreshed,
            terrain_data.heightmap_format,
            terrain_data.height_range,
            terrain_data.tile_world_size,
        ) {
            tracing::warn!(
                "upload_active_tiles_system: derived data failed for tile {:?}: {err}",
                tile.coord,
            );
            return;
        }
        if !acacia_loader::engine::handle_reload_with(tile_data_handle, refreshed.clone()) {
            tracing::warn!(
                "upload_active_tiles_system: could not publish derived data for tile {:?}",
                tile.coord,
            );
            return;
        }
        let published_arc = tile_data_handle.get().unwrap_or_else(|| Arc::new(refreshed.clone()));
        (refreshed, published_arc)
    } else {
        (tile_data.as_ref().clone(), Arc::clone(&tile_data))
    };
    if let Err(err) =
        crate::tile_loader::derived::validate_derived_tile_data(&upload_tile, terrain_data.heightmap_format)
    {
        tracing::warn!(
            "upload_active_tiles_system: invalid derived data for tile {:?}: {err}",
            tile.coord,
        );
        return;
    }

    // Reserve the actual slot before cloning upload payloads. The
    // upload pass writes into this same slot, and the render path
    // reads it through `slot_for`.
    let (slot, new_slot) = match existing_slot {
        Some(s) => (s, false),
        None => {
            let Some(mut storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) else {
                return;
            };
            match storage.assign_slot(tile.coord) {
                Ok(s) => (s, true),
                Err(err) => {
                    tracing::warn!(
                        "upload_active_tiles_system: could not reserve slot for terrain {terrain_entity:?} \
                         tile {coord:?}: {err}; deferring",
                        coord = tile.coord,
                    );
                    return;
                }
            }
        }
    };
    plan.uploads.push(UploadJob {
        terrain_entity,
        tile_entity,
        coord: tile.coord,
        slot,
        new_slot,
        tile_reloaded,
        tile_data_arc: uploaded_arc,
        dirty_region: dirty,
        heightmap: upload_tile.heightmap,
        heightmap_mips: upload_tile.heightmap_mips,
        target_mip: tile.target_mip,
        splatmaps: upload_tile.splatmaps,
        hole_bits: upload_tile.hole_mask.bits().to_vec(),
        normal_map: upload_tile.normal_map,
    });
}

fn apply_upload_plan(world: &mut World, plan: &mut UploadPlan) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };

    // Lazy-allocate the hole-mask buffer on every terrain that has
    // pending uploads. Done up front so the per-tile loop can write
    // hole bits with confidence the buffer exists; idempotent if the
    // buffer is already allocated and the shape matches.
    let mut terrains_with_uploads: std::collections::HashSet<Entity> = std::collections::HashSet::new();
    for job in &plan.uploads {
        terrains_with_uploads.insert(job.terrain_entity);
    }
    for terrain_entity in &terrains_with_uploads {
        if let Some(mut storage) = world.get_component_mut::<TerrainGpuStorage>(*terrain_entity)
            && let Err(error) = storage.ensure_hole_mask_buffer(&gpu)
        {
            tracing::warn!(%error, "failed to allocate terrain hole-mask buffer");
        }
    }

    // Collected `(terrain_entity, slot, effective_mip)` so the
    // post-pass can record which mip we actually wrote per slot.
    // Bridges the immutable-borrow upload loop with the mutable
    // bookkeeping loop further down.
    let mut mip_writes: Vec<(Entity, u32, u32)> = Vec::new();
    let mut tile_data_writes: Vec<(Entity, u32, Arc<TerrainTileData>)> = Vec::new();
    // Same idea, but for normal-map uploads. Records the
    // `(terrain_entity, slot)` pair for every job that successfully
    // wrote a normal-map payload so the post-pass can flip the storage's
    // per-slot bit (drives `frame.use_precomputed_normals`).
    let mut normal_map_writes: Vec<(Entity, u32)> = Vec::new();
    // Tile uploads that completed all critical texture writes. Only
    // these clear `dirty_region`; failed writes must retry next tick.
    let mut successful_tile_uploads: Vec<Entity> = Vec::new();
    // If the scheduler had to reserve a new slot for a job that then
    // failed, drop the mapping before rebuilding the GPU slot map so
    // render never sees an uninitialized tile slot.
    let mut failed_new_slots: Vec<(Entity, UVec2)> = Vec::new();

    // Run the uploads (immutable borrow of GpuStorage).
    for job in &plan.uploads {
        let Some(storage) = world.get_component::<TerrainGpuStorage>(job.terrain_entity) else {
            if job.new_slot {
                failed_new_slots.push((job.terrain_entity, job.coord));
            }
            continue;
        };
        let Some(textures) = storage.textures() else {
            if job.new_slot {
                failed_new_slots.push((job.terrain_entity, job.coord));
            }
            continue;
        };
        // Heightmap upload. Three paths:
        // - `dirty_region.is_some()`: authoring stroke → partial mip-0
        //   write (mip refinement is camera-driven so it always covers
        //   the whole tile; the partial rect path stays mip-0 only).
        // - Otherwise: figure out the highest mip we should upload
        //   (`effective_mip`) — clamped against the GPU mip allocation
        //   and the asset's actual mip availability.
        // - Mip zero uploads the base bytes via the mip-aware helper.
        let max_gpu_mip = textures.heightmap_mip_count.saturating_sub(1);
        let max_asset_mip = job.heightmap_mips.len() as u32;
        let effective_mip = job.target_mip.min(max_gpu_mip).min(max_asset_mip);
        let heightmap_bytes = if effective_mip == 0 {
            &job.heightmap[..]
        } else {
            // mip 1 lives at index 0 of heightmap_mips, etc.
            &job.heightmap_mips[(effective_mip - 1) as usize][..]
        };
        let use_partial_heightmap_rect =
            !job.tile_reloaded && effective_mip == 0 && storage.uploaded_heightmap_mip(job.slot) == Some(0);
        let result = if let Some(rect) = job.dirty_region
            && use_partial_heightmap_rect
        {
            // Authoring path: rect uploads write mip 0 in place when mip 0 is
            // already resident; otherwise upload the full active mip so the
            // shader never samples uninitialized texels.
            upload_tile_heightmap_rect(&gpu, textures, job.slot, rect, &job.heightmap)
        } else {
            upload_tile_heightmap_mip(&gpu, textures, job.slot, effective_mip, heightmap_bytes)
        };
        if let Err(err) = result {
            tracing::warn!(
                "upload_active_tiles_system: heightmap upload failed for tile {:?} (mip {}): {err}",
                job.coord,
                effective_mip,
            );
            if job.new_slot {
                failed_new_slots.push((job.terrain_entity, job.coord));
            }
            continue;
        }
        let mut critical_upload_failed = false;
        // Splatmap upload. Up to 4 chunks per tile (16 layers
        // total). The GPU storage reserves `SPLATMAP_CHUNKS_PER_TILE`
        // array layers per tile slot so every chunk has a
        // pre-allocated home.
        for (chunk_idx, chunk) in job.splatmaps.iter().enumerate() {
            if chunk_idx as u32 >= SPLATMAP_CHUNKS_PER_TILE {
                tracing::warn!(
                    "upload_active_tiles_system: tile {:?} has {} splatmap chunks, only {} \
                     are uploaded (the rest are dropped per spec maximum)",
                    job.coord,
                    job.splatmaps.len(),
                    SPLATMAP_CHUNKS_PER_TILE,
                );
                break;
            }
            let chunk_idx = chunk_idx as u32;
            let splat_result = if let Some(rect) = job.dirty_region
                && !job.tile_reloaded
            {
                upload_tile_splatmap_chunk_rect(&gpu, textures, job.slot, chunk_idx, rect, chunk)
            } else {
                upload_tile_splatmap_chunk(&gpu, textures, job.slot, chunk_idx, chunk)
            };
            if let Err(err) = splat_result {
                critical_upload_failed = true;
                tracing::warn!(
                    "upload_active_tiles_system: splatmap upload (chunk {chunk_idx}) failed for \
                     tile {:?}: {err}",
                    job.coord,
                );
            }
        }
        // Hole-mask upload. Always written on every upload pass so
        // an authoring stroke that toggles a hole (and re-flags the
        // tile's `dirty_region`) is reflected on the GPU within one
        // frame. Mismatched word counts (CPU asset has a different
        // heightmap resolution than the GPU allocation) are logged
        // rather than panicked — the streaming layer should already
        // have caught a stale tile blob.
        if let Err(err) = storage.write_hole_mask_slot(&gpu, job.slot, &job.hole_bits) {
            critical_upload_failed = true;
            tracing::warn!(
                "upload_active_tiles_system: hole-mask upload failed for tile {:?}: {err}",
                job.coord,
            );
        }
        // Upload required baked normals on first activation, on an in-place
        // tile reload, or whenever an authoring edit rebuilds derived data.
        if job.tile_reloaded || job.dirty_region.is_some() || !storage.has_normal_map_for_slot(job.slot) {
            match upload_tile_normal_map(&gpu, textures, job.slot, &job.normal_map) {
                Ok(()) => normal_map_writes.push((job.terrain_entity, job.slot)),
                Err(err) => {
                    critical_upload_failed = true;
                    tracing::warn!(
                        "upload_active_tiles_system: normal-map upload failed for tile {:?}: {err}",
                        job.coord,
                    );
                }
            }
        }
        if critical_upload_failed {
            if job.new_slot {
                failed_new_slots.push((job.terrain_entity, job.coord));
            }
        } else {
            // Record the mip and Arc we actually wrote so the next-tick
            // scheduler can skip re-issuing the same upload until the
            // target changes, the tile reloads, or the slot rebinds.
            mip_writes.push((job.terrain_entity, job.slot, effective_mip));
            tile_data_writes.push((job.terrain_entity, job.slot, Arc::clone(&job.tile_data_arc)));
            successful_tile_uploads.push(job.tile_entity);
        }
    }

    // Mutate the world (dirty_region clears, released slots) in a
    // second pass so the immutable borrows above are dropped first.
    for (terrain_entity, coord) in failed_new_slots {
        if let Some(mut storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.release_slot(coord);
        }
    }
    for (terrain_entity, coord) in plan.releases.drain(..) {
        if let Some(mut storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.release_slot(coord);
        }
    }
    // Record the mip we just wrote on each slot so a later tick
    // can skip the upload when nothing changed (camera stationary
    // and `target_mip` unchanged).
    for (terrain_entity, slot, mip) in mip_writes {
        if let Some(mut storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.mark_heightmap_mip_uploaded(slot, mip);
        }
    }
    for (terrain_entity, slot, tile_data_arc) in tile_data_writes {
        if let Some(mut storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.mark_tile_data_uploaded(slot, tile_data_arc);
        }
    }
    // Same idea for normal-map uploads: mark the slot as having data
    // so the next tick skips the redundant `write_texture` and the
    // render feature can flip `frame.use_precomputed_normals`.
    for (terrain_entity, slot) in normal_map_writes {
        if let Some(mut storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.mark_normal_map_uploaded(slot);
        }
    }
    // Clear dirty_region on tiles that were successfully uploaded.
    // Latch `pending_collider_rebuild` whenever a non-empty dirty region
    // clears so the physics sync rebuilds the heightfield collider.
    for job in plan.uploads.drain(..) {
        if !successful_tile_uploads.contains(&job.tile_entity) {
            continue;
        }
        if let Some(mut tile) = world
            .get_component::<TerrainTile>(job.tile_entity)
            .map(|tile| tile.clone())
        {
            if job.dirty_region.is_some() {
                tile.pending_collider_rebuild = true;
            }
            tile.dirty_region = None;
            world.add_component(job.tile_entity, tile);
        }
    }

    // Rebuild the per-terrain slot map GPU buffer so the vertex
    // shader's `tile_slot_map[]` lookup reflects this tick's slot
    // assignments. `rebuild_slot_map` is idempotent: it only
    // issues a GPU buffer write when the CPU-side mirror actually
    // changed, so a frame with no slot changes pays only the
    // hashmap walk.
    //
    // The hole-mask buffer was already allocated at the top of the
    // upload pass (the per-tile loop needs it for hole-bit writes);
    // call ensure again for terrains that had no uploads this tick
    // (e.g. a freshly allocated storage) so the binding is always
    // ready for the next frame's render pass.
    let terrain_entities: Vec<acacia_core::Entity> = collect_terrains_with_storage(world);
    for terrain_entity in &terrain_entities {
        let grid_size = match world.get_component::<Terrain3D>(*terrain_entity) {
            Some(t) => t.terrain_data.get().map_or(t.grid_size, |d| d.grid_size),
            None => continue,
        };
        if let Some(mut storage) = world.get_component_mut::<TerrainGpuStorage>(*terrain_entity) {
            if let Err(error) = storage.rebuild_slot_map(&gpu, grid_size) {
                tracing::warn!(%error, "failed to update terrain slot-map buffer");
            }
            if let Err(error) = storage.ensure_hole_mask_buffer(&gpu) {
                tracing::warn!(%error, "failed to allocate terrain hole-mask buffer");
            }
        }
    }
}

fn collect_terrains_with_storage(world: &World) -> Vec<acacia_core::Entity> {
    let terrain_tid = ComponentTypeId::of::<Terrain3D>();
    let storage_tid = ComponentTypeId::of::<TerrainGpuStorage>();
    let mut out = Vec::new();
    for table in world.archetypes().tables() {
        if table.has_component(terrain_tid) && table.has_component(storage_tid) {
            out.extend(table.rows().map(|(_, entity)| entity));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/upload_system/mod.rs"]
mod tests;
