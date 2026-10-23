use super::*;
use acacia_ecs::GlobalTransform3D;
use acacia_light3d::{AtmosphereLight, AtmosphereTransmittance, DirectionalLight3D};
use acacia_render::CurrentRenderCamera;
use glam::{Quat, Vec3};

fn scene() -> (World, Entity, Entity) {
    let mut world = World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    let camera = world.spawn();
    world.add_component(camera, GlobalTransform3D::default());
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera),
        is_main: true,
        target_texture: None,
        kind: Some(acacia_render::CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    world.insert_resource(AtmosphereLuts {
        scene: Some(Atmosphere::default()),
        ..Default::default()
    });
    let light = world.spawn();
    world.add_component(
        light,
        DirectionalLight3D {
            atmosphere_light: AtmosphereLight::Primary,
            ..Default::default()
        },
    );
    world.add_component(
        light,
        GlobalTransform3D {
            rotation: Quat::from_rotation_arc(Vec3::Z, -Vec3::new(0.0, 0.05, -1.0).normalize()),
            ..Default::default()
        },
    );
    (world, camera, light)
}

fn primary(world: &mut World) -> Vec3 {
    prepare_atmosphere_lighting(world);
    let transmission = world.resource::<AtmosphereTransmittance>();
    Vec3::from_slice(&transmission.lights[0][..3])
}

#[test]
fn each_output_receives_its_altitude_and_current_sunlight() {
    let (mut world, camera, light) = scene();
    let ground = primary(&mut world);
    assert!(ground.x > ground.y && ground.y > ground.z);
    world
        .get_component_mut::<GlobalTransform3D>(camera)
        .unwrap()
        .position
        .y = 20_000.0;
    let high = primary(&mut world);
    assert!(high.cmpgt(ground).all());
    world
        .get_component_mut::<GlobalTransform3D>(camera)
        .unwrap()
        .position
        .y = 0.0;
    assert_eq!(primary(&mut world), ground);
    world
        .get_component_mut::<GlobalTransform3D>(light)
        .unwrap()
        .rotation = Quat::from_rotation_arc(Vec3::Z, Vec3::Y);
    assert_eq!(primary(&mut world), Vec3::ZERO);
}

#[test]
fn missing_atmosphere_or_camera_clears_the_previous_outputs_tint() {
    let (mut world, _, _) = scene();
    assert_ne!(primary(&mut world), Vec3::ONE);
    world.resource_mut::<AtmosphereLuts>().scene = None;
    assert_eq!(primary(&mut world), Vec3::ONE);
    world.resource_mut::<AtmosphereLuts>().scene = Some(Atmosphere::default());
    assert_ne!(primary(&mut world), Vec3::ONE);
    world.resource_mut::<CurrentRenderCamera>().entity = None;
    assert_eq!(primary(&mut world), Vec3::ONE);
}
