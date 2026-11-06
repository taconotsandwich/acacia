/// Copy the entity's `GlobalTransform3D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform3D`. Must not be null.
#[unsafe(no_mangle)]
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

/// Copy a batch of entities' `GlobalTransform3D` values.
///
/// Each item follows [`acacia_entity_get_global_transform_3d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// transform unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable
/// `FfiTransform3D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_transform_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiTransform3D,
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

    for (index, (&entity, out_transform)) in entities.iter().zip(out.iter_mut()).enumerate() {
        let status = unsafe { acacia_entity_get_global_transform_3d(entity, out_transform) };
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

/// Copy the entity's world-space position (from its `GlobalTransform3D`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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

/// Copy world-space 3D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_get_global_position_3d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// position unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec3`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_position_3d_batch(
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
        let status = unsafe { acacia_entity_get_global_position_3d(entity, out_position) };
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

/// Copy world-space 3D rotations for a batch of entities.
///
/// Each item follows [`acacia_entity_get_global_rotation_3d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// rotation unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiQuat`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_rotation_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiQuat,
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

    for (index, (&entity, out_rotation)) in entities.iter().zip(out.iter_mut()).enumerate() {
        let status = unsafe { acacia_entity_get_global_rotation_3d(entity, out_rotation) };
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
