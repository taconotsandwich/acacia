//! ECS system that uploads `Active` tile bytes into the per-terrain
//! [`TerrainGpuStorage`] texture array slots.
//!
//! Spec the design notes §5 "Render Passes" — the render feature reads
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

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::world::World;
use acacia_gpu::GpuDevice;
use glam::UVec2;

use crate::components::{Terrain, TerrainTile, TexelRect, TileState};
use crate::data::HeightmapFormat;
use crate::gpu_storage::TerrainGpuStorage;
use crate::upload::{
    upload_tile_heightmap_mip, upload_tile_heightmap_rect, upload_tile_normal_map,
    upload_tile_splatmap_chunk, upload_tile_splatmap_chunk_rect, SPLATMAP_CHUNKS_PER_TILE,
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
    dirty_region: Option<TexelRect>,
    heightmap: Vec<u8>,
    /// Optional precomputed mip chain. `heightmap_mips[i]` is mip
    /// level `i + 1`. Empty when the asset pipeline did not produce
    /// mips (older blobs, or `StreamingConfig::mip_streaming = false`).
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
    /// Optional precomputed RGBA8 normal map. Cloned from
    /// `TerrainTileData::normal_map`; empty when the asset pipeline did
    /// not bake one. The apply pass writes the bytes into the
    /// `terrain_normal` texture array slot the first time the slot
    /// activates and skips re-issuing the upload on subsequent ticks
    /// (the per-slot bit in `TerrainGpuStorage::normal_map_slots`
    /// tracks this).
    normal_map: Vec<u8>,
    heightmap_format: HeightmapFormat,
}

