use acacia_ecs::world::World;
use acacia_physics3d::ffi::joints::{acacia_joint_get, acacia_joint_set};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred,
    flush_core_commands,
};
use acacia_scripting_core::{FfiJoint, FfiJointType3D, StatusCode};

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
        assert_eq!(
            unsafe { acacia_joint_set(entity, &seed as *const FfiJoint) },
            StatusCode::Ok
        );

        enter_deferred();
        begin_script_overlay();

        let joint = sample_joint(5.0);
        assert_eq!(
            unsafe { acacia_joint_set(entity, &joint as *const FfiJoint) },
            StatusCode::Ok
        );

        let mut out = sample_joint(0.0);
        assert_eq!(
            unsafe { acacia_joint_get(entity, &mut out as *mut FfiJoint) },
            StatusCode::Ok
        );
        assert_eq!(out.max_limit, 5.0);

        scope.with_mut(|world| {
            match world
                .get_component::<acacia_physics3d::Joint3D>(e)
                .as_deref()
            {
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Rope { max_distance, .. },
                    ..
                }) => assert_eq!(*max_distance, 1.0),
                other => panic!("expected live rope joint before flush, got {other:?}"),
            }
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            match world
                .get_component::<acacia_physics3d::Joint3D>(e)
                .as_deref()
            {
                Some(acacia_physics3d::Joint3D {
                    joint_type: acacia_physics3d::JointType3D::Rope { max_distance, .. },
                    ..
                }) => assert_eq!(*max_distance, 5.0),
                other => panic!("expected flushed rope joint, got {other:?}"),
            }
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}
