use super::*;
use acacia_animation3d::ragdoll::{RagdollControl, RagdollPhase};
use acacia_animation3d::root_motion::{RootMotionDelta, RootMotionMode};
use acacia_ecs::{Phase, ScheduleNodeKey};

fn bone_world(app: &App, controller: Entity) -> Mat4 {
    let global = app.world.get::<GlobalTransform3D>(controller).unwrap();
    let pose = app.world.get::<PoseOutput>(controller).unwrap();
    Mat4::from_scale_rotation_translation(global.scale, global.rotation, global.position)
        * pose.local_transforms[0].to_mat4()
        * pose.local_transforms[1].to_mat4()
}

fn controlled(app: &mut App) -> (Entity, Entity) {
    let (controller, body) = scene(app, BodyType3D::Kinematic, 1.0);
    app.world.insert(controller, RagdollControl::new(1));
    tick(app);
    tick(app);
    (controller, body)
}

#[test]
fn partial_physics_does_not_feed_its_result_back_into_a_static_graph() {
    let mut app = app(true);
    let (controller, _) = scene(&mut app, BodyType3D::Dynamic, 0.5);
    tick(&mut app);
    let expected = bone_world(&app, controller);
    for _ in 0..8 {
        tick(&mut app);
        assert!(bone_world(&app, controller).abs_diff_eq(expected, 1e-5));
    }
}

#[test]
fn entering_inherits_kinematic_linear_and_angular_velocity_in_either_plugin_order() {
    for physics_first in [true, false] {
        let mut app = app(physics_first);
        let (controller, body) = controlled(&mut app);
        app.world
            .get_component_mut::<LocalTransform3D>(controller)
            .unwrap()
            .position
            .x += 0.2;
        app.world
            .get_component_mut::<LocalTransform3D>(controller)
            .unwrap()
            .rotation = Quat::from_rotation_y(0.03);
        tick(&mut app);
        let (start, velocity, angular) = {
            let physics = app.world.resource::<PhysicsWorld3D>();
            (
                physics.body_pose(body).unwrap().0,
                physics.get_velocity(body).unwrap(),
                physics.get_angular_velocity(body).unwrap(),
            )
        };
        assert!(velocity.length() > 1.0);
        assert!(angular.length() > 0.1);
        app.world
            .get_component_mut::<RagdollControl>(controller)
            .unwrap()
            .enter(0.0)
            .unwrap();
        tick(&mut app);
        let physics = app.world.resource::<PhysicsWorld3D>();
        assert!(
            physics
                .get_velocity(body)
                .unwrap()
                .abs_diff_eq(velocity, 1e-4)
        );
        assert!(
            physics
                .get_angular_velocity(body)
                .unwrap()
                .abs_diff_eq(angular, 1e-4)
        );
        assert!(
            physics
                .body_pose(body)
                .unwrap()
                .0
                .abs_diff_eq(start + velocity * 0.1, 1e-4)
        );
        assert_eq!(
            app.world.get::<Rigidbody3D>(body).unwrap().body_type,
            BodyType3D::Dynamic
        );
    }
}

#[test]
fn recovery_retains_displaced_root_and_then_returns_bodies_to_animation() {
    let mut app = app(true);
    let (controller, body) = controlled(&mut app);
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .enter(0.0)
        .unwrap();
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_velocity(body, Vec3::X * 10.0);
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_velocity(body, Vec3::ZERO);
    let before = bone_world(&app, controller);
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .recover(0.2)
        .unwrap();
    tick(&mut app);
    assert!(bone_world(&app, controller).abs_diff_eq(before, 1e-4));
    assert_eq!(
        app.world.get::<RagdollControl>(controller).unwrap().phase(),
        RagdollPhase::Recovering
    );
    assert_eq!(
        app.world.get::<Rigidbody3D>(body).unwrap().body_type,
        BodyType3D::Dynamic
    );
    tick(&mut app);
    assert!(bone_world(&app, controller).abs_diff_eq(before, 1e-4));
    assert_eq!(
        app.world.get::<RagdollControl>(controller).unwrap().phase(),
        RagdollPhase::Animated
    );
    assert_eq!(
        app.world.get::<Rigidbody3D>(body).unwrap().body_type,
        BodyType3D::Kinematic
    );
    assert!(
        (app.world
            .get::<GlobalTransform3D>(controller)
            .unwrap()
            .position
            .x
            - 4.0)
            .abs()
            < 1e-4
    );
}

