//! Terrain layer texture upload.
//!
//! Spec the design notes §3 ("Terrain Layer Definition") + §5
//! ("Render Passes"): every [`crate::TerrainLayer`] contributes an
//! albedo and (optionally) a normal texture. These are uploaded
//! into the `layer_albedo` / `layer_normal` array slots inside the
//! parent terrain's [`crate::TerrainGpuStorage`] so the fragment
//! shader can sample them per pixel via the splatmap blend.
//!
//! Without this system the layer arrays stay zeroed and the
//! rendered terrain is solid black even when every other piece
//! (heightmap, splatmap, pipeline) works correctly. The upload
//! system is the missing link between the asset graph and the
//! GBuffer feature's group-2 texture binding.
//!
//! ## Lifecycle
//!
//! Runs at [`acacia_ecs::Phase::PreRender`] every frame.
//! Per-layer-slot bookkeeping in
//! [`crate::TerrainGpuStorage::uploaded_layer_textures`] tracks the
//! [`acacia_core::AssetId`] of the texture currently resident in
//! each slot, so unchanged layers skip GPU re-upload (the common
//! case after the first frame). A `terrain.toml` hot-reload that
//! swaps a layer texture invalidates the slot and the new texture
//! flows up on the next tick.
//!
//! ## Source format constraints
//!
//! The terrain layer texture arrays are pinned at
//! `Rgba8UnormSrgb` (albedo) and `Rgba8Unorm` (normal), matching
//! [`crate::upload::allocate_terrain_textures`]. The source
//! [`acacia_image::Texture`] must therefore be
//! [`ImageFormat::Rgba8`] and at the exact `layer_resolution`
//! the storage was allocated for. Compressed formats (BC7,
//! ASTC4x4, ETC2) are rejected with a warning until the texture-
//! array layout is extended to carry the matching format.

use acacia_core::ComponentTypeId;
use acacia_ecs::world::World;
use acacia_gpu::GpuDevice;
use acacia_image::{ImageFormat, Texture};
use acacia_loader::Handle;

use crate::components::Terrain3D;
use crate::gpu_storage::TerrainGpuStorage;

/// `PreRender` system: walk every terrain entity and upload any
/// not-yet-resident layer textures into their array slots.
///
/// No-op for runs without a [`GpuDevice`], for terrains whose
/// [`crate::TerrainData`] handle is not yet loaded, and for
/// terrains whose [`TerrainGpuStorage`] hasn't been allocated yet
/// (the allocation system runs first).
///
/// Logs once per failed layer with `tracing::warn!` so a
/// misconfigured asset surface (compressed format, wrong
/// resolution, unloaded handle) is visible in the editor console
/// but does not break the per-frame loop.
pub fn upload_terrain_layer_textures_system(world: &mut World) {
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    let mut plan = build_plan(world);
    if plan.uploads.is_empty() {
        return;
    }
    apply_plan(world, &mut plan);
}

#[derive(Debug, Default)]
struct LayerUploadPlan {
    uploads: Vec<LayerUploadJob>,
}

#[derive(Debug)]
struct LayerUploadJob {
    terrain_entity: acacia_core::Entity,
    slot: u32,
    /// `0` = albedo, `1` = normal.
    channel: u8,
    /// Asset UUID for cache bookkeeping.
    uuid: uuid::Uuid,
    /// Raw pixel data, expected to be `layer_resolution * layer_resolution * 4`
    /// bytes (`Rgba8`).
    pixels: Vec<u8>,
}

fn build_plan(world: &mut World) -> LayerUploadPlan {
    let mut plan = LayerUploadPlan::default();
    let terrain_tid = ComponentTypeId::of::<Terrain3D>();
    let storage_tid = ComponentTypeId::of::<TerrainGpuStorage>();

    let mut terrain_entities: Vec<acacia_core::Entity> = Vec::new();
    for table in world.archetypes().tables_iter() {
        if table.has_component(terrain_tid) && table.has_component(storage_tid) {
            terrain_entities.extend(table.entities().iter().copied());
        }
    }
    if terrain_entities.is_empty() {
        return plan;
    }

    for entity in terrain_entities {
        let Some(terrain) = world
            .get_component::<Terrain3D>(entity)
            .map(|terrain| terrain.clone())
        else {
            continue;
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            continue;
        };
        let Some(storage) = world.get_component::<TerrainGpuStorage>(entity) else {
            continue;
        };
        let Some(textures) = storage.textures() else {
            continue;
        };
        let layer_resolution = textures.layer_resolution;
        let layer_capacity = textures.layer_albedo.size().depth_or_array_layers;

        for (slot, layer) in terrain_data.layers.iter().enumerate() {
            let slot = slot as u32;
            if slot >= layer_capacity {
                // The GPU storage was sized for fewer layers than
                // the terrain configures. The allocation system
                // should keep them in sync; if it doesn't, skip the
                // extras with a one-time warning.
                tracing::warn!(
                    "terrain layer {slot} exceeds GPU storage layer_capacity {layer_capacity}; skipping",
                );
                break;
            }

            // Albedo (channel 0).
            collect_layer_upload(
                world,
                &mut plan,
                entity,
                slot,
                0,
                &layer.albedo,
                &storage,
                layer_resolution,
            );
            // Normal (channel 1), optional.
            if let Some(normal_handle) = layer.normal.as_ref() {
                collect_layer_upload(
                    world,
                    &mut plan,
                    entity,
                    slot,
                    1,
                    normal_handle,
                    &storage,
                    layer_resolution,
                );
            }
        }
    }
    plan
}

