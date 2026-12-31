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

use crate::error_buffer::{report, set_last_error};
use crate::ffi::access::{read_world, write_world};
use crate::script_commands;
use crate::status::StatusCode;
use crate::types::FfiEntity;
use acacia_ffi_abi::{ArgError, In, Out, required};

/// The FFI form of a component scripts read and write whole through
/// [`get_component`] and [`set_component`].
///
/// The crate that defines the form implements this, so the component's own
/// crate needs no scripting dependency.
pub trait ScriptedComponent: Copy {
    /// The component this is the FFI form of.
    type Component: Component + Clone;
    /// Script overlay key of a deferred write.
    const OVERLAY: &'static str;
    /// The error a script gets for an entity without the component.
    const MISSING: &'static str;
}

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn missing<F: ScriptedComponent>() -> StatusCode {
    set_last_error(F::MISSING);
    StatusCode::ComponentNotFound
}

/// Run `read` on the component a script sees: its own deferred write if it made
/// one this dispatch, the component otherwise.
fn read_component<F: ScriptedComponent, T>(
    entity: Entity,
    read: impl FnOnce(&F::Component) -> T,
) -> Result<T, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        script_commands::overlay_observe_value(entity, F::OVERLAY, |pending: Option<&F::Component>| match pending {
            Some(pending) => Ok(read(pending)),
            None => {
                let component = world.get_component::<F::Component>(entity).ok_or_else(missing::<F>)?;
                Ok(read(&component))
            }
        })
    })
    .unwrap_or_else(|| Err(no_world()))
}

fn write_component<F: ScriptedComponent>(entity: Entity, value: F::Component) -> StatusCode {
    if script_commands::is_deferred() {
        script_commands::overlay_record_value(entity, F::OVERLAY, value.clone());
        script_commands::push_world_command(move |world| {
            if let Some(mut component) = world.get_component_mut::<F::Component>(entity) {
                *component = value;
            }
        });
        return StatusCode::Ok;
    }
    write_world(|world| match world.get_component_mut::<F::Component>(entity) {
        Some(mut component) => {
            *component = value;
            StatusCode::Ok
        }
        None => missing::<F>(),
    })
    .unwrap_or_else(no_world)
}

/// Writes the entity's component to `out_data` in its FFI form `F`.
pub fn get_component<F>(entity: FfiEntity, out_data: Out<'_, F>) -> StatusCode
where
    F: ScriptedComponent + for<'a> From<&'a F::Component>,
{
    if out_data.is_null() {
        return report("out_data", ArgError::Null { len: None });
    }
    match read_component::<F, _>(Entity::from(entity), |component| F::from(component)) {
        Ok(data) => {
            out_data.write(data);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Replaces the entity's component with the one `decode` makes from its FFI
/// form `data`, once `decode` accepts it.
pub fn set_component<F, E>(
    entity: FfiEntity,
    data: In<'_, F>,
    decode: impl FnOnce(F) -> Result<F::Component, E>,
) -> StatusCode
where
    F: ScriptedComponent,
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
    if let Err(status) = read_component::<F, _>(entity, |_| ()) {
        return status;
    }
    write_component::<F>(entity, value)
}
