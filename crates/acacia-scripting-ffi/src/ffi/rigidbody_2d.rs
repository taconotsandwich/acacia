//! C ABI bindings for the 2D rigidbody deferral surface.
//!
//! Relocated here from `acacia-physics2d/src/ffi.rs` so the 2D rigidbody setters
//! share the same `DomainCommand` deferral path as the 3D rigidbody FFI (see
//! `crate::ffi::rigidbody` and `crate::domain_commands`). During script dispatch
//! the engine defers component value-writes to a command buffer (flushed at the
//! phase boundary) so the world is immutable mid-phase; a per-script read-through
//! overlay (`PendingRigidbody2D`, in `acacia-scripting-core`) gives
//! read-your-writes. This mirrors the 3D `acacia_rigidbody3d_*` surface exactly.
//!
//! Scope: the `Rigidbody2D` core surface (whole-component set, linear / angular
//! velocity, force / impulse / torque application, and wake-up). The collider /
//! character-controller / joint / layers setters still live in
//! `acacia-physics2d/src/ffi.rs` and write immediately.

use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::PendingRigidbody2D;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

use acacia_physics2d::ffi::{
    rigidbody_from_ffi, rigidbody_to_ffi, vec2_to_ffi, FfiBVec2, FfiRigidbody2D,
    FORCE_MODE_2D_FORCE, FORCE_MODE_2D_IMPULSE,
};
use acacia_physics2d::resources::{ForceBuffer2D, PhysicsWorlds2D};
use acacia_physics2d::{ForceMode2D, Rigidbody2D, World2DId};

fn invalid_rigidbody2d<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn vec2_from_ffi_checked(value: FfiVec2, name: &str) -> Result<glam::Vec2, StatusCode> {
    if !value.x.is_finite() || !value.y.is_finite() {
        return invalid_rigidbody2d(&format!("{name} must contain only finite values"));
    }
    Ok(glam::Vec2::new(value.x, value.y))
}

fn finite_scalar(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() {
        return invalid_rigidbody2d(&format!("{name} must be finite"));
    }
    Ok(value)
}

