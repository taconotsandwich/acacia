use super::*;

#[test]
fn add_camera_overlay_ignores_dead_base_entity() {
    let mut world = acacia_ecs::World::new();
    let dead = world.spawn();
    let overlay = world.spawn();
    world.despawn(dead);

    apply(&mut world, Render3dCommand::AddCameraOverlay { entity: dead, overlay });
    assert!(world.get_resource::<acacia_render3d::CameraOverlayStack>().is_none());
}
