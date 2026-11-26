use acacia_physics3d::{ColliderProps3D, CombineMode3D, PhysicsMaterial3D};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_commands;

use super::FfiColliderProps;

const COLLIDER_KIND_KEY: &str = "acacia.collider3d.kind";
pub(super) const COLLIDER_PROPS_KEY: &str = "acacia.collider3d.props";
pub(super) const COLLIDER_BOX_KEY: &str = "acacia.collider3d.box";
pub(super) const COLLIDER_SPHERE_KEY: &str = "acacia.collider3d.sphere";
pub(super) const COLLIDER_CAPSULE_KEY: &str = "acacia.collider3d.capsule";
pub(super) const COLLIDER_CYLINDER_KEY: &str = "acacia.collider3d.cylinder";
pub(super) const COLLIDER_CONE_KEY: &str = "acacia.collider3d.cone";

fn combine_mode_to_u8(mode: CombineMode3D) -> u8 {
    match mode {
        CombineMode3D::Average => 0,
        CombineMode3D::Minimum => 1,
        CombineMode3D::Maximum => 2,
        CombineMode3D::Multiply => 3,
    }
}

fn invalid_collider<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn require_finite(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() {
        return invalid_collider(&format!("{name} must be finite"));
    }
    Ok(value)
}

fn require_non_negative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_collider(&format!("{name} must be finite and non-negative"));
    }
    Ok(value)
}

fn require_positive(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_collider(&format!("{name} must be finite and greater than zero"));
    }
    Ok(value)
}

fn u8_to_combine_mode(v: u8) -> Result<CombineMode3D, StatusCode> {
    match v {
        0 => Ok(CombineMode3D::Average),
        1 => Ok(CombineMode3D::Minimum),
        2 => Ok(CombineMode3D::Maximum),
        3 => Ok(CombineMode3D::Multiply),
        _ => invalid_collider("invalid collider material combine mode"),
    }
}

impl From<ColliderProps3D> for FfiColliderProps {
    fn from(props: ColliderProps3D) -> Self {
        FfiColliderProps {
            collision_membership: props.filter.membership,
            collision_mask: props.filter.mask,
            offset: acacia_scripting_core::FfiVec3 {
                x: props.offset.x,
                y: props.offset.y,
                z: props.offset.z,
            },
            friction: props.material.friction,
            restitution: props.material.restitution,
            density: props.density,
            contact_skin: props.contact_skin,
            is_trigger: if props.is_trigger { 1 } else { 0 },
            friction_combine: combine_mode_to_u8(props.material.friction_combine),
            restitution_combine: combine_mode_to_u8(props.material.restitution_combine),
        }
    }
}

pub(super) fn collider_props_from_ffi(
    ffi: FfiColliderProps,
) -> Result<ColliderProps3D, StatusCode> {
    Ok(ColliderProps3D {
        filter: acacia_ecs::CollisionFilter {
            membership: ffi.collision_membership,
            mask: ffi.collision_mask,
        },
        offset: glam::Vec3::new(
            require_finite(ffi.offset.x, "collider offset x")?,
            require_finite(ffi.offset.y, "collider offset y")?,
            require_finite(ffi.offset.z, "collider offset z")?,
        ),
        is_trigger: ffi.is_trigger != 0,
        material: PhysicsMaterial3D {
            friction: require_non_negative(ffi.friction, "collider friction")?,
            restitution: require_non_negative(ffi.restitution, "collider restitution")?,
            friction_combine: u8_to_combine_mode(ffi.friction_combine)?,
            restitution_combine: u8_to_combine_mode(ffi.restitution_combine)?,
        },
        density: require_positive(ffi.density, "collider density")?,
        contact_skin: require_non_negative(ffi.contact_skin, "collider contact skin")?,
    })
}

pub(super) fn pending_collider_kind(entity: acacia_core::Entity) -> Option<u8> {
    script_commands::overlay_get_value(entity, COLLIDER_KIND_KEY)
}

pub(super) fn defer_collider_kind(entity: acacia_core::Entity, kind: u8) {
    script_commands::overlay_record_value(entity, COLLIDER_KIND_KEY, kind);
}