fn force_mode_from_ffi(mode: u8) -> Result<ForceMode2D, StatusCode> {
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
/// primitive overlay record so `acacia_rigidbody2d_get` can read it through and
/// `flush_domain_commands` can apply the deferred whole-component write.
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

/// Resolve the `World2DId` the entity's body lives in, reading the *live*
/// `Rigidbody2D` component (mirrors the immediate path's `entity_world_id` and
/// the 3D rigidbody FFI).
fn entity_world_id(world: &acacia_ecs::World, entity: Entity) -> World2DId {
    world
        .get_component::<Rigidbody2D>(entity)
        .map(|rb| rb.world)
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Rigidbody2D component get / set
// ---------------------------------------------------------------------------

/// Copy the entity's `Rigidbody2D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiRigidbody2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_get(
    entity: FfiEntity,
    out: *mut FfiRigidbody2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<Rigidbody2D>(e) {
            Some(rb) => {
                // Read-through overlay: during deferred dispatch, return this
                // script's own pending whole-rigidbody write so it observes its
                // own writes within the same callback (mirrors the 3D
                // `acacia_rigidbody3d_get`).
                let ffi_rb = if acacia_scripting_core::script_commands::is_deferred() {
                    acacia_scripting_core::script_commands::overlay_get_rigidbody_2d(e)
                        .map(rigidbody_from_overlay)
                        .unwrap_or_else(|| rigidbody_to_ffi(*rb))
                } else {
                    rigidbody_to_ffi(*rb)
                };
                unsafe { *out = ffi_rb };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Rigidbody2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the entity's `Rigidbody2D`. Adds the component if missing.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiRigidbody2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_set(
    entity: FfiEntity,
    data: *const FfiRigidbody2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    let new_rb = match rigidbody_from_ffi(ffi) {
        Ok(rb) => rb,
        Err(status) => return status,
    };
    // Deferred dispatch: record the whole-component write into the per-script
    // read-through overlay and enqueue it for the phase-boundary flush, leaving
    // the live world untouched (mirrors the 3D `acacia_rigidbody3d_set`).
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = Entity::from(entity);
        let overlay = rigidbody_to_overlay(ffi);
        acacia_scripting_core::script_commands::overlay_record_rigidbody_2d(e, overlay);
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::SetRigidbody2D {
                entity: e,
                data: overlay,
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        // Match 3D behavior: if the body is being moved between worlds (or its
        // body_type changes such that rapier needs to rebuild), drop the live
        // rapier body so sync rebuilds it cleanly on the next step.
        let prev_meta = world
            .get_component::<Rigidbody2D>(e)
            .map(|prev| (prev.world, prev.body_type));
        let needs_rebuild = prev_meta
            .map(|(prev_world, prev_body_type)| {
                prev_world != new_rb.world || prev_body_type != new_rb.body_type
            })
            .unwrap_or(false);
        if needs_rebuild {
            let prev_world = prev_meta.map(|(w, _)| w).unwrap_or_default();
            if let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() {
                if let Some(pw) = worlds.get_mut(prev_world) {
                    if pw.lookup_body(e).is_some() {
                        pw.remove_body(e);
                    }
                }
            }
        }
        world.add_component(e, new_rb);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

// ---------------------------------------------------------------------------
// Force application
// ---------------------------------------------------------------------------

fn push_force_entry<F: FnOnce(&mut ForceBuffer2D)>(entity: Entity, push: F) -> StatusCode {
    match with_world_mut(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<ForceBuffer2D>() {
            Some(buf) => {
                push(buf);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer2D resource not found");
                StatusCode::InternalError
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Queue a force (or impulse, depending on `mode`) for the next physics step.
///
/// `mode` is one of:
/// * 0 — `ForceMode2D::Force` (continuous force).
/// * 1 — `ForceMode2D::Impulse` (instant impulse).
///
/// # Safety
///
/// `force` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_apply_force(
    entity: FfiEntity,
    force: *const FfiVec2,
    mode: u8,
) -> StatusCode {
    if force.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let f = unsafe { *force };
    let f_vec = match vec2_from_ffi_checked(f, "force") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let mode = match force_mode_from_ffi(mode) {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyForce2D {
                entity: Entity::from(entity),
                force: [f.x, f.y],
                mode,
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add(Entity::from(entity), f_vec, mode);
    })
}

/// Queue an instant impulse. Equivalent to `apply_force` with mode = Impulse.
///
/// # Safety
///
/// `impulse` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_apply_impulse(
    entity: FfiEntity,
    impulse: *const FfiVec2,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i = unsafe { *impulse };
    let i_vec = match vec2_from_ffi_checked(i, "impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyForce2D {
                entity: Entity::from(entity),
                force: [i.x, i.y],
                mode: ForceMode2D::Impulse,
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_impulse(Entity::from(entity), i_vec);
    })
}

/// Queue a continuous torque (scalar in 2D).
#[no_mangle]
pub extern "C" fn acacia_rigidbody2d_apply_torque(entity: FfiEntity, torque: f32) -> StatusCode {
    let torque = match finite_scalar(torque, "torque") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyTorque2D {
                entity: Entity::from(entity),
                torque,
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_torque(Entity::from(entity), torque);
    })
}

/// Queue an instant torque impulse (scalar in 2D).
#[no_mangle]
pub extern "C" fn acacia_rigidbody2d_apply_torque_impulse(
    entity: FfiEntity,
    impulse: f32,
) -> StatusCode {
    let impulse = match finite_scalar(impulse, "torque impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyTorqueImpulse2D {
                entity: Entity::from(entity),
                impulse,
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_torque_impulse(Entity::from(entity), impulse);
    })
}

/// Apply a continuous force at a world-space point on the 2D rigidbody.
///
/// # Safety
///
/// `force` and `point` must each point to a valid, readable `FfiVec2`. Neither
/// may be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_apply_force_at_point(
    entity: FfiEntity,
    force: *const FfiVec2,
    point: *const FfiVec2,
) -> StatusCode {
    if force.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if point.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let f = unsafe { *force };
    let p = unsafe { *point };
    let f_vec = match vec2_from_ffi_checked(f, "force") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let p_vec = match vec2_from_ffi_checked(p, "point") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyForceAtPoint2D {
                entity: Entity::from(entity),
                force: [f.x, f.y],
                point: [p.x, p.y],
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_force_at_point(Entity::from(entity), f_vec, p_vec);
    })
}

/// Apply an instant impulse at a world-space point on the 2D rigidbody.
///
/// # Safety
///
/// `impulse` and `point` must each point to a valid, readable `FfiVec2`.
/// Neither may be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_apply_impulse_at_point(
    entity: FfiEntity,
    impulse: *const FfiVec2,
    point: *const FfiVec2,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if point.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i = unsafe { *impulse };
    let p = unsafe { *point };
    let i_vec = match vec2_from_ffi_checked(i, "impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let p_vec = match vec2_from_ffi_checked(p, "point") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyImpulseAtPoint2D {
                entity: Entity::from(entity),
                impulse: [i.x, i.y],
                point: [p.x, p.y],
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_impulse_at_point(Entity::from(entity), i_vec, p_vec);
    })
}

