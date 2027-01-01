//! 3D animation driving and driven by 3D physics: root motion, ragdolls and
//! the order the two plugins run in.

use acacia_animation_core::{AnimationUpdateMode, ParameterLayout};
use acacia_animation3d::components::{Animator3D, PoseOutput, SkeletonRef};
use acacia_animation3d::graph::node::GraphNode;
use acacia_animation3d::ragdoll::{RagdollBoneBinding, RagdollControl, RagdollMapping3D};
use acacia_animation3d::{AnimationRuntimePlugin, BoneTransform, Skeleton3D, SkinningData};
use acacia_app::{App, DefaultPlugins, Time};
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Asset, AssetId, BodyType, Entity, Resource, Vector3};
use acacia_ecs::{
    ExecutionPlacement, FixedTimestep, FrameExecution, Phase, ScheduleNodeKey, Transform3D, WorldTransform3D,
};
use acacia_loader::Handle;
use acacia_physics3d::{PhysicsSettings3D, PhysicsWorld3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use glam::{Mat4, Quat, Vec3};

fn loaded<T: Asset + Resource>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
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
    let mut config = app.world.resource_mut::<PhysicsSettings3D>();
    config.fixed_timestep = 0.1;
    config.gravity = Vector3::ZERO;
    app
}

fn set_transform(app: &mut App, entity: Entity, transform: BoneTransform) {
    app.world.insert(
        entity,
        Transform3D::identity()
            .with_local_position(transform.translation.to_script())
            .with_local_rotation(transform.rotation.to_script())
            .with_local_scale(transform.scale.to_script()),
    );
    app.world.insert(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(transform.translation.to_script())
            .with_local_rotation(transform.rotation.to_script())
            .with_local_scale(transform.scale.to_script())
            .to_world(),
    );
}

/// The frame the scene's body sits in against its bone, which its mapping's
/// first use works out from that placement.
fn body_from_bone() -> Mat4 {
    Mat4::from_rotation_translation(Quat::from_rotation_z(0.4), Vec3::Y * 0.5)
}

/// A fixed-update controller at x = 3 with scale 2, whose ragdoll maps its
/// second bone to one body. The body sits on that bone's rest frame times
/// `body_from_bone`, at (3, 3, 0) with the bone's world scale.
fn scene(app: &mut App, body_type: BodyType, weight: f32) -> (Entity, Entity) {
    let skeleton = loaded(acacia_animation3d::engine::skeleton_new(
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
    let graph = loaded(acacia_animation3d::engine::graph_new(
        skeleton.id(),
        vec![GraphNode::RestPose { out: 0 }, GraphNode::Output { input: 0 }],
        ParameterLayout::default(),
        Vec::new(),
        1,
        0,
        Vec::new(),
    ));
    let controller = app.world.spawn();
    let mut animator = acacia_animation3d::engine::animator_from_graph_handle(graph);
    animator.set_update_mode(AnimationUpdateMode::Fixed);
    app.world.insert(controller, animator);
    app.world.insert(controller, SkeletonRef { skeleton });
    app.world.insert(controller, PoseOutput::new(2));
    app.world.insert(controller, SkinningData { matrices: Vec::new() });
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
        Rigidbody3D::default()
            .with_body_type(body_type)
            .with_gravity_scale(0.0)
            .unwrap()
            .with_linear_damping(0.0)
            .unwrap()
            .with_angular_damping(0.0)
            .unwrap()
            .with_mass_override(Some(1.0))
            .unwrap(),
    );
    set_transform(
        app,
        body,
        BoneTransform {
            translation: Vec3::new(3.0, 3.0, 0.0),
            rotation: Quat::from_rotation_z(0.4),
            scale: Vec3::splat(2.0),
        },
    );
    app.world.insert(controller, mapping(body, weight));
    (controller, body)
}

/// A ragdoll that maps bone 1, its recovery root, to `body`.
fn mapping(body: Entity, weight: f32) -> RagdollMapping3D {
    RagdollMapping3D::default()
        .with_recovery_root_bone(1)
        .with_bones(vec![RagdollBoneBinding {
            bone_index: 1,
            body,
            physics_weight: weight,
        }])
}

fn tick(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.1);
    app.schedule.run_frame(&mut app.world, FrameExecution::UpdateOnly);
}

