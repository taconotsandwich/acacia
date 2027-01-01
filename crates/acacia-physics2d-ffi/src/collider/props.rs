use acacia_core::engine::{ToGlam, ToScript};
use core::convert::Infallible;

use acacia_core::{CombineMode, Entity};
use acacia_ecs::CollisionFilter;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_physics2d::Collider2D;
use acacia_scripting_core::checked_write;
use acacia_scripting_core::ffi::validation::{
    bool_from_u8, invalid_arg, require_finite_vec2, require_non_negative, require_positive,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec2;

use super::{COLLIDER_OVERLAY_KEY, MISSING_COLLIDER};
use crate::ffi_types::FfiColliderProps2D;

/// Every `Collider2D` property but the shape, validated.
#[derive(Clone, Copy)]
struct Props {
    filter: CollisionFilter,
    offset: Vec2,
    friction: f32,
    restitution: f32,
    density: f32,
    contact_skin: f32,
    is_trigger: bool,
    friction_combine: CombineMode,
    restitution_combine: CombineMode,
}

fn combine_mode(value: u8, name: &str) -> Result<CombineMode, StatusCode> {
    acacia_core::engine::combine_mode_from_u8(value)
        .map_or_else(|| invalid_arg(&format!("{name} must be a CombineMode")), Ok)
}

fn props_from_ffi(ffi: &FfiColliderProps2D) -> Result<Props, StatusCode> {
    Ok(Props {
        filter: CollisionFilter {
            membership: ffi.collision_membership,
            mask: ffi.collision_mask,
        },
        offset: require_finite_vec2(ffi.offset.to_glam(), "collider offset")?,
        friction: require_non_negative(ffi.friction, "collider friction")?,
        restitution: require_non_negative(ffi.restitution, "collider restitution")?,
        density: require_positive(ffi.density, "collider density")?,
        contact_skin: require_non_negative(ffi.contact_skin, "collider contact skin")?,
        is_trigger: bool_from_u8(ffi.is_trigger, "collider is_trigger")?,
        friction_combine: combine_mode(ffi.friction_combine, "collider friction combine")?,
        restitution_combine: combine_mode(ffi.restitution_combine, "collider restitution combine")?,
    })
}

fn props_to_ffi(collider: &Collider2D) -> FfiColliderProps2D {
    FfiColliderProps2D {
        collision_membership: collider.filter().membership,
        collision_mask: collider.filter().mask,
        offset: collider.offset().to_script(),
        friction: collider.friction(),
        restitution: collider.restitution(),
        density: collider.density(),
        contact_skin: collider.contact_skin(),
        is_trigger: u8::from(collider.is_trigger()),
        friction_combine: collider.friction_combine() as u8,
        restitution_combine: collider.restitution_combine() as u8,
        pad0: 0,
    }
}

fn apply_props(collider: &mut Collider2D, props: Props) {
    collider.set_filter(props.filter);
    collider.set_offset(props.offset);
    collider.set_friction(props.friction);
    collider.set_restitution(props.restitution);
    collider.set_density(props.density);
    collider.set_contact_skin(props.contact_skin);
    collider.set_is_trigger(props.is_trigger);
    collider.set_friction_combine(props.friction_combine);
    collider.set_restitution_combine(props.restitution_combine);
}

/// Copy every property of the entity's `Collider2D` but its shape into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collider2d_get_props(entity: FfiEntity, out: Out<'_, FfiColliderProps2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let props = checked_write::read_component_with(
            Entity::from(entity),
            COLLIDER_OVERLAY_KEY,
            MISSING_COLLIDER,
            |collider: &Collider2D| props_to_ffi(collider),
        );
        match props {
            Ok(props) => {
                out.write(props);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Overwrite every property of the entity's `Collider2D` but its shape.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collider2d_set_props(entity: FfiEntity, data: In<'_, FfiColliderProps2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        let props = match props_from_ffi(data) {
            Ok(props) => props,
            Err(status) => return status,
        };
        checked_write::write_component(
            Entity::from(entity),
            COLLIDER_OVERLAY_KEY,
            MISSING_COLLIDER,
            |_: &Collider2D| Ok::<_, Infallible>(props),
            apply_props,
        )
    })
}
