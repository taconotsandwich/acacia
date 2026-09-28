use super::*;
use acacia_core::AssetId;
use acacia_ecs::world::World;

fn register_components(world: &mut World) {
    world.register_enableable_component::<Terrain3D>("Terrain3D");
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
