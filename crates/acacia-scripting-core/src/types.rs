use glam::{Vec2, Vec3};

include!("../../../bindings/output/ffi_types.rs");

/// FFI-safe RGBA color retained for the frozen particle C ABI (`acacia-particles2d` /
/// `acacia-particles3d`). Authored-color FFI boundaries use [`acacia_core::Color`].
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

impl acacia_ffi_abi::ExportReturn for FfiEntity {
    fn panic_value() -> Self {
        Self(0)
    }
}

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
        if v { FfiBool::TRUE } else { FfiBool::FALSE }
    }
}

impl From<FfiBool> for bool {
    fn from(v: FfiBool) -> Self {
        v.0 != 0
    }
}

impl acacia_ffi_abi::ExportReturn for FfiBool {
    fn panic_value() -> Self {
        Self::FALSE
    }
}

const _: () = {
    assert!(core::mem::size_of::<acacia_core::Color>() == 16);
    assert!(core::mem::offset_of!(acacia_core::Color, r) == 0);
    assert!(core::mem::offset_of!(acacia_core::Color, g) == 4);
    assert!(core::mem::offset_of!(acacia_core::Color, b) == 8);
    assert!(core::mem::offset_of!(acacia_core::Color, a) == 12);
    assert!(core::mem::size_of::<FfiColor>() == 16);
    assert!(core::mem::offset_of!(FfiColor, r) == 0);
    assert!(core::mem::offset_of!(FfiColor, g) == 4);
    assert!(core::mem::offset_of!(FfiColor, b) == 8);
    assert!(core::mem::offset_of!(FfiColor, a) == 12);
    assert!(core::mem::size_of::<FfiEntity>() == 8);
    assert!(core::mem::offset_of!(FfiEntity, 0) == 0);
    assert!(core::mem::size_of::<FfiVec2>() == 8);
    assert!(core::mem::offset_of!(FfiVec2, x) == 0);
    assert!(core::mem::offset_of!(FfiVec2, y) == 4);
    assert!(core::mem::size_of::<FfiVec3>() == 12);
    assert!(core::mem::offset_of!(FfiVec3, x) == 0);
    assert!(core::mem::offset_of!(FfiVec3, y) == 4);
    assert!(core::mem::offset_of!(FfiVec3, z) == 8);
    assert!(core::mem::size_of::<FfiQuat>() == 16);
    assert!(core::mem::offset_of!(FfiQuat, x) == 0);
    assert!(core::mem::offset_of!(FfiQuat, y) == 4);
    assert!(core::mem::offset_of!(FfiQuat, z) == 8);
    assert!(core::mem::offset_of!(FfiQuat, w) == 12);
    assert!(core::mem::size_of::<FfiTransform3D>() == 40);
    assert!(core::mem::offset_of!(FfiTransform3D, position) == 0);
    assert!(core::mem::offset_of!(FfiTransform3D, rotation) == 12);
    assert!(core::mem::offset_of!(FfiTransform3D, scale) == 28);
    assert!(core::mem::size_of::<FfiTransform2D>() == 20);
    assert!(core::mem::offset_of!(FfiTransform2D, position) == 0);
    assert!(core::mem::offset_of!(FfiTransform2D, rotation) == 8);
    assert!(core::mem::offset_of!(FfiTransform2D, scale) == 12);
    assert!(core::mem::size_of::<FfiComponentTypeId>() == core::mem::size_of::<usize>());
    assert!(core::mem::offset_of!(FfiComponentTypeId, 0) == 0);
    assert!(core::mem::size_of::<FfiScriptTypeId>() == 8);
    assert!(core::mem::offset_of!(FfiScriptTypeId, 0) == 0);
    assert!(core::mem::size_of::<FfiGCHandle>() == 8);
    assert!(core::mem::offset_of!(FfiGCHandle, 0) == 0);
    assert!(core::mem::size_of::<FfiBool>() == 1);
    assert!(core::mem::offset_of!(FfiBool, 0) == 0);
};

#[cfg(test)]
#[path = "tests/types/mod.rs"]
mod tests;