#[allow(clippy::too_many_arguments)]
fn collect_layer_upload(
    _world: &World,
    plan: &mut LayerUploadPlan,
    terrain_entity: acacia_core::Entity,
    slot: u32,
    channel: u8,
    handle: &Handle<Texture>,
    storage: &TerrainGpuStorage,
    expected_resolution: u32,
) {
    let asset_id = handle.id();
    let uuid = asset_id.uuid();
    // Skip if the same UUID is already resident.
    if storage.uploaded_layer_texture(slot, channel) == Some(uuid) {
        return;
    }
    let Some(image) = handle.get() else {
        // Asset not yet loaded; retry next tick.
        return;
    };
    if image.format != ImageFormat::Rgba8 {
        tracing::warn!(
            "terrain layer slot={slot} channel={channel} skipped: image format {:?} is not Rgba8 \
             (compressed formats not yet supported by terrain layer arrays)",
            image.format,
        );
        return;
    }
    if image.width != expected_resolution || image.height != expected_resolution {
        tracing::warn!(
            "terrain layer slot={slot} channel={channel} skipped: image size {}x{} != \
             layer_resolution {}",
            image.width,
            image.height,
            expected_resolution,
        );
        return;
    }
    plan.uploads.push(LayerUploadJob {
        terrain_entity,
        slot,
        channel,
        uuid,
        pixels: image.data.clone(),
    });
}

fn apply_plan(world: &mut World, plan: &mut LayerUploadPlan) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let mut uploaded = Vec::new();

    // Write to the GPU first (immutable storage borrow), then mark
    // the slots resident in a second pass (mutable storage borrow).
    for job in &plan.uploads {
        let Some(storage) = world.get_component::<TerrainGpuStorage>(job.terrain_entity) else {
            continue;
        };
        let Some(textures) = storage.textures() else {
            continue;
        };
        let texture = match job.channel {
            0 => &textures.layer_albedo,
            1 => &textures.layer_normal,
            _ => continue,
        };
        let res = textures.layer_resolution;
        let result = gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: acacia_gpu::api::Origin3d {
                    x: 0,
                    y: 0,
                    z: job.slot,
                },
                aspect: acacia_gpu::api::TextureAspect::All,
            },
            &job.pixels,
            acacia_gpu::api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(res * 4),
                rows_per_image: Some(res),
            },
            acacia_gpu::api::Extent3d {
                width: res,
                height: res,
                depth_or_array_layers: 1,
            },
        );
        match result {
            Ok(_) => uploaded.push((job.terrain_entity, job.slot, job.channel, job.uuid)),
            Err(error) => tracing::warn!(
                %error,
                slot = job.slot,
                channel = job.channel,
                "failed to upload terrain layer texture"
            ),
        }
    }
    for (terrain_entity, slot, channel, uuid) in uploaded {
        if let Some(storage) = world.get_component_mut::<TerrainGpuStorage>(terrain_entity) {
            storage.mark_layer_texture_uploaded(slot, channel, uuid);
        }
    }
    plan.uploads.clear();
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_ecs::world::World;

    fn register_components(world: &mut World) {
        world.register_component::<Terrain3D>("Terrain3D");
        world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    }

    #[test]
    fn system_no_op_without_gpu() {
        let mut world = World::new();
        register_components(&mut world);
        // No GpuDevice resource: must short-circuit cleanly.
        upload_terrain_layer_textures_system(&mut world);
    }

    #[test]
    fn build_plan_skips_when_no_terrains_present() {
        let mut world = World::new();
        register_components(&mut world);
        let plan = build_plan(&mut world);
        assert!(plan.uploads.is_empty());
    }

    #[test]
    fn upload_cache_remembers_uuid_after_mark() {
        // No GpuDevice needed: this exercises the cache bookkeeping
        // on `TerrainGpuStorage` directly.
        let mut storage = TerrainGpuStorage::new();
        let asset_uuid = AssetId::new().uuid();
        assert_eq!(storage.uploaded_layer_texture(0, 0), None);
        storage.mark_layer_texture_uploaded(0, 0, asset_uuid);
        assert_eq!(storage.uploaded_layer_texture(0, 0), Some(asset_uuid));
        // A different slot/channel is still untouched.
        assert_eq!(storage.uploaded_layer_texture(0, 1), None);
        assert_eq!(storage.uploaded_layer_texture(1, 0), None);
    }
}
