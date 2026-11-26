//! The joint FFI against a world the runtime physics plugin built.
//!
//! `joints.rs` tests these entry points on a world that registers `Joint3D` by
//! hand. A game's world has only what `PhysicsPlugin3D` registers, so a script's
//! first joint has to find its column there.

use acacia_app::App;
use acacia_core::{ComponentTypeId, Entity};
use acacia_physics3d::Joint3D;
use acacia_physics3d_ffi::ffi_types::FfiJoint;
use acacia_physics3d_ffi::ffi_types::FfiJointType3D;
use acacia_physics3d_ffi::joints::acacia_joint_set;
use acacia_physics3d_rapier::PhysicsPlugin3D;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{clear_commands, exit_deferred};

fn fixed_joint_to(connected_entity: u64) -> FfiJoint {
    FfiJoint {
        connected_entity,
        joint_type: FfiJointType3D::FIXED,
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
        max_limit: 0.0,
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
fn a_script_adds_a_joint_to_a_world_the_plugin_built() {
    exit_deferred();
    clear_commands();
    let mut app = App::new();
    app.add_plugin(PhysicsPlugin3D);
    let (body, status) = enter_world(&mut app.world, |_| {
        let anchor = acacia_entity_create();
        let body = acacia_entity_create();
        let joint = fixed_joint_to(anchor.0);
        let status = acacia_joint_set(body, Some(&joint));
        (body, status)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    assert!(
        app.world
            .get_component::<Joint3D>(Entity::from(body))
            .is_some()
    );
    assert!(
        app.world
            .component_is_enableable(ComponentTypeId::of::<Joint3D>())
    );
}
