use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::world::World;

use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiQuat, FfiTransform3D, FfiVec3};

/// Read-through world transform for the global-space getters.
///
/// During deferred dispatch a script's own writes are recorded in the local
/// transform overlay (see [`acacia_entity_set_position_3d`] /
/// [`acacia_entity_set_transform_3d`]). The world-space getters
/// (`GlobalTransform3D`) are otherwise only refreshed by transform propagation,
/// which runs in a later phase, so without this they would return the
/// start-of-phase (stale) world value within the same frame.
///
/// When `entity` has a pending local overlay, recompute its world transform from
/// the overlaid local transform composed with the parent's last-known global
/// (or identity for a root). This delivers read-your-writes for the entity's own
/// world-space writes (and reads derived from them, e.g. Forward from
/// WorldRotation), recomputed via the same affine composition transform
/// propagation uses.
///
/// Returns `None` when not in deferred mode, when the entity has no overlay
/// entry, or when the entity has no live `GlobalTransform3D` (in which case the
/// caller preserves the live-component / `ComponentNotFound` semantics).
///
/// Known limitation (out of scope, by design): this is per-entity. Moving a
/// PARENT and reading a CHILD's world position in the same frame still returns
/// the child's start-of-phase world value — the parent's overlay does not
/// propagate to children until the next propagation phase.
fn overlaid_global_transform_3d(
    world: &World,
    entity: acacia_core::Entity,
) -> Option<GlobalTransform3D> {
    if !crate::script_commands::is_deferred() {
        return None;
    }
    // Only the entity's OWN pending write triggers a recompute; untouched
    // entities keep reading their live global directly.
    let pending = crate::script_commands::overlay_get(entity)?;
    // The read-through only overlays a *live* component; if the entity has no
    // GlobalTransform3D the caller reports ComponentNotFound, unchanged.
    world.get_component::<GlobalTransform3D>(entity)?;

    // Effective local = overlay fields merged over the live local transform
    // (or identity if the entity somehow lacks a live local).
    let mut effective_local = world
        .get_component::<LocalTransform3D>(entity)
        .copied()
        .unwrap_or_else(LocalTransform3D::identity);
    if let Some(p) = pending.position {
        effective_local.position = p;
    }
    if let Some(r) = pending.rotation {
        effective_local.rotation = r;
    }
    if let Some(s) = pending.scale {
        effective_local.scale = s;
    }

    // Resolve the parent, consulting the parent overlay first (mirrors
    // `acacia_entity_get_parent`), then the live `Parent` component. The parent's
    // global is its start-of-phase value (see the known-limitation note above).
    let parent = crate::script_commands::overlay_get_parent(entity).unwrap_or_else(|| {
        world
            .get_component::<acacia_ecs::hierarchy::Parent>(entity)
            .map(|p| p.0)
    });

    let parent_global = match parent {
        Some(p) => world
            .get_component::<GlobalTransform3D>(p)
            .copied()
            .unwrap_or_else(GlobalTransform3D::identity),
        None => GlobalTransform3D::identity(),
    };

    Some(parent_global.combined_with_local(&effective_local))
}

