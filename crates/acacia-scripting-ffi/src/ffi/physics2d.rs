//! C ABI bindings for the 2D physics surface.
//!
//! This mirrors the 3D physics ownership model: `acacia-physics2d` owns domain
//! types and simulation logic, while `acacia-scripting-ffi` owns managed-facing
//! C ABI exports.
//!
//! Scope: Stage 2 of the 2D physics roadmap, extended in Stage 3 with
//! Capsule / Polygon / Edge collider variants and Stage 4 with the embedded
//! `PhysicsMaterial2D` field on `ColliderProps2D`. The material itself is NOT
//! re-exported through `FfiColliderProps2D` — friction / restitution / combine
//! rules are configured from Rust via the node-descriptor TOML.

use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

use acacia_physics2d::components::{
    BodyType, Collider2D, ColliderProps2D, Interpolation2D, Rigidbody2D, World2DId,
};
use acacia_physics2d::layers::{CollisionMatrix2D, Layers2D};
use acacia_physics2d::resources::{Physics2DConfig, PhysicsWorlds2D};

mod character;
pub use character::{
    acacia_character_controller2d_get_ground_normal, acacia_character_controller2d_get_is_grounded,
    acacia_character_controller2d_get_velocity, acacia_character_controller2d_move,
    acacia_character_controller2d_set_skin_width, acacia_character_controller2d_set_slope_limit,
    acacia_character_controller2d_set_step_height,
};

mod joints;
pub use joints::{acacia_joint_2d_get, acacia_joint_2d_remove, acacia_joint_2d_set, FfiJoint2D};
mod queries;
pub use queries::{
    acacia_physics_2d_overlap_box, acacia_physics_2d_overlap_circle,
    acacia_physics_2d_point_inside, acacia_physics_2d_raycast, acacia_physics_2d_raycast_all,
    acacia_physics_2d_shapecast_box, acacia_physics_2d_shapecast_circle,
};

// ---------------------------------------------------------------------------
// FFI-safe value types for this module
// ---------------------------------------------------------------------------

pub const COLLIDER_2D_TYPE_CIRCLE: u8 = 0;
pub const COLLIDER_2D_TYPE_BOX: u8 = 1;
pub const COLLIDER_2D_TYPE_CAPSULE: u8 = 2;
pub const COLLIDER_2D_TYPE_POLYGON: u8 = 3;
pub const COLLIDER_2D_TYPE_EDGE: u8 = 4;

pub const FORCE_MODE_2D_FORCE: u8 = 0;
pub const FORCE_MODE_2D_IMPULSE: u8 = 1;

pub const INTERPOLATION_2D_NONE: u8 = 0;
pub const INTERPOLATION_2D_INTERPOLATE: u8 = 1;

pub const JOINT_TYPE_2D_FIXED: u8 = 0;
pub const JOINT_TYPE_2D_REVOLUTE: u8 = 1;
pub const JOINT_TYPE_2D_PRISMATIC: u8 = 2;
pub const JOINT_TYPE_2D_DISTANCE: u8 = 3;
pub const JOINT_TYPE_2D_SPRING: u8 = 4;

const COLLIDER_2D_KIND_KEY: &str = "acacia.collider2d.kind";
const COLLIDER_2D_PROPS_KEY: &str = "acacia.collider2d.props";
const COLLIDER_2D_CIRCLE_KEY: &str = "acacia.collider2d.circle";
const COLLIDER_2D_BOX_KEY: &str = "acacia.collider2d.box";
const COLLIDER_2D_CAPSULE_KEY: &str = "acacia.collider2d.capsule";
const COLLIDER_2D_EDGE_KEY: &str = "acacia.collider2d.edge";
const COLLIDER_2D_POLYGON_KEY: &str = "acacia.collider2d.polygon";
const LAYERS_2D_KEY: &str = "acacia.layers2d.value";
const JOINT_2D_KEY: &str = "acacia.joint2d.value";

/// FFI-safe view of `Rigidbody2D`. Layout matches the generated `FfiRigidbody2D`
/// in `bindings/output/ffi_types.rs` (size 28, alignment 4).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiRigidbody2D {
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub mass_override: f32,
    pub world_id: u32,
    pub freeze_position: FfiBVec2,
    pub body_type: u8,
    pub freeze_rotation: u8,
    pub ccd_enabled: u8,
    pub has_mass_override: u8,
    pub interpolation: u8,
}