fn build_upload_plan(world: &mut World) -> UploadPlan {
    let mut plan = UploadPlan::default();
    let tile_tid = ComponentTypeId::of::<TerrainTile>();

    // Collect (tile_entity, parent_entity, tile_clone) pairs.
    let mut tile_entries: Vec<(Entity, Entity, TerrainTile)> = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(tile_tid) {
            continue;
        }
        for entity in table.entities() {
            let Some(tile) = world.get_component::<TerrainTile>(*entity).cloned() else {
                continue;
            };
            let Some(parent) = world.get_component::<Parent>(*entity) else {
                continue;
            };
            tile_entries.push((*entity, parent.0, tile));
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
                if let Some(storage) = world.get_component::<TerrainGpuStorage>(terrain_entity) {
                    if storage.slot_for(tile.coord).is_some() {
                        plan.releases.push((terrain_entity, tile.coord));
                    }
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
    let Some(heightmap_format) = world
        .get_component::<Terrain>(terrain_entity)
        .and_then(|terrain| terrain.terrain_data.get())
        .map(|terrain_data| terrain_data.heightmap_format)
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

    // Decide whether to upload at all this frame. Three independent
    // reasons trigger a write:
    // - No slot yet: first-time upload (full tile, target mip).
    // - `dirty_region.is_some()`: authoring sub-rect upload.
    // - The streaming system's target mip is finer than what we
    //   already uploaded: refine progressively.
    let existing_slot = storage.slot_for(tile.coord);
    let dirty = tile.dirty_region;
    let already_uploaded_mip = existing_slot.and_then(|s| storage.uploaded_heightmap_mip(s));
    let mip_needs_refresh = match (existing_slot, already_uploaded_mip) {
        (None, _) => true,
        (Some(_), None) => true,
        (Some(_), Some(uploaded)) => uploaded != tile.target_mip,
    };
    let needs_upload = existing_slot.is_none() || dirty.is_some() || mip_needs_refresh;
    if !needs_upload {
        return;
    }

    // Reserve the actual slot before cloning upload payloads. The
    // upload pass writes into this same slot, and the render path
    // reads it through `slot_for`.
    let (slot, new_slot) = match existing_slot {
        Some(s) => (s, false),
        None => {
            let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) else {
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
        dirty_region: dirty,
        heightmap: tile_data.heightmap.clone(),
        heightmap_mips: tile_data.heightmap_mips.clone(),
        target_mip: tile.target_mip,
        splatmaps: tile_data.splatmaps.clone(),
        hole_bits: tile_data.hole_mask.bits().to_vec(),
        normal_map: tile_data.normal_map.clone(),
        heightmap_format,
    });
}

fn apply_upload_plan(world: &mut World, plan: &mut UploadPlan) {
    // Clone the device + queue handles so the per-tile loop can
    // grab `&mut` on world components without conflicting with the
    // GpuDevice borrow.
    let (device, queue_owned): (wgpu::Device, wgpu::Queue) = match world.get_resource::<GpuDevice>()
    {
        Some(gpu) => (gpu.device().clone(), gpu.queue().clone()),
        None => return,
    };
    let queue: &wgpu::Queue = &queue_owned;

    // Lazy-allocate the hole-mask buffer on every terrain that has
    // pending uploads. Done up front so the per-tile loop can write
    // hole bits with confidence the buffer exists; idempotent if the
    // buffer is already allocated and the shape matches.
    let mut terrains_with_uploads: std::collections::HashSet<Entity> =
        std::collections::HashSet::new();
    for job in &plan.uploads {
        terrains_with_uploads.insert(job.terrain_entity);
    }
    for terrain_entity in &terrains_with_uploads {
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(*terrain_entity) {
            storage.ensure_hole_mask_buffer(&device, queue);
        }
    }

    // Collected `(terrain_entity, slot, effective_mip)` so the
    // post-pass can record which mip we actually wrote per slot.
    // Bridges the immutable-borrow upload loop with the mutable
    // bookkeeping loop further down.
    let mut mip_writes: Vec<(Entity, u32, u32)> = Vec::new();
    // Same idea, but for normal-map uploads. Records the
    // `(terrain_entity, slot)` pair for every job that successfully
    // wrote a TNRM payload so the post-pass can flip the storage's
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
        // - When the chain is empty or the chosen mip is 0 we just
        //   upload the base bytes via the mip-aware helper.
        let max_gpu_mip = textures.heightmap_mip_count.saturating_sub(1);
        let max_asset_mip = job.heightmap_mips.len() as u32; // 0 when no chain.
        let effective_mip = job.target_mip.min(max_gpu_mip).min(max_asset_mip);
        let heightmap_bytes = if effective_mip == 0 {
            &job.heightmap[..]
        } else {
            // mip 1 lives at index 0 of heightmap_mips, etc.
            &job.heightmap_mips[(effective_mip - 1) as usize][..]
        };
        let result = if let Some(rect) = job.dirty_region {
            // Authoring path: rect uploads always target mip 0 with
            // the base bytes because the rect is in level-0 vertex
            // coordinates. The mip refinement still happens via the
            // separate mip-upload branch on the next tick when the
            // dirty region clears.
            upload_tile_heightmap_rect(queue, textures, job.slot, rect, &job.heightmap)
        } else {
            upload_tile_heightmap_mip(queue, textures, job.slot, effective_mip, heightmap_bytes)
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
            let splat_result = if let Some(rect) = job.dirty_region {
                upload_tile_splatmap_chunk_rect(queue, textures, job.slot, chunk_idx, rect, chunk)
            } else {
                upload_tile_splatmap_chunk(queue, textures, job.slot, chunk_idx, chunk)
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
        if let Err(err) = storage.write_hole_mask_slot(queue, job.slot, &job.hole_bits) {
            critical_upload_failed = true;
            tracing::warn!(
                "upload_active_tiles_system: hole-mask upload failed for tile {:?}: {err}",
                job.coord,
            );
        }
        // Precomputed normal-map upload (spec §5 / §11
        // `TERRAIN_PRECOMPUTED_NORMALS`). Optional asset data — when
        // present, write it on the first activation of the slot, and
        // skip subsequent ticks via the storage's
        // `has_normal_map_for_slot` bit. Editor strokes do NOT update
        // the normal map (normals are import-time only for this
        // sub-commit); the runtime keeps using the per-fragment
        // central-difference gradient on dirty rects until the
        // import-tool follow-up bakes refreshed normals on stroke end.
        if !job.normal_map.is_empty() && !storage.has_normal_map_for_slot(job.slot) {
            match upload_tile_normal_map(queue, textures, job.slot, &job.normal_map) {
                Ok(()) => normal_map_writes.push((job.terrain_entity, job.slot)),
                Err(err) => tracing::warn!(
                    "upload_active_tiles_system: normal-map upload failed for tile {:?}: {err}",
                    job.coord,
                ),
            }
        }
        if critical_upload_failed {
            if job.new_slot {
                failed_new_slots.push((job.terrain_entity, job.coord));
            }
        } else {
            // Record the mip we actually wrote so the next-tick
            // scheduler can skip re-issuing the same upload until the
            // target changes (camera movement) or the slot rebinds.
            mip_writes.push((job.terrain_entity, job.slot, effective_mip));
            successful_tile_uploads.push(job.tile_entity);
        }
        let _ = job.heightmap_format;
        let _ = job.tile_entity;
    }

    // Mutate the world (dirty_region clears, released slots) in a
    // second pass so the immutable borrows above are dropped first.
    for (terrain_entity, coord) in failed_new_slots {
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.release_slot(coord);
        }
    }
    for (terrain_entity, coord) in plan.releases.drain(..) {
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.release_slot(coord);
        }
    }
    // Record the mip we just wrote on each slot so a later tick
    // can skip the upload when nothing changed (camera stationary
    // and `target_mip` unchanged).
    for (terrain_entity, slot, mip) in mip_writes {
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.mark_heightmap_mip_uploaded(slot, mip);
        }
    }
    // Same idea for normal-map uploads: mark the slot as having data
    // so the next tick skips the redundant `write_texture` and the
    // render feature can flip `frame.use_precomputed_normals`.
    for (terrain_entity, slot) in normal_map_writes {
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.mark_normal_map_uploaded(slot);
        }
    }
    // Clear dirty_region on tiles that were successfully uploaded.
    // Latch `pending_collider_rebuild` whenever a non-empty dirty
    // region clears — the physics sync (next EarlyUpdate) reads the
    // latch and rebuilds the heightfield collider so post-edit
    // heights are visible to Rapier. Spec §7 "Physics Integration"
    // (line ~717): the collider is "rebuilt from the modified
    // heightmap on mouse-up".
    for job in plan.uploads.drain(..) {
        if !successful_tile_uploads.contains(&job.tile_entity) {
            continue;
        }
        if let Some(mut tile) = world.get_component::<TerrainTile>(job.tile_entity).cloned() {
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
        let grid_size = match world.get_component::<Terrain>(*terrain_entity) {
            Some(t) => t.grid_size,
            None => continue,
        };
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(*terrain_entity) {
            storage.rebuild_slot_map(&device, queue, grid_size);
            storage.ensure_hole_mask_buffer(&device, queue);
        }
    }
}

