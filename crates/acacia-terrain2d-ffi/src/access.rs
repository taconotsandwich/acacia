use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::checked_write::{read_component_with, write_component_with_status};
use acacia_scripting_core::{StatusCode, report, types::FfiEntity};
use acacia_terrain2d::engine::{apply_terrain_2d, check_terrain_2d};
use acacia_terrain2d::{Terrain2D, Terrain2DError};

use crate::errors::status;

const OVERLAY: &str = "acacia.terrain.Terrain2D";
const MISSING: &str = "entity has no Terrain2D";

/// Run `read` on the entity's `Terrain2D` as a script sees it.
pub(super) fn read_terrain<T>(entity: FfiEntity, read: impl FnOnce(&Terrain2D) -> T) -> Result<T, StatusCode> {
    read_component_with(Entity::from(entity), OVERLAY, MISSING, read)
}

/// Writes one property of the entity's `Terrain2D` into `out_value`.
pub(super) fn get_property<T>(
    entity: FfiEntity,
    out_value: Out<'_, T>,
    value: impl FnOnce(&Terrain2D) -> T,
) -> StatusCode {
    if out_value.is_null() {
        return report("out_value", ArgError::Null { len: None });
    }
    match read_terrain(entity, value) {
        Ok(value) => {
            out_value.write(value);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

pub(super) fn mutate(
    entity: FfiEntity,
    change: impl Fn(&mut Terrain2D) -> Result<(), Terrain2DError> + Send + Sync + 'static,
) -> StatusCode {
    let change = std::sync::Arc::new(change);
    let check_change = std::sync::Arc::clone(&change);
    write_component_with_status(
        Entity::from(entity),
        OVERLAY,
        MISSING,
        move |current| check_terrain_2d(current, &*check_change).map(|_| ()),
        move |target, ()| {
            if let Ok(updated) = check_terrain_2d(target, &*change) {
                apply_terrain_2d(target, updated);
            }
        },
        status,
    )
}
