use super::*;
use acacia_animation_core::{RagdollPhase, RootMotionMode};
use acacia_animation3d::root_motion::RootMotionDelta;
use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{Phase, ScheduleNodeKey};

fn bone_world(app: &App, controller: Entity) -> Mat4 {
    let global = app.world.get::<WorldTransform3D>(controller).unwrap();
    let pose = app.world.get::<PoseOutput>(controller).unwrap();
    Mat4::from_scale_rotation_translation(
        global.scale().to_glam(),
        global.rotation().to_glam(),
        global.position().to_glam(),
    ) * pose.local_transforms[0].to_mat4()
        * pose.local_transforms[1].to_mat4()
}

fn controlled(app: &mut App) -> (Entity, Entity) {
    let (controller, body) = scene(app, BodyType::Kinematic, 1.0);
    tick(app);
    tick(app);
    (controller, body)
}

#[test]
fn partial_physics_does_not_feed_its_result_back_into_a_static_graph() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType::Dynamic, 0.5);
    tick(&mut app);
    tick(&mut app);
    request(&mut app, controller, true, 0.0);
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_linear_velocity(body, (Vec3::X * 5.0).to_script());
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_linear_velocity(body, Vector3::ZERO);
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
        let mut transform = app.world.get_component_mut::<Transform3D>(controller).unwrap();
        let position = transform.local_position().to_glam() + Vec3::X * 0.2;
        transform.set_local_position(position.to_script());
        app.world
            .get_component_mut::<Transform3D>(controller)
            .unwrap()
            .set_local_rotation(Quat::from_rotation_y(0.03).to_script());
        tick(&mut app);
        let (start, velocity, angular) = {
            let physics = app.world.resource::<PhysicsWorld3D>();
            (
                physics.body_pose(body).unwrap().0,
                physics.linear_velocity(body).unwrap(),
                physics.angular_velocity(body).unwrap(),
            )
        };
        assert!(velocity.length() > 1.0);
        assert!(angular.length() > 0.1);
        request(&mut app, controller, true, 0.0);
        tick(&mut app);
        let physics = app.world.resource::<PhysicsWorld3D>();
        assert!(
            physics
                .linear_velocity(body)
                .unwrap()
                .to_glam()
                .abs_diff_eq(velocity.to_glam(), 1e-4)
        );
        assert!(
            physics
                .angular_velocity(body)
                .unwrap()
                .to_glam()
                .abs_diff_eq(angular.to_glam(), 1e-4)
        );
        assert!(
            physics
                .body_pose(body)
                .unwrap()
                .0
                .to_glam()
                .abs_diff_eq((start + velocity * 0.1).to_glam(), 1e-4)
        );
        assert_eq!(
            app.world.get::<Rigidbody3D>(body).unwrap().body_type(),
            BodyType::Dynamic
        );
    }
}

#[test]
fn recovery_retains_displaced_root_and_then_returns_bodies_to_animation() {
    let mut app = app(true);
    let (controller, body) = controlled(&mut app);
    request(&mut app, controller, true, 0.0);
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_linear_velocity(body, (Vec3::X * 10.0).to_script());
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_linear_velocity(body, Vector3::ZERO);
    let before = bone_world(&app, controller);
    request(&mut app, controller, false, 0.2);
    tick(&mut app);
    assert!(bone_world(&app, controller).abs_diff_eq(before, 1e-4));
    assert_eq!(
        app.world.get::<RagdollControl>(controller).unwrap().phase(),
        RagdollPhase::Recovering
    );
    assert_eq!(
        app.world.get::<Rigidbody3D>(body).unwrap().body_type(),
        BodyType::Dynamic
    );
    tick(&mut app);
    assert!(bone_world(&app, controller).abs_diff_eq(before, 1e-4));
    assert_eq!(
        app.world.get::<RagdollControl>(controller).unwrap().phase(),
        RagdollPhase::Animated
    );
    assert_eq!(
        app.world.get::<Rigidbody3D>(body).unwrap().body_type(),
        BodyType::Kinematic
    );
    assert!((app.world.get::<WorldTransform3D>(controller).unwrap().position().x - 4.0).abs() < 1e-4);
}

