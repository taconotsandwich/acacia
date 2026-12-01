//! The `Rigidbody2D` entry points: whole-component get/set, linear and angular
//! velocity, force / impulse / torque application, and wake-up.
//!
//! During script dispatch the engine defers world mutations to a command buffer
//! flushed at the phase boundary, so the world stays immutable mid-phase; a
//! per-script read-through overlay gives read-your-writes. This mirrors the 3D
//! `acacia_rigidbody3d_*` surface exactly.

use acacia_core::Entity;
use acacia_physics_core::ForceMode;
use acacia_physics2d::resources::{PhysicsWorld2D, PhysicsWorlds2D};
use acacia_physics2d::{Rigidbody2D, WorldId2D};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::validation::invalid_arg;

use super::types::{FORCE_MODE_2D_FORCE, FORCE_MODE_2D_IMPULSE};

pub(super) fn force_mode_from_ffi(mode: u8) -> Result<ForceMode, StatusCode> {
    match mode {
        FORCE_MODE_2D_FORCE => Ok(ForceMode::Force),
        FORCE_MODE_2D_IMPULSE => Ok(ForceMode::Impulse),
        _ => invalid_arg("invalid ForceMode"),
    }
}

/// Resolve the `WorldId2D` the entity's body lives in, reading the *live*
/// `Rigidbody2D` component (mirrors the immediate path's `entity_world_id` and
/// the 3D rigidbody FFI).
pub(super) fn entity_world_id(world: &acacia_ecs::World, entity: Entity) -> WorldId2D {
    world
        .get_component::<Rigidbody2D>(entity)
        .map(|rb| rb.world)
        .unwrap_or_default()
}

/// Queue a write to an entity's live 2D body for the phase-boundary flush.
///
/// The world id is resolved when the command runs, so a `Rigidbody2D` write
/// queued earlier in the same flush is already visible and the write lands in
/// the body's new world. A dead entity, an uncreated physics world or a body
/// the backend never built drops the write -- the same outcome the immediate
/// path reports as an error, minus a diagnostic no script can observe
/// mid-dispatch.
pub(super) fn defer_body_write<F>(entity: Entity, apply: F) -> StatusCode
where
    F: FnOnce(&mut PhysicsWorld2D, Entity) + Send + Sync + 'static,
{
    acacia_scripting_core::script_commands::push_world_command(move |world| {
        if !world.is_alive(entity) {
            return;
        }
        let world_id = entity_world_id(world, entity);
        let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
            return;
        };
        let Some(pw) = worlds.get_mut(world_id) else {
            return;
        };
        if pw.has_body(entity) {
            apply(pw, entity);
        }
    });
    StatusCode::Ok
}

mod component;
pub use component::{acacia_rigidbody2d_get, acacia_rigidbody2d_set};

mod forces;
pub use forces::{
    acacia_rigidbody2d_apply_force, acacia_rigidbody2d_apply_force_at_point, acacia_rigidbody2d_apply_impulse,
    acacia_rigidbody2d_apply_impulse_at_point, acacia_rigidbody2d_apply_torque,
    acacia_rigidbody2d_apply_torque_impulse,
};

mod velocity;
pub use velocity::{
    acacia_rigidbody2d_get_angular_velocity, acacia_rigidbody2d_get_linear_velocity,
    acacia_rigidbody2d_set_angular_velocity, acacia_rigidbody2d_set_linear_velocity,
};

mod wake;
pub use wake::acacia_rigidbody2d_wake_up;
