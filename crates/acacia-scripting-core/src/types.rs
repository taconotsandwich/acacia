use glam::{Quat, Vec2, Vec3};

include!("../../../bindings/output/ffi_types.rs");

/// FFI-safe RGBA color shared by rendering and debug drawing.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// FFI-safe entity handle. Mirrors `acacia_core::Entity` layout (single u64).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FfiEntity(pub u64);

/// FFI-safe 2D vector.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiVec2 {
    pub x: f32,
    pub y: f32,
}

/// FFI-safe 3D vector.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiVec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// FFI-safe quaternion (x, y, z, w order).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiQuat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// FFI-safe transform matching the layout of position+rotation+scale.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiTransform3D {
    pub position: FfiVec3,
    pub rotation: FfiQuat,
    pub scale: FfiVec3,
}

/// FFI-safe 2D transform: Vec2 position, scalar (radian) rotation, Vec2 scale.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiTransform2D {
    pub position: FfiVec2,
    pub rotation: f32,
    pub scale: FfiVec2,
}

/// FFI-safe Camera2D layout. The 4-channel background color is flattened so
/// the C# side can use a `Color` struct directly without unsafe-pointer math.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCamera2D {
    pub zoom: f32,
    pub background_color_r: f32,
    pub background_color_g: f32,
    pub background_color_b: f32,
    pub background_color_a: f32,
    pub viewport_x: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub target_texture: u64,
    pub culling_mask: u32,
    pub priority: i32,
    pub enabled: u8,
    pub clear_mode: u8,
}

/// FFI-safe component type identifier.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FfiComponentTypeId(pub usize);

/// FFI-safe script type identifier.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FfiScriptTypeId(pub u64);

/// FFI-safe GC handle for managed objects.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FfiGCHandle(pub u64);

/// Discriminator for [`FfiLight2D`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiLightType2D(pub i32);

impl FfiLightType2D {
    pub const POINT: Self = Self(0);
    pub const DIRECTIONAL: Self = Self(1);
    pub const AMBIENT: Self = Self(2);
}

/// FFI-safe union of all 2D light component types.
///
/// Fields that are not relevant for a given `light_type` are present for
/// padding / alignment parity and should be treated as zero on read.
///
/// Layout (40 bytes on all targets, all fields `f32` or `i32`/`u8`):
///   - `light_type`  : i32  — FfiLightType2D discriminator
///   - `color_r/g/b` : f32  — linear-RGB, no alpha
///   - `intensity`   : f32  — linear multiplier
///   - `radius`      : f32  — PointLight2D attenuation cutoff (world units)
///   - `falloff`     : f32  — PointLight2D exponent (1=linear, 2=quadratic)
///   - `direction_x` : f32  — DirectionalLight2D normalized direction X
///   - `direction_y` : f32  — DirectionalLight2D normalized direction Y
///   - `enabled`     : u8   — 0 = disabled, non-zero = enabled (unused by 2D
///     lights today but kept for ABI parity with FfiLight)
///   - 3 bytes implicit trailing padding
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiLight2D {
    pub light_type: FfiLightType2D,
    pub color_r: f32,
    pub color_g: f32,
    pub color_b: f32,
    pub intensity: f32,
    pub radius: f32,
    pub falloff: f32,
    pub direction_x: f32,
    pub direction_y: f32,
    pub enabled: u8,
}

/// FFI-safe boolean (0 = false, non-zero = true).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiBool(pub u8);

impl FfiBool {
    pub const TRUE: FfiBool = FfiBool(1);
    pub const FALSE: FfiBool = FfiBool(0);
}

impl From<bool> for FfiBool {
    fn from(v: bool) -> Self {
        if v {
            FfiBool::TRUE
        } else {
            FfiBool::FALSE
        }
    }
}

impl From<FfiBool> for bool {
    fn from(v: FfiBool) -> Self {
        v.0 != 0
    }
}

#[cfg(test)]
#[path = "tests/types/mod.rs"]
mod tests;
