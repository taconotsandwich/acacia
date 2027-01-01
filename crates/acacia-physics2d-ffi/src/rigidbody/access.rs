//! What every rigidbody export shares: the check that the entity has a
//! `Rigidbody2D`, and reads and writes of its body the way a script sees them.

use acacia_core::{Entity, Vector2};
use acacia_ecs::{Resource, World};
use acacia_ffi_abi::{In, required};
use acacia_physics2d::resources::{PhysicsWorld2D, PhysicsWorlds2D};
use acacia_physics2d::{Rigidbody2D, WorldId2D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{with_world_status, write_world_status};
use acacia_scripting_core::ffi::validation::require_finite_vec2;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_read_value, overlay_update_value, push_world_command,
};
use acacia_scripting_core::{FfiVec2, StatusCode, checked_write, report};

pub(super) const RIGIDBODY_OVERLAY_KEY: &str = "acacia.rigidbody2d.component";
pub(super) const MISSING_RIGIDBODY: &str = "entity has no Rigidbody2D";
const BODY_OVERLAY_KEY: &str = "acacia.rigidbody2d.body";
const MISSING_PHYSICS_WORLDS: &str = "PhysicsWorlds2D resource not found";

/// The body state this script wrote during a deferred dispatch.
#[derive(Default)]
pub(super) struct WrittenBody {
    pub(super) linear_velocity: Option<Vector2>,
    pub(super) angular_velocity: Option<f32>,
}

/// Run `read` on the entity's `Rigidbody2D` as the script sees it.
pub(super) fn read_rigidbody<T>(entity: Entity, read: impl FnOnce(&Rigidbody2D) -> T) -> Result<T, StatusCode> {
    checked_write::read_component_with(entity, RIGIDBODY_OVERLAY_KEY, MISSING_RIGIDBODY, read)
}

/// The physics world the entity's body lives in. It follows the component in
/// the world, not the script's pending write of it: a queued write finds the
/// body where the writes queued before it put it.
fn live_world_id(world: &World, entity: Entity) -> Option<WorldId2D> {
    world
        .get_component::<Rigidbody2D>(entity)
        .map(|rigidbody| WorldId2D(rigidbody.world_id()))
}

/// Read body state of an entity with a `Rigidbody2D`: what the script `written`
/// in this dispatch, else what its physics world holds. `None` means nothing is
/// known of it, which is so before the body is built.
pub(super) fn read_body<T>(
    entity: Entity,
    written: impl FnOnce(&WrittenBody) -> Option<T>,
    live: impl FnOnce(&PhysicsWorld2D) -> Option<T>,
) -> Result<Option<T>, StatusCode> {
    read_rigidbody(entity, |_| ())?;
    if is_deferred()
        && let Some(Some(value)) = overlay_read_value(entity, BODY_OVERLAY_KEY, written)
    {
        return Ok(Some(value));
    }
    with_world_status(|world| match world.get_resource::<PhysicsWorlds2D>() {
        Some(worlds) => Ok(live_world_id(world, entity)
            .and_then(|id| worlds.get(id))
            .and_then(live)),
        None => Err(missing_resource(MISSING_PHYSICS_WORLDS)),
    })
}

/// Change the body of an entity with a `Rigidbody2D`, and `record` the change
/// for the script's own reads while the write is deferred. `apply` gets the
/// registry and the world the body lives in.
pub(super) fn write_body(
    entity: Entity,
    record: impl FnOnce(&mut WrittenBody),
    apply: impl FnOnce(&mut PhysicsWorlds2D, WorldId2D) + Send + Sync + 'static,
) -> StatusCode {
    let status = write_resource(entity, MISSING_PHYSICS_WORLDS, apply);
    if status == StatusCode::Ok && is_deferred() {
        overlay_update_value(entity, BODY_OVERLAY_KEY, record);
    }
    status
}

/// Change a physics resource on behalf of an entity with a `Rigidbody2D`.
pub(super) fn write_resource<R: Resource>(
    entity: Entity,
    missing: &'static str,
    apply: impl FnOnce(&mut R, WorldId2D) + Send + Sync + 'static,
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
        if let Some(id) = live_world_id(world, entity)
            && let Some(mut resource) = world.get_resource_mut::<R>()
        {
            apply(&mut resource, id);
        }
    })
}

/// Take the entity's body out of world `from`, so the next sync builds it in
/// world `to` from the component. Velocities set before the body was built go
/// with it.
pub(super) fn rebuild_body(entity: Entity, from: WorldId2D, to: WorldId2D) -> StatusCode {
    write_or_defer(move |world| {
        let Some(mut worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
            return;
        };
        let Some(physics) = worlds.get_mut(from) else {
            return;
        };
        if physics.has_body(entity) {
            physics.remove_body(entity);
        }
        if from == to {
            return;
        }
        let linear = physics.linear_velocity(entity);
        let angular = physics.angular_velocity(entity);
        if let Some(velocity) = linear {
            worlds.get_or_default(to).set_linear_velocity(entity, velocity);
        }
        if let Some(velocity) = angular {
            worlds.get_or_default(to).set_angular_velocity(entity, velocity);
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
pub(super) fn finite_vec2(value: In<'_, FfiVec2>, parameter: &'static str, name: &str) -> Result<Vector2, StatusCode> {
    match required(value) {
        Ok(value) => require_finite_vec2(Vector2::from(*value), name),
        Err(err) => Err(report(parameter, err)),
    }
}