/// Move `controller` one unit down, so the bone its body follows does too.
fn lower(app: &mut App, controller: Entity) {
    let mut transform = app.world.get_component_mut::<Transform3D>(controller).unwrap();
    let lowered = transform.local_position().to_glam() - Vec3::Y;
    transform.set_local_position(lowered.to_script());
}

/// Start a transition the way a script does, through the checks every script
/// language shares.
fn request(app: &mut App, controller: Entity, simulate: bool, seconds: f32) {
    let seconds = acacia_animation3d::engine::ragdoll::check_transition(
        app.world.get::<Animator3D>(controller).as_deref(),
        app.world.get::<RagdollMapping3D>(controller).as_deref(),
        seconds,
    )
    .unwrap();
    let mut control = app.world.get_component_mut::<RagdollControl>(controller).unwrap();
    acacia_animation3d::engine::ragdoll::apply_transition(&mut control, simulate, seconds);
}

fn body_position(app: &App, body: Entity) -> Vec3 {
    app.world
        .resource::<PhysicsWorld3D>()
        .body_pose(body)
        .unwrap()
        .0
        .to_glam()
}

/// Put `controller`'s skeleton back to loading, as a spawned prefab's is;
/// loading the returned skeleton into the returned handle finishes it.
fn hold_skeleton(app: &mut App, controller: Entity) -> (Handle<Skeleton3D>, Skeleton3D) {
    let mut reference = app.world.get_component_mut::<SkeletonRef>(controller).unwrap();
    let skeleton = reference.skeleton.get().unwrap().as_ref().clone();
    let held = Handle::new(reference.skeleton.id());
    assert!(acacia_loader::engine::handle_set_loading(&held));
    reference.skeleton = held.clone();
    (held, skeleton)
}

/// Set `body` moving and turning, so a simulated body leaves where it was
/// authored.
fn push(app: &mut App, body: Entity) {
    let mut physics = app.world.resource_mut::<PhysicsWorld3D>();
    physics.set_linear_velocity(body, (Vec3::NEG_Y * 5.0).to_script());
    physics.set_angular_velocity(body, (Vec3::Z * 2.0).to_script());
}

fn set_update_mode(app: &mut App, controller: Entity, mode: AnimationUpdateMode) {
    app.world
        .get_component_mut::<Animator3D>(controller)
        .unwrap()
        .set_update_mode(mode);
}

/// `body` sits on its bone's frame times `body_from_bone` under a controller
/// lowered once from where `scene` put it.
#[track_caller]
fn assert_on_the_lowered_bone(app: &App, body: Entity) {
    let (position, rotation) = app.world.resource::<PhysicsWorld3D>().body_pose(body).unwrap();
    assert!(
        position.to_glam().abs_diff_eq(Vec3::new(3.0, 2.0, 0.0), 1e-4),
        "body at {position}"
    );
    assert!(
        rotation.to_glam().abs_diff_eq(Quat::from_rotation_z(0.4), 1e-4),
        "body turned {rotation:?}"
    );
}

/// Tick `app` while the pushed `body` moves away from where it was authored.
fn let_it_move(app: &mut App, body: Entity) {
    tick(app);
    push(app, body);
    for _ in 0..3 {
        tick(app);
    }
    let moved = body_position(app, body);
    assert!(
        !moved.abs_diff_eq(Vec3::new(3.0, 3.0, 0.0), 0.5),
        "body stayed at {moved}"
    );
}

#[test]
fn kinematic_targets_reach_the_same_step_in_either_plugin_registration_order() {
    for physics_first in [false, true] {
        let mut app = app(physics_first);
        let (controller, body) = scene(&mut app, BodyType::Kinematic, 1.0);
        tick(&mut app);
        assert!(body_position(&app, body).abs_diff_eq(Vec3::new(3.0, 3.0, 0.0), 1e-4));
        lower(&mut app, controller);
        tick(&mut app);
        let physics = app.world.resource::<PhysicsWorld3D>();
        let (position, rotation) = physics.body_pose(body).unwrap();
        assert!(position.to_glam().abs_diff_eq(Vec3::new(3.0, 2.0, 0.0), 1e-4));
        assert!(rotation.to_glam().abs_diff_eq(Quat::from_rotation_z(0.4), 1e-4));
        assert!(
            physics
                .linear_velocity(body)
                .unwrap()
                .to_glam()
                .abs_diff_eq(Vec3::NEG_Y * 10.0, 1e-3)
        );
    }
}