fn collect_terrains_with_storage(world: &World) -> Vec<acacia_core::Entity> {
    let terrain_tid = ComponentTypeId::of::<Terrain>();
    let storage_tid = ComponentTypeId::of::<TerrainGpuStorage>();
    let mut out = Vec::new();
    for table in world.archetypes().tables_iter() {
        if table.has_component(terrain_tid) && table.has_component(storage_tid) {
            out.extend(table.entities().iter().copied());
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::hierarchy::{Children, Parent};

    #[test]
    fn system_no_op_without_gpu() {
        let mut world = World::new();
        register_components(&mut world);
        upload_active_tiles_system(&mut world);
        // No GpuDevice, no panic, no upload.
        assert_eq!(0, count_tiles(&world));
    }

    fn register_components(world: &mut World) {
        world.register_component::<Terrain>("Terrain");
        world.register_component::<TerrainTile>("TerrainTile");
        world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
        world.register_component::<Children>("Children");
        world.register_component::<Parent>("Parent");
    }

    fn count_tiles(world: &World) -> usize {
        let tid = ComponentTypeId::of::<TerrainTile>();
        let mut count = 0;
        for table in world.archetypes().tables_iter() {
            if table.has_component(tid) {
                count += table.entities().len();
            }
        }
        count
    }

    // Confirms the upload job's `hole_bits` field is cloned from
    // the tile data's `HoleMask::bits()` and matches the per-slot
    // word count. This is the structural contract the apply pass
    // depends on: if `build_upload_plan` were to skip the
    // hole_bits clone, the apply pass would write zeros, silently
    // dropping authored holes. The integration of
    // `write_hole_mask_slot` itself is covered by the real-adapter
    // tests in `gpu_storage::tests`.
    #[test]
    fn upload_job_clones_hole_bits_from_tile_data() {
        use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
        use crate::hole_mask::HoleMask;
        use acacia_core::AssetId;
        use acacia_loader::Handle;

        let resolution: u32 = 17;
        let mut hole_mask = HoleMask::new(resolution);
        hole_mask.set_hole(3, 5, true).unwrap();
        hole_mask.set_hole(15, 9, true).unwrap();
        let expected_bits = hole_mask.bits().to_vec();

        let mut world = World::new();
        register_components(&mut world);
        let terrain_data = TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: resolution,
            heightmap_format: HeightmapFormat::R32Float,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
        terrain_handle.set_loading();
        terrain_handle.set_loaded(terrain_data);
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            Terrain {
                terrain_data: terrain_handle,
                grid_size: UVec2::new(1, 1),
                tile_world_size: 64.0,
                world_origin_xz: glam::Vec2::ZERO,
                streaming_config: crate::components::StreamingConfig::default(),
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );
        // Storage with a fake textures allocation just so the
        // plan's `assign_slot` returns a slot rather than bailing.
        let mut storage = TerrainGpuStorage::new();
        let alloc = crate::upload::TerrainGpuAllocation {
            tile_capacity: 4,
            heightmap_resolution: resolution,
            splatmap_resolution: resolution,
            layer_resolution: 64,
            layer_capacity: 4,
            heightmap_format: HeightmapFormat::R32Float,
            heightmap_mip_levels: 1,
        };
        // Inject a fake textures via the same path the alloc system
        // uses, but skip the real wgpu allocation when no adapter
        // is available — we only need the cached
        // `hole_mask_words_per_slot` for the plan walk.
        // The plan uses `storage.is_allocated()` so we have to
        // pass through a real allocation. Skip when no adapter.
        let Some((device, _queue)) = try_device_with_queue() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let textures = crate::upload::allocate_terrain_textures(&device, alloc).unwrap();
        storage.replace_with(textures, alloc);
        world.add_component(terrain_entity, storage);

        let tile_data = TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: vec![0u8; (resolution * resolution * 4) as usize],
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask,
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        };
        let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
        tile_handle.set_loading();
        tile_handle.set_loaded(tile_data);
        let tile_entity = world.spawn();
        world.add_component(
            tile_entity,
            TerrainTile {
                state: TileState::Active,
                coord: UVec2::ZERO,
                tile_data: Some(tile_handle),
                dirty_region: None,
                pending_collider_rebuild: false,
                target_mip: 0,
                scripted: false,
            },
        );
        world.add_component(tile_entity, Parent(terrain_entity));

        let plan = build_upload_plan(&mut world);
        assert_eq!(plan.uploads.len(), 1, "single active tile -> one job");
        let job = &plan.uploads[0];
        assert_eq!(
            job.hole_bits, expected_bits,
            "hole_bits payload must match HoleMask::bits() verbatim",
        );
        assert_eq!(
            job.hole_bits.len(),
            HoleMask::word_count(resolution),
            "word count must match the heightmap resolution",
        );
    }

    #[test]
    fn planning_reserves_distinct_slot_when_existing_coord_is_above_64() {
        use crate::components::StreamingConfig;
        use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
        use crate::hole_mask::HoleMask;
        use acacia_core::AssetId;
        use acacia_loader::Handle;

        let Some((device, _queue)) = try_device_with_queue() else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let resolution: u32 = 17;
        let mut world = World::new();
        register_components(&mut world);

        let terrain_data = TerrainData {
            grid_size: UVec2::new(128, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: resolution,
            heightmap_format: HeightmapFormat::R32Float,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
        terrain_handle.set_loading();
        terrain_handle.set_loaded(terrain_data);
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            Terrain {
                terrain_data: terrain_handle,
                grid_size: UVec2::new(128, 1),
                tile_world_size: 64.0,
                world_origin_xz: glam::Vec2::ZERO,
                streaming_config: StreamingConfig::default(),
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );

        let alloc = crate::upload::TerrainGpuAllocation {
            tile_capacity: 4,
            heightmap_resolution: resolution,
            splatmap_resolution: resolution,
            layer_resolution: 64,
            layer_capacity: 4,
            heightmap_format: HeightmapFormat::R32Float,
            heightmap_mip_levels: 1,
        };
        let textures = crate::upload::allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        let occupied_slot = storage.assign_slot(UVec2::new(100, 0)).unwrap();
        world.add_component(terrain_entity, storage);

        let pixels = (resolution * resolution) as usize;
        let tile_data = TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: vec![0u8; pixels * 4],
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        };
        let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
        tile_handle.set_loading();
        tile_handle.set_loaded(tile_data);
        let tile_entity = world.spawn();
        world.add_component(
            tile_entity,
            TerrainTile {
                state: TileState::Active,
                coord: UVec2::ZERO,
                tile_data: Some(tile_handle),
                dirty_region: None,
                pending_collider_rebuild: false,
                target_mip: 0,
                scripted: false,
            },
        );
        world.add_component(tile_entity, Parent(terrain_entity));

        let plan = build_upload_plan(&mut world);
        assert_eq!(plan.uploads.len(), 1);
        assert_ne!(
            plan.uploads[0].slot, occupied_slot,
            "new upload must not overwrite an existing high-coordinate tile slot",
        );
        let storage = world
            .get_component::<TerrainGpuStorage>(terrain_entity)
            .unwrap();
        assert_eq!(storage.slot_for(UVec2::new(100, 0)), Some(occupied_slot));
        assert_eq!(storage.slot_for(UVec2::ZERO), Some(plan.uploads[0].slot));
    }

    #[test]
    fn failed_new_slot_upload_keeps_dirty_region_and_releases_slot() {
        use crate::components::StreamingConfig;
        use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
        use crate::hole_mask::HoleMask;
        use acacia_core::AssetId;
        use acacia_loader::Handle;

        let Ok(gpu) = GpuDevice::new(None) else {
            eprintln!("skipping: no wgpu adapter");
            return;
        };
        let resolution: u32 = 17;
        let mut world = World::new();
        register_components(&mut world);

        let terrain_data = TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: resolution,
            heightmap_format: HeightmapFormat::R32Float,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
        terrain_handle.set_loading();
        terrain_handle.set_loaded(terrain_data);
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            Terrain {
                terrain_data: terrain_handle,
                grid_size: UVec2::new(1, 1),
                tile_world_size: 64.0,
                world_origin_xz: glam::Vec2::ZERO,
                streaming_config: StreamingConfig::default(),
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );

        let alloc = crate::upload::TerrainGpuAllocation {
            tile_capacity: 4,
            heightmap_resolution: resolution,
            splatmap_resolution: resolution,
            layer_resolution: 64,
            layer_capacity: 4,
            heightmap_format: HeightmapFormat::R32Float,
            heightmap_mip_levels: 1,
        };
        let textures = crate::upload::allocate_terrain_textures(gpu.device(), alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        world.add_component(terrain_entity, storage);

        let tile_data = TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: vec![0u8; 4],
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        };
        let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
        tile_handle.set_loading();
        tile_handle.set_loaded(tile_data);
        let tile_entity = world.spawn();
        world.add_component(
            tile_entity,
            TerrainTile {
                state: TileState::Active,
                coord: UVec2::ZERO,
                tile_data: Some(tile_handle),
                dirty_region: Some(TexelRect::full(resolution)),
                pending_collider_rebuild: false,
                target_mip: 0,
                scripted: false,
            },
        );
        world.add_component(tile_entity, Parent(terrain_entity));
        world.insert_resource(gpu);

        upload_active_tiles_system(&mut world);

        let storage = world
            .get_component::<TerrainGpuStorage>(terrain_entity)
            .unwrap();
        assert_eq!(
            storage.slot_for(UVec2::ZERO),
            None,
            "failed first upload must not expose a slot to render",
        );
        let tile = world.get_component::<TerrainTile>(tile_entity).unwrap();
        assert_eq!(tile.dirty_region, Some(TexelRect::full(resolution)));
        assert!(!tile.pending_collider_rebuild);
    }

    /// End-to-end integration: spawn a terrain with a tile whose
    /// `normal_map` field is populated, run the upload system, and
    /// confirm the storage's `has_any_normal_map()` flag flips on so
    /// the render feature switches to the precomputed-normal path.
    /// Closes the spec §5 / §11 contract: this is the only place the
    /// tile blob's `TNRM` payload gets routed into
    /// `frame.use_precomputed_normals` end-to-end.
    #[test]
    fn upload_marks_normal_map_slot_when_tile_carries_normal_map() {
        use crate::components::StreamingConfig;
        use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
        use crate::hole_mask::HoleMask;
        use acacia_core::AssetId;
        use acacia_gpu::GpuDevice;
        use acacia_loader::Handle;

        let Some(gpu_device) = GpuDevice::new(None).ok() else {
            eprintln!("skipping: no GpuDevice (no adapter)");
            return;
        };
        let device = gpu_device.device().clone();
        let resolution: u32 = 17;

        let mut world = World::new();
        register_components(&mut world);
        world.insert_resource(gpu_device);

        let terrain_data = TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: resolution,
            heightmap_format: HeightmapFormat::R32Float,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
        terrain_handle.set_loading();
        terrain_handle.set_loaded(terrain_data);
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            Terrain {
                terrain_data: terrain_handle,
                grid_size: UVec2::new(1, 1),
                tile_world_size: 64.0,
                world_origin_xz: glam::Vec2::ZERO,
                streaming_config: StreamingConfig::default(),
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );

        let alloc = crate::upload::TerrainGpuAllocation {
            tile_capacity: 4,
            heightmap_resolution: resolution,
            splatmap_resolution: resolution,
            layer_resolution: 64,
            layer_capacity: 4,
            heightmap_format: HeightmapFormat::R32Float,
            heightmap_mip_levels: 1,
        };
        let textures = crate::upload::allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        world.add_component(terrain_entity, storage);

        // Tile data with a non-empty normal map. Exact bytes don't
        // matter — the test only checks the upload-side bookkeeping
        // flag, not the GPU readback.
        let pixels = (resolution * resolution) as usize;
        let tile_data = TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: vec![0u8; pixels * 4], // R32Float
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: vec![0x80u8; pixels * 4],
        };
        let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
        tile_handle.set_loading();
        tile_handle.set_loaded(tile_data);
        let tile_entity = world.spawn();
        world.add_component(
            tile_entity,
            TerrainTile {
                state: TileState::Active,
                coord: UVec2::ZERO,
                tile_data: Some(tile_handle),
                dirty_region: None,
                pending_collider_rebuild: false,
                target_mip: 0,
                scripted: false,
            },
        );
        world.add_component(tile_entity, Parent(terrain_entity));

        // Pre-condition: storage has no normal maps yet.
        assert!(!world
            .get_component::<TerrainGpuStorage>(terrain_entity)
            .unwrap()
            .has_any_normal_map());

        upload_active_tiles_system(&mut world);

        // Post-condition: the slot now reports a normal map, which
        // the render feature reads to set `use_precomputed_normals`.
        let storage = world
            .get_component::<TerrainGpuStorage>(terrain_entity)
            .unwrap();
        assert!(
            storage.has_any_normal_map(),
            "uploading a tile with non-empty normal_map must flip the flag",
        );
        let slot = storage.slot_for(UVec2::ZERO).unwrap();
        assert!(storage.has_normal_map_for_slot(slot));
    }

    /// Companion test: a tile WITHOUT a normal map must NOT set the
    /// flag (preserves backward compat with legacy `TNRM`-less blobs).
    #[test]
    fn upload_leaves_flag_off_for_tile_without_normal_map() {
        use crate::components::StreamingConfig;
        use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
        use crate::hole_mask::HoleMask;
        use acacia_core::AssetId;
        use acacia_gpu::GpuDevice;
        use acacia_loader::Handle;

        let Some(gpu_device) = GpuDevice::new(None).ok() else {
            eprintln!("skipping: no GpuDevice (no adapter)");
            return;
        };
        let device = gpu_device.device().clone();
        let resolution: u32 = 17;

        let mut world = World::new();
        register_components(&mut world);
        world.insert_resource(gpu_device);

        let terrain_data = TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: resolution,
            heightmap_format: HeightmapFormat::R32Float,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        };
        let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
        terrain_handle.set_loading();
        terrain_handle.set_loaded(terrain_data);
        let terrain_entity = world.spawn();
        world.add_component(
            terrain_entity,
            Terrain {
                terrain_data: terrain_handle,
                grid_size: UVec2::new(1, 1),
                tile_world_size: 64.0,
                world_origin_xz: glam::Vec2::ZERO,
                streaming_config: StreamingConfig::default(),
                clipmap_levels: 6,
                clipmap_base_resolution: 64,
                collision_resolution: 0,
            },
        );
        let alloc = crate::upload::TerrainGpuAllocation {
            tile_capacity: 4,
            heightmap_resolution: resolution,
            splatmap_resolution: resolution,
            layer_resolution: 64,
            layer_capacity: 4,
            heightmap_format: HeightmapFormat::R32Float,
            heightmap_mip_levels: 1,
        };
        let textures = crate::upload::allocate_terrain_textures(&device, alloc).unwrap();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        world.add_component(terrain_entity, storage);

        let pixels = (resolution * resolution) as usize;
        let tile_data = TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: vec![0u8; pixels * 4],
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: Vec::new(),
            normal_map: Vec::new(), // intentionally empty
        };
        let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
        tile_handle.set_loading();
        tile_handle.set_loaded(tile_data);
        let tile_entity = world.spawn();
        world.add_component(
            tile_entity,
            TerrainTile {
                state: TileState::Active,
                coord: UVec2::ZERO,
                tile_data: Some(tile_handle),
                dirty_region: None,
                pending_collider_rebuild: false,
                target_mip: 0,
                scripted: false,
            },
        );
        world.add_component(tile_entity, Parent(terrain_entity));

        upload_active_tiles_system(&mut world);

        let storage = world
            .get_component::<TerrainGpuStorage>(terrain_entity)
            .unwrap();
        assert!(
            !storage.has_any_normal_map(),
            "legacy tile (no normal_map) must NOT set the flag",
        );
    }

    fn try_device_with_queue() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok()?;
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("acacia.terrain.upload_system.test.device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            ..Default::default()
        }))
        .ok()?;
        Some((device, queue))
    }
}
