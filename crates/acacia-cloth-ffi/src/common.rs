use core::fmt::Display;

use acacia_cloth::Cloth;
use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::checked_write;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec3;

pub(super) const CLOTH_OVERLAY_KEY: &str = "acacia.cloth.data";
const MISSING_CLOTH: &str = "entity has no Cloth component";

pub(super) fn write_cloth<V, E>(
    entity: FfiEntity,
    check: impl FnOnce(&Cloth) -> Result<V, E>,
    apply: impl Fn(&mut Cloth, V) + Send + Sync + 'static,
) -> StatusCode
where
    V: Clone + Send + Sync + 'static,
    E: Display,
{
    checked_write::write_component::<Cloth, V, E>(Entity::from(entity), CLOTH_OVERLAY_KEY, MISSING_CLOTH, check, apply)
}

pub(super) fn write_cloth_infallible<V>(
    entity: FfiEntity,
    value: V,
    apply: impl Fn(&mut Cloth, V) + Send + Sync + 'static,
) -> StatusCode
where
    V: Clone + Send + Sync + 'static,
{
    write_cloth(entity, |_| Ok::<_, &'static str>(value), apply)
}

/// Write what `project` reads of the entity's `Cloth`, as a script sees it, to
/// `out`. A failed read leaves `out` as it was.
pub(super) fn read_cloth<T>(entity: FfiEntity, out: Out<'_, T>, project: impl FnOnce(&Cloth) -> T) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    checked_write::read_component_with(
        Entity::from(entity),
        CLOTH_OVERLAY_KEY,
        MISSING_CLOTH,
        |cloth: &Cloth| {
            out.write(project(cloth));
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
}

/// [`read_cloth`] for a vector, written as its x, y and z to `out`.
pub(super) fn read_cloth_vec3(
    entity: FfiEntity,
    out: [Out<'_, f32>; 3],
    project: impl FnOnce(&Cloth) -> Vec3,
) -> StatusCode {
    for (slot, name) in out.iter().zip(["out_x", "out_y", "out_z"]) {
        if slot.is_null() {
            return report(name, ArgError::Null { len: None });
        }
    }
    checked_write::read_component_with(
        Entity::from(entity),
        CLOTH_OVERLAY_KEY,
        MISSING_CLOTH,
        |cloth: &Cloth| {
            for (slot, value) in out.into_iter().zip(project(cloth).to_array()) {
                slot.write(value);
            }
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
}

pub(super) fn reject_error<E: Display>(error: E) -> StatusCode {
    set_last_error(&error.to_string());
    StatusCode::InvalidArgument
}