#[test]
fn transition_reversal_preserves_body_state_and_redraw_does_not_advance_weight() {
    let mut app = app(false);
    let (controller, body) = controlled(&mut app);
    request(&mut app, controller, true, 0.4);
    tick(&mut app);
    assert_eq!(app.world.get::<RagdollControl>(controller).unwrap().weight(), 0.25);
    request(&mut app, controller, false, 0.4);
    tick(&mut app);
    let state = app.world.get::<RagdollControl>(controller).unwrap().clone();
    let body_before = app.world.resource::<PhysicsWorld3D>().body_pose(body).unwrap();
    for _ in 0..5 {
        app.schedule.run_frame(&mut app.world, FrameExecution::RenderOnly);
    }
    assert_eq!(*app.world.get::<RagdollControl>(controller).unwrap(), state);
    assert_eq!(
        app.world.resource::<PhysicsWorld3D>().body_pose(body).unwrap(),
        body_before
    );
    request(&mut app, controller, true, 0.4);
    tick(&mut app);
    assert!(
        app.world
            .resource::<PhysicsWorld3D>()
            .body_pose(body)
            .unwrap()
            .0
            .to_glam()
            .abs_diff_eq(body_before.0.to_glam(), 1e-5)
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
        .set_root_motion_mode(RootMotionMode::Transform);
    app.schedule.upsert_exclusive_system(
        Phase::FixedUpdate,
        ScheduleNodeKey::new(99, 1),
        "TestRootMotion",
        move |world| {
            *world.get_component_mut::<RootMotionDelta>(controller).unwrap() = RootMotionDelta {
                translation: Vec3::X,
                rotation: Quat::IDENTITY,
            };
        },
    );
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "AnimEvaluate", "TestRootMotion");
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "TestRootMotion", "RootMotionApply");
    request(&mut app, controller, true, 0.0);
    tick(&mut app);
    assert!((app.world.get::<Transform3D>(controller).unwrap().local_position().x - 3.0).abs() < 1e-4);
    assert_eq!(
        app.world.get::<RootMotionDelta>(controller).unwrap().translation,
        Vec3::ZERO
    );
    request(&mut app, controller, false, 0.0);
    tick(&mut app);
    assert!((app.world.get::<Transform3D>(controller).unwrap().local_position().x - 4.0).abs() < 1e-4);
}

#[test]
fn invalid_controller_does_not_change_body_types_or_swallow_root_motion() {
    let mut app = app(true);
    let (controller, body) = controlled(&mut app);
    let rootless = RagdollMapping3D::default()
        .with_recovery_root_bone(0)
        .with_bones(app.world.get::<RagdollMapping3D>(controller).unwrap().bones().to_vec());
    app.world.insert(controller, rootless);
    request(&mut app, controller, true, 0.0);
    tick(&mut app);
    assert_eq!(
        app.world.get::<Rigidbody3D>(body).unwrap().body_type(),
        BodyType::Kinematic
    );
    assert!(!app.world.get::<RagdollControl>(controller).unwrap().owns_root_motion());
}

#[test]
fn recovery_preserves_world_pose_under_a_scaled_parent_and_child_body() {
    let mut app = app(false);
    app.world
        .register_component::<acacia_ecs::hierarchy::Children>("Children");
    let (controller, body) = scene(&mut app, BodyType::Kinematic, 1.0);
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
        Transform3D::identity()
            .with_local_position((Vec3::Y * 1.5).to_script())
            .with_local_rotation(Quat::from_rotation_z(0.4).to_script())
            .with_local_scale(Vector3::ONE),
    );
    tick(&mut app);
    tick(&mut app);
    request(&mut app, controller, true, 0.0);
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_linear_velocity(body, (Vec3::X * 10.0).to_script());
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_linear_velocity(body, Vector3::ZERO);
    let before = bone_world(&app, controller);
    let before_body = app.world.resource::<PhysicsWorld3D>().body_pose(body).unwrap();
    request(&mut app, controller, false, 0.2);
    tick(&mut app);
    assert!(bone_world(&app, controller).abs_diff_eq(before, 1e-4));
    assert!(
        app.world
            .resource::<PhysicsWorld3D>()
            .body_pose(body)
            .unwrap()
            .0
            .to_glam()
            .abs_diff_eq(before_body.0.to_glam(), 1e-4)
    );
    tick(&mut app);
    assert!(bone_world(&app, controller).abs_diff_eq(before, 1e-4));
}

