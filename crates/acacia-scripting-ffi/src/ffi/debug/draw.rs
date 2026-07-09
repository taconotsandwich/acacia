use acacia_ecs::resource::Resource;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiVec3, StatusCode};

/// FFI-safe RGBA color.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// A debug draw line with color and lifetime.
#[derive(Clone, Debug)]
pub struct DebugLine {
    pub from: FfiVec3,
    pub to: FfiVec3,
    pub color: FfiColor,
    pub duration: f32,
}

/// Resource that accumulates debug draw lines for the current frame.
#[derive(Default)]
pub struct DebugDrawBuffer {
    pub lines: Vec<DebugLine>,
}

impl Resource for DebugDrawBuffer {}

fn vec3_is_finite(v: FfiVec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn color_is_unit(color: FfiColor) -> bool {
    [color.r, color.g, color.b, color.a]
        .into_iter()
        .all(|component| component.is_finite() && (0.0..=1.0).contains(&component))
}

/// Draw a debug line in 3D space.
///
/// The line is stored in a `DebugDrawBuffer` resource on the World and persists
/// for `duration` seconds (0 = single frame).
#[no_mangle]
pub extern "C" fn acacia_debug_draw_line(
    from: FfiVec3,
    to: FfiVec3,
    color: FfiColor,
    duration: f32,
) -> StatusCode {
    if !vec3_is_finite(from) {
        set_last_error("debug line start must contain only finite values");
        return StatusCode::InvalidArgument;
    }
    if !vec3_is_finite(to) {
        set_last_error("debug line end must contain only finite values");
        return StatusCode::InvalidArgument;
    }
    if !color_is_unit(color) {
        set_last_error("debug line color components must be finite and in range 0..1");
        return StatusCode::InvalidArgument;
    }
    if !duration.is_finite() || duration < 0.0 {
        set_last_error("debug line duration must be finite and non-negative");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        if world.get_resource::<DebugDrawBuffer>().is_none() {
            world.insert_resource(DebugDrawBuffer::default());
        }
        world
            .resource_mut::<DebugDrawBuffer>()
            .lines
            .push(DebugLine {
                from,
                to,
                color,
                duration,
            });
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
