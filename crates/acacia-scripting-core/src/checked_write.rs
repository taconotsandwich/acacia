//! Shared read-through and deferred `check`/`apply` helpers for domain FFI
//! exports that mutate components or resources.
//!
//! Each write splits into a pure `check` against the state the script sees and
//! an infallible `apply`. On a rejected check, `set_last_error` records the
//! diagnostic, the mapped [`StatusCode`] is returned, and neither the script
//! overlay nor the deferred command queue changes. Inside a deferred dispatch,
//! an accepted write applies immediately to an overlay clone (so later reads
//! and checks in the same dispatch observe it) and enqueues the live mutation
//! through [`script_commands::push_world_command`]. Outside deferred dispatch,
//! the write applies directly in [`write_world`] after `check` succeeds so a
//! rejected write never borrows component or resource storage mutably.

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

/// Read `entity`'s component `C` as a script sees it: the pending overlay
/// value recorded under `overlay_key` during deferred dispatch, or the live
/// component from `World` otherwise.
pub fn read_component<C>(entity: Entity, overlay_key: &'static str, missing: &str) -> Result<C, StatusCode>
where
    C: Component + Clone,
{
    read_world(|world| {
        if !world.is_alive(entity) {
            return Err(dead_entity());
        }
        if script_commands::is_deferred()
            && let Some(pending) = script_commands::overlay_get_value::<C>(entity, overlay_key)
        {
            return Ok(pending);
        }
        world
            .get_component::<C>(entity)
            .map(|component| component.clone())
            .ok_or_else(|| missing_component(missing))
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
        let mut current = match read_component::<C>(entity, overlay_key, missing) {
            Ok(value) => value,
            Err(status) => return status,
        };
        let validated = match check(&current) {
            Ok(validated) => validated,
            Err(error) => return report_check_error(&error, map_error),
        };
        apply(&mut current, validated.clone());
        script_commands::overlay_record_value(entity, overlay_key, current);
        script_commands::push_world_command(move |world| {
            if world.is_alive(entity)
                && let Some(mut component) = world.get_component_mut::<C>(entity)
            {
                apply(&mut component, validated);
            }
        });
        return StatusCode::Ok;
    }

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

/// Read resource `R` as a script sees it: the pending overlay value recorded
/// under `overlay_key` during deferred dispatch, or the live resource from
/// `World` otherwise.
///
/// Resource overlay entries live under [`Entity::PLACEHOLDER`], which is never
/// alive in a world and therefore disjoint from component overlay entries.
pub fn read_resource<R>(overlay_key: &'static str, missing: &str) -> Result<R, StatusCode>
where
    R: Resource + Clone,
{
    read_world(|world| {
        if script_commands::is_deferred()
            && let Some(pending) = script_commands::overlay_get_value::<R>(Entity::PLACEHOLDER, overlay_key)
        {
            return Ok(pending);
        }
        world
            .get_resource::<R>()
            .map(|resource| resource.clone())
            .ok_or_else(|| missing_resource(missing))
    })
    .unwrap_or_else(|| Err(no_world()))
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
        let mut current = match read_resource::<R>(overlay_key, missing) {
            Ok(value) => value,
            Err(status) => return status,
        };
        let validated = match check(&current) {
            Ok(validated) => validated,
            Err(error) => return report_check_error(&error, map_error),
        };
        apply(&mut current, validated.clone());
        script_commands::overlay_record_value(Entity::PLACEHOLDER, overlay_key, current);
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
