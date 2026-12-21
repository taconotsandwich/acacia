use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::{StatusCode, report, types::FfiEntity};
use acacia_terrain::engine::terrain2d::{apply_terrain_2d, check_terrain_2d};
use acacia_terrain::terrain2d::{Terrain2D, TerrainError};

const OVERLAY: &str = "acacia.terrain.Terrain2D";
const MISSING: &str = "entity has no Terrain2D";

pub(super) fn read(entity: FfiEntity) -> Result<Terrain2D, StatusCode> {
    read_component::<Terrain2D>(Entity::from(entity), OVERLAY, MISSING)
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
    match read(entity) {
        Ok(terrain) => {
            out_value.write(value(&terrain));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

pub(super) fn mutate(
    entity: FfiEntity,
    change: impl Fn(&mut Terrain2D) -> Result<(), TerrainError> + Send + Sync + 'static,
) -> StatusCode {
    let change = std::sync::Arc::new(change);
    let check_change = std::sync::Arc::clone(&change);
    write_component(
        Entity::from(entity),
        OVERLAY,
        MISSING,
        move |current| check_terrain_2d(current, &*check_change).map(|_| ()),
        move |target, ()| {
            if let Ok(updated) = check_terrain_2d(target, &*change) {
                apply_terrain_2d(target, updated);
            }
        },
    )
}
