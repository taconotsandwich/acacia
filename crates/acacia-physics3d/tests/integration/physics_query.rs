use acacia_physics3d::ffi::physics_query::{
    FfiPhysicsQuery, FfiRaycastHit, acacia_physics_boxcast, acacia_physics_overlap_box,
    acacia_physics_overlap_sphere, acacia_physics_point_inside, acacia_physics_raycast,
    acacia_physics_raycast_all, acacia_physics_spherecast,
};

use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiQuat, FfiVec3};
use glam::Quat;

fn origin() -> FfiVec3 {
    FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }
}

fn direction() -> FfiVec3 {
    FfiVec3 {
        x: 0.0,
        y: -1.0,
        z: 0.0,
    }
}

fn rotation() -> FfiQuat {
    Quat::IDENTITY.into()
}

/// A hit no query in a world without physics writes.
fn blank_hit() -> FfiRaycastHit {
    FfiRaycastHit {
        point: origin(),
        normal: origin(),
        distance: 0.0,
        entity: 0,
    }
}

fn query() -> FfiPhysicsQuery {
    FfiPhysicsQuery {
        layer_mask: u32::MAX,
        trigger_mode: 0,
        hit_backfaces: 0,
        has_ignore: 0,
        reserved: 0,
        ignore_entity: 0,
    }
}

#[test]
fn raycast_without_physics_world_returns_false() {
    let mut hit = blank_hit();
    let result = acacia_physics_raycast(origin(), direction(), 100.0, query(), Out::from(&mut hit));
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn raycast_null_out_returns_false() {
    acacia_scripting_core::error_buffer::acacia_clear_error();
    let result = acacia_physics_raycast(origin(), direction(), 100.0, query(), Out::null());
    assert_eq!(result, FfiBool::FALSE);
    assert_eq!(peek_last_error(), "out_hit: null pointer");
}

#[test]
fn invalid_query_values_set_last_error_and_return_empty() {
    let mut hit = blank_hit();

    acacia_scripting_core::error_buffer::acacia_clear_error();
    let mut invalid_query = query();
    invalid_query.trigger_mode = 255;
    let result = acacia_physics_raycast(
        origin(),
        direction(),
        100.0,
        invalid_query,
        Out::from(&mut hit),
    );
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("invalid QueryTriggerMode"));

    acacia_scripting_core::error_buffer::acacia_clear_error();
    let result = acacia_physics_spherecast(
        origin(),
        0.0,
        direction(),
        100.0,
        query(),
        Out::from(&mut hit),
    );
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("spherecast radius"));

    acacia_scripting_core::error_buffer::acacia_clear_error();
    // SAFETY: the length is zero, so the null buffer is never written.
    let count = unsafe {
        acacia_physics_overlap_box(
            origin(),
            FfiVec3 {
                x: 1.0,
                y: f32::NAN,
                z: 1.0,
            },
            rotation(),
            query(),
            std::ptr::null_mut(),
            0,
        )
    };
    assert_eq!(count, 0);
    assert!(peek_last_error().contains("box half extents"));
}

