use super::*;

#[test]
fn camera_jobs_carry_their_zone_position_and_layers() {
    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let position = glam::Vec3::new(3.0, -4.0, 5.0);
    let entity = world.spawn();
    world.add_component(
        entity,
        Camera3D {
            zone_layers: 0b1010,
            ..Default::default()
        },
    );
    world.add_component(
        entity,
        GlobalTransform3D {
            position,
            ..GlobalTransform3D::identity()
        },
    );
    let jobs = camera_render_jobs(&world);
    assert_eq!(jobs.len(), 1);
    let output = jobs[0].render_output(None);
    assert_eq!(output.camera_entity, Some(entity));
    assert_eq!(
        output.zone_point,
        Some(acacia_render::ZonePoint::Point3D(position))
    );
    assert_eq!(output.zone_layers, 0b1010);
}
