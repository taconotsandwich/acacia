//! The rigidbody FFI cases that need a live physics body.
//!
//! `rigidbody.rs` tests the rest of these entry points, but a body only exists
//! once a backend is installed, so these cases build their world over the Rapier
//! backend. The backend is a dev-dependency of this crate only, so
//! acacia-physics3d itself still never depends on its backend.

use acacia_core::engine::ToGlam;
use acacia_core::{BodyType, Quaternion, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_physics3d::{Collider3D, ColliderShape3D, PhysicsSettings3D, PhysicsWorld3D, Rigidbody3D};
use acacia_physics3d_ffi::rigidbody::{
    acacia_rigidbody3d_get_center_of_mass, acacia_rigidbody3d_get_mass, acacia_rigidbody3d_is_sleeping,
    acacia_rigidbody3d_move_position, acacia_rigidbody3d_move_rotation, acacia_rigidbody3d_sleep,
    acacia_rigidbody3d_wake_up,
};
use acacia_physics3d_rapier::RapierBackend3D;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{clear_commands, enter_deferred, exit_deferred, flush_core_commands};
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiVec3, StatusCode};

use crate::written;

fn setup_world_with_physics() -> World {
    let mut world = World::new();
    world.register_component::<Rigidbody3D>("Rigidbody3D");
    world.insert_resource(PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new())));
    world
}

fn make_global(pos: Vector3) -> WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(pos.to_glam(), Quaternion::IDENTITY.to_glam(), Vector3::ONE.to_glam())
}

/// Give `e` the rigidbody and build its physics body from neutral components --
/// the same path `physics_sync_3d` uses -- so these tests never touch rapier
/// types.
fn sync_body(world: &mut World, e: acacia_core::Entity, rb: Rigidbody3D, pos: Vector3, collider: Option<Collider3D>) {
    let config = PhysicsSettings3D::default();
    world.add_component(e, rb);
    world
        .resource_mut::<PhysicsWorld3D>()
        .sync_entity(e, &rb, &make_global(pos), collider.as_ref(), &config);
}

fn sync_kinematic(world: &mut World, e: acacia_core::Entity) {
    sync_body(
        world,
        e,
        Rigidbody3D::default().with_body_type(BodyType::Kinematic),
        Vector3::ZERO,
        None,
    );
}

/// A collider of a unit sphere with `density`.
fn unit_sphere(density: f32) -> Collider3D {
    Collider3D::default()
        .with_shape(ColliderShape3D::sphere(1.0))
        .unwrap()
        .with_density(density)
        .unwrap()
}

fn is_sleeping(entity: FfiEntity) -> u8 {
    written(u8::MAX, |out| acacia_rigidbody3d_is_sleeping(entity, out)).expect("the sleep state is readable")
}

/// Advance the sim one fixed step so a kinematic body's queued next pose
/// becomes its current pose, then read that pose back through the neutral
/// facade (the facade exposes the current pose, not the queued one).
fn stepped_pose(world: &mut World, e: acacia_core::Entity) -> (Vector3, Quaternion) {
    world
        .resource_mut::<PhysicsWorld3D>()
        .step(&PhysicsSettings3D::default());
    world.resource::<PhysicsWorld3D>().body_pose(e).unwrap()
}

#[test]
fn get_mass_prefers_live_physics_body() {
    let mut world = setup_world_with_physics();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        // A live body whose mass comes from collider density (~8.38 for a unit
        // sphere at density 2.0), deliberately larger than the component's
        // mass_override so the FFI must be reading the live body, not the
        // component.
        scope.with_mut(|world| {
            sync_body(world, e, Rigidbody3D::default(), Vector3::ZERO, Some(unit_sphere(2.0)));
        });
        scope.with_mut(|world| {
            world.add_component(e, Rigidbody3D::default().with_mass_override(Some(2.0)).unwrap());
        });

        let mass = written(0.0, |out| acacia_rigidbody3d_get_mass(entity, out)).expect("the mass is readable");
        assert!(mass > 2.0);
    })
    .expect("no world is bound");
}

#[test]
fn center_of_mass_reads_live_physics_body() {
    let mut world = setup_world_with_physics();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            sync_body(
                world,
                e,
                Rigidbody3D::default(),
                Vector3::new(2.0, 3.0, 4.0),
                Some(unit_sphere(1.0)),
            );
        });

        let mut out = FfiVec3::from(Vector3::ZERO);
        assert_eq!(
            acacia_rigidbody3d_get_center_of_mass(entity, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!((out.x, out.y, out.z), (2.0, 3.0, 4.0));
    })
    .expect("no world is bound");
}