#[test]
fn a_body_without_its_bones_world_scale_is_never_driven() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType::Kinematic, 1.0);
    set_transform(
        &mut app,
        body,
        BoneTransform {
            translation: Vec3::new(3.0, 3.0, 0.0),
            ..BoneTransform::IDENTITY
        },
    );
    tick(&mut app);
    lower(&mut app, controller);
    tick(&mut app);
    assert!(body_position(&app, body).abs_diff_eq(Vec3::new(3.0, 3.0, 0.0), 1e-4));
    assert!(!app.world.get::<RagdollControl>(controller).unwrap().owns_root_motion());
}

#[test]
fn simulated_body_blends_back_after_the_step_and_redraw_does_not_advance_it() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType::Dynamic, 1.0);
    tick(&mut app);
    tick(&mut app);
    request(&mut app, controller, true, 0.0);
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_linear_velocity(body, (Vec3::X * 2.0).to_script());
    tick(&mut app);
    let (body_position, body_rotation) = app.world.resource::<PhysicsWorld3D>().body_pose(body).unwrap();
    assert!((body_position.x - 3.2).abs() < 1e-4);
    let expected_bone_world =
        Mat4::from_scale_rotation_translation(Vec3::splat(2.0), body_rotation.to_glam(), body_position.to_glam())
            * body_from_bone().inverse();
    let pose = app
        .world
        .get::<PoseOutput>(controller)
        .unwrap()
        .local_transforms
        .clone();
    let root = Mat4::from_scale_rotation_translation(Vec3::splat(2.0), Quat::IDENTITY, Vec3::X * 3.0);
    assert!((root * pose[0].to_mat4() * pose[1].to_mat4()).abs_diff_eq(expected_bone_world, 1e-4));
    assert!(!app.world.get::<SkinningData>(controller).unwrap().matrices.is_empty());
    for _ in 0..4 {
        app.schedule.run_frame(&mut app.world, FrameExecution::RenderOnly);
    }
    assert_eq!(app.world.get::<PoseOutput>(controller).unwrap().local_transforms, pose);
    assert_eq!(
        app.world.resource::<PhysicsWorld3D>().body_pose(body).unwrap(),
        (body_position, body_rotation)
    );
}

#[test]
fn omitted_lod_bone_can_still_receive_physics_and_publish_a_full_palette() {
    let mut app = app(false);
    let (controller, body) = scene(&mut app, BodyType::Dynamic, 1.0);
    let original = app.world.get::<SkeletonRef>(controller).unwrap().skeleton.clone();
    let mut skeleton = original.get().unwrap().as_ref().clone();
    acacia_animation3d::engine::skeleton_bone_lods_mut(&mut skeleton).push(acacia_animation3d::BoneLodLevel {
        required_bones: vec![0],
    });
    let replacement = Handle::new(original.id());
    acacia_loader::engine::handle_set_loading(&replacement);
    assert!(acacia_loader::engine::handle_set_loaded(&replacement, skeleton.clone()));
    app.world.get_component_mut::<SkeletonRef>(controller).unwrap().skeleton = replacement;
    app.world
        .get_component_mut::<Animator3D>(controller)
        .unwrap()
        .set_lod_level(1);
    tick(&mut app);
    tick(&mut app);
    request(&mut app, controller, true, 0.0);
    tick(&mut app);
    app.world
        .resource_mut::<PhysicsWorld3D>()
        .set_linear_velocity(body, Vector3::UNIT_X);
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
    let (controller, body) = scene(&mut app, BodyType::Kinematic, 1.0);
    let (other_controller, _) = scene(&mut app, BodyType::Kinematic, 1.0);
    app.world.insert(other_controller, mapping(body, 1.0));
    tick(&mut app);
    lower(&mut app, controller);
    lower(&mut app, other_controller);
    tick(&mut app);
    assert!(body_position(&app, body).abs_diff_eq(Vec3::new(3.0, 3.0, 0.0), 1e-4));
}

#[test]
fn frame_clock_controller_does_not_drive_a_fixed_physics_target() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType::Kinematic, 1.0);
    app.world
        .get_component_mut::<Animator3D>(controller)
        .unwrap()
        .set_update_mode(AnimationUpdateMode::Frame);
    tick(&mut app);
    lower(&mut app, controller);
    tick(&mut app);
    assert!(body_position(&app, body).abs_diff_eq(Vec3::new(3.0, 3.0, 0.0), 1e-4));
}

