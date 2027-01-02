//! Shared read-through and deferred `check`/`apply` helpers for domain FFI
//! exports that mutate components or resources.
//!
//! Each write splits into a pure `check` against the state the script sees and
//! an infallible `apply`. On a rejected check, `set_last_error` records the
//! diagnostic, the mapped [`StatusCode`] is returned, and neither the script
//! overlay nor the deferred command queue changes. Inside a deferred dispatch,
//! an accepted write applies immediately to an overlay value (so later reads
//! and checks in the same dispatch observe it), a clone of the component that
//! the first write makes and later ones change in place, and enqueues the live
//! mutation through [`script_commands::push_world_command`]. Outside deferred dispatch,
//! the write applies directly in [`write_world`] after `check` succeeds so a
//! rejected write never borrows component or resource storage mutably.

use acacia_core::engine::EntityBits;
use core::fmt::Display;

use acacia_core::Entity;
use acacia_ecs::{Component, Resource};

use crate::error_buffer::set_last_error;
use crate::ffi::access::{read_world, write_world};
use crate::script_commands;
use crate::status::StatusCode;

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn dead_entity() -> StatusCode {
    set_last_error("entity is not alive");
    StatusCode::EntityDead
}

fn missing_component(missing: &str) -> StatusCode {
    set_last_error(missing);
    StatusCode::ComponentNotFound
}

fn missing_resource(missing: &str) -> StatusCode {
    set_last_error(missing);
    StatusCode::InternalError
}

fn report_check_error<E: Display>(error: &E, map_error: impl FnOnce(&E) -> StatusCode) -> StatusCode {
    set_last_error(&error.to_string());
    map_error(error)
}

/// Run `read` on `entity`'s component `C` as a script sees it: the pending
/// overlay value recorded under `overlay_key` during deferred dispatch, or the
/// live component from `World` otherwise. `read` must not write an overlay.
pub fn read_component_with<C, T>(
    entity: Entity,
    overlay_key: &'static str,
    missing: &str,
    read: impl FnOnce(&C) -> T,
) -> Result<T, StatusCode>
where
    C: Component,
{
    read_component_noted(entity, overlay_key, missing, || None, read)
}

/// [`read_component_with`] for a domain whose deferred writes go through
/// [`write_component_noted`]: during deferred dispatch, what `noted` finds in
/// the domain's own record comes before the component.
pub fn read_component_noted<C, T, F>(
    entity: Entity,
    overlay_key: &'static str,
    missing: &str,
    noted: impl FnOnce() -> Option<T>,
    read: F,
) -> Result<T, StatusCode>
where
    C: Component,
    F: FnOnce(&C) -> T,
{
    read_world(|world| {
        if !world.is_alive(entity) {
            return Err(dead_entity());
        }
        let live = |read: F| {
            let component = world
                .get_component::<C>(entity)
                .ok_or_else(|| missing_component(missing))?;
            Ok(read(&component))
        };
        if !script_commands::is_deferred() {
            return live(read);
        }
        if let Some(value) = noted() {
            return Ok(value);
        }
        script_commands::overlay_observe_value(entity, overlay_key, |pending| match pending {
            Some(pending) => Ok(read(pending)),
            None => live(read),
        })
    })
    .unwrap_or_else(|| Err(no_world()))
}

/// Show the rest of a deferred dispatch a write to `entity`'s component `C`:
/// `apply` changes the overlay value under `overlay_key`, which starts as a copy
/// of the live component. The caller queues the live write itself. `apply` must
/// not touch an overlay.
pub fn write_component_overlay<C, T>(
    entity: Entity,
    overlay_key: &'static str,
    missing: &str,
    apply: impl FnOnce(&mut C) -> T,
) -> Result<T, StatusCode>
where
    C: Component + Clone,
{
    read_world(|world| {
        if !world.is_alive(entity) {
            return Err(dead_entity());
        }
        if script_commands::overlay_read_value(entity, overlay_key, |_: &C| ()).is_none() {
            let Some(component) = world.get_component::<C>(entity) else {
                return Err(missing_component(missing));
            };
            script_commands::overlay_record_value(entity, overlay_key, component.clone());
        }
        script_commands::overlay_change_value(entity, overlay_key, apply).ok_or_else(|| missing_component(missing))
    })
    .unwrap_or_else(|| Err(no_world()))
}

