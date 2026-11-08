use acacia_core::Entity;
use acacia_scripting_core::abi::{Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::{with_world, with_world_mut};
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_get_value, overlay_record_value, push_world_command,
};
use acacia_scripting_core::{StatusCode, report, types::FfiEntity};

use super::super::{Terrain2D, TerrainError};
use super::types::invalid;

const OVERLAY: &str = "acacia.terrain.Terrain2D";

pub(super) fn read(entity: FfiEntity) -> Result<Terrain2D, StatusCode> {
    let entity = Entity::from(entity);
    with_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        if is_deferred()
            && let Some(terrain) = overlay_get_value::<Terrain2D>(entity, OVERLAY)
        {
            return Ok(terrain);
        }
        world
            .get_component::<Terrain2D>(entity)
            .map(|terrain| terrain.clone())
            .ok_or_else(|| {
                set_last_error("entity has no Terrain2D");
                StatusCode::ComponentNotFound
            })
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

/// Writes one property of the entity's `Terrain2D` into `out_value`.
pub(super) fn get_property<T>(
    entity: FfiEntity,
    out_value: Out<'_, T>,
    value: impl FnOnce(&Terrain2D) -> T,
) -> StatusCode {
    let out_value = match required(out_value) {
        Ok(out_value) => out_value,
        Err(err) => return report("out_value", err),
    };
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
    let mut terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    if let Err(error) = change(&mut terrain).and_then(|()| terrain.validate()) {
        return invalid(error.to_string());
    }
    let entity = Entity::from(entity);
    if is_deferred() {
        overlay_record_value(entity, OVERLAY, terrain.clone());
        push_world_command(move |world| {
            if let Some(current) = world.get_component_mut::<Terrain2D>(entity) {
                let mut updated = current.clone();
                if change(&mut updated)
                    .and_then(|()| updated.validate())
                    .is_ok()
                {
                    *current = updated;
                }
            }
        });
        StatusCode::Ok
    } else {
        with_world_mut(|world| {
            world.add_component(entity, terrain);
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    }
}
