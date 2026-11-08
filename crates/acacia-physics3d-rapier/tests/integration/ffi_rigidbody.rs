//! The rigidbody FFI cases that need a live physics body.
//!
//! `acacia-physics3d` owns these entry points and tests the rest of them in its
//! own `tests/integration/main.rs`, but a body only exists once a backend is
//! installed. The backend crate already depends on `acacia-physics3d` normally,
//! so hosting them here costs no new dependency edge -- the reverse (a
//! dev-dependency from the API crate onto its backend) would reintroduce
//! exactly the cycle shape the physics API crates were split to remove.

use std::mem::MaybeUninit;

use acacia_ecs::GlobalTransform3D;
use acacia_ecs::world::World;
use acacia_physics3d::ffi::rigidbody::{
    acacia_rigidbody3d_get_center_of_mass, acacia_rigidbody3d_get_mass,
    acacia_rigidbody3d_is_sleeping, acacia_rigidbody3d_move_position,
    acacia_rigidbody3d_move_rotation, acacia_rigidbody3d_sleep, acacia_rigidbody3d_wake_up,
};
use acacia_physics3d::{
    BodyType3D, Collider3D, ColliderProps3D, PhysicsConfig3D, PhysicsWorld3D, Rigidbody3D,
};
use acacia_physics3d_rapier::RapierBackend3D;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    clear_commands, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiQuat, FfiVec3, StatusCode};
use glam::{Quat, Vec3};

/// Calls an export with one output slot and returns what it wrote on `Ok`.
fn written<T>(call: impl FnOnce(Out<'_, T>) -> StatusCode) -> Result<T, StatusCode> {
    let mut slot = MaybeUninit::uninit();
    match call(Some(&mut slot)) {
        // SAFETY: the rigidbody exports write their output before returning Ok.
        StatusCode::Ok => Ok(unsafe { slot.assume_init() }),
        status => Err(status),
    }
}

fn setup_world_with_physics() -> World {
    let mut world = World::new();
    world.register_component::<Rigidbody3D>("Rigidbody3D");
    world.insert_resource(PhysicsWorld3D::from_backend(Box::new(
        RapierBackend3D::new(),
    )));
    world
}

fn make_global(pos: Vec3) -> GlobalTransform3D {
    GlobalTransform3D {
        position: pos,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

/// Register a live physics body for `e` from neutral components -- the same
/// path `physics_sync` uses -- so these tests never touch rapier types.
fn sync_body(
    world: &mut World,
    e: acacia_core::Entity,
    rb: Rigidbody3D,
    pos: Vec3,
    collider: Option<Collider3D>,
    props: Option<ColliderProps3D>,
) {
    let config = PhysicsConfig3D::default();
    world.resource_mut::<PhysicsWorld3D>().sync_entity(
        e,
        &rb,
        &make_global(pos),
        collider.as_ref(),
        props.as_ref(),
        &config,
    );
}

fn sync_kinematic(world: &mut World, e: acacia_core::Entity) {
    sync_body(
        world,
        e,
        Rigidbody3D {
            body_type: BodyType3D::Kinematic,
            ..Rigidbody3D::default()
        },
        Vec3::ZERO,
        None,
        None,
    );
}

/// Advance the sim one fixed step so a kinematic body's queued next pose
/// becomes its current pose, then read that pose back through the neutral
/// facade (the facade exposes the current pose, not the queued one).
fn stepped_pose(world: &mut World, e: acacia_core::Entity) -> (Vec3, Quat) {
    world
        .resource_mut::<PhysicsWorld3D>()
        .step(&PhysicsConfig3D::default());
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
            sync_body(
                world,
                e,
                Rigidbody3D::default(),
                Vec3::ZERO,
                Some(Collider3D::sphere(1.0)),
                Some(ColliderProps3D {
                    density: 2.0,
                    ..ColliderProps3D::default()
                }),
            );
        });
        scope.with_mut(|world| {
            world.add_component(
                e,
                Rigidbody3D {
                    mass_override: Some(2.0),
                    ..Default::default()
                },
            );
        });

        let mass = acacia_rigidbody3d_get_mass(entity);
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
                Vec3::new(2.0, 3.0, 4.0),
                Some(Collider3D::sphere(1.0)),
                None,
            );
        });

        let out = written(|out| acacia_rigidbody3d_get_center_of_mass(entity, out))
            .expect("the body has a center of mass");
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
            sync_body(world, e, Rigidbody3D::default(), Vec3::ZERO, None, None);
        });

        let sleep_status = acacia_rigidbody3d_sleep(entity);
        assert_eq!(sleep_status, StatusCode::Ok);
        assert_eq!(acacia_rigidbody3d_is_sleeping(entity), 1);

        let wake_status = acacia_rigidbody3d_wake_up(entity);
        assert_eq!(wake_status, StatusCode::Ok);
        assert_eq!(acacia_rigidbody3d_is_sleeping(entity), 0);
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

        let target = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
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

        let target_quat = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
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

        let target_position = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let target_quat = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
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

        let target_position = FfiVec3 {
            x: 7.0,
            y: 8.0,
            z: 9.0,
        };
        let target_quat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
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
