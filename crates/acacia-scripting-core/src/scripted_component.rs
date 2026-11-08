//! Whole-component script access for domain FFI exports.
//!
//! A script reads and writes such a component whole, as one plain FFI struct:
//! the fields are tuned together and only mean something together. A write is
//! decoded and validated before it touches the world, so a rejected call
//! leaves the component exactly as it was. Inside a deferred script dispatch
//! the write is queued for the end of the dispatch and recorded in the script
//! overlay, so the script reads back what it wrote.

use core::fmt::Display;

use acacia_core::Entity;
use acacia_ecs::Component;

use crate::abi::{In, Out, required};
use crate::error_buffer::{report, set_last_error};
use crate::ffi::access::{read_world, write_world};
use crate::script_commands;
use crate::status::StatusCode;
use crate::types::FfiEntity;

/// A component scripts read and write whole through [`get_component`] and
/// [`set_component`].
pub trait ScriptedComponent: Component + Clone {
    /// Script overlay key of a deferred write.
    const OVERLAY: &'static str;
    /// The error a script gets for an entity without the component.
    const MISSING: &'static str;
}

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn missing<C: ScriptedComponent>() -> StatusCode {
    set_last_error(C::MISSING);
    StatusCode::ComponentNotFound
}

/// The component a script sees: its own deferred write if it made one this
/// dispatch, the component otherwise.
fn read_component<C: ScriptedComponent>(entity: Entity) -> Result<C, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        if let Some(pending) = script_commands::overlay_get_value::<C>(entity, C::OVERLAY) {
            return Ok(pending);
        }
        world
            .get_component::<C>(entity)
            .map(|component| component.clone())
            .ok_or_else(missing::<C>)
    })
    .unwrap_or_else(|| Err(no_world()))
}

fn write_component<C: ScriptedComponent>(entity: Entity, value: C) -> StatusCode {
    if script_commands::is_deferred() {
        script_commands::overlay_record_value(entity, C::OVERLAY, value.clone());
        script_commands::push_world_command(move |world| {
            if let Some(component) = world.get_component_mut::<C>(entity) {
                *component = value;
            }
        });
        return StatusCode::Ok;
    }
    write_world(|world| match world.get_component_mut::<C>(entity) {
        Some(component) => {
            *component = value;
            StatusCode::Ok
        }
        None => missing::<C>(),
    })
    .unwrap_or_else(no_world)
}

/// Writes the entity's `C` to `out_data` in its FFI form `F`.
pub fn get_component<C, F>(entity: FfiEntity, out_data: Out<'_, F>) -> StatusCode
where
    C: ScriptedComponent,
    F: for<'a> From<&'a C>,
{
    let out_data = match required(out_data) {
        Ok(out) => out,
        Err(err) => return report("out_data", err),
    };
    match read_component::<C>(Entity::from(entity)) {
        Ok(component) => {
            out_data.write(F::from(&component));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Replaces the entity's `C` with the one `decode` makes from `data`, once
/// `decode` accepts it.
pub fn set_component<C, F, E>(
    entity: FfiEntity,
    data: In<'_, F>,
    decode: impl FnOnce(F) -> Result<C, E>,
) -> StatusCode
where
    C: ScriptedComponent,
    F: Copy,
    E: Display,
{
    let data = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };
    let value = match decode(data) {
        Ok(value) => value,
        Err(invalid) => {
            set_last_error(&invalid.to_string());
            return StatusCode::InvalidArgument;
        }
    };
    let entity = Entity::from(entity);
    if let Err(status) = read_component::<C>(entity) {
        return status;
    }
    write_component(entity, value)
}