/// Validate and apply a write to `entity`'s component `C`, mapping any check
/// error to [`StatusCode::InvalidArgument`].
pub fn write_component<C, V, E>(
    entity: Entity,
    overlay_key: &'static str,
    missing: &str,
    check: impl FnOnce(&C) -> Result<V, E>,
    apply: impl Fn(&mut C, V) + Send + Sync + 'static,
) -> StatusCode
where
    C: Component + Clone,
    V: Clone + Send + Sync + 'static,
    E: Display,
{
    write_component_with_status(entity, overlay_key, missing, check, apply, |_| {
        StatusCode::InvalidArgument
    })
}

/// Validate and apply a write to `entity`'s component `C` using `map_error` to
/// choose the [`StatusCode`] when `check` fails.
pub fn write_component_with_status<C, V, E>(
    entity: Entity,
    overlay_key: &'static str,
    missing: &str,
    check: impl FnOnce(&C) -> Result<V, E>,
    apply: impl Fn(&mut C, V) + Send + Sync + 'static,
    map_error: impl FnOnce(&E) -> StatusCode,
) -> StatusCode
where
    C: Component + Clone,
    V: Clone + Send + Sync + 'static,
    E: Display,
{
    if script_commands::is_deferred() {
        let validated = match read_component_with(entity, overlay_key, missing, check) {
            Ok(Ok(validated)) => validated,
            Ok(Err(error)) => return report_check_error(&error, map_error),
            Err(status) => return status,
        };
        let shown = validated.clone();
        if let Err(status) = write_component_overlay(entity, overlay_key, missing, |component| apply(component, shown))
        {
            return status;
        }
        queue_component_write(entity, apply, validated);
        return StatusCode::Ok;
    }

    write_live_component(entity, missing, check, apply, map_error)
}

/// Validate and apply a write to `entity`'s component `C` for a domain that
/// keeps a smaller record of its deferred writes than a copy of `C`. A deferred
/// write leaves the overlay under `overlay_key` as it is and hands the accepted
/// value to `note`; the domain's reads consult what `note` recorded.
pub fn write_component_noted<C, V, E>(
    entity: Entity,
    overlay_key: &'static str,
    missing: &str,
    check: impl FnOnce(&C) -> Result<V, E>,
    apply: impl Fn(&mut C, V) + Send + Sync + 'static,
    note: impl FnOnce(&V),
) -> StatusCode
where
    C: Component,
    V: Send + Sync + 'static,
    E: Display,
{
    let map_error = |_: &E| StatusCode::InvalidArgument;
    if !script_commands::is_deferred() {
        return write_live_component(entity, missing, check, apply, map_error);
    }
    match read_component_with(entity, overlay_key, missing, check) {
        Ok(Ok(validated)) => {
            note(&validated);
            queue_component_write(entity, apply, validated);
            StatusCode::Ok
        }
        Ok(Err(error)) => report_check_error(&error, map_error),
        Err(status) => status,
    }
}

fn queue_component_write<C: Component, V: Send + Sync + 'static>(
    entity: Entity,
    apply: impl Fn(&mut C, V) + Send + Sync + 'static,
    validated: V,
) {
    script_commands::push_world_command(move |world| {
        if world.is_alive(entity)
            && let Some(mut component) = world.get_component_mut::<C>(entity)
        {
            apply(&mut component, validated);
        }
    });
}

fn write_live_component<C: Component, V, E: Display>(
    entity: Entity,
    missing: &str,
    check: impl FnOnce(&C) -> Result<V, E>,
    apply: impl Fn(&mut C, V),
    map_error: impl FnOnce(&E) -> StatusCode,
) -> StatusCode {
    write_world(|world| {
        if !world.is_alive(entity) {
            return dead_entity();
        }
        let validated = {
            let Some(component) = world.get_component::<C>(entity) else {
                return missing_component(missing);
            };
            match check(&component) {
                Ok(validated) => validated,
                Err(error) => return report_check_error(&error, map_error),
            }
        };
        let Some(mut component) = world.get_component_mut::<C>(entity) else {
            return missing_component(missing);
        };
        apply(&mut component, validated);
        StatusCode::Ok
    })
    .unwrap_or_else(no_world)
}