// ---------------------------------------------------------------------------
// Linear / angular velocity get & set
// ---------------------------------------------------------------------------

/// Read the linear velocity from the live rapier body.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_get_linear_velocity(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let world_id = entity_world_id(world, e);
        let Some(worlds) = world.get_resource::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        let Some(pw) = worlds.get(world_id) else {
            set_last_error("entity's physics world has not been created");
            return StatusCode::ComponentNotFound;
        };
        match pw.linear_velocity(e) {
            Some(v) => {
                unsafe { *out = vec2_to_ffi(v) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no 2D physics body");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set the linear velocity on the live rapier body.
///
/// # Safety
///
/// `velocity` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_set_linear_velocity(
    entity: FfiEntity,
    velocity: *const FfiVec2,
) -> StatusCode {
    if velocity.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let v = unsafe { *velocity };
    let v_vec = match vec2_from_ffi_checked(v, "linear velocity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::SetLinearVelocity2D {
                entity: Entity::from(entity),
                velocity: [v.x, v.y],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let world_id = entity_world_id(world, e);
        let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        let Some(pw) = worlds.get_mut(world_id) else {
            set_last_error("entity's physics world has not been created");
            return StatusCode::ComponentNotFound;
        };
        if pw.lookup_body(e).is_none() {
            set_last_error("entity has no 2D physics body");
            return StatusCode::ComponentNotFound;
        }
        pw.set_linear_velocity(e, v_vec);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the angular velocity (scalar in 2D) from the live rapier body.
///
/// # Safety
///
/// `out` must point to a valid, writable `f32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_get_angular_velocity(
    entity: FfiEntity,
    out: *mut f32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let world_id = entity_world_id(world, e);
        let Some(worlds) = world.get_resource::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        let Some(pw) = worlds.get(world_id) else {
            set_last_error("entity's physics world has not been created");
            return StatusCode::ComponentNotFound;
        };
        match pw.angular_velocity(e) {
            Some(av) => {
                unsafe { *out = av };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no 2D physics body");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set the angular velocity (scalar in 2D) on the live rapier body.
#[no_mangle]
pub extern "C" fn acacia_rigidbody2d_set_angular_velocity(
    entity: FfiEntity,
    velocity: f32,
) -> StatusCode {
    let velocity = match finite_scalar(velocity, "angular velocity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::SetAngularVelocity2D {
                entity: Entity::from(entity),
                velocity,
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let world_id = entity_world_id(world, e);
        let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        let Some(pw) = worlds.get_mut(world_id) else {
            set_last_error("entity's physics world has not been created");
            return StatusCode::ComponentNotFound;
        };
        if pw.lookup_body(e).is_none() {
            set_last_error("entity has no 2D physics body");
            return StatusCode::ComponentNotFound;
        }
        pw.set_angular_velocity(e, velocity);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Wake a sleeping rigid body.
#[no_mangle]
pub extern "C" fn acacia_rigidbody2d_wake_up(entity: FfiEntity) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::WakeUp2D {
                entity: Entity::from(entity),
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let world_id = entity_world_id(world, e);
        let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        let Some(pw) = worlds.get_mut(world_id) else {
            set_last_error("entity's physics world has not been created");
            return StatusCode::ComponentNotFound;
        };
        if pw.lookup_body(e).is_none() {
            set_last_error("entity has no 2D physics body");
            return StatusCode::ComponentNotFound;
        }
        pw.wake_up(e);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_physics2d::{Collider2D, CollisionMatrix2D, Layers2D, Physics2DConfig};
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Rigidbody2D>("Rigidbody2D");
        world.register_component::<Collider2D>("Collider2D");
        world.register_component::<Layers2D>("Layers2D");
        world.insert_resource(ForceBuffer2D::default());
        world.insert_resource(PhysicsWorlds2D::default());
        world.insert_resource(CollisionMatrix2D::default());
        world.insert_resource(Physics2DConfig::default());
        world
    }

    #[test]
    fn rigidbody_2d_set_and_get_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let rb = FfiRigidbody2D {
            gravity_scale: 0.5,
            linear_damping: 0.1,
            angular_damping: 0.2,
            mass_override: 7.5,
            world_id: 0,
            freeze_position: FfiBVec2 { x: 1, y: 0 },
            body_type: 1,
            freeze_rotation: 1,
            ccd_enabled: 1,
            has_mass_override: 1,
            interpolation: 1,
        };
        assert_eq!(unsafe { acacia_rigidbody2d_set(e, &rb) }, StatusCode::Ok);
        let mut out = rb;
        out.gravity_scale = 0.0;
        assert_eq!(
            unsafe { acacia_rigidbody2d_get(e, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.gravity_scale, 0.5);
        assert_eq!(out.linear_damping, 0.1);
        assert_eq!(out.angular_damping, 0.2);
        assert_eq!(out.mass_override, 7.5);
        assert_eq!(out.body_type, 1);
        assert_eq!(out.freeze_rotation, 1);
        assert_eq!(out.freeze_position.x, 1);
        assert_eq!(out.freeze_position.y, 0);
        assert_eq!(out.ccd_enabled, 1);
        assert_eq!(out.has_mass_override, 1);
        assert_eq!(out.interpolation, 1);

        clear_world_ptr();
    }

    #[test]
    fn rigidbody_2d_set_rejects_invalid_ffi_values() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let mut rb = rb_2d(1.0);
        rb.body_type = 255;
        assert_eq!(
            unsafe { acacia_rigidbody2d_set(e, &rb) },
            StatusCode::InvalidArgument
        );

        rb = rb_2d(1.0);
        rb.interpolation = 255;
        assert_eq!(
            unsafe { acacia_rigidbody2d_set(e, &rb) },
            StatusCode::InvalidArgument
        );

        rb = rb_2d(f32::NAN);
        assert_eq!(
            unsafe { acacia_rigidbody2d_set(e, &rb) },
            StatusCode::InvalidArgument
        );

        rb = rb_2d(1.0);
        rb.has_mass_override = 1;
        rb.mass_override = 0.0;
        assert_eq!(
            unsafe { acacia_rigidbody2d_set(e, &rb) },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn apply_force_buffer_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let f = FfiVec2 { x: 1.0, y: 2.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_force(e, &f, FORCE_MODE_2D_IMPULSE) },
            StatusCode::Ok
        );
        let buf = world.get_resource::<ForceBuffer2D>().unwrap();
        assert_eq!(buf.len(), 1);

        clear_world_ptr();
    }

    #[test]
    fn rigidbody_2d_operations_reject_invalid_values_before_world_lookup() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let invalid_vec = FfiVec2 {
            x: f32::NAN,
            y: 0.0,
        };
        let valid_vec = FfiVec2 { x: 1.0, y: 0.0 };

        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_force(entity, &invalid_vec, FORCE_MODE_2D_FORCE) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_force(entity, &valid_vec, 255) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_rigidbody2d_set_linear_velocity(entity, &invalid_vec) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_rigidbody2d_apply_torque(entity, f32::NAN),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_rigidbody2d_set_angular_velocity(entity, f32::INFINITY),
            StatusCode::InvalidArgument
        );
    }

    // -------------------------------------------------------------------
    // Deferred dispatch: read-through overlay + DomainCommand flush.
    // Mirrors the 3D `acacia_rigidbody3d_*` deferred tests.
    // -------------------------------------------------------------------

    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
    };

    /// Reset all thread-local dispatch state so deferred tests are independent
    /// of one another and of any non-deferred test that ran first on this
    /// thread.
    fn reset_dispatch_state() {
        clear_world_ptr();
        exit_deferred();
        end_script_overlay();
        let _ = crate::domain_commands::take_domain_commands();
    }

    fn rb_2d(gravity_scale: f32) -> FfiRigidbody2D {
        FfiRigidbody2D {
            gravity_scale,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            world_id: 0,
            freeze_position: FfiBVec2 { x: 0, y: 0 },
            body_type: 0,
            freeze_rotation: 0,
            ccd_enabled: 0,
            has_mass_override: 0,
            interpolation: 0,
        }
    }

    fn get_rb_2d(entity: FfiEntity) -> FfiRigidbody2D {
        let mut out = rb_2d(f32::NAN);
        assert_eq!(
            unsafe { acacia_rigidbody2d_get(entity, &mut out) },
            StatusCode::Ok
        );
        out
    }

    /// Read-your-writes: in deferred mode, `acacia_rigidbody2d_set` then
    /// `acacia_rigidbody2d_get` returns the freshly written value within the
    /// same overlay scope, while the live component stays untouched.
    #[test]
    fn deferred_read_your_writes_gravity_scale_2d() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        world.add_component(e, rigidbody_from_ffi(rb_2d(1.0)).unwrap());

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            unsafe { acacia_rigidbody2d_set(entity, &rb_2d(9.0)) },
            StatusCode::Ok
        );
        assert_eq!(
            get_rb_2d(entity).gravity_scale,
            9.0,
            "must read its own pending write"
        );

        // Live component is untouched (write was only deferred + overlaid).
        assert_eq!(
            world.get_component::<Rigidbody2D>(e).unwrap().gravity_scale,
            1.0,
            "live world must not be mutated mid-dispatch"
        );

        reset_dispatch_state();
    }

    /// Cross-script snapshot: script A's pending rigidbody write must NOT leak
    /// into script B's overlay scope; B sees the start-of-phase snapshot.
    #[test]
    fn deferred_cross_script_rigidbody_sees_snapshot_2d() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        world.add_component(e, rigidbody_from_ffi(rb_2d(1.0)).unwrap());

        enter_deferred();

        begin_script_overlay();
        assert_eq!(
            unsafe { acacia_rigidbody2d_set(entity, &rb_2d(42.0)) },
            StatusCode::Ok
        );
        assert_eq!(
            get_rb_2d(entity).gravity_scale,
            42.0,
            "A sees its own write"
        );
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(
            get_rb_2d(entity).gravity_scale,
            1.0,
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        reset_dispatch_state();
    }

    /// Cross-phase visibility: a deferred rigidbody write is NOT live during the
    /// dispatch scope, but after `flush_domain_commands` the live component
    /// reflects it (the next phase observes the write). The per-script overlay
    /// is also cleared once the scope ends, so no pending write survives the
    /// flush.
    #[test]
    fn deferred_rigidbody_write_becomes_live_after_flush_2d() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        world.add_component(e, rigidbody_from_ffi(rb_2d(1.0)).unwrap());

        enter_deferred();

        begin_script_overlay();
        assert_eq!(
            unsafe { acacia_rigidbody2d_set(entity, &rb_2d(9.0)) },
            StatusCode::Ok
        );
        end_script_overlay();

        // Overlay cleared at scope end; live component still at the old value.
        assert!(
            acacia_scripting_core::script_commands::overlay_get_rigidbody_2d(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        assert_eq!(
            world.get_component::<Rigidbody2D>(e).unwrap().gravity_scale,
            1.0,
            "live world must not be mutated before flush"
        );

        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        assert_eq!(
            world.get_component::<Rigidbody2D>(e).unwrap().gravity_scale,
            9.0,
            "next phase must observe the flushed rigidbody write"
        );

        reset_dispatch_state();
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately, get reflects it, and nothing is enqueued.
    #[test]
    fn non_deferred_rigidbody_2d_writes_are_immediate() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        // Deferred is OFF (editor path).

        assert_eq!(
            unsafe { acacia_rigidbody2d_set(entity, &rb_2d(6.0)) },
            StatusCode::Ok
        );
        assert_eq!(get_rb_2d(entity).gravity_scale, 6.0);
        assert_eq!(
            world.get_component::<Rigidbody2D>(e).unwrap().gravity_scale,
            6.0,
            "live world reflects write immediately"
        );
        assert!(
            crate::domain_commands::take_domain_commands().is_empty(),
            "immediate path must not defer"
        );

        reset_dispatch_state();
    }

    /// Velocity / force / torque setters enqueue (instead of mutating) in
    /// deferred mode and do not touch the force buffer until flush.
    #[test]
    fn deferred_force_and_velocity_setters_enqueue_2d() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();

        enter_deferred();
        begin_script_overlay();

        let f = FfiVec2 { x: 1.0, y: 2.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_force(entity, &f, FORCE_MODE_2D_IMPULSE) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_impulse(entity, &f) },
            StatusCode::Ok
        );
        assert_eq!(acacia_rigidbody2d_apply_torque(entity, 3.0), StatusCode::Ok);
        assert_eq!(
            acacia_rigidbody2d_apply_torque_impulse(entity, 4.0),
            StatusCode::Ok
        );
        let v = FfiVec2 { x: 5.0, y: 6.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_set_linear_velocity(entity, &v) },
            StatusCode::Ok
        );
        assert_eq!(
            acacia_rigidbody2d_set_angular_velocity(entity, 7.0),
            StatusCode::Ok
        );
        assert_eq!(acacia_rigidbody2d_wake_up(entity), StatusCode::Ok);

        end_script_overlay();

        // Nothing applied to the live force buffer yet.
        assert_eq!(
            world.get_resource::<ForceBuffer2D>().unwrap().len(),
            0,
            "deferred force/velocity writes must not touch the live world mid-dispatch"
        );

        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        // After flush, the two force/impulse entries plus the two torque
        // entries are in the buffer (4 total). Velocity / wake-up target a
        // missing rapier body, so they are safely skipped without error.
        assert_eq!(
            world.get_resource::<ForceBuffer2D>().unwrap().len(),
            4,
            "flush must replay the queued force/impulse/torque commands"
        );

        reset_dispatch_state();
    }

    #[test]
    fn apply_force_at_point_null_force_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let point = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_force_at_point(entity, std::ptr::null(), &point) },
            StatusCode::InvalidArgument
        );
        clear_world_ptr();
    }

    #[test]
    fn apply_force_at_point_null_point_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let force = FfiVec2 { x: 1.0, y: 0.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_force_at_point(entity, &force, std::ptr::null()) },
            StatusCode::InvalidArgument
        );
        clear_world_ptr();
    }

    #[test]
    fn apply_impulse_at_point_null_impulse_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let point = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_impulse_at_point(entity, std::ptr::null(), &point) },
            StatusCode::InvalidArgument
        );
        clear_world_ptr();
    }

    #[test]
    fn apply_impulse_at_point_null_point_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let impulse = FfiVec2 { x: 1.0, y: 0.0 };
        assert_eq!(
            unsafe {
                acacia_rigidbody2d_apply_impulse_at_point(entity, &impulse, std::ptr::null())
            },
            StatusCode::InvalidArgument
        );
        clear_world_ptr();
    }

    #[test]
    fn apply_force_at_point_non_finite_force_returns_invalid_argument() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let nan_force = FfiVec2 {
            x: f32::NAN,
            y: 0.0,
        };
        let point = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_force_at_point(entity, &nan_force, &point) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn apply_force_at_point_non_finite_point_returns_invalid_argument() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let force = FfiVec2 { x: 1.0, y: 0.0 };
        let inf_point = FfiVec2 {
            x: f32::INFINITY,
            y: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_force_at_point(entity, &force, &inf_point) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn apply_impulse_at_point_non_finite_impulse_returns_invalid_argument() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let nan_impulse = FfiVec2 {
            x: 0.0,
            y: f32::NAN,
        };
        let point = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_impulse_at_point(entity, &nan_impulse, &point) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn apply_impulse_at_point_non_finite_point_returns_invalid_argument() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let impulse = FfiVec2 { x: 1.0, y: 0.0 };
        let nan_point = FfiVec2 {
            x: 0.0,
            y: f32::NAN,
        };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_impulse_at_point(entity, &impulse, &nan_point) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn apply_force_at_point_immediate_writes_to_buffer() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let force = FfiVec2 { x: 1.0, y: 2.0 };
        let point = FfiVec2 { x: 3.0, y: 4.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_force_at_point(entity, &force, &point) },
            StatusCode::Ok
        );
        assert_eq!(world.get_resource::<ForceBuffer2D>().unwrap().len(), 1);
        clear_world_ptr();
    }

    #[test]
    fn apply_impulse_at_point_immediate_writes_to_buffer() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let impulse = FfiVec2 { x: 1.0, y: 2.0 };
        let point = FfiVec2 { x: 3.0, y: 4.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_impulse_at_point(entity, &impulse, &point) },
            StatusCode::Ok
        );
        assert_eq!(world.get_resource::<ForceBuffer2D>().unwrap().len(), 1);
        clear_world_ptr();
    }

    #[test]
    fn deferred_at_point_commands_enqueue_and_flush_2d() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();

        enter_deferred();
        begin_script_overlay();

        let force = FfiVec2 { x: 1.0, y: 0.0 };
        let impulse = FfiVec2 { x: 0.0, y: 1.0 };
        let point = FfiVec2 { x: 5.0, y: 5.0 };
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_force_at_point(entity, &force, &point) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_rigidbody2d_apply_impulse_at_point(entity, &impulse, &point) },
            StatusCode::Ok
        );

        end_script_overlay();

        // Nothing in the buffer yet.
        assert_eq!(
            world.get_resource::<ForceBuffer2D>().unwrap().len(),
            0,
            "deferred at-point writes must not touch the live world mid-dispatch"
        );

        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        assert_eq!(
            world.get_resource::<ForceBuffer2D>().unwrap().len(),
            2,
            "flush must replay the queued at-point force/impulse commands"
        );

        reset_dispatch_state();
    }
}
