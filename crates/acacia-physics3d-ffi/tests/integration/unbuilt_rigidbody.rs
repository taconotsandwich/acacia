//! The rigidbody entry points before a sync builds the body, and on entities
//! that have no rigidbody.

use acacia_core::engine::ToGlam;
use acacia_core::{BodyType, Entity, Quaternion, Vector3};
use acacia_ecs::transform3d::Transform3D;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_physics3d::{ForceBuffer3D, PhysicsSettings3D, PhysicsWorld3D, Rigidbody3D};
use acacia_physics3d_ffi::conversions::rigidbody_to_ffi;
use acacia_physics3d_ffi::rigidbody::{
    acacia_rigidbody3d_add_force, acacia_rigidbody3d_add_force_at_point, acacia_rigidbody3d_add_impulse,
    acacia_rigidbody3d_add_impulse_at_point, acacia_rigidbody3d_add_torque, acacia_rigidbody3d_add_torque_impulse,
    acacia_rigidbody3d_get, acacia_rigidbody3d_get_angular_velocity, acacia_rigidbody3d_get_center_of_mass,
    acacia_rigidbody3d_get_linear_velocity, acacia_rigidbody3d_get_mass, acacia_rigidbody3d_is_sleeping,
    acacia_rigidbody3d_move_position, acacia_rigidbody3d_move_rotation, acacia_rigidbody3d_set,
    acacia_rigidbody3d_set_angular_velocity, acacia_rigidbody3d_set_linear_velocity, acacia_rigidbody3d_sleep,
    acacia_rigidbody3d_wake_up,
};
use acacia_physics3d_rapier::RapierBackend3D;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
    take_commands,
};
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiVec3, StatusCode};

use crate::{ZERO, written};

fn setup_world() -> World {
    exit_deferred();
    end_script_overlay();
    clear_commands();
    let mut world = World::new();
    world.register_component::<Rigidbody3D>("Rigidbody3D");
    world.insert_resource(ForceBuffer3D::default());
    world.insert_resource(PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new())));
    world
}

fn spawn(world: &mut World, rigidbody: Rigidbody3D) -> FfiEntity {
    let entity = world.spawn();
    world.add_component(entity, rigidbody);
    entity.into()
}

/// Build the entity's body from its component, as a sync does.
fn build_body(world: &mut World, entity: FfiEntity) {
    let entity = Entity::from(entity);
    let rigidbody = *world.get_component::<Rigidbody3D>(entity).unwrap();
    let global = acacia_ecs::engine::world_transform_3d(
        Vector3::ZERO.to_glam(),
        Quaternion::IDENTITY.to_glam(),
        Vector3::ONE.to_glam(),
    );
    let mut physics = world.resource_mut::<PhysicsWorld3D>();
    physics.sync_entity(entity, &rigidbody, &global, None, &PhysicsSettings3D::default());
    assert!(physics.has_body(entity), "the body was built");
}

fn body_velocity(world: &World, entity: FfiEntity) -> (Option<Vector3>, Option<Vector3>) {
    let entity = Entity::from(entity);
    let physics = world.resource::<PhysicsWorld3D>();
    (physics.linear_velocity(entity), physics.angular_velocity(entity))
}

fn velocity(entity: FfiEntity) -> (Vector3, Vector3) {
    let unwritten = FfiVec3::from(Vector3::splat(f32::NAN));
    let linear = written(unwritten, |out| acacia_rigidbody3d_get_linear_velocity(entity, out));
    let angular = written(unwritten, |out| acacia_rigidbody3d_get_angular_velocity(entity, out));
    (linear.unwrap().into(), angular.unwrap().into())
}

fn set_velocity(entity: FfiEntity, linear: Vector3, angular: Vector3) {
    assert_eq!(
        acacia_rigidbody3d_set_linear_velocity(entity, Some(&linear.into())),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_rigidbody3d_set_angular_velocity(entity, Some(&angular.into())),
        StatusCode::Ok
    );
}

fn is_sleeping(entity: FfiEntity) -> bool {
    written(u8::MAX, |out| acacia_rigidbody3d_is_sleeping(entity, out)).unwrap() == 1
}

fn mass(entity: FfiEntity) -> f32 {
    written(f32::NAN, |out| acacia_rigidbody3d_get_mass(entity, out)).unwrap()
}

