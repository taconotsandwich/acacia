use super::*;
use acacia_animation3d::ragdoll::RagdollControl;

#[test]
fn disabled_animator_releases_ownership_and_resumes_control_when_enabled() {
    for disable_parent in [false, true] {
        let mut app = app(true);
        app.world
            .register_component::<acacia_ecs::hierarchy::Children>("Children");
        let (controller, _) = scene(&mut app, BodyType3D::Kinematic, 1.0);
        let parent = app.world.spawn();
        app.world.set_parent(controller, parent);
        app.world.insert(controller, RagdollControl::new(1));
        tick(&mut app);
        tick(&mut app);
        app.world
            .get_component_mut::<RagdollControl>(controller)
            .unwrap()
            .enter(0.4)
            .unwrap();
        tick(&mut app);
        let weight = app
            .world
            .get::<RagdollControl>(controller)
            .unwrap()
            .weight();
        assert!(
            app.world
                .get::<RagdollControl>(controller)
                .unwrap()
                .owns_root_motion()
        );

        if disable_parent {
            app.world.set_active(parent, false);
        } else {
            assert!(
                app.world
                    .set_component_enabled::<Animator3D>(controller, false)
            );
        }
        tick(&mut app);
        {
            let control = app.world.get::<RagdollControl>(controller).unwrap();
            assert!(!control.owns_root_motion());
            assert_eq!(control.weight(), weight);
        }

        if disable_parent {
            app.world.set_active(parent, true);
        } else {
            assert!(
                app.world
                    .set_component_enabled::<Animator3D>(controller, true)
            );
        }
        tick(&mut app);
        tick(&mut app);
        let control = app.world.get::<RagdollControl>(controller).unwrap();
        assert!(control.owns_root_motion());
        assert!(control.weight() > weight);
    }
}

#[test]
fn disabled_rigidbody_cannot_be_taken_over_by_a_ragdoll_transition() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType3D::Kinematic, 1.0);
    app.world.insert(controller, RagdollControl::new(1));
    tick(&mut app);
    tick(&mut app);
    assert!(app.world.set_component_enabled::<Rigidbody3D>(body, false));
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .enter(0.0)
        .unwrap();
    tick(&mut app);
    let control = app.world.get::<RagdollControl>(controller).unwrap();
    assert!(!control.owns_root_motion());
    assert_eq!(control.weight(), 0.0);
    assert_eq!(
        app.world.get::<Rigidbody3D>(body).unwrap().body_type,
        BodyType3D::Kinematic
    );
}

#[test]
fn disabled_controller_does_not_compete_for_a_body() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType3D::Kinematic, 1.0);
    app.world.insert(controller, RagdollControl::new(1));
    let (other, _) = scene(&mut app, BodyType3D::Kinematic, 1.0);
    app.world
        .get_component_mut::<RagdollMapping>(other)
        .unwrap()
        .bones[0]
        .body = body;
    app.world.insert(other, RagdollControl::new(1));
    assert!(app.world.set_component_enabled::<Animator3D>(other, false));
    tick(&mut app);
    tick(&mut app);
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .enter(0.0)
        .unwrap();
    tick(&mut app);
    assert!(
        app.world
            .get::<RagdollControl>(controller)
            .unwrap()
            .owns_root_motion()
    );
    assert_eq!(
        app.world.get::<Rigidbody3D>(body).unwrap().body_type,
        BodyType3D::Dynamic
    );
}
