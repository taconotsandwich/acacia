/// Read the entity's computed world-space 2D transform.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform2D`. Must not be null.
#[unsafe(no_mangle)]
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
        // Same-frame read-through: reflect this script's own and any ancestor's
        // pending writes, composed exactly as propagation will at flush.
        if let Some(gt) = overlaid_global_transform_2d(world, e) {
            unsafe { *out = ffi_transform_2d_from_global(gt) };
            return StatusCode::Ok;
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

/// Copy a batch of entities' `GlobalTransform2D` values.
///
/// Each item follows [`acacia_entity_get_global_transform_2d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// transform unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable
/// `FfiTransform2D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_transform_2d_batch(
    entities: *const FfiEntity,
    out: *mut FfiTransform2D,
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
        let status = unsafe { acacia_entity_get_global_transform_2d(entity, out_transform) };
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

/// Read the entity's world-space 2D position.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec2`. Must not be null.
#[unsafe(no_mangle)]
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
        // Same-frame read-through: reflect this script's own and any ancestor's
        // pending writes, composed exactly as propagation will at flush.
        if let Some(gt) = overlaid_global_transform_2d(world, e) {
            unsafe { *out = ffi_vec2(gt.position) };
            return StatusCode::Ok;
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
#[unsafe(no_mangle)]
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
        // Same-frame read-through: reflect this script's own and any ancestor's
        // pending writes, composed exactly as propagation will at flush.
        if let Some(gt) = overlaid_global_transform_2d(world, e) {
            unsafe { *out = gt.rotation };
            return StatusCode::Ok;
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

/// Read world-space 2D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_get_global_position_2d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// position unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec2`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_position_2d_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec2,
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
        let status = unsafe { acacia_entity_get_global_position_2d(entity, out_position) };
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

/// Read world-space 2D rotations for a batch of entities.
///
/// Each item follows [`acacia_entity_get_global_rotation_2d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// rotation unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `f32` values.
/// `statuses`, when non-null, must point to `count` writable `StatusCode`
/// values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_rotation_2d_batch(
    entities: *const FfiEntity,
    out: *mut f32,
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
        let status = unsafe { acacia_entity_get_global_rotation_2d(entity, out_rotation) };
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