/// Calls every rigidbody export on `entity`, by name.
fn call_every_export(entity: FfiEntity) -> Vec<(&'static str, StatusCode)> {
    let vector = FfiVec3 { x: 1.0, y: 2.0, z: 3.0 };
    let turn = FfiQuat::from(Quaternion::IDENTITY);
    let data = rigidbody_to_ffi(Rigidbody3D::default());
    let (mut read, mut read_vector, mut read_scalar, mut read_flag) = (data, vector, 0.0, 0);
    vec![
        ("get", acacia_rigidbody3d_get(entity, Out::from(&mut read))),
        ("set", acacia_rigidbody3d_set(entity, Some(&data))),
        (
            "get_mass",
            acacia_rigidbody3d_get_mass(entity, Out::from(&mut read_scalar)),
        ),
        (
            "get_center_of_mass",
            acacia_rigidbody3d_get_center_of_mass(entity, Out::from(&mut read_vector)),
        ),
        (
            "get_linear_velocity",
            acacia_rigidbody3d_get_linear_velocity(entity, Out::from(&mut read_vector)),
        ),
        (
            "set_linear_velocity",
            acacia_rigidbody3d_set_linear_velocity(entity, Some(&vector)),
        ),
        (
            "get_angular_velocity",
            acacia_rigidbody3d_get_angular_velocity(entity, Out::from(&mut read_vector)),
        ),
        (
            "set_angular_velocity",
            acacia_rigidbody3d_set_angular_velocity(entity, Some(&vector)),
        ),
        ("move_position", acacia_rigidbody3d_move_position(entity, Some(&vector))),
        ("move_rotation", acacia_rigidbody3d_move_rotation(entity, Some(&turn))),
        (
            "is_sleeping",
            acacia_rigidbody3d_is_sleeping(entity, Out::from(&mut read_flag)),
        ),
        ("wake_up", acacia_rigidbody3d_wake_up(entity)),
        ("sleep", acacia_rigidbody3d_sleep(entity)),
        ("add_force", acacia_rigidbody3d_add_force(entity, Some(&vector))),
        ("add_impulse", acacia_rigidbody3d_add_impulse(entity, Some(&vector))),
        ("add_torque", acacia_rigidbody3d_add_torque(entity, Some(&vector))),
        (
            "add_torque_impulse",
            acacia_rigidbody3d_add_torque_impulse(entity, Some(&vector)),
        ),
        (
            "add_force_at_point",
            acacia_rigidbody3d_add_force_at_point(entity, Some(&vector), Some(&vector)),
        ),
        (
            "add_impulse_at_point",
            acacia_rigidbody3d_add_impulse_at_point(entity, Some(&vector), Some(&vector)),
        ),
    ]
}

fn assert_every_export_fails(entity: FfiEntity, expected: StatusCode, error: &str) {
    for (name, status) in call_every_export(entity) {
        assert_eq!(status, expected, "acacia_rigidbody3d_{name}");
    }
    assert_eq!(peek_last_error(), error);
}

#[test]
fn every_export_fails_on_an_entity_without_a_rigidbody() {
    let mut world = setup_world();
    let bare = FfiEntity::from(world.spawn());
    let gone = spawn(&mut world, Rigidbody3D::default());
    world.despawn(Entity::from(gone));
    enter_world(&mut world, |scope| {
        assert_every_export_fails(bare, StatusCode::ComponentNotFound, "entity has no Rigidbody3D");
        assert_every_export_fails(gone, StatusCode::EntityDead, "entity is not alive");

        enter_deferred();
        begin_script_overlay();
        assert_every_export_fails(bare, StatusCode::ComponentNotFound, "entity has no Rigidbody3D");
        assert_every_export_fails(gone, StatusCode::EntityDead, "entity is not alive");
        end_script_overlay();
        exit_deferred();
        assert!(take_commands().is_empty(), "a failed write must not be queued");

        scope.with_mut(|world| {
            assert!(world.get_component::<Rigidbody3D>(Entity::from(bare)).is_none());
            assert!(world.resource::<ForceBuffer3D>().is_empty());
        });
    })
    .expect("no world is bound");
}

#[test]
fn body_and_force_exports_fail_without_the_physics_resources() {
    let mut world = World::new();
    world.register_component::<Rigidbody3D>("Rigidbody3D");
    let entity = spawn(&mut world, Rigidbody3D::default());
    enter_world(&mut world, |_| {
        for (name, status) in call_every_export(entity) {
            let expected = if matches!(name, "get" | "set") {
                StatusCode::Ok
            } else {
                StatusCode::InternalError
            };
            assert_eq!(status, expected, "acacia_rigidbody3d_{name}");
        }
        assert_eq!(peek_last_error(), "ForceBuffer3D resource not found");
    })
    .expect("no world is bound");
}