/// Copy the entity's `LocalTransform3D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform3D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_transform_3d(
    entity: FfiEntity,
    out: *mut FfiTransform3D,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_transform_3d called entity={:?}", entity);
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
        match world.get_component::<LocalTransform3D>(e) {
            Some(lt) => {
                let mut lt = *lt;
                // Read-through overlay: during deferred dispatch, return this
                // script's own pending writes merged field-wise over the live
                // component so it observes its own writes.
                if crate::script_commands::is_deferred() {
                    if let Some(pending) = crate::script_commands::overlay_get(e) {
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
                unsafe { *out = FfiTransform3D::from(lt) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform3D");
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

/// Overwrite the entity's `LocalTransform3D` with the value at `transform`.
/// If the entity does not have a `LocalTransform3D`, one is added.
///
/// # Safety
///
/// `transform` must point to a valid, readable `FfiTransform3D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_transform_3d(
    entity: FfiEntity,
    transform: *const FfiTransform3D,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_transform_3d called entity={:?}", entity);
    if transform.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    if crate::script_commands::is_deferred() {
        let ffi_t = unsafe { *transform };
        let e = acacia_core::Entity::from(entity);
        crate::script_commands::overlay_record_transform(e, ffi_t);
        access::enqueue(crate::script_commands::CoreCommand::SetTransform {
            entity: e,
            transform: ffi_t,
        });
        return StatusCode::Ok;
    }

    let e = acacia_core::Entity::from(entity);
    let ffi_t = unsafe { *transform };
    match access::insert_component(e, LocalTransform3D::from(ffi_t)) {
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

/// Copy the entity's position (from its `LocalTransform3D`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_position_3d(
    entity: FfiEntity,
    out: *mut FfiVec3,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_position_3d called entity={:?}", entity);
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
        match world.get_component::<LocalTransform3D>(e) {
            Some(lt) => {
                let mut position = lt.position;
                // Read-through overlay: return this script's own pending
                // position write during deferred dispatch.
                if crate::script_commands::is_deferred() {
                    if let Some(pending) = crate::script_commands::overlay_get(e) {
                        if let Some(p) = pending.position {
                            position = p;
                        }
                    }
                }
                unsafe { *out = FfiVec3::from(position) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform3D");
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

/// Set only the position field of the entity's `LocalTransform3D`.
/// The entity must already have a `LocalTransform3D` component.
///
/// # Safety
///
/// `position` must point to a valid, readable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_position_3d(
    entity: FfiEntity,
    position: *const FfiVec3,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_position_3d called entity={:?}", entity);
    if position.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    if crate::script_commands::is_deferred() {
        let pos = unsafe { *position };
        let e = acacia_core::Entity::from(entity);
        crate::script_commands::overlay_record_position(e, glam::Vec3::new(pos.x, pos.y, pos.z));
        access::enqueue(crate::script_commands::CoreCommand::SetPosition {
            entity: e,
            position: [pos.x, pos.y, pos.z],
        });
        return StatusCode::Ok;
    }

    let e = acacia_core::Entity::from(entity);
    let pos: glam::Vec3 = unsafe { (*position).into() };
    match access::write_component::<LocalTransform3D, _>(e, |lt| {
        lt.position = pos;
    }) {
        Ok(()) => StatusCode::Ok,
        Err(StatusCode::EntityDead) => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        Err(StatusCode::ComponentNotFound) => {
            set_last_error("entity has no LocalTransform3D");
            StatusCode::ComponentNotFound
        }
        Err(StatusCode::InternalError) => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        Err(status) => status,
    }
}

/// Copy the entity's `GlobalTransform3D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform3D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_transform_3d(
    entity: FfiEntity,
    out: *mut FfiTransform3D,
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
        if let Some(gt) = overlaid_global_transform_3d(world, e) {
            unsafe {
                *out = FfiTransform3D {
                    position: FfiVec3::from(gt.position),
                    rotation: FfiQuat::from(gt.rotation),
                    scale: FfiVec3::from(gt.scale),
                }
            };
            return StatusCode::Ok;
        }
        match world.get_component::<GlobalTransform3D>(e) {
            Some(gt) => {
                unsafe {
                    *out = FfiTransform3D {
                        position: FfiVec3::from(gt.position),
                        rotation: FfiQuat::from(gt.rotation),
                        scale: FfiVec3::from(gt.scale),
                    }
                };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform3D");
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

/// Copy the entity's world-space position (from its `GlobalTransform3D`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_position_3d(
    entity: FfiEntity,
    out: *mut FfiVec3,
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
        if let Some(gt) = overlaid_global_transform_3d(world, e) {
            unsafe { *out = FfiVec3::from(gt.position) };
            return StatusCode::Ok;
        }
        match world.get_component::<GlobalTransform3D>(e) {
            Some(gt) => {
                unsafe { *out = FfiVec3::from(gt.position) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform3D");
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

/// Copy the entity's world-space rotation (from its `GlobalTransform3D`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiQuat`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_rotation_3d(
    entity: FfiEntity,
    out: *mut FfiQuat,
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
        if let Some(gt) = overlaid_global_transform_3d(world, e) {
            unsafe { *out = FfiQuat::from(gt.rotation) };
            return StatusCode::Ok;
        }
        match world.get_component::<GlobalTransform3D>(e) {
            Some(gt) => {
                unsafe { *out = FfiQuat::from(gt.rotation) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform3D");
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
    use glam::{Quat, Vec3};

    /// Reset all thread-local dispatch state and build a world with a single
    /// entity that owns an identity `LocalTransform3D`.
    fn setup() -> (World, FfiEntity) {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        let entity = world.spawn();
        world.add_component(
            entity,
            LocalTransform3D {
                position: Vec3::new(0.0, 0.0, 0.0),
                rotation: Quat::from_rotation_z(1.0),
                scale: Vec3::new(2.0, 3.0, 4.0),
            },
        );
        (world, FfiEntity::from(entity))
    }

    fn get_position(entity: FfiEntity) -> FfiVec3 {
        let mut out = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn get_transform(entity: FfiEntity) -> FfiTransform3D {
        let mut out = FfiTransform3D {
            position: FfiVec3 {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
            },
            rotation: FfiQuat {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
                w: f32::NAN,
            },
            scale: FfiVec3 {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
            },
        };
        let status = unsafe { acacia_entity_get_transform_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32, z: f32) {
        let pos = FfiVec3 { x, y, z };
        let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
    }

    /// Read-your-writes: in deferred mode, set_position then get_position
    /// returns the freshly written value within the same overlay scope.
    #[test]
    fn deferred_read_your_writes_position() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 5.0, 6.0, 7.0);
        let pos = get_position(entity);

        assert_eq!(
            pos,
            FfiVec3 {
                x: 5.0,
                y: 6.0,
                z: 7.0
            }
        );

        // The live world is still untouched (write was only deferred + overlaid).
        let live = world
            .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.position, Vec3::ZERO, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Move-then-clamp: a read of the just-written value drives a conditional
    /// second write, and the final read composes both writes within one scope.
    #[test]
    fn deferred_move_then_clamp_composes() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Move far past a clamp ceiling of 10.0 on x.
        set_position(entity, 42.0, 1.0, 2.0);
        let moved = get_position(entity);
        if moved.x > 10.0 {
            set_position(entity, 10.0, moved.y, moved.z);
        }
        let clamped = get_position(entity);

        assert_eq!(
            clamped,
            FfiVec3 {
                x: 10.0,
                y: 1.0,
                z: 2.0
            }
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Field merge: writing only position must leave rotation/scale reads
    /// returning the LIVE values, not defaults.
    #[test]
    fn deferred_position_write_merges_over_live_transform() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 9.0, 9.0, 9.0);
        let t = get_transform(entity);

        assert_eq!(
            t.position,
            FfiVec3 {
                x: 9.0,
                y: 9.0,
                z: 9.0
            },
            "pending position must read through"
        );
        assert_eq!(
            Quat::from(t.rotation),
            Quat::from_rotation_z(1.0),
            "rotation must come from live component"
        );
        assert_eq!(
            Vec3::from(t.scale),
            Vec3::new(2.0, 3.0, 4.0),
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
    fn deferred_cross_script_sees_snapshot_not_other_scripts_write() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Script A scope: write and observe its own value.
        begin_script_overlay();
        set_position(entity, 100.0, 0.0, 0.0);
        assert_eq!(get_position(entity).x, 100.0, "A sees its own write");
        end_script_overlay();

        // Script B scope: must see the live snapshot (0,0,0), not A's write.
        begin_script_overlay();
        let b_pos = get_position(entity);
        assert_eq!(
            b_pos,
            FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            },
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cross-phase visibility: a deferred position write is NOT live during the
    /// dispatch scope, but after `flush_core_commands` the live world reflects
    /// it (simulating the next phase observing the write). The overlay is also
    /// cleared once the script scope ends, so no pending write survives.
    #[test]
    fn deferred_write_becomes_live_after_flush() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        set_position(entity, 5.0, 6.0, 7.0);
        end_script_overlay();

        // Overlay is cleared at scope end; the live world is still untouched.
        assert!(
            crate::script_commands::overlay_get(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        let before = world.get_component::<LocalTransform3D>(e).unwrap();
        assert_eq!(
            before.position,
            Vec3::ZERO,
            "live world must not be mutated before flush"
        );

        // The world pointer must be released before flush takes &mut world.
        clear_world_ptr();
        exit_deferred();

        // Phase-boundary flush applies the buffered write to the live world.
        crate::script_commands::flush_core_commands(&mut world);

        let after = world.get_component::<LocalTransform3D>(e).unwrap();
        assert_eq!(
            after.position,
            Vec3::new(5.0, 6.0, 7.0),
            "next phase must observe the flushed write"
        );
        // Other fields are preserved by the SetPosition flush.
        assert_eq!(
            after.scale,
            Vec3::new(2.0, 3.0, 4.0),
            "scale must be unchanged by a position-only write"
        );
    }

    /// Order-independence / determinism: two scripts run in one phase. Script A
    /// writes its own entity's position and reads B's; script B writes its own
    /// and reads A's. Each must see the OTHER at the start-of-phase snapshot
    /// (never the other's pending write), and after the phase flush BOTH writes
    /// are live. Running the scopes in the opposite order yields the identical
    /// final state, proving the result is independent of dispatch order.
    #[test]
    fn deferred_two_scripts_order_independent() {
        // Build a world with two entities, each starting at a distinct position.
        fn setup_two() -> (World, FfiEntity, FfiEntity) {
            clear_world_ptr();
            exit_deferred();
            let _ = take_commands();
            end_script_overlay();

            let mut world = World::new();
            world.register_component::<LocalTransform3D>("LocalTransform3D");
            let a = world.spawn();
            world.add_component(
                a,
                LocalTransform3D {
                    position: Vec3::new(1.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            let b = world.spawn();
            world.add_component(
                b,
                LocalTransform3D {
                    position: Vec3::new(2.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            (world, FfiEntity::from(a), FfiEntity::from(b))
        }

        // Script A: write own (a) position, then observe the other (b).
        // Returns what A read for b's x.
        fn run_script_a(a: FfiEntity, b: FfiEntity) -> f32 {
            begin_script_overlay();
            set_position(a, 10.0, 0.0, 0.0);
            let seen_b = get_position(b).x;
            end_script_overlay();
            seen_b
        }

        // Script B: write own (b) position, then observe the other (a).
        // Returns what B read for a's x.
        fn run_script_b(a: FfiEntity, b: FfiEntity) -> f32 {
            begin_script_overlay();
            set_position(b, 20.0, 0.0, 0.0);
            let seen_a = get_position(a).x;
            end_script_overlay();
            seen_a
        }

        fn live_x(world: &World, entity: FfiEntity) -> f32 {
            world
                .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
                .unwrap()
                .position
                .x
        }

        // --- Ordering 1: A then B ---
        let (mut world, a, b) = setup_two();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        let a_saw_b = run_script_a(a, b);
        let b_saw_a = run_script_b(a, b);

        assert_eq!(
            a_saw_b, 2.0,
            "A must read B's start-of-phase value, not B's pending write"
        );
        assert_eq!(
            b_saw_a, 1.0,
            "B must read A's start-of-phase value, not A's pending write"
        );

        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);

        assert_eq!(
            live_x(&world, a),
            10.0,
            "A's write must be live after flush"
        );
        assert_eq!(
            live_x(&world, b),
            20.0,
            "B's write must be live after flush"
        );

        // --- Ordering 2: B then A (symmetric) ---
        let (mut world2, a2, b2) = setup_two();
        set_world_ptr(&mut world2 as *mut World);
        enter_deferred();

        let b_saw_a2 = run_script_b(a2, b2);
        let a_saw_b2 = run_script_a(a2, b2);

        assert_eq!(
            b_saw_a2, 1.0,
            "B must still read A's start-of-phase value regardless of order"
        );
        assert_eq!(
            a_saw_b2, 2.0,
            "A must still read B's start-of-phase value regardless of order"
        );

        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world2);

        // Final state is identical to ordering 1: dispatch order does not matter.
        assert_eq!(
            live_x(&world2, a2),
            10.0,
            "final A state must be order-independent"
        );
        assert_eq!(
            live_x(&world2, b2),
            20.0,
            "final B state must be order-independent"
        );
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay.
    #[test]
    fn non_deferred_writes_are_immediate() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        // Deferred is OFF (editor path).

        set_position(entity, 3.0, 4.0, 5.0);
        let pos = get_position(entity);
        assert_eq!(
            pos,
            FfiVec3 {
                x: 3.0,
                y: 4.0,
                z: 5.0
            }
        );

        // Live world reflects the write immediately.
        let live = world
            .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.position, Vec3::new(3.0, 4.0, 5.0));
        // No command was buffered in the immediate path.
        assert!(take_commands().is_empty(), "immediate path must not defer");

        clear_world_ptr();
    }
}

#[cfg(test)]
mod dual_path_tests {
    //! Coverage for the deferred-vs-immediate dual paths and the error guards
    //! (null pointer, no world pointer, dead entity, missing component) that the
    //! happy-path read-your-writes tests above do not reach.

    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::world::World;
    use glam::{Quat, Vec3};

    /// Reset thread-local dispatch state and return an empty world with the
    /// transform component registered.
    fn fresh_world() -> World {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world
    }

    fn with_transform(world: &mut World) -> FfiEntity {
        let e = world.spawn();
        world.add_component(
            e,
            LocalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        FfiEntity::from(e)
    }

    fn identity_ffi_transform() -> FfiTransform3D {
        FfiTransform3D {
            position: FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            rotation: FfiQuat::from(Quat::IDENTITY),
            scale: FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        }
    }

    #[test]
    fn set_position_null_pointer_returns_invalid_argument() {
        let mut world = fresh_world();
        let entity = with_transform(&mut world);
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_entity_set_position_3d(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_position_null_pointer_returns_invalid_argument() {
        let mut world = fresh_world();
        let entity = with_transform(&mut world);
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_entity_get_position_3d(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_position_without_world_ptr_returns_internal_error() {
        // fresh_world() clears the thread-local pointer; we deliberately leave it unset.
        let mut world = fresh_world();
        let entity = with_transform(&mut world);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_position_on_dead_entity_returns_entity_dead() {
        let mut world = fresh_world();
        let entity = with_transform(&mut world);
        world.despawn(acacia_core::Entity::from(entity));
        set_world_ptr(&mut world as *mut World);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn immediate_get_position_on_missing_component_returns_component_not_found() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        set_world_ptr(&mut world as *mut World);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn immediate_set_position_on_missing_component_returns_component_not_found() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        set_world_ptr(&mut world as *mut World);

        let pos = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert!(
            take_commands().is_empty(),
            "immediate path must not enqueue"
        );

        clear_world_ptr();
    }

    /// Contrast with the immediate path: a deferred set_position only records an
    /// overlay and queues a command, so it returns Ok even without a live
    /// component (the queued write is reconciled at flush).
    #[test]
    fn deferred_set_position_on_missing_component_is_ok() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let pos = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
        assert!(
            !take_commands().is_empty(),
            "deferred path must enqueue a command"
        );

        end_script_overlay();
        exit_deferred();
        clear_world_ptr();
    }

    /// `set_transform_3d` inserts the component when it is missing (immediate).
    #[test]
    fn immediate_set_transform_adds_component_when_missing() {
        let mut world = fresh_world();
        let e = world.spawn();
        let entity = FfiEntity::from(e);
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();

        let live = world
            .get_component::<LocalTransform3D>(e)
            .expect("set_transform must add the component");
        assert_eq!(live.position, Vec3::new(1.0, 2.0, 3.0));
    }

    /// A deferred set_transform on a component-less entity returns Ok (queued),
    /// but a later get_transform still reports ComponentNotFound: read-through
    /// only merges the overlay over a *live* component.
    #[test]
    fn deferred_set_transform_on_missing_component_ok_but_get_not_found() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let set_status =
            unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
        assert_eq!(set_status, StatusCode::Ok);

        let mut out = FfiTransform3D {
            position: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            rotation: FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let get_status = unsafe { acacia_entity_get_transform_3d(entity, &mut out) };
        assert_eq!(get_status, StatusCode::ComponentNotFound);

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }
}

#[cfg(test)]
mod world_space_read_your_writes_tests {
    //! Read-your-writes for the WORLD-space transform getters. The local getters
    //! already merge the per-field overlay (see the `tests` module above); these
    //! tests guard that a script's own write to a world-space property is visible
    //! to a same-frame read of that property (and of derived reads like Forward),
    //! recomputed from the overlaid local transform combined with the parent's
    //! last global. Cross-entity staleness (move a PARENT, read the CHILD same
    //! frame) is an explicit known limitation, documented by
    //! `world_read_of_child_is_stale_when_parent_moved_known_limitation`.

    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::hierarchy::Parent;
    use acacia_ecs::world::World;
    use glam::{Quat, Vec3};

    /// Build a world with the transform + hierarchy components registered.
    fn fresh_world() -> World {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world
    }

    /// Spawn a root entity with the given local transform and a matching global
    /// (as transform propagation would have produced at start-of-phase).
    fn spawn_root(world: &mut World, local: LocalTransform3D) -> FfiEntity {
        let e = world.spawn();
        world.add_component(e, local);
        world.add_component(
            e,
            GlobalTransform3D {
                position: local.position,
                rotation: local.rotation,
                scale: local.scale,
            },
        );
        FfiEntity::from(e)
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32, z: f32) {
        let pos = FfiVec3 { x, y, z };
        let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_transform(entity: FfiEntity, t: FfiTransform3D) {
        let status = unsafe { acacia_entity_set_transform_3d(entity, &t) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn get_global_position(entity: FfiEntity) -> Vec3 {
        let mut out = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_global_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        Vec3::new(out.x, out.y, out.z)
    }

    fn get_global_rotation(entity: FfiEntity) -> Quat {
        let mut out = FfiQuat {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
            w: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_global_rotation_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        Quat::from_xyzw(out.x, out.y, out.z, out.w)
    }

    fn get_global_transform(entity: FfiEntity) -> (Vec3, Quat, Vec3) {
        let mut out = FfiTransform3D {
            position: FfiVec3 {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
            },
            rotation: FfiQuat {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
                w: f32::NAN,
            },
            scale: FfiVec3 {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
            },
        };
        let status = unsafe { acacia_entity_get_global_transform_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        (
            Vec3::new(out.position.x, out.position.y, out.position.z),
            Quat::from_xyzw(
                out.rotation.x,
                out.rotation.y,
                out.rotation.z,
                out.rotation.w,
            ),
            Vec3::new(out.scale.x, out.scale.y, out.scale.z),
        )
    }

    fn assert_vec3_eq(actual: Vec3, expected: Vec3, what: &str) {
        assert!(
            (actual - expected).length() < 1e-4,
            "{what}: expected {expected:?}, got {actual:?}"
        );
    }

    fn assert_quat_eq(actual: Quat, expected: Quat, what: &str) {
        // Quaternions q and -q represent the same rotation.
        let dot = actual.dot(expected).abs();
        assert!(
            dot > 0.9999,
            "{what}: expected {expected:?}, got {actual:?} (|dot|={dot})"
        );
    }

    /// FAILING-FIRST repro for engine finding #48: a root entity's own
    /// same-frame world-position write must be visible to a same-frame
    /// world-position read.
    #[test]
    fn root_world_position_read_your_writes() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, LocalTransform3D::identity());
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // C#'s WorldPosition setter on a root translates to a local-position write.
        set_position(e, 5.0, 6.0, 7.0);
        let got = get_global_position(e);

        assert_vec3_eq(
            got,
            Vec3::new(5.0, 6.0, 7.0),
            "same-frame world-position read must observe own write",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// World-rotation same-frame read-back, plus the derived Forward (+Z) read
    /// that C#'s `Forward` property computes from `WorldRotation`.
    #[test]
    fn root_world_rotation_and_forward_read_your_writes() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, LocalTransform3D::identity());
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // C#'s WorldRotation setter on a root translates to a full local-transform
        // write (LocalRotation reads the local transform then re-sets it).
        let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        set_transform(
            e,
            FfiTransform3D {
                position: FfiVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                rotation: FfiQuat::from(rot),
                scale: FfiVec3 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
            },
        );

        assert_quat_eq(
            get_global_rotation(e),
            rot,
            "same-frame world-rotation read must observe own write",
        );

        // Forward = rotate local +Z by WorldRotation. Rotating +Z by +90deg about
        // Y yields +X.
        let forward = Quat::from(FfiQuat::from(get_global_rotation(e))) * Vec3::Z;
        assert_vec3_eq(
            forward,
            Vec3::X,
            "derived Forward must reflect the just-written world rotation",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Mixed sequence: a LOCAL position write on a root must also be visible to a
    /// same-frame WORLD position read (root local == world), and the full global
    /// transform must merge the overlaid field over the live rotation/scale.
    #[test]
    fn local_write_then_world_read_is_coherent_on_root() {
        let mut world = fresh_world();
        let e = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::from_rotation_z(0.5),
                scale: Vec3::new(2.0, 2.0, 2.0),
            },
        );
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(e, 1.0, 2.0, 3.0);
        let (pos, rot, scale) = get_global_transform(e);

        assert_vec3_eq(
            pos,
            Vec3::new(1.0, 2.0, 3.0),
            "overlaid local position must read through to the world transform",
        );
        assert_quat_eq(
            rot,
            Quat::from_rotation_z(0.5),
            "untouched world rotation must come from the live transform",
        );
        assert_vec3_eq(
            scale,
            Vec3::new(2.0, 2.0, 2.0),
            "untouched world scale must come from the live transform",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// After the frame boundary the deferred write lands in the live world, and a
    /// next-frame world read (post-propagation) agrees with the same-frame
    /// overlaid read. No divergence across the boundary.
    #[test]
    fn world_read_back_agrees_across_frame_boundary() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, LocalTransform3D::identity());
        let entity = acacia_core::Entity::from(e);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        begin_script_overlay();
        set_position(e, 9.0, 8.0, 7.0);
        let same_frame = get_global_position(e);
        end_script_overlay();

        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);
        // Propagation recomputes GlobalTransform3D from the now-live local write.
        world.propagate_transforms_3d();

        let next_frame = world
            .get_component::<GlobalTransform3D>(entity)
            .unwrap()
            .position;
        assert_vec3_eq(
            next_frame,
            same_frame,
            "next-frame world position must match the same-frame overlaid read",
        );
        assert_vec3_eq(next_frame, Vec3::new(9.0, 8.0, 7.0), "write must be live");
    }

    /// A PARENTED entity's own world-position write reads back correctly: the
    /// overlay must NOT double-apply the parent transform. C#'s WorldPosition
    /// setter computes the local from the parent's world, writes local; the world
    /// getter recombines parent-global with overlaid-local to reproduce the value.
    #[test]
    fn parented_world_position_own_read_your_writes() {
        let mut world = fresh_world();
        // Parent translated to (10,0,0), rotated +90deg about Y, uniform scale 2.
        let parent_rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let parent = world.spawn();
        let parent_local = LocalTransform3D {
            position: Vec3::new(10.0, 0.0, 0.0),
            rotation: parent_rot,
            scale: Vec3::new(2.0, 2.0, 2.0),
        };
        world.add_component(parent, parent_local);
        world.add_component(
            parent,
            GlobalTransform3D {
                position: parent_local.position,
                rotation: parent_local.rotation,
                scale: parent_local.scale,
            },
        );

        // Child under that parent, starting at local origin.
        let child = world.spawn();
        world.add_component(child, LocalTransform3D::identity());
        world.add_component(child, GlobalTransform3D::identity());
        world.add_component(child, Parent(parent));
        // Establish the child's start-of-phase global via real propagation.
        world.propagate_transforms_3d();

        let child_ffi = FfiEntity::from(child);
        let parent_global = *world.get_component::<GlobalTransform3D>(parent).unwrap();

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Emulate C#'s WorldPosition setter for a parented node: compute local
        // from desired world and the parent's world, then write local.
        let desired_world = Vec3::new(3.0, 4.0, 5.0);
        let unrotated = parent_global.rotation.inverse() * (desired_world - parent_global.position);
        let local = unrotated / parent_global.scale;
        set_position(child_ffi, local.x, local.y, local.z);

        let got = get_global_position(child_ffi);
        assert_vec3_eq(
            got,
            desired_world,
            "parented own world-write must read back as the written world value (no double parent math)",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// KNOWN LIMITATION (out of scope, documented): moving a PARENT and reading a
    /// CHILD's world position in the SAME frame returns the child's
    /// start-of-phase world value, because the overlay is per-entity and the
    /// child's parent-derived world is only recomputed at propagation. This test
    /// pins the current (stale) behavior so a future cross-entity campaign can
    /// flip it deliberately.
    #[test]
    fn world_read_of_child_is_stale_when_parent_moved_known_limitation() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, LocalTransform3D::identity());
        world.add_component(parent, GlobalTransform3D::identity());

        let child = world.spawn();
        world.add_component(child, LocalTransform3D::identity());
        world.add_component(child, GlobalTransform3D::identity());
        world.add_component(child, Parent(parent));
        world.propagate_transforms_3d();

        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Move the PARENT this frame.
        set_position(parent_ffi, 100.0, 0.0, 0.0);

        // The CHILD (untouched by this script) still reads its start-of-phase
        // world position: the overlay does not propagate to children.
        let child_world = get_global_position(child_ffi);
        assert_vec3_eq(
            child_world,
            Vec3::ZERO,
            "known limitation: child world is stale until propagation (parent move not seen same-frame)",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// An entity the script did not touch (no overlay entry) reads the live
    /// GlobalTransform3D unchanged: the read-through must not perturb the
    /// non-overlaid path.
    #[test]
    fn untouched_entity_reads_live_global_unchanged() {
        let mut world = fresh_world();
        let e = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // No write for `e`.
        let got = get_global_position(e);
        assert_vec3_eq(
            got,
            Vec3::new(1.0, 2.0, 3.0),
            "untouched entity must read its live global position",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }
}