#[test]
fn transition_reversal_preserves_body_state_and_redraw_does_not_advance_weight() {
    let mut app = app(false);
    let (controller, body) = controlled(&mut app);
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .enter(0.4)
        .unwrap();
    tick(&mut app);
    assert_eq!(
        app.world
            .get::<RagdollControl>(controller)
            .unwrap()
            .weight(),
        0.25
    );
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .recover(0.4)
        .unwrap();
    tick(&mut app);
    let state = app.world.get::<RagdollControl>(controller).unwrap().clone();
    let body_before = app
        .world
        .resource::<PhysicsWorld3D>()
        .body_pose(body)
        .unwrap();
    for _ in 0..5 {
        app.schedule
            .run_frame(&mut app.world, FrameExecution::RenderOnly);
    }
    assert_eq!(*app.world.get::<RagdollControl>(controller).unwrap(), state);
    assert_eq!(
        app.world
            .resource::<PhysicsWorld3D>()
            .body_pose(body)
            .unwrap(),
        body_before
    );
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .enter(0.4)
        .unwrap();
    tick(&mut app);
    assert!(
        app.world
            .resource::<PhysicsWorld3D>()
            .body_pose(body)
            .unwrap()
            .0
            .abs_diff_eq(body_before.0, 1e-5)
    );
    assert_eq!(
        app.world.get::<RagdollControl>(controller).unwrap().phase(),
        RagdollPhase::Entering
    );
}

#[test]
fn root_motion_is_suppressed_only_while_physics_owns_the_controller() {
    let mut app = app(true);
    let (controller, _) = controlled(&mut app);
    app.world
        .get_component_mut::<Animator3D>(controller)
        .unwrap()
        .root_motion_mode = RootMotionMode::Transform;
    app.schedule.upsert_exclusive_system(
        Phase::FixedUpdate,
        ScheduleNodeKey::new(99, 1),
        "TestRootMotion",
        move |world| {
            *world
                .get_component_mut::<RootMotionDelta>(controller)
                .unwrap() = RootMotionDelta {
                translation: Vec3::X,
                rotation: Quat::IDENTITY,
            };
        },
    );
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "AnimEvaluate", "TestRootMotion");
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "TestRootMotion", "RootMotionApply");
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .enter(0.0)
        .unwrap();
    tick(&mut app);
    assert!(
        (app.world
            .get::<LocalTransform3D>(controller)
            .unwrap()
            .position
            .x
            - 3.0)
            .abs()
            < 1e-4
    );
    assert_eq!(
        app.world
            .get::<RootMotionDelta>(controller)
            .unwrap()
            .translation,
        Vec3::ZERO
    );
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .recover(0.0)
        .unwrap();
    tick(&mut app);
    assert!(
        (app.world
            .get::<LocalTransform3D>(controller)
            .unwrap()
            .position
            .x
            - 4.0)
            .abs()
            < 1e-4
    );
}

#[test]
fn invalid_controller_does_not_change_body_types_or_swallow_root_motion() {
    let mut app = app(true);
    let (controller, body) = controlled(&mut app);
    let mut control = RagdollControl::new(0);
    control.enter(0.0).unwrap();
    app.world.insert(controller, control);
    tick(&mut app);
    assert_eq!(
        app.world.get::<Rigidbody3D>(body).unwrap().body_type,
        BodyType3D::Kinematic
    );
    assert!(
        !app.world
            .get::<RagdollControl>(controller)
            .unwrap()
            .owns_root_motion()
    );
}

