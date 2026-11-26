//! The `Rigidbody2D` entry points: whole-component get/set, linear and angular
//! velocity, force / impulse / torque application, and wake-up.
//!
//! During script dispatch the engine defers world mutations to a command buffer
//! flushed at the phase boundary, so the world stays immutable mid-phase; a
//! per-script read-through overlay (`PendingRigidbody2D`, in
//! `acacia-scripting-core`) gives read-your-writes. This mirrors the 3D
//! `acacia_rigidbody3d_*` surface exactly.

use acacia_core::Entity;
use acacia_physics2d::resources::{PhysicsWorld2D, PhysicsWorlds2D};
use acacia_physics2d::{ForceMode2D, Rigidbody2D, WorldId2D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_commands::PendingRigidbody2D;
use acacia_scripting_core::{FfiVec2, StatusCode};

use super::types::{FORCE_MODE_2D_FORCE, FORCE_MODE_2D_IMPULSE, FfiBVec2, FfiRigidbody2D};

fn invalid_rigidbody2d<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

pub(super) fn vec2_from_ffi_checked(value: FfiVec2, name: &str) -> Result<glam::Vec2, StatusCode> {
    if !value.x.is_finite() || !value.y.is_finite() {
        return invalid_rigidbody2d(&format!("{name} must contain only finite values"));
    }
    Ok(glam::Vec2::new(value.x, value.y))
}

pub(super) fn finite_scalar(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() {
        return invalid_rigidbody2d(&format!("{name} must be finite"));
    }
    Ok(value)
}

pub(super) fn force_mode_from_ffi(mode: u8) -> Result<ForceMode2D, StatusCode> {
    match mode {
        FORCE_MODE_2D_FORCE => Ok(ForceMode2D::Force),
        FORCE_MODE_2D_IMPULSE => Ok(ForceMode2D::Impulse),
        _ => invalid_rigidbody2d("invalid ForceMode2D"),
    }
}

/// Convert an `FfiRigidbody2D` into the primitive overlay record stored in
/// `acacia-scripting-core` (which is kept free of `acacia-physics2d` types).
pub(crate) fn rigidbody_to_overlay(ffi: FfiRigidbody2D) -> PendingRigidbody2D {
    PendingRigidbody2D {
        gravity_scale: ffi.gravity_scale,
        linear_damping: ffi.linear_damping,
        angular_damping: ffi.angular_damping,
        mass_override: ffi.mass_override,
        world_id: ffi.world_id,
        freeze_position_x: ffi.freeze_position.x,
        freeze_position_y: ffi.freeze_position.y,
        body_type: ffi.body_type,
        freeze_rotation: ffi.freeze_rotation,
        ccd_enabled: ffi.ccd_enabled,
        has_mass_override: ffi.has_mass_override,
        interpolation: ffi.interpolation,
    }
}

/// Inverse of [`rigidbody_to_overlay`]: rebuild an `FfiRigidbody2D` from the
/// primitive overlay record so `acacia_rigidbody2d_get` can read it through.
pub(crate) fn rigidbody_from_overlay(p: PendingRigidbody2D) -> FfiRigidbody2D {
    FfiRigidbody2D {
        gravity_scale: p.gravity_scale,
        linear_damping: p.linear_damping,
        angular_damping: p.angular_damping,
        mass_override: p.mass_override,
        world_id: p.world_id,
        freeze_position: FfiBVec2 {
            x: p.freeze_position_x,
            y: p.freeze_position_y,
        },
        body_type: p.body_type,
        freeze_rotation: p.freeze_rotation,
        ccd_enabled: p.ccd_enabled,
        has_mass_override: p.has_mass_override,
        interpolation: p.interpolation,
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
    acacia_rigidbody2d_apply_force, acacia_rigidbody2d_apply_force_at_point,
    acacia_rigidbody2d_apply_impulse, acacia_rigidbody2d_apply_impulse_at_point,
    acacia_rigidbody2d_apply_torque, acacia_rigidbody2d_apply_torque_impulse,
};

mod velocity;
pub use velocity::{
    acacia_rigidbody2d_get_angular_velocity, acacia_rigidbody2d_get_linear_velocity,
    acacia_rigidbody2d_set_angular_velocity, acacia_rigidbody2d_set_linear_velocity,
};

mod wake;
pub use wake::acacia_rigidbody2d_wake_up;
