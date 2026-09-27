use acacia_scripting_core::FfiVec3;

pub const COLLIDER_TYPE_SPHERE: u8 = 0;
pub const COLLIDER_TYPE_BOX: u8 = 1;
pub const COLLIDER_TYPE_CAPSULE: u8 = 2;
pub const COLLIDER_TYPE_CYLINDER: u8 = 3;
pub const COLLIDER_TYPE_CONE: u8 = 4;
pub const COLLIDER_TYPE_CONVEX_HULL: u8 = 5;
pub const COLLIDER_TYPE_TRIMESH: u8 = 6;
pub const COLLIDER_TYPE_HEIGHTFIELD: u8 = 7;

/// FFI-safe collider properties (flattened PhysicsMaterial3D into top-level fields).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiColliderProps {
    pub collision_membership: u32,
    pub collision_mask: u32,
    pub offset: FfiVec3,
    pub friction: f32,
    pub restitution: f32,
    pub density: f32,
    pub contact_skin: f32,
    pub is_trigger: u8,
    pub friction_combine: u8,
    pub restitution_combine: u8,
}

/// FFI-safe box collider shape data.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiBoxCollider {
    pub half_extents: FfiVec3,
}

/// FFI-safe sphere collider shape data.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiSphereCollider {
    pub radius: f32,
}

/// FFI-safe capsule collider shape data.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCapsuleCollider {
    pub half_height: f32,
    pub radius: f32,
}

/// FFI-safe cylinder collider shape data.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCylinderCollider {
    pub half_height: f32,
    pub radius: f32,
}

/// FFI-safe cone collider shape data.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiConeCollider {
    pub half_height: f32,
    pub radius: f32,
}
