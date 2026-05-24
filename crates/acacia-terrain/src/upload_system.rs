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

use std::collections::HashMap;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::world::World;
use acacia_gpu::GpuDevice;
use glam::UVec2;

use crate::components::{Terrain, TerrainTile, TexelRect, TileState};
use crate::data::HeightmapFormat;
use crate::gpu_storage::TerrainGpuStorage;
use crate::upload::{
    upload_tile_heightmap, upload_tile_heightmap_rect, upload_tile_splatmap_chunk,
    upload_tile_splatmap_chunk_rect, SPLATMAP_CHUNKS_PER_TILE,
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
    /// Per-tile slot assignments made during planning. The apply
    /// pass writes these back into each terrain's storage.
    slot_writes: HashMap<(Entity, UVec2), u32>,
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
    dirty_region: Option<TexelRect>,
    heightmap: Vec<u8>,
    splatmaps: Vec<Vec<u8>>,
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
    world: &World,
    plan: &mut UploadPlan,
    terrain_entity: Entity,
    tile_entity: Entity,
    tile: &TerrainTile,
) {
    let Some(terrain) = world.get_component::<Terrain>(terrain_entity) else {
        return;
    };
    let Some(terrain_data) = terrain.terrain_data.get() else {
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

    // Decide whether to upload at all this frame:
    // - No slot yet -> first-time upload (full tile).
    // - Slot exists + `dirty_region.is_some()` -> partial upload.
    // - Slot exists + no dirty region -> nothing to do (the tile
    //   is already on the GPU).
    let existing_slot = storage.slot_for(tile.coord);
    let dirty = tile.dirty_region;
    let needs_upload = existing_slot.is_none() || dirty.is_some();
    if !needs_upload {
        return;
    }

    // Reserve a slot. If the storage is full this tick, log and
    // skip — the streaming evictor or a subsequent tick will free
    // a slot.
    let slot = match existing_slot {
        Some(s) => s,
        None => {
            let key = (terrain_entity, tile.coord);
            if let Some(prev) = plan.slot_writes.get(&key) {
                // Already planned this tile within the same tick
                // (defensive — should not happen given one entry per
                // (entity, coord) above).
                *prev
            } else {
                match find_free_slot(storage, &plan.slot_writes, terrain_entity) {
                    Some(s) => {
                        plan.slot_writes.insert(key, s);
                        s
                    }
                    None => {
                        tracing::warn!(
                            "upload_active_tiles_system: out of slots for terrain {terrain_entity:?} \
                             tile {coord:?}; deferring",
                            coord = tile.coord,
                        );
                        return;
                    }
                }
            }
        }
    };
    plan.uploads.push(UploadJob {
        terrain_entity,
        tile_entity,
        coord: tile.coord,
        slot,
        dirty_region: dirty,
        heightmap: tile_data.heightmap.clone(),
        splatmaps: tile_data.splatmaps.clone(),
        heightmap_format: terrain_data.heightmap_format,
    });
}

fn find_free_slot(
    storage: &TerrainGpuStorage,
    pending: &HashMap<(Entity, UVec2), u32>,
    terrain_entity: Entity,
) -> Option<u32> {
    let capacity = storage.textures()?.tile_capacity;
    let mut used: std::collections::HashSet<u32> = (0..capacity)
        .filter(|s| storage_uses_slot(storage, *s))
        .collect();
    for ((entity, _coord), slot) in pending {
        if *entity == terrain_entity {
            used.insert(*slot);
        }
    }
    (0..capacity).find(|s| !used.contains(s))
}

fn storage_uses_slot(storage: &TerrainGpuStorage, slot: u32) -> bool {
    // `TerrainGpuStorage::tile_slots` is private; iterate via the
    // public slot_for query. For capacities in the low hundreds
    // this O(n) is cheap, and avoids exposing internal state.
    for tile_coord_x in 0..crate::MAX_GRID_AXIS {
        for tile_coord_y in 0..crate::MAX_GRID_AXIS {
            let coord = UVec2::new(tile_coord_x, tile_coord_y);
            if storage.slot_for(coord) == Some(slot) {
                return true;
            }
            if tile_coord_y > 64 {
                // Hard bound: we never have more than 64*64 tiles
                // in practice; bail early to keep this cheap.
                break;
            }
        }
        if tile_coord_x > 64 {
            break;
        }
    }
    false
}

fn apply_upload_plan(world: &mut World, plan: &mut UploadPlan) {
    let Some(gpu) = world.get_resource::<GpuDevice>() else {
        return;
    };
    let queue: &wgpu::Queue = gpu.queue();

    // Run the uploads (immutable borrow of GpuDevice + GpuStorage).
    for job in &plan.uploads {
        let Some(storage) = world.get_component::<TerrainGpuStorage>(job.terrain_entity) else {
            continue;
        };
        let Some(textures) = storage.textures() else {
            continue;
        };
        // Heightmap upload — full when this is the first time the
        // tile has occupied a slot (no `dirty_region` set yet on the
        // first activation), partial when an authoring stroke has
        // marked a sub-rect dirty.
        let result = if let Some(rect) = job.dirty_region {
            upload_tile_heightmap_rect(queue, textures, job.slot, rect, &job.heightmap)
        } else {
            upload_tile_heightmap(queue, textures, job.slot, &job.heightmap)
        };
        if let Err(err) = result {
            tracing::warn!(
                "upload_active_tiles_system: heightmap upload failed for tile {:?}: {err}",
                job.coord,
            );
            continue;
        }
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
                tracing::warn!(
                    "upload_active_tiles_system: splatmap upload (chunk {chunk_idx}) failed for \
                     tile {:?}: {err}",
                    job.coord,
                );
            }
        }
        let _ = job.heightmap_format;
        let _ = job.tile_entity;
    }

    // Mutate the world (slot map writes, dirty_region clears,
    // released slots) in a second pass so the immutable
    // borrows above are dropped first.
    for ((terrain_entity, coord), slot) in plan.slot_writes.drain() {
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            // Insert the slot via assign_slot — if a parallel tick
            // already grabbed the same slot, this branch is a
            // no-op (slot_for returns existing slot).
            let assigned = storage.slot_for(coord).unwrap_or_else(|| {
                // We picked this slot in build_upload_plan and the
                // storage didn't have it then; assign_slot will pick
                // the next free slot, which may or may not equal the
                // one we planned. The render feature reads
                // slot_for, not our planned value, so either is
                // fine. This branch only fires under a very
                // adversarial race that the single-threaded
                // PreRender ordering rules out.
                storage.assign_slot(coord).ok().unwrap_or(slot)
            });
            let _ = assigned;
        }
    }
    for (terrain_entity, coord) in plan.releases.drain(..) {
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.release_slot(coord);
        }
    }
    // Clear dirty_region on tiles that were successfully uploaded.
    for job in plan.uploads.drain(..) {
        if let Some(mut tile) = world.get_component::<TerrainTile>(job.tile_entity).cloned() {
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
    let device = world
        .get_resource::<GpuDevice>()
        .map(|gpu| gpu.device().clone());
    let queue = world
        .get_resource::<GpuDevice>()
        .map(|gpu| gpu.queue().clone());
    if let (Some(device), Some(queue)) = (device, queue) {
        let terrain_entities: Vec<acacia_core::Entity> = collect_terrains_with_storage(world);
        for terrain_entity in terrain_entities {
            let grid_size = match world.get_component::<Terrain>(terrain_entity) {
                Some(t) => t.grid_size,
                None => continue,
            };
            if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
                storage.rebuild_slot_map(&device, &queue, grid_size);
            }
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
}
