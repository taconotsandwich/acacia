use acacia_core::CombineMode;
use acacia_physics_core::PhysicsMaterial;
use acacia_physics3d::ColliderProps3D;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::validation::{
    invalid_arg, require_finite_vec3, require_non_negative, require_positive,
};
use acacia_scripting_core::script_commands;

use crate::ffi_types::FfiColliderProps;

const COLLIDER_KIND_KEY: &str = "acacia.collider3d.kind";
pub(super) const COLLIDER_PROPS_KEY: &str = "acacia.collider3d.props";
pub(super) const COLLIDER_BOX_KEY: &str = "acacia.collider3d.box";
pub(super) const COLLIDER_SPHERE_KEY: &str = "acacia.collider3d.sphere";
pub(super) const COLLIDER_CAPSULE_KEY: &str = "acacia.collider3d.capsule";
pub(super) const COLLIDER_CYLINDER_KEY: &str = "acacia.collider3d.cylinder";
pub(super) const COLLIDER_CONE_KEY: &str = "acacia.collider3d.cone";

fn u8_to_combine_mode(v: u8) -> Result<CombineMode, StatusCode> {
    acacia_core::engine::combine_mode_from_u8(v)
        .map_or_else(|| invalid_arg("invalid collider material combine mode"), Ok)
}

impl From<ColliderProps3D> for FfiColliderProps {
    fn from(props: ColliderProps3D) -> Self {
        FfiColliderProps {
            collision_membership: props.filter.membership,
            collision_mask: props.filter.mask,
            offset: props.offset,
            friction: props.material.friction,
            restitution: props.material.restitution,
            density: props.density,
            contact_skin: props.contact_skin,
            is_trigger: u8::from(props.is_trigger),
            friction_combine: props.material.friction_combine as u8,
            restitution_combine: props.material.restitution_combine as u8,
        }
    }
}

pub(super) fn collider_props_from_ffi(ffi: FfiColliderProps) -> Result<ColliderProps3D, StatusCode> {
    Ok(ColliderProps3D {
        filter: acacia_ecs::CollisionFilter {
            membership: ffi.collision_membership,
            mask: ffi.collision_mask,
        },
        offset: require_finite_vec3(ffi.offset, "collider offset")?,
        is_trigger: ffi.is_trigger != 0,
        material: PhysicsMaterial {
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
