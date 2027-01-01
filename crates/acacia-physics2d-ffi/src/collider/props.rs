use core::convert::Infallible;

use acacia_core::{CombineMode, Entity};
use acacia_ecs::CollisionFilter;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_physics_core::ColliderError;
use acacia_physics_core::engine::copy_collider_surface;
use acacia_physics2d::Collider2D;
use acacia_scripting_core::checked_write;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::validation::{bool_from_u8, invalid_arg};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::{COLLIDER_OVERLAY_KEY, MISSING_COLLIDER};
use crate::ffi_types::FfiColliderProps2D;

fn combine_mode(value: u8, name: &str) -> Result<CombineMode, StatusCode> {
    acacia_core::engine::combine_mode_from_u8(value)
        .map_or_else(|| invalid_arg(&format!("{name} must be a CombineMode")), Ok)
}

fn refused(error: ColliderError) -> StatusCode {
    set_last_error(&error.to_string());
    StatusCode::InvalidArgument
}

/// A collider with every property of `ffi`, validated, on the default shape.
fn props_from_ffi(ffi: &FfiColliderProps2D) -> Result<Collider2D, StatusCode> {
    Collider2D::default()
        .with_filter(CollisionFilter::new(ffi.collision_membership, ffi.collision_mask))
        .with_is_trigger(bool_from_u8(ffi.is_trigger, "collider is_trigger")?)
        .with_friction_combine(combine_mode(ffi.friction_combine, "collider friction combine")?)
        .with_restitution_combine(combine_mode(ffi.restitution_combine, "collider restitution combine")?)
        .with_offset(ffi.offset)
        .and_then(|collider| collider.with_friction(ffi.friction))
        .and_then(|collider| collider.with_restitution(ffi.restitution))
        .and_then(|collider| collider.with_density(ffi.density))
        .and_then(|collider| collider.with_contact_skin(ffi.contact_skin))
        .map_err(refused)
}

fn props_to_ffi(collider: &Collider2D) -> FfiColliderProps2D {
    FfiColliderProps2D {
        collision_membership: collider.filter().membership.value(),
        collision_mask: collider.filter().mask.value(),
        offset: collider.offset(),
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
            |collider: &mut Collider2D, props: Collider2D| copy_collider_surface(collider, &props),
        )
    })
}
