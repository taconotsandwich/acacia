//! 3D animation driving and driven by 3D physics: root motion, ragdolls and
//! the order the two plugins run in.

use acacia_animation3d::components::{Animator3D, PoseOutput, SkeletonRef};
use acacia_animation3d::graph::node::{AnimationGraph, GraphNode};
use acacia_animation3d::ragdoll::{RagdollBone, RagdollMapping};
use acacia_animation3d::{
    AnimationRuntimePlugin, AnimationUpdateMode, BoneTransform, ParameterLayout, Skeleton,
    SkinningData,
};
use acacia_app::{App, DefaultPlugins, Time};
use acacia_core::{Asset, AssetId, Entity, Resource};
use acacia_ecs::{FixedTimestep, FrameExecution, GlobalTransform3D, LocalTransform3D};
use acacia_loader::Handle;
use acacia_physics3d::{BodyType3D, PhysicsConfig3D, PhysicsWorld3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use glam::{Mat4, Quat, Vec3};

fn loaded<T: Asset + Resource>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(value));
    handle
}

fn app(physics_first: bool) -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    if physics_first {
        app.add_plugin(PhysicsPlugin3D);
    }
    app.add_plugin(AnimationRuntimePlugin);
    if !physics_first {
        app.add_plugin(PhysicsPlugin3D);
    }
    app.world.resource_mut::<FixedTimestep>().fixed_delta_secs = 0.1;
    let config = app.world.resource_mut::<PhysicsConfig3D>();
    config.fixed_timestep = 0.1;
    config.gravity = Vec3::ZERO;
    app
}

fn set_transform(app: &mut App, entity: Entity, transform: BoneTransform) {
    app.world.insert(
        entity,
        LocalTransform3D {
            position: transform.translation,
            rotation: transform.rotation,
            scale: transform.scale,
        },
    );
    app.world.insert(
        entity,
        GlobalTransform3D {
            position: transform.translation,
            rotation: transform.rotation,
            scale: transform.scale,
        },
    );
}

fn scene(app: &mut App, body_type: BodyType3D, weight: f32) -> (Entity, Entity) {
    let skeleton = loaded(Skeleton::new(
        vec!["root".into(), "bone".into()],
        vec![-1, 0],
        vec![
            BoneTransform::IDENTITY,
            BoneTransform {
                translation: Vec3::Y,
                ..BoneTransform::IDENTITY
            },
        ],
        vec![Mat4::IDENTITY; 2],
    ));
    let graph = loaded(AnimationGraph {
        skeleton_id: skeleton.id(),
        nodes: vec![
            GraphNode::RestPose { out: 0 },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 0,
        state_metadata: Vec::new(),
    });
    let controller = app.world.spawn();
    let mut animator = Animator3D::from_graph_handle(graph);
    animator.update_mode = AnimationUpdateMode::Fixed;
    app.world.insert(controller, animator);
    app.world.insert(controller, SkeletonRef { skeleton });
    app.world.insert(controller, PoseOutput::new(2));
    app.world.insert(
        controller,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    set_transform(
        app,
        controller,
        BoneTransform {
            translation: Vec3::X * 3.0,
            scale: Vec3::splat(2.0),
            ..BoneTransform::IDENTITY
        },
    );
    let body = app.world.spawn();
    app.world.insert(
        body,
        Rigidbody3D {
            body_type,
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: Some(1.0),
            ..Rigidbody3D::default()
        },
    );
    set_transform(
        app,
        body,
        BoneTransform {
            translation: Vec3::new(3.0, 4.0, 0.0),
            ..BoneTransform::IDENTITY
        },
    );
    app.world.insert(
        controller,
        RagdollMapping {
            bones: vec![RagdollBone {
                bone_index: 1,
                body,
                body_from_bone: BoneTransform {
                    translation: Vec3::Y * 0.5,
                    rotation: Quat::from_rotation_z(0.4),
                    ..BoneTransform::IDENTITY
                },
                physics_weight: weight,
            }],
        },
    );
    (controller, body)
}

fn tick(app: &mut App) {
    app.world
        .resource_mut::<Time>()
        .advance_seconds_before_schedule(0.1);
    app.schedule
        .run_frame(&mut app.world, FrameExecution::UpdateOnly);
}

#[test]
fn kinematic_targets_reach_the_same_step_in_either_plugin_registration_order() {
    for physics_first in [false, true] {
        let mut app = app(physics_first);
        let (_, body) = scene(&mut app, BodyType3D::Kinematic, 0.0);
        tick(&mut app);
        let physics = app.world.resource::<PhysicsWorld3D>();
        let (position, rotation) = physics.body_pose(body).unwrap();
        assert!(position.abs_diff_eq(Vec3::new(3.0, 3.0, 0.0), 1e-4));
        assert!(rotation.abs_diff_eq(Quat::from_rotation_z(0.4), 1e-4));
        assert!(
            physics
                .get_velocity(body)
                .unwrap()
                .abs_diff_eq(Vec3::NEG_Y * 10.0, 1e-3)
        );
    }
}

#[test]
fn simulated_body_blends_back_after_the_step_and_redraw_does_not_advance_it() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType3D::Dynamic, 1.0);
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_velocity(body, Vec3::X * 2.0);
    tick(&mut app);
    let (body_position, body_rotation) = app
        .world
        .resource::<PhysicsWorld3D>()
        .body_pose(body)
        .unwrap();
    assert!((body_position.x - 3.2).abs() < 1e-4);
    let body_from_bone = app.world.get::<RagdollMapping>(controller).unwrap().bones[0]
        .body_from_bone
        .to_mat4();
    let expected_bone_world =
        Mat4::from_scale_rotation_translation(Vec3::splat(2.0), body_rotation, body_position)
            * body_from_bone.inverse();
    let pose = app
        .world
        .get::<PoseOutput>(controller)
        .unwrap()
        .local_transforms
        .clone();
    let root =
        Mat4::from_scale_rotation_translation(Vec3::splat(2.0), Quat::IDENTITY, Vec3::X * 3.0);
    assert!((root * pose[0].to_mat4() * pose[1].to_mat4()).abs_diff_eq(expected_bone_world, 1e-4));
    assert!(
        !app.world
            .get::<SkinningData>(controller)
            .unwrap()
            .matrices
            .is_empty()
    );
    for _ in 0..4 {
        app.schedule
            .run_frame(&mut app.world, FrameExecution::RenderOnly);
    }
    assert_eq!(
        app.world
            .get::<PoseOutput>(controller)
            .unwrap()
            .local_transforms,
        pose
    );
    assert_eq!(
        app.world
            .resource::<PhysicsWorld3D>()
            .body_pose(body)
            .unwrap(),
        (body_position, body_rotation)
    );
}