#[test]
fn a_dynamic_body_that_moved_while_the_skeleton_loaded_follows_its_bone_as_authored() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType::Dynamic, 1.0);
    let (held, skeleton) = hold_skeleton(&mut app, controller);
    let_it_move(&mut app, body);
    assert!(acacia_loader::engine::handle_set_loaded(&held, skeleton));
    tick(&mut app);
    lower(&mut app, controller);
    tick(&mut app);
    assert_on_the_lowered_bone(&app, body);
}

#[test]
fn a_dynamic_body_that_moved_while_the_animator_ran_on_the_frame_clock_follows_its_bone_as_authored() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType::Dynamic, 1.0);
    set_update_mode(&mut app, controller, AnimationUpdateMode::Frame);
    let_it_move(&mut app, body);
    set_update_mode(&mut app, controller, AnimationUpdateMode::Fixed);
    tick(&mut app);
    lower(&mut app, controller);
    tick(&mut app);
    assert_on_the_lowered_bone(&app, body);
}

#[test]
fn a_body_outside_its_controller_follows_its_bone_as_authored_after_the_controller_moved_while_the_skeleton_loaded() {
    let mut app = app(true);
    // `scene` spawns the body at the root, not under its controller.
    let (controller, body) = scene(&mut app, BodyType::Kinematic, 1.0);
    let (held, skeleton) = hold_skeleton(&mut app, controller);
    tick(&mut app);
    lower(&mut app, controller);
    tick(&mut app);
    assert!(acacia_loader::engine::handle_set_loaded(&held, skeleton));
    tick(&mut app);
    assert_on_the_lowered_bone(&app, body);
}

#[test]
fn a_dynamic_body_that_moved_while_its_controller_was_inactive_follows_its_bone_as_authored() {
    let mut app = app(true);
    // `scene` spawns the body at the root, so it stays active.
    let (controller, body) = scene(&mut app, BodyType::Dynamic, 1.0);
    app.world.set_active(controller, false);
    let_it_move(&mut app, body);
    app.world.set_active(controller, true);
    tick(&mut app);
    lower(&mut app, controller);
    tick(&mut app);
    assert_on_the_lowered_bone(&app, body);
}

#[test]
fn a_dynamic_body_that_moved_while_another_row_had_no_transform_follows_its_bone_as_authored() {
    let mut app = app(true);
    let (controller, body) = scene(&mut app, BodyType::Dynamic, 1.0);
    let late = app.world.spawn();
    app.world
        .insert(late, Rigidbody3D::default().with_body_type(BodyType::Kinematic));
    app.world.insert(
        controller,
        RagdollMapping3D::default().with_recovery_root_bone(1).with_bones(vec![
            RagdollBoneBinding {
                bone_index: 1,
                body,
                physics_weight: 1.0,
            },
            RagdollBoneBinding {
                bone_index: 0,
                body: late,
                physics_weight: 0.0,
            },
        ]),
    );
    let_it_move(&mut app, body);
    // On the root bone's rest frame, with its world scale.
    set_transform(
        &mut app,
        late,
        BoneTransform {
            translation: Vec3::X * 3.0,
            scale: Vec3::splat(2.0),
            ..BoneTransform::IDENTITY
        },
    );
    tick(&mut app);
    lower(&mut app, controller);
    tick(&mut app);
    assert_on_the_lowered_bone(&app, body);
}

#[test]
fn a_dynamic_body_given_its_first_world_transform_before_physics_sync_keeps_its_authored_offset() {
    let mut app = app(true);
    app.world.resource_mut::<PhysicsSettings3D>().gravity = (Vec3::NEG_Y * 20.0).to_script();
    let (controller, body) = scene(&mut app, BodyType::Dynamic, 1.0);
    app.world
        .get_component_mut::<Rigidbody3D>(body)
        .unwrap()
        .set_gravity_scale(1.0)
        .unwrap();
    assert!(app.world.remove_component::<Transform3D>(body));
    assert!(app.world.remove_component::<WorldTransform3D>(body));
    let local = Transform3D::identity()
        .with_local_position(Vector3::new(3.0, 3.0, 0.0))
        .with_local_rotation(Quat::from_rotation_z(0.4).to_script())
        .with_local_scale(Vector3::splat(2.0));
    let authored = local.to_world();
    let placed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let placed_in_system = placed.clone();
    app.schedule.upsert_exclusive_system(
        Phase::FixedUpdate,
        ScheduleNodeKey::new(0x5241_4744_4f4c_4c01, 1),
        "LateBodyTransform",
        move |world| {
            if !placed_in_system.swap(true, std::sync::atomic::Ordering::Relaxed) {
                world.insert(body, local);
                world.insert(body, authored);
            }
        },
    );
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "AnimationRagdollPrepare", "LateBodyTransform");
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "LateBodyTransform", "PhysicsSync3D");

    // Tick 1: prepare sees no transform on `body`; LateBodyTransform inserts its first transform
    // before PhysicsSync3D; gravity then moves the Dynamic body during PhysicsStep3D unless the
    // mapping captured its authored placement before the first physics step.
    tick(&mut app);
    assert!(placed.load(std::sync::atomic::Ordering::Relaxed));
    // Tick 2: the mapping derives offsets from the captured placement and switches the body to
    // Kinematic on the animated pose.
    tick(&mut app);
    lower(&mut app, controller);
    tick(&mut app);
    assert_on_the_lowered_bone(&app, body);
}

