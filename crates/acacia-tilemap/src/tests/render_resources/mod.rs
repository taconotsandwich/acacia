use super::*;
use acacia_ecs::World;
use acacia_render2d::view_bind_group_layout;

#[test]
fn lazy_init_no_op_without_settings_or_gpu() {
    // First early-return: `RenderTargetSettings` missing.
    let mut world = World::new();
    prepare_tilemap_render_resources_system(&mut world);
    assert!(world.get_resource::<TilemapRenderResources>().is_none());
}

#[test]
fn lazy_init_no_op_when_settings_present_but_gpu_missing() {
    // Second early-return: settings inserted, but no `GpuDevice` resource.
    // The system must reach the GPU check (skipping the first guard) and
    // still leave `TilemapRenderResources` unset without panicking.
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings::default());
    prepare_tilemap_render_resources_system(&mut world);
    assert!(world.get_resource::<TilemapRenderResources>().is_none());
}

#[test]
fn lazy_init_waits_for_the_sprite_group_zero_layout() {
    // The tilemap pipeline binds `SpriteViewBuffer` at group 0, so it has
    // to be built from the sprite renderer's own layout object. Without
    // `SpriteRenderResources` there is no such object, and building one
    // here would produce a pipeline every tilemap draw is rejected against.
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings::default());
    assert!(world.get_resource::<SpriteRenderResources>().is_none());
    prepare_tilemap_render_resources_system(&mut world);
    assert!(world.get_resource::<TilemapRenderResources>().is_none());
}

#[test]
fn shared_view_layout_clone_preserves_pipeline_identity() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let sprite_layout = view_bind_group_layout(gpu).unwrap();
    let shared_layout = sprite_layout.clone();
    let duplicate_layout = view_bind_group_layout(gpu).unwrap();

    assert_eq!(sprite_layout, shared_layout);
    assert_ne!(sprite_layout, duplicate_layout);
}