/// 2-component bool vector packed as bytes. Mirrors generated `FfiBVec2`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiBVec2 {
    pub x: u8,
    pub y: u8,
}

/// FFI-safe view of `ColliderProps2D`. Note: the embedded `PhysicsMaterial2D`
/// is intentionally NOT mirrored here; friction / restitution / combine rules
/// are configured via the node-descriptor TOML, not via direct C# API. Calls to
/// `acacia_collider_props_2d_set` preserve the existing material on the entity
/// (see `collider_props_from_ffi` below).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiColliderProps2D {
    pub offset: FfiVec2,
    pub density: f32,
    pub contact_skin: f32,
    pub is_trigger: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCircleCollider2D {
    pub radius: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiBoxCollider2D {
    pub half_extents: FfiVec2,
}

/// Capsule whose axis is local Y.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCapsuleCollider2D {
    pub half_height: f32,
    pub radius: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiEdgeCollider2D {
    pub a: FfiVec2,
    pub b: FfiVec2,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiLayers2D {
    pub bits: u32,
}

/// 2D physics query descriptor. Layout matches generated `FfiPhysicsQuery2DFfi`
/// (size 16, alignment 8) — `hit_backfaces` is omitted because rapier2d does
/// not expose it. V1 names both padding bytes `reserved0` and `reserved1`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiPhysicsQuery2D {
    pub layer_mask: u32,
    pub trigger_mode: u8,
    pub has_ignore: u8,
    pub reserved0: u8,
    pub reserved1: u8,
    pub ignore_entity: u64,
}

/// 2D raycast / shapecast hit result. Layout matches generated
/// `FfiRaycastHit2DFfi` (size 32, alignment 8).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiRaycastHit2D {
    pub point: FfiVec2,
    pub normal: FfiVec2,
    pub distance: f32,
    pub _padding: u32,
    pub entity: u64,
}

// ---------------------------------------------------------------------------
// Conversions
// ---------------------------------------------------------------------------

fn invalid_ffi<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn require_non_negative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_ffi(&format!("{name} must be finite and non-negative"));
    }
    Ok(value)
}

fn require_positive(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_ffi(&format!("{name} must be finite and greater than zero"));
    }
    Ok(value)
}

fn require_finite(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() {
        return invalid_ffi(&format!("{name} must be finite"));
    }
    Ok(value)
}

fn body_type_from_u8(value: u8) -> Result<BodyType, StatusCode> {
    match value {
        0 => Ok(BodyType::Dynamic),
        1 => Ok(BodyType::Kinematic),
        2 => Ok(BodyType::Static),
        _ => invalid_ffi("invalid BodyType2D"),
    }
}

fn body_type_to_u8(value: BodyType) -> u8 {
    match value {
        BodyType::Dynamic => 0,
        BodyType::Kinematic => 1,
        BodyType::Static => 2,
    }
}

fn interpolation_from_u8(value: u8) -> Result<Interpolation2D, StatusCode> {
    match value {
        INTERPOLATION_2D_NONE => Ok(Interpolation2D::None),
        INTERPOLATION_2D_INTERPOLATE => Ok(Interpolation2D::Interpolate),
        _ => invalid_ffi("invalid Interpolation2D"),
    }
}

fn interpolation_to_u8(value: Interpolation2D) -> u8 {
    match value {
        Interpolation2D::None => 0,
        Interpolation2D::Interpolate => 1,
    }
}

pub fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

