use acacia_ecs::world::World;
use acacia_physics3d_ffi::ffi_types::FfiJoint;
use acacia_physics3d_ffi::ffi_types::FfiJointType3D;
use acacia_physics3d_ffi::joints::{acacia_joint_get, acacia_joint_set};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};

use crate::written;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<acacia_physics3d::Joint3D>("Joint3D");
    world
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

fn sample_joint(max_limit: f32) -> FfiJoint {
    FfiJoint {
        connected_entity: 0,
        joint_type: FfiJointType3D::ROPE,
        anchor_a_x: 0.0,
        anchor_a_y: 0.0,
        anchor_a_z: 0.0,
        anchor_b_x: 0.0,
        anchor_b_y: 0.0,
        anchor_b_z: 0.0,
        axis_x: 0.0,
        axis_y: 1.0,
        axis_z: 0.0,
        min_limit: 0.0,
        max_limit,
        stiffness: 0.0,
        damping: 0.0,
        max_force: f32::MAX,
        break_force: f32::MAX,
        break_torque: f32::MAX,
        enable_collision: 0,
        has_limits: 0,
        has_motor: 0,
    }
}

#[test]
fn deferred_joint_reads_through_and_flushes() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let seed = sample_joint(1.0);
        assert_eq!(acacia_joint_set(entity, Some(&seed)), StatusCode::Ok);

        enter_deferred();
        begin_script_overlay();

        let joint = sample_joint(5.0);
        assert_eq!(acacia_joint_set(entity, Some(&joint)), StatusCode::Ok);

        let out = written(seed, |out| acacia_joint_get(entity, out)).expect("the deferred joint reads through");
        assert_eq!(out.max_limit, 5.0);

        scope.with_mut(
            |world| match world.get_component::<acacia_physics3d::Joint3D>(e).as_deref() {
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Rope { max_distance, .. },
                    ..
                }) => assert_eq!(*max_distance, 1.0),
                other => panic!("expected live rope joint before flush, got {other:?}"),
            },
        );

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(
            |world| match world.get_component::<acacia_physics3d::Joint3D>(e).as_deref() {
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Rope { max_distance, .. },
                    ..
                }) => assert_eq!(*max_distance, 5.0),
                other => panic!("expected flushed rope joint, got {other:?}"),
            },
        );

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn immediate_joint_set_assigns_owning_body_a_and_preserves_existing_body_a() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let joint = sample_joint(2.5);
        assert_eq!(acacia_joint_set(entity, Some(&joint)), StatusCode::Ok);

        scope.with_mut(|world| {
            let stored = world
                .get_component::<acacia_physics3d::Joint3D>(e)
                .expect("joint inserted");
            assert_eq!(
                stored.body_a, e,
                "acacia_joint_set must bind body_a to the owning entity"
            );
        });

        let custom_owner = acacia_entity_create();
        let custom_owner_entity = acacia_core::Entity::from(custom_owner);
        scope.with_mut(|world| {
            world.get_component_mut::<acacia_physics3d::Joint3D>(e).unwrap().body_a = custom_owner_entity;
        });

        let updated = sample_joint(4.0);
        assert_eq!(acacia_joint_set(entity, Some(&updated)), StatusCode::Ok);
        scope.with_mut(|world| {
            let stored = world
                .get_component::<acacia_physics3d::Joint3D>(e)
                .expect("joint updated");
            assert_eq!(
                stored.body_a, custom_owner_entity,
                "acacia_joint_set must preserve existing body_a"
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn deferred_new_joint_set_assigns_owning_body_a_after_flush() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);

        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_joint_set(entity, Some(&sample_joint(6.0))), StatusCode::Ok);
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let stored = world
                .get_component::<acacia_physics3d::Joint3D>(e)
                .expect("flushed joint");
            assert_eq!(stored.body_a, e, "flushed new joint must bind body_a to owning entity");
        });
        reset_dispatch_state();
    })
    .expect("no world is bound");
}
