use super::*;

use acacia_render::AcaciaRenderer;
use acacia_render::feature::AcaciaRenderFeature;

use crate::render::AcaciaTerrainGBufferFeature;

/// ECS system that walks every [`Terrain3D`] entity and ensures it
/// has a [`TerrainGpuStorage`] with allocated textures matching
/// the current configuration.
///
/// No-op for terrains whose [`TerrainData`] handle is not loaded
/// (the streaming system hasn't pulled the asset into memory yet)
/// and for runs without a [`GpuDevice`] resource.
///
/// Logs a warning if the GPU allocation fails (e.g. requested
/// array layers exceed the device limit) but does not panic —
/// the terrain renders nothing on that frame and retries next
/// tick.
pub fn allocate_terrain_gpu_storage_system(world: &mut World) {
    let terrain_entities = collect_terrains(world);
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }

    // First pass (immutable borrow of GpuDevice): build every
    // (entity, textures, alloc) tuple for terrains that need a
    // fresh allocation. Second pass (mutable World borrow): write
    // the components. Splitting avoids the
    // "cannot borrow World as mutable while GpuDevice is borrowed"
    // conflict.
    let mut pending: Vec<(acacia_core::Entity, TerrainGpuTextures, TerrainGpuAllocation)> = Vec::new();
    {
        let gpu = world.get_resource::<GpuDevice>().expect("checked above").clone();
        for entity in &terrain_entities {
            let Some(terrain) = world.get_component::<Terrain3D>(*entity).map(|terrain| terrain.clone()) else {
                continue;
            };
            let Some(data) = terrain.terrain_data.get() else {
                continue;
            };
            let mip_levels = if terrain.streaming_config.mip_streaming {
                crate::upload::heightmap_mip_levels_for(data.heightmap_resolution)
            } else {
                1
            };
            let alloc = TerrainGpuAllocation {
                tile_capacity: tile_capacity_for(&terrain, &data, &gpu),
                heightmap_resolution: data.heightmap_resolution,
                splatmap_resolution: data.splatmap_resolution,
                layer_resolution: DEFAULT_LAYER_RESOLUTION,
                layer_capacity: data.layers.len().max(1) as u32,
                heightmap_format: data.heightmap_format,
                heightmap_mip_levels: mip_levels,
            };
            let needs_alloc = match world.get_component::<TerrainGpuStorage>(*entity) {
                Some(existing) => !existing.matches_allocation(&alloc),
                None => true,
            };
            if !needs_alloc {
                continue;
            }
            match allocate_terrain_textures(&gpu, alloc) {
                Ok(textures) => pending.push((*entity, textures, alloc)),
                Err(err) => {
                    tracing::warn!(
                        "allocate_terrain_gpu_storage: failed to allocate textures for terrain \
                         ({err}); will retry next frame"
                    );
                }
            }
        }
    }

    // Second pass: install the freshly allocated storage. The slot
    // map is intentionally reset because a reallocation
    // invalidates every cached slot index.
    for (entity, textures, alloc) in pending {
        let loaded = world.get_component::<TerrainGpuStorage>(entity).is_none();
        let mut storage = TerrainGpuStorage::new();
        storage.replace_with(textures, alloc);
        world.add_component(entity, storage);
        if loaded {
            warn_if_terrain_is_not_drawn(world);
        }
    }
}

/// Warn, as a terrain loads, when the frame draws without the terrain
/// G-buffer pass: no rendering path but the deferred one draws terrain yet.
fn warn_if_terrain_is_not_drawn(world: &World) {
    let id = AcaciaTerrainGBufferFeature.id();
    let drawn = world.get_resource::<AcaciaRenderer>().is_none_or(|pipeline| {
        pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == id && feature.enabled)
    });
    if !drawn {
        tracing::warn!(
            "the scene has terrain, which only the deferred rendering path draws so far; the \
             renderer draws without it"
        );
    }
}

/// Drain [`TerrainGpuReleaseQueue`] and release each queued slot on
/// the recorded parent's [`TerrainGpuStorage`].
///
/// `streaming::despawn_orphaned_terrain_tiles_system` (`runtime`) has
/// no dependency on this module (`runtime-render`), so it cannot call
/// [`TerrainGpuStorage::release_slot`] directly when a tile evicts —
/// it queues the release instead. This system is the other half of
/// that split: scheduled every `Phase::PreRender` tick by
/// [`crate::TerrainRenderPlugin3D`], ahead of
/// [`allocate_terrain_gpu_storage_system`] so a slot freed this frame
/// is available for reallocation in the same tick. Draining
/// unconditionally every frame is what keeps the queue bounded while
/// `runtime-render` is enabled — see [`TerrainGpuReleaseQueue`]'s docs
/// for the `runtime`-only case where nothing drains it.
///
/// A parent entity that died before this system ran (fully despawned,
/// not just missing the `Terrain3D` component) has no `TerrainGpuStorage`
/// to look up; the queued entry is simply dropped, which is correct —
/// the storage component died with the entity.
pub fn drain_terrain_gpu_release_queue_system(world: &mut World) {
    if world
        .get_resource::<TerrainGpuReleaseQueue>()
        .is_none_or(|queue| queue.is_empty())
    {
        return;
    }
    let Some(mut queue) = world.get_resource_mut::<TerrainGpuReleaseQueue>() else {
        return;
    };
    let pending = queue.drain();
    for (parent, coord) in pending {
        if let Some(mut storage) = world.get_component_mut::<TerrainGpuStorage>(parent) {
            storage.release_slot(coord);
        }
    }
}

fn collect_terrains(world: &World) -> Vec<acacia_core::Entity> {
    let tid = ComponentTypeId::of::<Terrain3D>();
    let mut out = Vec::new();
    for table in world.archetypes().tables() {
        if !table.has_component(tid) {
            continue;
        }
        out.extend(table.rows().map(|(_, entity)| entity));
    }
    out
}

fn tile_capacity_for(_terrain: &Terrain3D, data: &crate::data::TerrainData, gpu: &GpuDevice) -> u32 {
    let max_layers = gpu.limits().max_texture_array_layers;
    let grid_tiles = data.grid_size.x.saturating_mul(data.grid_size.y);
    // Start with the whole grid (the simplest "every tile resident"
    // policy) and clamp by the GPU limit + the minimum.
    grid_tiles.max(MIN_TILE_CAPACITY).min(max_layers.max(MIN_TILE_CAPACITY))
}

#[cfg(test)]
#[path = "../tests/gpu_storage/systems.rs"]
mod tests;
