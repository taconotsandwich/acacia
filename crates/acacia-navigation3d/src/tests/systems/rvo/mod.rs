use super::*;
use acacia_core::Vector3;

#[test]
fn angle_between_identical_quats_is_zero() {
    let q = Quat::from_rotation_y(0.5);
    assert!(angle_between(q, q).abs() < 1e-5);
}

#[test]
fn angle_between_opposite_yaw_is_pi() {
    let a = Quat::IDENTITY;
    let b = Quat::from_rotation_y(std::f32::consts::PI);
    let angle = angle_between(a, b);
    assert!((angle - std::f32::consts::PI).abs() < 1e-4);
}

#[test]
fn integrate_rvo_agents_3d_applies_move_by_even_when_arrived_or_on_link() {
    use crate::NavigationPlugin3D;
    use acacia_app::App;

    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep {
        fixed_delta_secs: 1.0 / 60.0,
        max_iterations: 1,
        accumulator: 1.0 / 60.0,
        delta_secs: 1.0 / 60.0,
        in_fixed_update: false,
        tick_count: 0,
    });
    app.add_plugin(NavigationPlugin3D);

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Transform3D::identity().with_local_position(Vector3::new(5.0, 0.0, 7.0)),
    );
    app.world.insert(
        entity,
        acacia_ecs::engine::world_transform_3d(Vec3::new(5.0, 0.0, 7.0), glam::Quat::IDENTITY, glam::Vec3::ONE),
    );
    let mut agent = NavMeshAgent3D::default();
    agent.set_destination(Vector3::new(10.0, 0.0, 10.0)).unwrap();
    agent.on_off_mesh_link = true;
    agent.move_by(Vector3::new(1.0, 2.0, -3.0)).unwrap();
    app.world.insert(entity, agent);

    app.update();

    assert_eq!(
        app.world.get_component::<Transform3D>(entity).unwrap().local_position(),
        Vector3::new(6.0, 2.0, 4.0)
    );
    {
        let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
        assert_eq!(agent.destination(), Some(Vec3::new(10.0, 0.0, 10.0)).to_script());
        assert!(agent.is_on_off_mesh_link());
    }

    // Subsequent tick does not re-apply the consumed offset.
    app.world.resource_mut::<FixedTimestep>().accumulator = 1.0 / 60.0;
    app.update();
    assert_eq!(
        app.world.get_component::<Transform3D>(entity).unwrap().local_position(),
        Vector3::new(6.0, 2.0, 4.0)
    );
}
