use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use std::path::Path;

use acacia_ffi_abi::Out;
use acacia_physics3d_ffi::DOMAIN_FFI_EXPORTS;
use acacia_physics3d_ffi::ffi_types::{FfiColliderShape3D, FfiColliderShapeKind3D};
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::{FfiVec3, StatusCode};
use glam::Vec3;

// Six descriptor domains share this target, so the cases stay in a module each
// rather than being `include!`d into one namespace: several halves declare
// their own `setup_world` and `reset_dispatch_state`.
mod character;
mod collider;
mod collider_shape;
mod conversions;
mod joints;
mod live_rigidbody;
mod physics_debug;
mod physics_query;
mod plugin_joint;
mod rigidbody;
mod unbuilt_rigidbody;

/// Calls an export with one output slot that starts at `value` and returns
/// what the slot holds on `Ok`.
fn written<T: Copy>(mut value: T, call: impl FnOnce(Out<'_, T>) -> StatusCode) -> Result<T, StatusCode> {
    match call(Out::from(&mut value)) {
        StatusCode::Ok => Ok(value),
        status => Err(status),
    }
}

/// The vector a read-back slot starts from: no case reads back zero.
const ZERO: FfiVec3 = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };

/// A collider shape of `kind` with every scalar field zero, which is what
/// `acacia_collider3d_get_shape` reports for the fields the kind does not use.
fn blank_shape(kind: FfiColliderShapeKind3D) -> FfiColliderShape3D {
    FfiColliderShape3D {
        kind,
        pad0: 0,
        pad1: 0,
        pad2: 0,
        radius: 0.0,
        half_height: 0.0,
        half_extents: Vector3::ZERO,
        scale: Vector3::ZERO,
        rows: 0,
        cols: 0,
    }
}

fn sphere_shape(radius: f32) -> FfiColliderShape3D {
    FfiColliderShape3D {
        radius,
        ..blank_shape(FfiColliderShapeKind3D::SPHERE)
    }
}

fn box_shape(half_extents: Vec3) -> FfiColliderShape3D {
    FfiColliderShape3D {
        half_extents: half_extents.to_script(),
        ..blank_shape(FfiColliderShapeKind3D::BOX)
    }
}

/// A capsule, cylinder or cone shape.
fn rounded_shape(kind: FfiColliderShapeKind3D, half_height: f32, radius: f32) -> FfiColliderShape3D {
    FfiColliderShape3D {
        half_height,
        radius,
        ..blank_shape(kind)
    }
}

/// The length of `buffer` as the `i32` count an export takes with it.
fn count<T>(buffer: &[T]) -> i32 {
    i32::try_from(buffer.len()).expect("a test buffer fits an i32 count")
}

#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-physics3d-ffi sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered physics3d FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "physics3d");
}
