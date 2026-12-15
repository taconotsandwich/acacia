use super::*;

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
    use acacia_app::{App, Time};
    use acacia_ecs::WorldTransform3D;

    let mut app = App::new();
    app.add_resource(Time::new());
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
        Transform3D {
            position: Vec3::new(5.0, 0.0, 7.0),
            ..Transform3D::default()
        },
    );
    app.world.insert(
        entity,
        WorldTransform3D {
            position: Vec3::new(5.0, 0.0, 7.0),
            ..WorldTransform3D::default()
        },
    );
    let mut agent = NavMeshAgent3D::default();
    agent.set_destination(Vec3::new(10.0, 0.0, 10.0));
    agent.on_off_mesh_link = true;
    agent.move_by(Vec3::new(1.0, 2.0, -3.0));
    app.world.insert(entity, agent);

    app.update();

    assert_eq!(
        app.world.get_component::<Transform3D>(entity).unwrap().position,
        Vec3::new(6.0, 2.0, 4.0)
    );
    {
        let agent = app.world.get_component::<NavMeshAgent3D>(entity).unwrap();
        assert_eq!(agent.destination(), Some(Vec3::new(10.0, 0.0, 10.0)));
        assert!(agent.is_on_off_mesh_link());
    }

    // Subsequent tick does not re-apply the consumed offset.
    app.world.resource_mut::<FixedTimestep>().accumulator = 1.0 / 60.0;
    app.update();
    assert_eq!(
        app.world.get_component::<Transform3D>(entity).unwrap().position,
        Vec3::new(6.0, 2.0, 4.0)
    );
}