/// Run `read` on resource `R` as a script sees it: the pending overlay value
/// recorded under `overlay_key` during deferred dispatch, or the live resource
/// from `World` otherwise. `read` must not write an overlay.
///
/// Resource overlay entries live under [`Entity::PLACEHOLDER`], which is never
/// alive in a world and therefore disjoint from component overlay entries.
pub fn read_resource_with<R, T>(
    overlay_key: &'static str,
    missing: &str,
    read: impl FnOnce(&R) -> T,
) -> Result<T, StatusCode>
where
    R: Resource,
{
    read_world(|world| {
        let observe = |pending: Option<&R>| match pending {
            Some(pending) => Ok(read(pending)),
            None => {
                let resource = world.get_resource::<R>().ok_or_else(|| missing_resource(missing))?;
                Ok(read(&resource))
            }
        };
        if script_commands::is_deferred() {
            script_commands::overlay_observe_value(Entity::PLACEHOLDER, overlay_key, observe)
        } else {
            observe(None)
        }
    })
    .unwrap_or_else(|| Err(no_world()))
}

/// Show the rest of a deferred dispatch a write to resource `R`, in the one copy
/// of it that the dispatch's first write makes.
fn write_resource_overlay<R: Resource + Clone>(
    overlay_key: &'static str,
    missing: &str,
    apply: impl FnOnce(&mut R),
) -> Result<(), StatusCode> {
    if script_commands::overlay_read_value(Entity::PLACEHOLDER, overlay_key, |_: &R| ()).is_none() {
        let resource = read_resource_with(overlay_key, missing, R::clone)?;
        script_commands::overlay_record_value(Entity::PLACEHOLDER, overlay_key, resource);
    }
    script_commands::overlay_change_value(Entity::PLACEHOLDER, overlay_key, apply)
        .ok_or_else(|| missing_resource(missing))
}

/// Validate and apply a write to resource `R`, mapping any check error to
/// [`StatusCode::InvalidArgument`].
pub fn write_resource<R, V, E>(
    overlay_key: &'static str,
    missing: &str,
    check: impl FnOnce(&R) -> Result<V, E>,
    apply: impl Fn(&mut R, V) + Send + Sync + 'static,
) -> StatusCode
where
    R: Resource + Clone,
    V: Clone + Send + Sync + 'static,
    E: Display,
{
    write_resource_with_status(overlay_key, missing, check, apply, |_| StatusCode::InvalidArgument)
}

/// Validate and apply a write to resource `R` using `map_error` to choose the
/// [`StatusCode`] when `check` fails.
pub fn write_resource_with_status<R, V, E>(
    overlay_key: &'static str,
    missing: &str,
    check: impl FnOnce(&R) -> Result<V, E>,
    apply: impl Fn(&mut R, V) + Send + Sync + 'static,
    map_error: impl FnOnce(&E) -> StatusCode,
) -> StatusCode
where
    R: Resource + Clone,
    V: Clone + Send + Sync + 'static,
    E: Display,
{
    if script_commands::is_deferred() {
        let validated = match read_resource_with(overlay_key, missing, check) {
            Ok(Ok(validated)) => validated,
            Ok(Err(error)) => return report_check_error(&error, map_error),
            Err(status) => return status,
        };
        let shown = validated.clone();
        if let Err(status) = write_resource_overlay(overlay_key, missing, |resource| apply(resource, shown)) {
            return status;
        }
        script_commands::push_world_command(move |world| {
            if let Some(mut resource) = world.get_resource_mut::<R>() {
                apply(&mut resource, validated);
            }
        });
        return StatusCode::Ok;
    }

    write_world(|world| {
        let validated = {
            let Some(resource) = world.get_resource::<R>() else {
                return missing_resource(missing);
            };
            match check(&resource) {
                Ok(validated) => validated,
                Err(error) => return report_check_error(&error, map_error),
            }
        };
        let Some(mut resource) = world.get_resource_mut::<R>() else {
            return missing_resource(missing);
        };
        apply(&mut resource, validated);
        StatusCode::Ok
    })
    .unwrap_or_else(no_world)
}

#[cfg(test)]
#[path = "tests/checked_write.rs"]
mod tests;