#[test]
fn sleep_and_wake_up_mutate_live_physics_body() {
    let mut world = setup_world_with_physics();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            sync_body(world, e, Rigidbody3D::default(), Vector3::ZERO, None);
        });

        let sleep_status = acacia_rigidbody3d_sleep(entity);
        assert_eq!(sleep_status, StatusCode::Ok);
        assert_eq!(is_sleeping(entity), 1);

        let wake_status = acacia_rigidbody3d_wake_up(entity);
        assert_eq!(wake_status, StatusCode::Ok);
        assert_eq!(is_sleeping(entity), 0);
    })
    .expect("no world is bound");
}

#[test]
fn move_position_sets_kinematic_next_position() {
    let mut world = setup_world_with_physics();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| sync_kinematic(world, e));

        let target = FfiVec3 { x: 4.0, y: 5.0, z: 6.0 };
        let status = acacia_rigidbody3d_move_position(entity, Some(&target));
        assert_eq!(status, StatusCode::Ok);

        let (pos, _rot) = scope.with_mut(|world| stepped_pose(world, e));
        assert_eq!((pos.x, pos.y, pos.z), (4.0, 5.0, 6.0));
    })
    .expect("no world is bound");
}

#[test]
fn move_rotation_sets_kinematic_next_rotation() {
    let mut world = setup_world_with_physics();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| sync_kinematic(world, e));

        let target_quat = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, std::f32::consts::FRAC_PI_2);
        let target = FfiQuat::from(target_quat);
        let status = acacia_rigidbody3d_move_rotation(entity, Some(&target));
        assert_eq!(status, StatusCode::Ok);

        let (_pos, rot) = scope.with_mut(|world| stepped_pose(world, e));
        assert!(
            (rot.x - target_quat.x).abs() < 1e-5
                && (rot.y - target_quat.y).abs() < 1e-5
                && (rot.z - target_quat.z).abs() < 1e-5
                && (rot.w - target_quat.w).abs() < 1e-5
        );
    })
    .expect("no world is bound");
}

#[test]
fn move_position_and_rotation_preserve_same_step_target() {
    let mut world = setup_world_with_physics();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| sync_kinematic(world, e));

        let target_position = FfiVec3 { x: 4.0, y: 5.0, z: 6.0 };
        let target_quat = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, std::f32::consts::FRAC_PI_2);
        let target_rotation = FfiQuat::from(target_quat);
        assert_eq!(
            acacia_rigidbody3d_move_position(entity, Some(&target_position)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_rigidbody3d_move_rotation(entity, Some(&target_rotation)),
            StatusCode::Ok
        );

        let (pos, rot) = scope.with_mut(|world| stepped_pose(world, e));
        assert_eq!((pos.x, pos.y, pos.z), (4.0, 5.0, 6.0));
        assert!(
            (rot.x - target_quat.x).abs() < 1e-5
                && (rot.y - target_quat.y).abs() < 1e-5
                && (rot.z - target_quat.z).abs() < 1e-5
                && (rot.w - target_quat.w).abs() < 1e-5
        );
    })
    .expect("no world is bound");
}

#[test]
fn deferred_move_position_and_rotation_replay_preserves_same_step_target() {
    let mut world = setup_world_with_physics();
    enter_world(&mut world, |scope| {
        exit_deferred();
        clear_commands();

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| sync_kinematic(world, e));

        let target_position = FfiVec3 { x: 7.0, y: 8.0, z: 9.0 };
        let target_quat = Quaternion::create_from_axis_angle(Vector3::UNIT_X, std::f32::consts::FRAC_PI_2);
        let target_rotation = FfiQuat::from(target_quat);
        enter_deferred();
        assert_eq!(
            acacia_rigidbody3d_move_position(entity, Some(&target_position)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_rigidbody3d_move_rotation(entity, Some(&target_rotation)),
            StatusCode::Ok
        );
        exit_deferred();

        scope.with_mut(flush_core_commands);
        let (pos, rot) = scope.with_mut(|world| stepped_pose(world, e));
        assert_eq!((pos.x, pos.y, pos.z), (7.0, 8.0, 9.0));
        assert!(
            (rot.x - target_quat.x).abs() < 1e-5
                && (rot.y - target_quat.y).abs() < 1e-5
                && (rot.z - target_quat.z).abs() < 1e-5
                && (rot.w - target_quat.w).abs() < 1e-5
        );
    })
    .expect("no world is bound");
}
