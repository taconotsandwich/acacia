use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ecs::Resource;
use acacia_render::{CameraRef, CameraViewportProviders};
use acacia_script_host::test_harness::ScriptHarness;

use crate::CameraRefScriptExt;

struct Fake2DCameras(Vec<Entity>);
impl Resource for Fake2DCameras {}

struct Fake3DCameras(Vec<Entity>);
impl Resource for Fake3DCameras {}

fn is_fake_2d(world: &acacia_ecs::World, entity: Entity) -> bool {
    world
        .get_resource::<Fake2DCameras>()
        .is_some_and(|cams| cams.0.contains(&entity))
}

fn is_fake_3d(world: &acacia_ecs::World, entity: Entity) -> bool {
    world
        .get_resource::<Fake3DCameras>()
        .is_some_and(|cams| cams.0.contains(&entity))
}

#[test]
fn from_entity_accepts_live_2d_and_3d_cameras_and_rejects_non_cameras_and_dead() {
    let mut harness = ScriptHarness::new();
    let runner = harness.spawn();
    let cam_2d = harness.spawn();
    let cam_3d = harness.spawn();
    let plain = harness.spawn();
    let dead = harness.spawn();
    harness.destroy(dead);

    let mut providers = CameraViewportProviders::new();
    providers.register_target_validator(is_fake_2d);
    providers.register_target_validator(is_fake_3d);
    harness.insert_resource(providers);
    harness.insert_resource(Fake2DCameras(vec![cam_2d, dead]));
    harness.insert_resource(Fake3DCameras(vec![cam_3d]));

    harness.ctx(runner, |ctx| {
        let ref_2d = CameraRef::from_entity(ctx, cam_2d).expect("2D camera accepted");
        assert_eq!(ref_2d.entity(), cam_2d);

        let ref_3d = CameraRef::from_entity(ctx, cam_3d).expect("3D camera accepted");
        assert_eq!(ref_3d.entity(), cam_3d);

        assert_ne!(ref_2d, ref_3d);
        assert_eq!(CameraRef::from_entity(ctx, plain), None);
        assert_eq!(CameraRef::from_entity(ctx, dead), None);
        assert_eq!(CameraRef::from_entity(ctx, Entity::PLACEHOLDER), None);
    });
}

#[test]
fn from_entity_returns_none_without_camera_providers() {
    let mut harness = ScriptHarness::new();
    let runner = harness.spawn();
    let cam = harness.spawn();
    harness.insert_resource(Fake3DCameras(vec![cam]));

    harness.ctx(runner, |ctx| {
        assert_eq!(CameraRef::from_entity(ctx, cam), None);
    });
}