#[test]
fn losing_the_physics_backend_releases_root_motion_without_advancing_control() {
    let mut app = app(true);
    let (controller, _) = controlled(&mut app);
    request(&mut app, controller, true, 0.4);
    tick(&mut app);
    let weight = app.world.get::<RagdollControl>(controller).unwrap().weight();
    assert!(app.world.get::<RagdollControl>(controller).unwrap().owns_root_motion());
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
    let (controller, body) = scene(&mut app, BodyType::Kinematic, 1.0);
    set_transform(
        &mut app,
        body,
        BoneTransform {
            translation: Vec3::new(3.0, 3.0, 0.0),
            scale: Vec3::splat(2.0),
            ..BoneTransform::IDENTITY
        },
    );
    tick(&mut app);
    tick(&mut app);
    request(&mut app, controller, true, 0.4);
    tick(&mut app);
    let saved = AnimationSnapshot::capture(&app.world, controller).unwrap();
    let mut saved = AnimationSnapshot::from_bytes(&saved.to_bytes().unwrap()).unwrap();
    let body_at_capture = app.world.resource::<PhysicsWorld3D>().body_pose(body).unwrap();
    tick(&mut app);
    let expected = AnimationSnapshot::capture(&app.world, controller)
        .unwrap()
        .to_bytes()
        .unwrap();
    tick(&mut app);
    // This fixture has stationary dynamic bodies, zero gravity and no contacts;
    // the external physics state is identical at both simulation boundaries.
    assert_eq!(
        app.world.resource::<PhysicsWorld3D>().body_pose(body).unwrap(),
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

/// A world spawned like `first`, on `first`'s assets, whose body sits where
/// `first`'s simulation has it, as restoring the rest of the world puts it.
fn second_world(first: &App, controller: Entity, body: Entity) -> App {
    let mut second = app(true);
    assert_eq!(scene(&mut second, BodyType::Dynamic, 1.0), (controller, body));
    let skeleton = first.world.get::<SkeletonRef>(controller).unwrap().clone();
    let animator = first.world.get::<Animator3D>(controller).unwrap().clone();
    second.world.insert(controller, skeleton);
    second.world.insert(controller, animator);
    let (translation, rotation) = first.world.resource::<PhysicsWorld3D>().body_pose(body).unwrap();
    set_transform(
        &mut second,
        body,
        BoneTransform {
            translation: translation.to_glam(),
            rotation: rotation.to_glam(),
            scale: Vec3::splat(2.0),
        },
    );
    second
}

#[test]
fn a_snapshot_restored_before_the_first_prepare_brings_the_body_frames_it_was_taken_with() {
    use acacia_animation3d::systems::AnimationSnapshot;
    let mut first = app(true);
    let (controller, body) = scene(&mut first, BodyType::Dynamic, 1.0);
    tick(&mut first);
    tick(&mut first);
    request(&mut first, controller, true, 0.4);
    tick(&mut first);
    first
        .world
        .resource_mut::<PhysicsWorld3D>()
        .set_linear_velocity(body, (Vec3::X * 5.0).to_script());
    tick(&mut first);
    first
        .world
        .resource_mut::<PhysicsWorld3D>()
        .set_linear_velocity(body, Vector3::ZERO);
    let bytes = AnimationSnapshot::capture(&first.world, controller)
        .unwrap()
        .to_bytes()
        .unwrap();
    let mut second = second_world(&first, controller, body);
    AnimationSnapshot::from_bytes(&bytes)
        .unwrap()
        .restore(&mut second.world)
        .unwrap();
    tick(&mut first);
    tick(&mut second);
    let (expected, actual) = (bone_world(&first, controller), bone_world(&second, controller));
    assert!(actual.abs_diff_eq(expected, 1e-4), "bone at {actual}, not {expected}");
}

#[test]
fn rolling_back_to_before_the_first_prepare_takes_the_same_placements_again() {
    use acacia_animation3d::systems::AnimationSnapshot;
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType::Dynamic, 1.0);
    let mut spawned = AnimationSnapshot::capture(&app.world, controller).unwrap();
    tick(&mut app);
    tick(&mut app);
    request(&mut app, controller, true, 0.0);
    tick(&mut app);
    push(&mut app, body);
    tick(&mut app);
    // The rest of the world goes back first: the body where it was spawned,
    // at rest.
    set_transform(
        &mut app,
        body,
        BoneTransform {
            translation: Vec3::new(3.0, 3.0, 0.0),
            rotation: Quat::from_rotation_z(0.4),
            scale: Vec3::splat(2.0),
        },
    );
    let mut physics = app.world.resource_mut::<PhysicsWorld3D>();
    physics.set_linear_velocity(body, Vector3::ZERO);
    physics.set_angular_velocity(body, Vector3::ZERO);
    spawned.restore(&mut app.world).unwrap();
    tick(&mut app);
    lower(&mut app, controller);
    tick(&mut app);
    assert_on_the_lowered_bone(&app, body);
}
