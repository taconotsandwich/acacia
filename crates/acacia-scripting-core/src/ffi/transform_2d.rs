//! FFI for 2D transform components. Parallels `ffi/transform3d.rs`.
//!
//! All rotation values cross the FFI in **radians**. C# wrappers convert to
//! degrees on the managed side per the pinned 2D conventions.

use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use glam::Vec2;

use crate::abi::{ArgError, In, Out, out_slice, query_out_slice, required, slice};
use crate::error_buffer::{report, set_last_error};
use crate::ffi::batch::{each_status, write_result};
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform2D, FfiVec2};

#[path = "transform_2d/read_through.rs"]
mod read_through;
use read_through::overlaid_global_transform_2d;

fn ffi_vec2(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

fn ffi_transform_2d(t: LocalTransform2D) -> FfiTransform2D {
    FfiTransform2D {
        position: ffi_vec2(t.position),
        rotation: t.rotation,
        scale: ffi_vec2(t.scale),
    }
}

fn ffi_transform_2d_from_global(t: GlobalTransform2D) -> FfiTransform2D {
    FfiTransform2D {
        position: ffi_vec2(t.position),
        rotation: t.rotation,
        scale: ffi_vec2(t.scale),
    }
}

fn local_2d_from_ffi(t: FfiTransform2D) -> LocalTransform2D {
    LocalTransform2D {
        position: vec2_from_ffi(t.position),
        rotation: t.rotation,
        scale: vec2_from_ffi(t.scale),
    }
}

include!("transform_2d/local.rs");
include!("transform_2d/global.rs");

#[cfg(test)]
#[path = "../tests/ffi/transform_2d/mod.rs"]
mod tests;
