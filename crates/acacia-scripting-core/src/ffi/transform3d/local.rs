/// Copy the entity's `LocalTransform3D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform3D`. Must not be null.
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_transform_3d(
    entity: FfiEntity,
    transform: *const FfiTransform3D,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_transform_3d called entity={:?}", entity);
    if transform.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let e = acacia_core::Entity::from(entity);

    // The dimension marker is authoritative: refuse to insert a 3D transform
    // onto a general or 2D node. A node entity that already owns a matching
    // transform is unaffected (a mutate-in-place, not an insert).
    if let Some(status) = access::guard_transform_insert(e, crate::node_guard::DIMENSION_3D) {
        return status;
    }

    if crate::script_commands::is_deferred() {
        let ffi_t = unsafe { *transform };
        crate::script_commands::overlay_record_transform(e, ffi_t);
        access::enqueue(crate::script_commands::CoreCommand::SetTransform {
            entity: e,
            transform: ffi_t,
        });
        return StatusCode::Ok;
    }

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

/// Set the entity's local pose without its jump contributing object motion.
///
/// # Safety
///
/// `transform` must point to a valid, readable `FfiTransform3D`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_teleport_transform_3d(
    entity: FfiEntity,
    transform: *const FfiTransform3D,
) -> StatusCode {
    if transform.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let entity = acacia_core::Entity::from(entity);
    // Refusal must precede overlay/enqueue, not merely the eventual flush.
    match with_world(|world| world.validate_transform_motion_write(entity)) {
        Some(Ok(())) => {}
        Some(Err(error)) => return teleport_status(Err(error)),
        None => {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        }
    }
    if let Some(status) = access::guard_transform_insert(entity, crate::node_guard::DIMENSION_3D) {
        return status;
    }
    let transform = unsafe { *transform };
    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_transform(entity, transform);
        access::enqueue(crate::script_commands::CoreCommand::TeleportTransform { entity, transform });
        return StatusCode::Ok;
    }
    with_world_mut(|world| teleport_status(world.teleport_transform_3d(entity, transform.into())))
        .unwrap_or_else(|| {
            set_last_error("no exclusive world access");
            StatusCode::InternalError
        })
}

/// Overwrite a batch of entities' `LocalTransform3D` components.
///
/// Each item follows [`acacia_entity_set_transform_3d`] semantics, including
/// deferred read-through overlay recording and node-dimension guards. When
/// `statuses` is non-null, it receives one status per item. The return value is
/// `Ok` only when every item succeeds; otherwise it is the first failing item
/// status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `transforms` must point to `count` readable
/// `FfiTransform3D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_transform_3d_batch(
    entities: *const FfiEntity,
    transforms: *const FfiTransform3D,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if transforms.is_null() {
        set_last_error("null transforms pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let transforms = unsafe { std::slice::from_raw_parts(transforms, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, transform)) in entities.iter().zip(transforms.iter()).enumerate() {
        let status = unsafe { acacia_entity_set_transform_3d(entity, transform) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Copy the entity's position (from its `LocalTransform3D`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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

/// Copy local 3D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_get_position_3d`] semantics. When
/// `statuses` is non-null, it receives one status per item. Failed items leave
/// the corresponding output position unchanged. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec3`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_position_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec3,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out = unsafe { std::slice::from_raw_parts_mut(out, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, out_position)) in entities.iter().zip(out.iter_mut()).enumerate() {
        let status = unsafe { acacia_entity_get_position_3d(entity, out_position) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Set local 3D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_set_position_3d`] semantics, including
/// deferred read-through overlay recording. When `statuses` is non-null, it
/// receives one status per item. The return value is `Ok` only when every item
/// succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `positions` must point to `count` readable `FfiVec3`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_position_3d_batch(
    entities: *const FfiEntity,
    positions: *const FfiVec3,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if positions.is_null() {
        set_last_error("null positions pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let positions = unsafe { std::slice::from_raw_parts(positions, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, position)) in entities.iter().zip(positions.iter()).enumerate() {
        let status = unsafe { acacia_entity_set_position_3d(entity, position) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}