#[test]
fn raycast_all_without_physics_world_returns_zero() {
    let mut buf = [FfiRaycastHit {
        point: origin(),
        normal: origin(),
        distance: 0.0,
        entity: 0,
    }; 8];
    // SAFETY: `buf` holds `buf.len()` writable hits.
    let count = unsafe {
        acacia_physics_raycast_all(
            origin(),
            direction(),
            100.0,
            query(),
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    assert_eq!(count, 0);
}

#[test]
fn raycast_all_null_buf_returns_zero() {
    acacia_scripting_core::error_buffer::acacia_clear_error();
    // SAFETY: the buffer is null, which the export refuses before writing.
    let count = unsafe {
        acacia_physics_raycast_all(
            origin(),
            direction(),
            100.0,
            query(),
            std::ptr::null_mut(),
            8,
        )
    };
    assert_eq!(count, 0);
    assert_eq!(peek_last_error(), "out_buf: null pointer with length 8");
}

#[test]
fn overlap_sphere_without_physics_world_returns_zero() {
    let mut buf = [FfiEntity(0); 8];
    // SAFETY: `buf` holds `buf.len()` writable entities.
    let count = unsafe {
        acacia_physics_overlap_sphere(origin(), 5.0, query(), buf.as_mut_ptr(), buf.len() as i32)
    };
    assert_eq!(count, 0);
}

#[test]
fn overlap_sphere_null_buf_returns_zero() {
    // SAFETY: the buffer is null, which the export refuses before writing.
    let count =
        unsafe { acacia_physics_overlap_sphere(origin(), 5.0, query(), std::ptr::null_mut(), 8) };
    assert_eq!(count, 0);
}

#[test]
fn point_inside_without_physics_world_returns_zero() {
    let mut buf = [FfiEntity(0); 8];
    // SAFETY: `buf` holds `buf.len()` writable entities.
    let count = unsafe {
        acacia_physics_point_inside(origin(), query(), buf.as_mut_ptr(), buf.len() as i32)
    };
    assert_eq!(count, 0);
}

#[test]
fn point_inside_null_buf_returns_zero() {
    // SAFETY: the buffer is null, which the export refuses before writing.
    let count = unsafe { acacia_physics_point_inside(origin(), query(), std::ptr::null_mut(), 8) };
    assert_eq!(count, 0);
}

#[test]
fn point_inside_invalid_query_sets_last_error_and_returns_zero() {
    let mut buf = [FfiEntity(0); 8];
    acacia_scripting_core::error_buffer::acacia_clear_error();
    let mut invalid_query = query();
    invalid_query.trigger_mode = 255;
    // SAFETY: `buf` holds `buf.len()` writable entities.
    let count = unsafe {
        acacia_physics_point_inside(origin(), invalid_query, buf.as_mut_ptr(), buf.len() as i32)
    };
    assert_eq!(count, 0);
    assert!(peek_last_error().contains("invalid QueryTriggerMode"));
}

#[test]
fn point_inside_non_finite_point_sets_last_error_and_returns_zero() {
    let mut buf = [FfiEntity(0); 8];
    acacia_scripting_core::error_buffer::acacia_clear_error();
    let bad_point = FfiVec3 {
        x: f32::NAN,
        y: 0.0,
        z: 0.0,
    };
    // SAFETY: `buf` holds `buf.len()` writable entities.
    let count = unsafe {
        acacia_physics_point_inside(bad_point, query(), buf.as_mut_ptr(), buf.len() as i32)
    };
    assert_eq!(count, 0);
    assert!(peek_last_error().contains("point"));
}

#[test]
fn ffi_raycast_hit_layout() {
    assert_eq!(std::mem::size_of::<FfiRaycastHit>(), 40);
    assert_eq!(std::mem::align_of::<FfiRaycastHit>(), 8);
}

#[test]
fn ffi_physics_query_layout() {
    assert_eq!(std::mem::size_of::<FfiPhysicsQuery>(), 16);
    assert_eq!(std::mem::align_of::<FfiPhysicsQuery>(), 8);
}

#[test]
fn spherecast_without_physics_world_returns_false() {
    let mut hit = blank_hit();
    let result = acacia_physics_spherecast(
        origin(),
        1.0,
        direction(),
        100.0,
        query(),
        Out::from(&mut hit),
    );
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn spherecast_null_out_returns_false() {
    let result = acacia_physics_spherecast(origin(), 1.0, direction(), 100.0, query(), Out::null());
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn boxcast_without_physics_world_returns_false() {
    let half = FfiVec3 {
        x: 1.0,
        y: 1.0,
        z: 1.0,
    };
    let mut hit = blank_hit();
    let result = acacia_physics_boxcast(
        origin(),
        half,
        rotation(),
        direction(),
        100.0,
        query(),
        Out::from(&mut hit),
    );
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn boxcast_null_out_returns_false() {
    let half = FfiVec3 {
        x: 1.0,
        y: 1.0,
        z: 1.0,
    };
    let result = acacia_physics_boxcast(
        origin(),
        half,
        rotation(),
        direction(),
        100.0,
        query(),
        Out::null(),
    );
    assert_eq!(result, FfiBool::FALSE);
}