#[test]
fn omitted_lod_bone_can_still_receive_physics_and_publish_a_full_palette() {
    let mut app = app(false);
    let (controller, body) = scene(&mut app, BodyType3D::Dynamic, 1.0);
    let original = app
        .world
        .get::<SkeletonRef>(controller)
        .unwrap()
        .skeleton
        .clone();
    let mut skeleton = original.get().unwrap().as_ref().clone();
    skeleton.bone_lods.push(acacia_animation3d::BoneLodLevel {
        required_bones: vec![0],
    });
    let replacement = Handle::new(original.id());
    replacement.set_loading();
    assert!(replacement.set_loaded(skeleton.clone()));
    app.world
        .get_component_mut::<SkeletonRef>(controller)
        .unwrap()
        .skeleton = replacement;
    app.world
        .get_component_mut::<Animator3D>(controller)
        .unwrap()
        .lod_level = 1;
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_velocity(body, Vec3::X);
    tick(&mut app);
    let pose = app.world.get::<PoseOutput>(controller).unwrap();
    assert_eq!(pose.local_transforms.len(), 2);
    assert!(pose.local_transforms[1].translation.x.abs() > 0.01);
    assert_eq!(
        app.world.get::<SkinningData>(controller).unwrap().matrices,
        acacia_animation3d::skinning::compute_skinning_matrices(&skeleton, &pose.local_transforms)
    );
}

#[test]
fn multiply_owned_body_is_not_driven_by_an_arbitrary_controller() {
    let mut app = app(true);
    let (_, body) = scene(&mut app, BodyType3D::Kinematic, 0.0);
    let (other_controller, _) = scene(&mut app, BodyType3D::Kinematic, 0.0);
    app.world
        .get_component_mut::<RagdollMapping>(other_controller)
        .unwrap()
        .bones[0]
        .body = body;
    tick(&mut app);
    assert!(
        app.world
            .resource::<PhysicsWorld3D>()
            .body_pose(body)
            .unwrap()
            .0
            .abs_diff_eq(Vec3::new(3.0, 4.0, 0.0), 1e-4)
    );
}

#[test]
fn frame_clock_controller_does_not_drive_a_fixed_physics_target() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType3D::Kinematic, 0.0);
    app.world
        .get_component_mut::<Animator3D>(controller)
        .unwrap()
        .update_mode = AnimationUpdateMode::Frame;
    tick(&mut app);
    assert!(
        app.world
            .resource::<PhysicsWorld3D>()
            .body_pose(body)
            .unwrap()
            .0
            .abs_diff_eq(Vec3::new(3.0, 4.0, 0.0), 1e-4)
    );
}

mod transitions;

mod activity;