#[test]
fn recovery_preserves_world_pose_under_a_scaled_parent_and_child_body() {
    let mut app = app(false);
    app.world
        .register_component::<acacia_ecs::hierarchy::Children>("Children");
    let (controller, body) = scene(&mut app, BodyType3D::Kinematic, 1.0);
    let parent = app.world.spawn();
    set_transform(
        &mut app,
        parent,
        BoneTransform {
            translation: Vec3::X * 10.0,
            rotation: Quat::from_rotation_y(0.3),
            scale: Vec3::splat(2.0),
        },
    );
    app.world.set_parent(controller, parent);
    app.world.set_parent(body, controller);
    app.world.insert(
        body,
        LocalTransform3D {
            position: Vec3::Y * 1.5,
            rotation: Quat::from_rotation_z(0.4),
            scale: Vec3::ONE,
        },
    );
    app.world.insert(controller, RagdollControl::new(1));
    tick(&mut app);
    tick(&mut app);
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .enter(0.0)
        .unwrap();
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_velocity(body, Vec3::X * 10.0);
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_velocity(body, Vec3::ZERO);
    let before = bone_world(&app, controller);
    let before_body = app
        .world
        .resource::<PhysicsWorld3D>()
        .body_pose(body)
        .unwrap();
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .recover(0.2)
        .unwrap();
    tick(&mut app);
    assert!(bone_world(&app, controller).abs_diff_eq(before, 1e-4));
    assert!(
        app.world
            .resource::<PhysicsWorld3D>()
            .body_pose(body)
            .unwrap()
            .0
            .abs_diff_eq(before_body.0, 1e-4)
    );
    tick(&mut app);
    assert!(bone_world(&app, controller).abs_diff_eq(before, 1e-4));
}

#[test]
fn losing_the_physics_backend_releases_root_motion_without_advancing_control() {
    let mut app = app(true);
    let (controller, _) = controlled(&mut app);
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
    app.world.remove_resource::<PhysicsWorld3D>();
    acacia_animation3d::systems::animation_prepare_ragdolls(&mut app.world);
    let control = app.world.get::<RagdollControl>(controller).unwrap();
    assert!(!control.owns_root_motion());
    assert_eq!(control.weight(), weight);
}

#[test]
fn rollback_restores_ragdoll_blend_and_animated_pose_cache() {
    use acacia_animation3d::systems::AnimationSnapshot;
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType3D::Kinematic, 1.0);
    app.world
        .get_component_mut::<RagdollMapping>(controller)
        .unwrap()
        .bones[0]
        .body_from_bone
        .rotation = Quat::IDENTITY;
    app.world.insert(controller, RagdollControl::new(1));
    tick(&mut app);
    tick(&mut app);
    app.world
        .get_component_mut::<RagdollControl>(controller)
        .unwrap()
        .enter(0.4)
        .unwrap();
    tick(&mut app);
    let saved = AnimationSnapshot::capture(&app.world, controller).unwrap();
    let mut saved = AnimationSnapshot::from_bytes(&saved.to_bytes().unwrap()).unwrap();
    let body_at_capture = app
        .world
        .resource::<PhysicsWorld3D>()
        .body_pose(body)
        .unwrap();
    tick(&mut app);
    let expected = AnimationSnapshot::capture(&app.world, controller)
        .unwrap()
        .to_bytes()
        .unwrap();
    tick(&mut app);
    // This fixture has stationary dynamic bodies, zero gravity and no contacts;
    // the external physics state is identical at both simulation boundaries.
    assert_eq!(
        app.world
            .resource::<PhysicsWorld3D>()
            .body_pose(body)
            .unwrap(),
        body_at_capture
    );
    saved.restore(&mut app.world).unwrap();
    tick(&mut app);
    assert_eq!(
        AnimationSnapshot::capture(&app.world, controller)
            .unwrap()
            .to_bytes()
            .unwrap(),
        expected
    );
}
