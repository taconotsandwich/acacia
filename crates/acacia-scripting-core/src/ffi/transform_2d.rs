//! FFI for 2D transform components. Parallels `ffi/transform.rs` (3D).
//!
//! All rotation values cross the FFI in **radians**. C# wrappers convert to
//! degrees on the managed side per the pinned 2D conventions.

use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use glam::Vec2;

use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform2D, FfiVec2};

fn ffi_vec2(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

fn ffi_transform_2d(t: LocalTransform2D) -> FfiTransform2D {
    FfiTransform2D {
        position: ffi_vec2(t.position),
        rotation: t.rotation,
        scale: ffi_vec2(t.scale),
    }
}

fn ffi_transform_2d_from_global(t: GlobalTransform2D) -> FfiTransform2D {
    FfiTransform2D {
        position: ffi_vec2(t.position),
        rotation: t.rotation,
        scale: ffi_vec2(t.scale),
    }
}

fn local_2d_from_ffi(t: FfiTransform2D) -> LocalTransform2D {
    LocalTransform2D {
        position: vec2_from_ffi(t.position),
        rotation: t.rotation,
        scale: vec2_from_ffi(t.scale),
    }
}

/// Copy the entity's `LocalTransform2D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_transform_2d(
    entity: FfiEntity,
    out: *mut FfiTransform2D,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_transform_2d called entity={:?}", entity);
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<LocalTransform2D>(e) {
            Some(lt) => {
                let mut lt = *lt;
                // Read-through overlay: during deferred dispatch, return this
                // script's own pending writes merged field-wise over the live
                // component so it observes its own writes.
                if crate::script_commands::is_deferred() {
                    if let Some(pending) = crate::script_commands::overlay_get_2d(e) {
                        if let Some(p) = pending.position {
                            lt.position = p;
                        }
                        if let Some(r) = pending.rotation {
                            lt.rotation = r;
                        }
                        if let Some(s) = pending.scale {
                            lt.scale = s;
                        }
                    }
                }
                unsafe { *out = ffi_transform_2d(lt) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform2D");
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

/// Overwrite the entity's `LocalTransform2D`. Adds the component if absent.
///
/// # Safety
///
/// `transform` must point to a valid, readable `FfiTransform2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_transform_2d(
    entity: FfiEntity,
    transform: *const FfiTransform2D,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_transform_2d called entity={:?}", entity);
    if transform.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let e = acacia_core::Entity::from(entity);
    let ffi_t = unsafe { *transform };

    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_transform_2d(e, ffi_t);
        access::enqueue(crate::script_commands::CoreCommand::SetTransform2D {
            entity: e,
            transform: ffi_t,
        });
        return StatusCode::Ok;
    }

    match access::insert_component(e, local_2d_from_ffi(ffi_t)) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Read the position component of the entity's `LocalTransform2D`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_position_2d(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<LocalTransform2D>(e) {
            Some(lt) => {
                let mut position = lt.position;
                // Read-through overlay: return this script's own pending
                // position write during deferred dispatch.
                if crate::script_commands::is_deferred() {
                    if let Some(pending) = crate::script_commands::overlay_get_2d(e) {
                        if let Some(p) = pending.position {
                            position = p;
                        }
                    }
                }
                unsafe { *out = ffi_vec2(position) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform2D");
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

/// Write the position component of the entity's `LocalTransform2D`. The entity
/// must already have a `LocalTransform2D` component.
///
/// # Safety
///
/// `position` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_position_2d(
    entity: FfiEntity,
    position: *const FfiVec2,
) -> StatusCode {
    if position.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let pos = vec2_from_ffi(unsafe { *position });
    let e = acacia_core::Entity::from(entity);

    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_position_2d(e, pos);
        access::enqueue(crate::script_commands::CoreCommand::SetPosition2D {
            entity: e,
            position: [pos.x, pos.y],
        });
        return StatusCode::Ok;
    }

    let existing = with_world(|w| {
        if !w.is_alive(e) {
            return None;
        }
        w.get_component::<LocalTransform2D>(e).copied()
    });
    let Some(maybe_lt) = existing else {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    };
    let Some(mut updated) = maybe_lt else {
        set_last_error("entity has no LocalTransform2D");
        return StatusCode::ComponentNotFound;
    };
    updated.position = pos;
    match access::insert_component(e, updated) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        s => s,
    }
}

/// Read the entity's local 2D rotation (radians).
///
/// # Safety
///
/// `out` must point to a valid, writable `f32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_rotation_2d(
    entity: FfiEntity,
    out: *mut f32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<LocalTransform2D>(e) {
            Some(lt) => {
                let mut rotation = lt.rotation;
                // Read-through overlay: return this script's own pending
                // rotation write during deferred dispatch.
                if crate::script_commands::is_deferred() {
                    if let Some(pending) = crate::script_commands::overlay_get_2d(e) {
                        if let Some(r) = pending.rotation {
                            rotation = r;
                        }
                    }
                }
                unsafe { *out = rotation };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform2D");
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

/// Write the entity's local 2D rotation (radians).
///
/// # Safety
///
/// `rotation` must point to a valid, readable `f32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_rotation_2d(
    entity: FfiEntity,
    rotation: *const f32,
) -> StatusCode {
    if rotation.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let new_rot = unsafe { *rotation };
    let e = acacia_core::Entity::from(entity);

    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_rotation_2d(e, new_rot);
        access::enqueue(crate::script_commands::CoreCommand::SetRotation2D {
            entity: e,
            rotation: new_rot,
        });
        return StatusCode::Ok;
    }

    if let Some(lt) = with_world(|w| w.get_component::<LocalTransform2D>(e).copied()).flatten() {
        let mut updated = lt;
        updated.rotation = new_rot;
        match access::insert_component(e, updated) {
            StatusCode::Ok => StatusCode::Ok,
            s => s,
        }
    } else {
        set_last_error("entity has no LocalTransform2D");
        StatusCode::ComponentNotFound
    }
}

/// Read the entity's computed world-space 2D transform.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_transform_2d(
    entity: FfiEntity,
    out: *mut FfiTransform2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<GlobalTransform2D>(e) {
            Some(gt) => {
                unsafe { *out = ffi_transform_2d_from_global(*gt) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform2D");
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

/// Read the entity's world-space 2D position.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_position_2d(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<GlobalTransform2D>(e) {
            Some(gt) => {
                unsafe { *out = ffi_vec2(gt.position) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform2D");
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

/// Read the entity's world-space 2D rotation (radians).
///
/// # Safety
///
/// `out` must point to a valid, writable `f32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_rotation_2d(
    entity: FfiEntity,
    out: *mut f32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<GlobalTransform2D>(e) {
            Some(gt) => {
                unsafe { *out = gt.rotation };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform2D");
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::world::World;

    /// Reset all thread-local dispatch state and build a world with a single
    /// entity owning a `LocalTransform2D` with distinct, non-default fields.
    fn setup() -> (World, FfiEntity) {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        let entity = world.spawn();
        world.add_component(
            entity,
            LocalTransform2D {
                position: Vec2::new(0.0, 0.0),
                rotation: 1.0,
                scale: Vec2::new(2.0, 3.0),
            },
        );
        (world, FfiEntity::from(entity))
    }

    fn get_position(entity: FfiEntity) -> FfiVec2 {
        let mut out = FfiVec2 {
            x: f32::NAN,
            y: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_position_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn get_rotation(entity: FfiEntity) -> f32 {
        let mut out = f32::NAN;
        let status = unsafe { acacia_entity_get_rotation_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn get_transform(entity: FfiEntity) -> FfiTransform2D {
        let mut out = FfiTransform2D {
            position: FfiVec2 {
                x: f32::NAN,
                y: f32::NAN,
            },
            rotation: f32::NAN,
            scale: FfiVec2 {
                x: f32::NAN,
                y: f32::NAN,
            },
        };
        let status = unsafe { acacia_entity_get_transform_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32) {
        let pos = FfiVec2 { x, y };
        let status = unsafe { acacia_entity_set_position_2d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_rotation(entity: FfiEntity, rot: f32) {
        let status = unsafe { acacia_entity_set_rotation_2d(entity, &rot) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_transform(entity: FfiEntity, t: FfiTransform2D) {
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::Ok);
    }

    /// Read-your-writes: in deferred mode, set_position_2d then get_position_2d
    /// returns the freshly written value within the same overlay scope.
    #[test]
    fn deferred_read_your_writes_position_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 5.0, 6.0);
        let pos = get_position(entity);

        assert_eq!(pos, FfiVec2 { x: 5.0, y: 6.0 });

        // The live world is still untouched (write was only deferred + overlaid).
        let live = world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.position, Vec2::ZERO, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Read-your-writes for the dedicated 2D rotation setter.
    #[test]
    fn deferred_read_your_writes_rotation_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_rotation(entity, 2.5);
        assert_eq!(get_rotation(entity), 2.5, "rotation reads through overlay");

        // Live world unchanged (still the start-of-phase 1.0).
        let live = world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.rotation, 1.0, "live rotation must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Move-then-clamp: a read of the just-written value drives a conditional
    /// second write, and the final read composes both writes within one scope.
    #[test]
    fn deferred_move_then_clamp_composes_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Move far past a clamp ceiling of 10.0 on x.
        set_position(entity, 42.0, 1.0);
        let moved = get_position(entity);
        if moved.x > 10.0 {
            set_position(entity, 10.0, moved.y);
        }
        let clamped = get_position(entity);

        assert_eq!(clamped, FfiVec2 { x: 10.0, y: 1.0 });

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Field merge: writing only position must leave rotation/scale reads
    /// returning the LIVE values, not defaults.
    #[test]
    fn deferred_position_write_merges_over_live_transform_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 9.0, 9.0);
        let t = get_transform(entity);

        assert_eq!(
            t.position,
            FfiVec2 { x: 9.0, y: 9.0 },
            "pending position must read through"
        );
        assert_eq!(t.rotation, 1.0, "rotation must come from live component");
        assert_eq!(
            t.scale,
            FfiVec2 { x: 2.0, y: 3.0 },
            "scale must come from live component"
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cross-script snapshot: script A's pending write must NOT leak into
    /// script B's overlay scope; B sees the start-of-phase snapshot.
    #[test]
    fn deferred_cross_script_sees_snapshot_not_other_scripts_write_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Script A scope: write and observe its own value.
        begin_script_overlay();
        set_position(entity, 100.0, 0.0);
        assert_eq!(get_position(entity).x, 100.0, "A sees its own write");
        end_script_overlay();

        // Script B scope: must see the live snapshot (0,0), not A's write.
        begin_script_overlay();
        let b_pos = get_position(entity);
        assert_eq!(
            b_pos,
            FfiVec2 { x: 0.0, y: 0.0 },
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cross-phase visibility: a deferred 2D write is NOT live during the
    /// dispatch scope, but after `flush_core_commands` the live world reflects
    /// it. The overlay is also cleared once the script scope ends.
    #[test]
    fn deferred_write_becomes_live_after_flush_2d() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        set_position(entity, 5.0, 6.0);
        end_script_overlay();

        // Overlay is cleared at scope end; the live world is still untouched.
        assert!(
            crate::script_commands::overlay_get_2d(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        let before = world.get_component::<LocalTransform2D>(e).unwrap();
        assert_eq!(
            before.position,
            Vec2::ZERO,
            "live world must not be mutated before flush"
        );

        // The world pointer must be released before flush takes &mut world.
        clear_world_ptr();
        exit_deferred();

        // Phase-boundary flush applies the buffered write to the live world.
        crate::script_commands::flush_core_commands(&mut world);

        let after = world.get_component::<LocalTransform2D>(e).unwrap();
        assert_eq!(
            after.position,
            Vec2::new(5.0, 6.0),
            "next phase must observe the flushed write"
        );
        // Other fields are preserved by the SetPosition2D flush.
        assert_eq!(
            after.scale,
            Vec2::new(2.0, 3.0),
            "scale must be unchanged by a position-only write"
        );
        assert_eq!(
            after.rotation, 1.0,
            "rotation must be unchanged by a position-only write"
        );
    }

    /// A deferred whole-transform write replaces every field after flush.
    #[test]
    fn deferred_set_transform_replaces_after_flush_2d() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        let new_t = FfiTransform2D {
            position: FfiVec2 { x: 7.0, y: 8.0 },
            rotation: 0.5,
            scale: FfiVec2 { x: 4.0, y: 5.0 },
        };

        begin_script_overlay();
        set_transform(entity, new_t);
        // Read-your-writes: all fields reflect the pending whole-transform write.
        let t = get_transform(entity);
        assert_eq!(t, new_t, "whole-transform write must read through");
        end_script_overlay();

        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);

        let after = world.get_component::<LocalTransform2D>(e).unwrap();
        assert_eq!(after.position, Vec2::new(7.0, 8.0));
        assert_eq!(after.rotation, 0.5);
        assert_eq!(after.scale, Vec2::new(4.0, 5.0));
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay or buffered command.
    #[test]
    fn non_deferred_writes_are_immediate_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        // Deferred is OFF (editor path).

        set_position(entity, 3.0, 4.0);
        assert_eq!(get_position(entity), FfiVec2 { x: 3.0, y: 4.0 });

        set_rotation(entity, 0.75);
        assert_eq!(get_rotation(entity), 0.75);

        // Live world reflects the writes immediately.
        let live = world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.position, Vec2::new(3.0, 4.0));
        assert_eq!(live.rotation, 0.75);
        // No command was buffered in the immediate path.
        assert!(take_commands().is_empty(), "immediate path must not defer");

        clear_world_ptr();
    }
}