#[test]
fn inactive_controller_body_transformed_before_physics_sync_keeps_offset() {
    let mut app = app(true);
    app.world.resource_mut::<PhysicsSettings3D>().gravity = (Vec3::NEG_Y * 20.0).to_script();
    let (controller, body) = scene(&mut app, BodyType::Dynamic, 1.0);
    app.world
        .get_component_mut::<Rigidbody3D>(body)
        .unwrap()
        .set_gravity_scale(1.0)
        .unwrap();
    assert!(app.world.remove_component::<Transform3D>(body));
    assert!(app.world.remove_component::<WorldTransform3D>(body));
    app.world.set_active(controller, false);
    let local = Transform3D::identity()
        .with_local_position(Vector3::new(3.0, 3.0, 0.0))
        .with_local_rotation(Quat::from_rotation_z(0.4).to_script())
        .with_local_scale(Vector3::splat(2.0));
    let authored = local.to_world();
    let placed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let placed_in_system = placed.clone();
    app.schedule.upsert_exclusive_system(
        Phase::FixedUpdate,
        ScheduleNodeKey::new(0x5241_4744_4f4c_4c01, 3),
        "LateInactiveBodyTransform",
        move |world| {
            if !placed_in_system.swap(true, std::sync::atomic::Ordering::Relaxed) {
                world.insert(body, local);
                world.insert(body, authored);
            }
        },
    );
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        "AnimationRagdollPrepare",
        "LateInactiveBodyTransform",
    );
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "LateInactiveBodyTransform", "PhysicsSync3D");

    // Tick 1: controller is inactive and prepare sees no transform on `body`; then
    // LateInactiveBodyTransform inserts its first transform before PhysicsSync3D, and gravity
    // pulls the Dynamic body down during PhysicsStep3D unless inactive mappings also capture
    // newly available placements before the first physics step.
    tick(&mut app);
    assert!(placed.load(std::sync::atomic::Ordering::Relaxed));
    app.world.set_active(controller, true);
    tick(&mut app);
    lower(&mut app, controller);
    tick(&mut app);
    assert_on_the_lowered_bone(&app, body);
}

#[test]
fn a_steady_state_ragdoll_does_not_mark_its_mapping_changed() {
    use acacia_ecs::{Changed, IncludeInactive, Query};

    let mut app = app(true);
    let (_controller, _body) = scene(&mut app, BodyType::Kinematic, 1.0);
    let changes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let changes_in_system = changes.clone();
    app.schedule.upsert_system(
        Phase::FixedUpdate,
        ScheduleNodeKey::new(0x5241_4744_4f4c_4c01, 2),
        "ObserveMappingChange",
        ExecutionPlacement::AnyWorker,
        move |query: Query<Entity, IncludeInactive, Changed<RagdollMapping3D>>| {
            changes_in_system.fetch_add(query.iter().count(), std::sync::atomic::Ordering::Relaxed);
        },
    );
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "AnimationPhysicsDrive", "ObserveMappingChange");
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "ObserveMappingChange", "PhysicsStep3D");

    tick(&mut app);
    let after_first = changes.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(after_first, 1, "first tick places bodies and derives offsets");
    tick(&mut app);
    assert_eq!(
        changes.load(std::sync::atomic::Ordering::Relaxed),
        after_first,
        "steady-state ticks must not mark RagdollMapping3D changed"
    );
}

mod transitions;

mod activity;
