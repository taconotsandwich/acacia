use glam::{Quat, Vec2, Vec3};

include!("../../../bindings/output/ffi_types.rs");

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
pub struct FfiTransform {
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
    pub priority: i32,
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
#[repr(C)]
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
mod tests {
    use super::*;
    use std::mem;

    #[test]
    fn ffi_entity_size_align() {
        assert_eq!(mem::size_of::<FfiEntity>(), 8);
        assert_eq!(mem::align_of::<FfiEntity>(), 8);
    }

    #[test]
    fn ffi_vec2_size_align() {
        assert_eq!(mem::size_of::<FfiVec2>(), 8);
        assert_eq!(mem::align_of::<FfiVec2>(), 4);
    }

    #[test]
    fn ffi_vec3_size_align() {
        assert_eq!(mem::size_of::<FfiVec3>(), 12);
        assert_eq!(mem::align_of::<FfiVec3>(), 4);
    }

    #[test]
    fn ffi_quat_size_align() {
        assert_eq!(mem::size_of::<FfiQuat>(), 16);
        assert_eq!(mem::align_of::<FfiQuat>(), 4);
    }

    #[test]
    fn ffi_transform_size() {
        assert_eq!(mem::size_of::<FfiTransform>(), 40);
        assert_eq!(mem::align_of::<FfiTransform>(), 4);
    }

    #[test]
    fn ffi_component_type_id_size() {
        assert_eq!(
            mem::size_of::<FfiComponentTypeId>(),
            mem::size_of::<usize>()
        );
    }

    #[test]
    fn ffi_script_type_id_size() {
        assert_eq!(mem::size_of::<FfiScriptTypeId>(), 8);
    }

    #[test]
    fn ffi_gc_handle_size() {
        assert_eq!(mem::size_of::<FfiGCHandle>(), 8);
    }

    #[test]
    fn ffi_bool_size() {
        assert_eq!(mem::size_of::<FfiBool>(), 1);
    }

    #[test]
    fn ffi_bool_true_false() {
        assert!(bool::from(FfiBool::TRUE));
        assert!(!bool::from(FfiBool::FALSE));
    }

    #[test]
    fn ffi_bool_from_bool() {
        assert_eq!(FfiBool::from(true), FfiBool::TRUE);
        assert_eq!(FfiBool::from(false), FfiBool::FALSE);
    }

    #[test]
    fn ffi_bool_nonzero_is_true() {
        assert!(bool::from(FfiBool(42)));
        assert!(bool::from(FfiBool(255)));
    }

    #[test]
    fn ffi_action_phase_size() {
        assert_eq!(mem::size_of::<FfiActionPhase>(), 1);
    }

    #[test]
    fn ffi_gamepad_model_size() {
        assert_eq!(mem::size_of::<FfiGamepadModel>(), 1);
    }

    #[test]
    fn ffi_action_event_size() {
        assert_eq!(mem::size_of::<FfiActionEvent>(), 88);
        assert_eq!(mem::align_of::<FfiActionEvent>(), 8);
    }

    #[test]
    fn ffi_intent_entry_size() {
        assert_eq!(mem::size_of::<FfiIntentEntry>(), 96);
        assert_eq!(mem::align_of::<FfiIntentEntry>(), 8);
    }

    #[test]
    fn ffi_body_type_size() {
        assert_eq!(mem::size_of::<FfiBodyType>(), 1);
    }

    #[test]
    fn ffi_bvec3_size() {
        assert_eq!(mem::size_of::<FfiBVec3>(), 3);
    }

    #[test]
    fn ffi_rigidbody_size() {
        assert_eq!(mem::size_of::<FfiRigidbody>(), 28);
        assert_eq!(mem::align_of::<FfiRigidbody>(), 4);
    }
}