pub fn vec2_to_ffi(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

fn vec2_from_ffi_checked(value: FfiVec2, name: &str) -> Result<Vec2, StatusCode> {
    if !value.x.is_finite() || !value.y.is_finite() {
        return invalid_ffi(&format!("{name} must contain only finite values"));
    }
    Ok(Vec2::new(value.x, value.y))
}

fn nonzero_vec2_from_ffi_checked(value: FfiVec2, name: &str) -> Result<Vec2, StatusCode> {
    let value = vec2_from_ffi_checked(value, name)?;
    let length_squared = value.length_squared();
    if !length_squared.is_finite() || length_squared <= 0.0 {
        return invalid_ffi(&format!("{name} must not be the zero vector"));
    }
    Ok(value)
}

fn require_positive_vec2(value: FfiVec2, name: &str) -> Result<Vec2, StatusCode> {
    let value = vec2_from_ffi_checked(value, name)?;
    if value.x <= 0.0 || value.y <= 0.0 {
        return invalid_ffi(&format!("{name} components must be greater than zero"));
    }
    Ok(value)
}

pub fn rigidbody_to_ffi(rb: Rigidbody2D) -> FfiRigidbody2D {
    let (has_mass_override, mass_override) = match rb.mass_override {
        Some(m) => (1u8, m),
        None => (0u8, 0.0),
    };
    FfiRigidbody2D {
        gravity_scale: rb.gravity_scale,
        linear_damping: rb.linear_damping,
        angular_damping: rb.angular_damping,
        mass_override,
        world_id: rb.world.0,
        freeze_position: FfiBVec2 {
            x: rb.freeze_position.x as u8,
            y: rb.freeze_position.y as u8,
        },
        body_type: body_type_to_u8(rb.body_type),
        freeze_rotation: rb.freeze_rotation as u8,
        ccd_enabled: rb.ccd_enabled as u8,
        has_mass_override,
        interpolation: interpolation_to_u8(rb.interpolation),
    }
}

pub fn rigidbody_from_ffi(ffi: FfiRigidbody2D) -> Result<Rigidbody2D, StatusCode> {
    Ok(Rigidbody2D {
        body_type: body_type_from_u8(ffi.body_type)?,
        gravity_scale: require_non_negative(ffi.gravity_scale, "2D rigidbody gravity scale")?,
        linear_damping: require_non_negative(ffi.linear_damping, "2D rigidbody linear damping")?,
        angular_damping: require_non_negative(ffi.angular_damping, "2D rigidbody angular damping")?,
        freeze_rotation: ffi.freeze_rotation != 0,
        freeze_position: glam::BVec2::new(ffi.freeze_position.x != 0, ffi.freeze_position.y != 0),
        ccd_enabled: ffi.ccd_enabled != 0,
        mass_override: if ffi.has_mass_override != 0 {
            Some(require_positive(
                ffi.mass_override,
                "2D rigidbody mass override",
            )?)
        } else {
            None
        },
        world: World2DId(ffi.world_id),
        interpolation: interpolation_from_u8(ffi.interpolation)?,
    })
}

fn collider_props_to_ffi(p: ColliderProps2D) -> FfiColliderProps2D {
    FfiColliderProps2D {
        offset: vec2_to_ffi(p.offset),
        density: p.density,
        contact_skin: p.contact_skin,
        is_trigger: p.is_trigger as u8,
    }
}

/// Build a `ColliderProps2D` from FFI, preserving `material` from an existing
/// component (when present) since the FFI struct does not carry material data.
fn collider_props_from_ffi(
    ffi: FfiColliderProps2D,
    prev: Option<ColliderProps2D>,
) -> ColliderProps2D {
    ColliderProps2D {
        offset: vec2_from_ffi(ffi.offset),
        is_trigger: ffi.is_trigger != 0,
        material: prev.map(|p| p.material).unwrap_or_default(),
        density: ffi.density,
        contact_skin: ffi.contact_skin,
    }
}

fn pending_collider_2d_kind(entity: Entity) -> Option<u8> {
    script_commands::overlay_get_value(entity, COLLIDER_2D_KIND_KEY)
}

fn defer_collider_2d_kind(entity: Entity, kind: u8) {
    script_commands::overlay_record_value(entity, COLLIDER_2D_KIND_KEY, kind);
}

fn encode_vec2_list(vertices: &[Vec2]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(vertices.len() * 2 * std::mem::size_of::<f32>());
    for vertex in vertices {
        bytes.extend_from_slice(&vertex.x.to_ne_bytes());
        bytes.extend_from_slice(&vertex.y.to_ne_bytes());
    }
    bytes
}

fn decode_vec2_list(bytes: &[u8]) -> Vec<Vec2> {
    bytes
        .chunks_exact(2 * std::mem::size_of::<f32>())
        .map(|chunk| {
            let x = f32::from_ne_bytes(chunk[0..4].try_into().unwrap_or([0; 4]));
            let y = f32::from_ne_bytes(chunk[4..8].try_into().unwrap_or([0; 4]));
            Vec2::new(x, y)
        })
        .collect()
}

include!("physics2d/colliders.rs");
include!("physics2d/extended_colliders.rs");
include!("physics2d/layers_and_gravity.rs");
include!("physics2d/tests.rs");
