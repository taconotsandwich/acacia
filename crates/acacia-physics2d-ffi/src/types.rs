//! The constants, validation helpers, and FFI conversions shared across the
//! 2D physics entry points using the bindgen-generated structs in
//! [`crate::ffi_types`].
//!
//! The material embedded in `ColliderProps2D` is deliberately NOT mirrored
//! through `FfiColliderProps2D` — friction, restitution and combine rules are
//! configured from Rust via the node-descriptor TOML, so
//! `acacia_collider_props2d_set` preserves whatever material the entity
//! already carries (see `collider_props_from_ffi`).

use acacia_core::{BodyType, Entity};
use acacia_physics2d::components::{ColliderProps2D, Interpolation, Rigidbody2D};
use acacia_scripting_core::ffi::validation::{invalid_arg, require_non_negative, require_positive};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiBodyType, StatusCode};
use glam::Vec2;

use crate::ffi_types::{FfiBVec2, FfiColliderProps2D, FfiRigidbody2D};

pub const COLLIDER_2D_TYPE_CIRCLE: u8 = 0;
pub const COLLIDER_2D_TYPE_BOX: u8 = 1;
pub const COLLIDER_2D_TYPE_CAPSULE: u8 = 2;
pub const COLLIDER_2D_TYPE_POLYGON: u8 = 3;
pub const COLLIDER_2D_TYPE_EDGE: u8 = 4;

pub const INTERPOLATION_2D_NONE: u8 = 0;
pub const INTERPOLATION_2D_INTERPOLATE: u8 = 1;

pub(super) const COLLIDER_2D_KIND_KEY: &str = "acacia.collider2d.kind";
pub(super) const COLLIDER_2D_PROPS_KEY: &str = "acacia.collider2d.props";
pub(super) const COLLIDER_2D_CIRCLE_KEY: &str = "acacia.collider2d.circle";
pub(super) const COLLIDER_2D_BOX_KEY: &str = "acacia.collider2d.box";
pub(super) const COLLIDER_2D_CAPSULE_KEY: &str = "acacia.collider2d.capsule";
pub(super) const COLLIDER_2D_EDGE_KEY: &str = "acacia.collider2d.edge";
pub(super) const COLLIDER_2D_POLYGON_KEY: &str = "acacia.collider2d.polygon";
pub(super) const JOINT_2D_KEY: &str = "acacia.joint2d.value";

fn body_type_from_ffi(value: FfiBodyType) -> Result<BodyType, StatusCode> {
    acacia_core::engine::body_type_from_u8(value.0).map_or_else(|| invalid_arg("invalid BodyType"), Ok)
}

fn body_type_to_ffi(value: BodyType) -> FfiBodyType {
    FfiBodyType(value as u8)
}

fn interpolation_from_u8(value: u8) -> Result<Interpolation, StatusCode> {
    match value {
        INTERPOLATION_2D_NONE => Ok(Interpolation::None),
        INTERPOLATION_2D_INTERPOLATE => Ok(Interpolation::Interpolate),
        _ => invalid_arg("invalid Interpolation"),
    }
}

fn interpolation_to_u8(value: Interpolation) -> u8 {
    match value {
        Interpolation::None => 0,
        Interpolation::Interpolate => 1,
    }
}

pub fn rigidbody_to_ffi(rb: Rigidbody2D) -> FfiRigidbody2D {
    let (has_mass_override, mass_override) = match rb.mass_override() {
        Some(m) => (1u8, m),
        None => (0u8, 0.0),
    };
    FfiRigidbody2D {
        gravity_scale: rb.gravity_scale(),
        linear_damping: rb.linear_damping(),
        angular_damping: rb.angular_damping(),
        mass_override,
        world_id: rb.world_id(),
        freeze_position: FfiBVec2 {
            x: rb.freeze_position().x as u8,
            y: rb.freeze_position().y as u8,
        },
        body_type: body_type_to_ffi(rb.body_type()),
        freeze_rotation: rb.freeze_rotation() as u8,
        ccd_enabled: rb.ccd_enabled() as u8,
        has_mass_override,
        interpolation: interpolation_to_u8(rb.interpolation()),
    }
}

pub fn rigidbody_from_ffi(ffi: FfiRigidbody2D) -> Result<Rigidbody2D, StatusCode> {
    let mut rb = Rigidbody2D::default()
        .with_body_type(body_type_from_ffi(ffi.body_type)?)
        .with_freeze_rotation(ffi.freeze_rotation != 0)
        .with_freeze_position(glam::BVec2::new(ffi.freeze_position.x != 0, ffi.freeze_position.y != 0))
        .with_ccd_enabled(ffi.ccd_enabled != 0)
        .with_world_id(ffi.world_id)
        .with_interpolation(interpolation_from_u8(ffi.interpolation)?);
    rb.set_gravity_scale(require_non_negative(ffi.gravity_scale, "2D rigidbody gravity scale")?);
    rb.set_linear_damping(require_non_negative(ffi.linear_damping, "2D rigidbody linear damping")?);
    rb.set_angular_damping(require_non_negative(
        ffi.angular_damping,
        "2D rigidbody angular damping",
    )?);
    let mass_override = if ffi.has_mass_override != 0 {
        Some(require_positive(ffi.mass_override, "2D rigidbody mass override")?)
    } else {
        None
    };
    rb.set_mass_override(mass_override);
    Ok(rb)
}

pub(super) fn collider_props_to_ffi(p: ColliderProps2D) -> FfiColliderProps2D {
    FfiColliderProps2D {
        collision_membership: p.filter.membership,
        collision_mask: p.filter.mask,
        offset: p.offset,
        density: p.density,
        contact_skin: p.contact_skin,
        is_trigger: p.is_trigger as u8,
    }
}

/// Build a `ColliderProps2D` from FFI, preserving `material` from an existing
/// component (when present) since the FFI struct does not carry material data.
pub(super) fn collider_props_from_ffi(ffi: FfiColliderProps2D, prev: Option<ColliderProps2D>) -> ColliderProps2D {
    ColliderProps2D {
        filter: acacia_ecs::CollisionFilter {
            membership: ffi.collision_membership,
            mask: ffi.collision_mask,
        },
        offset: ffi.offset,
        is_trigger: ffi.is_trigger != 0,
        material: prev.map(|p| p.material).unwrap_or_default(),
        density: ffi.density,
        contact_skin: ffi.contact_skin,
    }
}

pub(super) fn pending_collider_2d_kind(entity: Entity) -> Option<u8> {
    script_commands::overlay_get_value(entity, COLLIDER_2D_KIND_KEY)
}

pub(super) fn defer_collider_2d_kind(entity: Entity, kind: u8) {
    script_commands::overlay_record_value(entity, COLLIDER_2D_KIND_KEY, kind);
}

pub(super) fn encode_vec2_list(vertices: &[Vec2]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(vertices.len() * 2 * std::mem::size_of::<f32>());
    for vertex in vertices {
        bytes.extend_from_slice(&vertex.x.to_ne_bytes());
        bytes.extend_from_slice(&vertex.y.to_ne_bytes());
    }
    bytes
}

pub(super) fn decode_vec2_list(bytes: &[u8]) -> Vec<Vec2> {
    bytes
        .as_chunks::<{ 2 * std::mem::size_of::<f32>() }>()
        .0
        .iter()
        .map(|chunk| {
            let x = f32::from_ne_bytes(chunk[0..4].try_into().unwrap_or([0; 4]));
            let y = f32::from_ne_bytes(chunk[4..8].try_into().unwrap_or([0; 4]));
            Vec2::new(x, y)
        })
        .collect()
}
