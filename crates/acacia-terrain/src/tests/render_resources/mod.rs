use super::*;
use acacia_ecs::World;

#[test]
fn lazy_init_no_op_without_settings() {
    let mut world = World::new();
    prepare_terrain_render_resources_system(&mut world);
    assert!(world.get_resource::<TerrainRenderResources>().is_none());
}

#[test]
fn lazy_init_no_op_when_settings_present_but_gpu_missing() {
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings::default());
    prepare_terrain_render_resources_system(&mut world);
    assert!(world.get_resource::<TerrainRenderResources>().is_none());
}
