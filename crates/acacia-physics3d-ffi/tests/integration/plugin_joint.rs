//! The joint FFI against a world the runtime physics plugin built.
//!
//! `joints.rs` tests these entry points on a world that registers `Joint3D` by
//! hand. A game's world has only what `PhysicsPlugin3D` registers, so the joint
//! a scene gives an entity, and a script's write to it, use the column the
//! plugin registered.

use acacia_app::App;
use acacia_core::{ComponentTypeId, Vector3};
use acacia_physics3d::{Joint3D, JointKind3D};
use acacia_physics3d_ffi::ffi_types::{FfiJoint3D, FfiJointKind3D};
use acacia_physics3d_ffi::joints::acacia_joint3d_set;
use acacia_physics3d_rapier::PhysicsPlugin3D;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{clear_commands, exit_deferred};
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::Vec3;

use crate::joints::ffi_joint;

#[test]
fn a_script_writes_a_joint_in_a_world_the_plugin_built() {
    exit_deferred();
    clear_commands();
    let mut app = App::new();
    app.add_plugin(PhysicsPlugin3D);
    let anchor = app.world.spawn();
    let body = app.world.spawn();
    app.world
        .add_component(body, Joint3D::default().with_body_a(body).with_body_b(anchor));
    let joint = FfiJoint3D {
        axis: Vector3::UNIT_Z,
        ..ffi_joint(FfiJointKind3D::REVOLUTE, FfiEntity::from(body), FfiEntity::from(anchor))
    };
    let status = enter_world(&mut app.world, |_| {
        acacia_joint3d_set(FfiEntity::from(body), Some(&joint))
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        app.world
            .get_component::<Joint3D>(body)
            .map(|joint| joint.kind().clone()),
        Some(JointKind3D::Revolute {
            axis: Vec3::Z,
            limits: None,
            motor: None,
        })
    );
    assert!(app.world.component_is_enableable(ComponentTypeId::of::<Joint3D>()));
}
