//! What every rigidbody export shares: the check that the entity has a
//! `Rigidbody3D`, and reads and writes of its body the way a script sees them.

use acacia_core::{Entity, Vector3};
use acacia_ecs::{Resource, World};
use acacia_ffi_abi::{In, required};
use acacia_physics3d::{PhysicsWorld3D, Rigidbody3D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{with_world_status, write_world_status};
use acacia_scripting_core::ffi::validation::require_finite_vec3;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_read_value, overlay_update_value, push_world_command,
};
use acacia_scripting_core::{FfiVec3, StatusCode, checked_write, report};

pub(super) const RIGIDBODY_OVERLAY_KEY: &str = "acacia.rigidbody3d.component";
pub(super) const MISSING_RIGIDBODY: &str = "entity has no Rigidbody3D";
const BODY_OVERLAY_KEY: &str = "acacia.rigidbody3d.body";
const MISSING_PHYSICS_WORLD: &str = "PhysicsWorld3D resource not found";

/// The body state this script wrote during a deferred dispatch.
#[derive(Default)]
pub(super) struct WrittenBody {
    pub(super) linear_velocity: Option<Vector3>,
    pub(super) angular_velocity: Option<Vector3>,
    pub(super) asleep: Option<bool>,
}

/// Run `read` on the entity's `Rigidbody3D` as the script sees it.
pub(super) fn read_rigidbody<T>(entity: Entity, read: impl FnOnce(&Rigidbody3D) -> T) -> Result<T, StatusCode> {
    checked_write::read_component_with(entity, RIGIDBODY_OVERLAY_KEY, MISSING_RIGIDBODY, read)
}

/// Read body state of an entity with a `Rigidbody3D`: what the script `written`
/// in this dispatch, else what the physics world holds. `None` means nothing is
/// known of it, which is so before the body is built.
pub(super) fn read_body<T>(
    entity: Entity,
    written: impl FnOnce(&WrittenBody) -> Option<T>,
    live: impl FnOnce(&PhysicsWorld3D) -> Option<T>,
) -> Result<Option<T>, StatusCode> {
    read_rigidbody(entity, |_| ())?;
    if is_deferred()
        && let Some(Some(value)) = overlay_read_value(entity, BODY_OVERLAY_KEY, written)
    {
        return Ok(Some(value));
    }
    with_world_status(|world| match world.get_resource::<PhysicsWorld3D>() {
        Some(physics) => Ok(live(&physics)),
        None => Err(missing_resource(MISSING_PHYSICS_WORLD)),
    })
}

/// Change the body of an entity with a `Rigidbody3D`, and `record` the change
/// for the script's own reads while the write is deferred.
pub(super) fn write_body(
    entity: Entity,
    record: impl FnOnce(&mut WrittenBody),
    apply: impl FnOnce(&mut PhysicsWorld3D) + Send + Sync + 'static,
) -> StatusCode {
    let status = write_resource(entity, MISSING_PHYSICS_WORLD, apply);
    if status == StatusCode::Ok && is_deferred() {
        overlay_update_value(entity, BODY_OVERLAY_KEY, record);
    }
    status
}

/// Change a physics resource on behalf of an entity with a `Rigidbody3D`.
pub(super) fn write_resource<R: Resource>(
    entity: Entity,
    missing: &'static str,
    apply: impl FnOnce(&mut R) + Send + Sync + 'static,
) -> StatusCode {
    let writable = read_rigidbody(entity, |_| ()).and_then(|()| {
        with_world_status(|world| match world.get_resource::<R>() {
            Some(_) => Ok(()),
            None => Err(missing_resource(missing)),
        })
    });
    if let Err(status) = writable {
        return status;
    }
    write_or_defer(move |world| {
        if world.get_component::<Rigidbody3D>(entity).is_some()
            && let Some(mut resource) = world.get_resource_mut::<R>()
        {
            apply(&mut resource);
        }
    })
}

/// Take the entity's body out of the physics world, so the next sync builds it
/// from the component.
pub(super) fn rebuild_body(entity: Entity) -> StatusCode {
    write_or_defer(move |world| {
        if let Some(mut physics) = world.get_resource_mut::<PhysicsWorld3D>()
            && physics.has_body(entity)
        {
            physics.remove_body(entity);
        }
    })
}

fn write_or_defer(write: impl FnOnce(&mut World) + Send + Sync + 'static) -> StatusCode {
    if is_deferred() {
        push_world_command(write);
        return StatusCode::Ok;
    }
    match write_world_status(|world| {
        write(world);
        Ok(())
    }) {
        Ok(()) => StatusCode::Ok,
        Err(status) => status,
    }
}

fn missing_resource(missing: &str) -> StatusCode {
    set_last_error(missing);
    StatusCode::InternalError
}

/// The vector a script passed as `parameter`, which errors call `name`.
pub(super) fn finite_vec3(value: In<'_, FfiVec3>, parameter: &'static str, name: &str) -> Result<Vector3, StatusCode> {
    match required(value) {
        Ok(value) => require_finite_vec3(Vector3::from(*value), name),
        Err(err) => Err(report(parameter, err)),
    }
}
