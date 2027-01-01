//! Collider, joint, collision-filter and scene-query entry points.
//!
//! None of these cases needs a live physics body, so the world is built with a
//! backend factory that is never invoked; the gravity setter, which does create
//! a world, is tested in `gravity.rs`.

use acacia_core::Vector2;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_physics2d::components::{CharacterController2D, Joint2D};
use acacia_physics2d::resources::{ForceBuffer2D, PhysicsWorlds2D};
use acacia_physics2d::{Collider2D, PhysicsBackend2D, PhysicsSettings2D, Rigidbody2D};
use acacia_physics2d_ffi::ffi_types::{
    FfiBVec2, FfiColliderProps2D, FfiColliderShape2D, FfiJoint2D, FfiPhysicsQuery2DFfi as FfiPhysicsQuery2D,
    FfiRaycastHit2DFfi as FfiRaycastHit2D, FfiRigidbody2D,
};
use acacia_physics2d_ffi::queries::{
    acacia_physics2d_boxcast, acacia_physics2d_circlecast, acacia_physics2d_overlap_box, acacia_physics2d_raycast,
};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::script_commands::{clear_commands, end_script_overlay, exit_deferred};
use acacia_scripting_core::{FfiBool, FfiVec2};
use glam::Vec2;

mod collider;
mod edge;
mod joint;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<Joint2D>("Joint2D");
    world.register_component::<CharacterController2D>("CharacterController2D");
    world.insert_resource(ForceBuffer2D::default());
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        // No case here creates a physics world, so the factory is never called.
        std::sync::Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> { unreachable!() }),
        Vec2::new(0.0, -9.81),
    ));
    world.insert_resource(PhysicsSettings2D::default());
    world
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

fn query_2d() -> FfiPhysicsQuery2D {
    FfiPhysicsQuery2D {
        layer_mask: u32::MAX,
        trigger_mode: 0,
        has_ignore: 0,
        reserved0: 0,
        reserved1: 0,
        ignore_entity: 0,
    }
}

#[test]
fn ffi_rigidbody_2d_layout() {
    assert_eq!(std::mem::size_of::<FfiRigidbody2D>(), 28);
    assert_eq!(std::mem::align_of::<FfiRigidbody2D>(), 4);
}

#[test]
fn ffi_collider_props_2d_layout() {
    assert_eq!(std::mem::size_of::<FfiColliderProps2D>(), 36);
    assert_eq!(std::mem::align_of::<FfiColliderProps2D>(), 4);
}

#[test]
fn ffi_collider_shape_2d_layout() {
    assert_eq!(std::mem::size_of::<FfiColliderShape2D>(), 20);
    assert_eq!(std::mem::align_of::<FfiColliderShape2D>(), 4);
}

#[test]
fn ffi_joint_2d_layout() {
    assert_eq!(std::mem::size_of::<FfiJoint2D>(), 96);
    assert_eq!(std::mem::align_of::<FfiJoint2D>(), 8);
}

#[test]
fn ffi_raycast_hit_2d_layout() {
    assert_eq!(std::mem::size_of::<FfiRaycastHit2D>(), 32);
    assert_eq!(std::mem::align_of::<FfiRaycastHit2D>(), 8);
}

#[test]
fn ffi_physics_query_2d_layout() {
    assert_eq!(std::mem::size_of::<FfiPhysicsQuery2D>(), 16);
    assert_eq!(std::mem::align_of::<FfiPhysicsQuery2D>(), 8);
}

#[test]
fn ffi_bvec2_layout() {
    assert_eq!(std::mem::size_of::<FfiBVec2>(), 2);
    assert_eq!(std::mem::align_of::<FfiBVec2>(), 1);
}

#[test]
fn raycast_null_out_returns_false() {
    let zero = FfiVec2 { x: 0.0, y: 0.0 };
    let result = acacia_physics2d_raycast(0, zero, zero, 1.0, query_2d(), Out::null());
    assert_eq!(result, FfiBool::FALSE);
    assert_eq!(peek_last_error(), "out_hit: null pointer");
}

#[test]
fn invalid_query_2d_values_set_last_error_and_return_empty() {
    let zero = FfiVec2 { x: 0.0, y: 0.0 };
    let direction = FfiVec2 { x: 1.0, y: 0.0 };
    let mut hit = FfiRaycastHit2D {
        point: Vector2::ZERO,
        normal: Vector2::ZERO,
        distance: 0.0,
        _padding: 0,
        entity: 0,
    };

    acacia_scripting_core::error_buffer::acacia_error_clear();
    let mut invalid_query = query_2d();
    invalid_query.trigger_mode = 255;
    let result = acacia_physics2d_raycast(0, zero, direction, 1.0, invalid_query, Out::from(&mut hit));
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("invalid QueryTriggerMode2D"));

    acacia_scripting_core::error_buffer::acacia_error_clear();
    invalid_query = query_2d();
    invalid_query.trigger_mode = 4;
    let result = acacia_physics2d_raycast(0, zero, direction, 1.0, invalid_query, Out::from(&mut hit));
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("invalid QueryTriggerMode2D"));

    acacia_scripting_core::error_buffer::acacia_error_clear();
    let result = acacia_physics2d_circlecast(0, zero, 0.0, direction, 1.0, query_2d(), Out::from(&mut hit));
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("circlecast radius"));

    acacia_scripting_core::error_buffer::acacia_error_clear();
    let result = acacia_physics2d_boxcast(
        0,
        FfiVec2 { x: f32::NAN, y: 0.0 },
        FfiVec2 { x: 1.0, y: 1.0 },
        0.0,
        direction,
        1.0,
        query_2d(),
        Out::from(&mut hit),
    );
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("boxcast center"));

    acacia_scripting_core::error_buffer::acacia_error_clear();
    // SAFETY: a zero-length buffer is never written.
    let count = unsafe {
        acacia_physics2d_overlap_box(
            0,
            zero,
            FfiVec2 { x: 1.0, y: f32::NAN },
            0.0,
            query_2d(),
            std::ptr::null_mut(),
            0,
        )
    };
    assert_eq!(count, 0);
    assert!(peek_last_error().contains("box half extents"));
}