#[test]
fn a_velocity_set_before_the_body_is_built_reads_back_and_starts_the_body() {
    let mut world = setup_world();
    let entity = spawn(&mut world, Rigidbody3D::default());
    enter_world(&mut world, |scope| {
        assert_eq!(velocity(entity), (Vector3::ZERO, Vector3::ZERO), "nothing was set");
        set_velocity(entity, Vector3::UNIT_X, Vector3::UNIT_Y);
        assert_eq!(velocity(entity), (Vector3::UNIT_X, Vector3::UNIT_Y));

        scope.with_mut(|world| {
            build_body(world, entity);
            assert_eq!(
                body_velocity(world, entity),
                (Some(Vector3::UNIT_X), Some(Vector3::UNIT_Y))
            );
        });
        assert_eq!(velocity(entity), (Vector3::UNIT_X, Vector3::UNIT_Y));
    })
    .expect("no world is bound");
}

#[test]
fn a_velocity_set_by_a_worker_before_the_body_is_built_starts_the_body() {
    let mut world = setup_world();
    let entity = spawn(&mut world, Rigidbody3D::default());
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();
        assert_eq!(velocity(entity), (Vector3::ZERO, Vector3::ZERO), "nothing was set");
        set_velocity(entity, Vector3::UNIT_X, Vector3::UNIT_Y);
        assert_eq!(
            velocity(entity),
            (Vector3::UNIT_X, Vector3::UNIT_Y),
            "the script sees its write"
        );
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(
            velocity(entity),
            (Vector3::ZERO, Vector3::ZERO),
            "another script does not"
        );
        end_script_overlay();
        exit_deferred();

        scope.with_mut(|world| {
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
        });
        assert_eq!(velocity(entity), (Vector3::UNIT_X, Vector3::UNIT_Y));
        scope.with_mut(|world| {
            build_body(world, entity);
            assert_eq!(
                body_velocity(world, entity),
                (Some(Vector3::UNIT_X), Some(Vector3::UNIT_Y))
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_velocity_set_on_a_built_body_reads_back_directly_and_from_a_worker() {
    let mut world = setup_world();
    let entity = spawn(&mut world, Rigidbody3D::default());
    build_body(&mut world, entity);
    enter_world(&mut world, |scope| {
        set_velocity(entity, Vector3::UNIT_X, Vector3::UNIT_Y);
        assert_eq!(velocity(entity), (Vector3::UNIT_X, Vector3::UNIT_Y));

        enter_deferred();
        begin_script_overlay();
        assert_eq!(velocity(entity), (Vector3::UNIT_X, Vector3::UNIT_Y));
        set_velocity(entity, Vector3::UNIT_Y, Vector3::UNIT_Z);
        assert_eq!(velocity(entity), (Vector3::UNIT_Y, Vector3::UNIT_Z));
        end_script_overlay();
        exit_deferred();

        scope.with_mut(|world| {
            assert_eq!(
                body_velocity(world, entity),
                (Some(Vector3::UNIT_X), Some(Vector3::UNIT_Y))
            );
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            assert_eq!(
                body_velocity(world, entity),
                (Some(Vector3::UNIT_Y), Some(Vector3::UNIT_Z))
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn a_body_put_to_sleep_before_it_is_built_starts_asleep() {
    let mut world = setup_world();
    let sleeper = spawn(&mut world, Rigidbody3D::default());
    let woken = spawn(&mut world, Rigidbody3D::default());
    let moving = spawn(&mut world, Rigidbody3D::default());
    let sleep_and_read = || {
        for entity in [sleeper, woken, moving] {
            assert!(!is_sleeping(entity), "nothing was asked of it");
            set_velocity(entity, Vector3::UNIT_X, Vector3::UNIT_X);
            assert_eq!(acacia_rigidbody3d_sleep(entity), StatusCode::Ok);
            assert!(is_sleeping(entity));
            assert_eq!(velocity(entity), (Vector3::ZERO, Vector3::ZERO), "sleep stops the body");
        }
        set_velocity(sleeper, Vector3::ZERO, Vector3::ZERO);
        assert!(is_sleeping(sleeper), "standing still wakes nothing");
        assert_eq!(acacia_rigidbody3d_wake_up(woken), StatusCode::Ok);
        assert!(!is_sleeping(woken));
        set_velocity(moving, Vector3::UNIT_X, Vector3::ZERO);
        assert!(!is_sleeping(moving), "a velocity wakes the body");
    };
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();
        sleep_and_read();
        end_script_overlay();
        exit_deferred();
        clear_commands();

        sleep_and_read();
        scope.with_mut(|world| {
            for entity in [sleeper, woken, moving] {
                build_body(world, entity);
            }
        });
        assert!(is_sleeping(sleeper));
        assert!(!is_sleeping(woken));
        assert!(!is_sleeping(moving));
    })
    .expect("no world is bound");
}

#[test]
fn a_kinematic_move_asked_before_the_body_is_built_runs_on_its_first_step() {
    let mut world = setup_world();
    let entity = spawn(&mut world, Rigidbody3D::default().with_body_type(BodyType::Kinematic));
    let target = Vector3::new(4.0, 5.0, 6.0);
    let turn = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, std::f32::consts::FRAC_PI_2);
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_rigidbody3d_move_position(entity, Some(&target.into())),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_rigidbody3d_move_rotation(entity, Some(&turn.into())),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            build_body(world, entity);
            let mut physics = world.resource_mut::<PhysicsWorld3D>();
            physics.step(&PhysicsSettings3D::default());
            let (position, rotation) = physics.body_pose(Entity::from(entity)).unwrap();
            assert_eq!(position, target);
            assert!(
                rotation.to_glam().abs_diff_eq(turn.to_glam(), 1e-5),
                "{rotation:?} is not {turn:?}"
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn mass_and_center_of_mass_come_from_the_components_before_the_body_is_built() {
    let mut world = setup_world();
    world.register_component::<Transform3D>("Transform3D");
    let plain = spawn(&mut world, Rigidbody3D::default());
    let heavy = spawn(
        &mut world,
        Rigidbody3D::default().with_mass_override(Some(4.0)).unwrap(),
    );
    let mut transform = Transform3D::default();
    transform.set_local_position(Vector3::new(1.0, 2.0, 3.0));
    world.add_component(Entity::from(heavy), transform);
    enter_world(&mut world, |_| {
        assert_eq!(mass(plain), 1.0);
        assert_eq!(mass(heavy), 4.0);
        let center = |entity| written(ZERO, |out| acacia_rigidbody3d_get_center_of_mass(entity, out));
        assert_eq!(center(plain), Ok(ZERO));
        assert_eq!(center(heavy), Ok(FfiVec3 { x: 1.0, y: 2.0, z: 3.0 }));

        enter_deferred();
        begin_script_overlay();
        let lighter = rigidbody_to_ffi(Rigidbody3D::default().with_mass_override(Some(2.0)).unwrap());
        assert_eq!(acacia_rigidbody3d_set(heavy, Some(&lighter)), StatusCode::Ok);
        assert_eq!(mass(heavy), 2.0, "the script sees its write");
        end_script_overlay();
        exit_deferred();
        clear_commands();
    })
    .expect("no world is bound");
}

#[test]
fn a_change_of_body_type_rebuilds_the_body() {
    let mut world = setup_world();
    let retyped = spawn(&mut world, Rigidbody3D::default());
    let kept = spawn(&mut world, Rigidbody3D::default());
    build_body(&mut world, retyped);
    build_body(&mut world, kept);
    let has_body = |world: &World, entity: FfiEntity| world.resource::<PhysicsWorld3D>().has_body(Entity::from(entity));
    enter_world(&mut world, |scope| {
        let mut heavier = rigidbody_to_ffi(Rigidbody3D::default());
        heavier.gravity_scale = 3.0;
        assert_eq!(acacia_rigidbody3d_set(kept, Some(&heavier)), StatusCode::Ok);

        enter_deferred();
        begin_script_overlay();
        let kinematic = rigidbody_to_ffi(Rigidbody3D::default().with_body_type(BodyType::Kinematic));
        assert_eq!(acacia_rigidbody3d_set(retyped, Some(&kinematic)), StatusCode::Ok);
        end_script_overlay();
        exit_deferred();

        scope.with_mut(|world| {
            assert!(has_body(world, kept));
            assert!(has_body(world, retyped), "the write is queued");
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            assert!(!has_body(world, retyped));
        });
    })
    .expect("no world is bound");
}
