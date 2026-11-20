/// The entity's computed world-space 2D transform. Same-frame read-through
/// reflects this script's own and any ancestor's pending writes, composed
/// exactly as propagation will at flush.
fn global_transform_2d(entity: FfiEntity) -> Result<GlobalTransform2D, StatusCode> {
    access::with_world_status(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        if let Some(gt) = overlaid_global_transform_2d(world, e) {
            return Ok(gt);
        }
        match world.get_component::<GlobalTransform2D>(e) {
            Some(gt) => Ok(*gt),
            None => {
                set_last_error("entity has no GlobalTransform2D");
                Err(StatusCode::ComponentNotFound)
            }
        }
    })
}

fn global_position_2d(entity: FfiEntity) -> Result<FfiVec2, StatusCode> {
    global_transform_2d(entity).map(|gt| ffi_vec2(gt.position))
}

fn global_rotation_2d(entity: FfiEntity) -> Result<f32, StatusCode> {
    global_transform_2d(entity).map(|gt| gt.rotation)
}

/// Read the entity's computed world-space 2D transform.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_global_transform_2d(
    entity: FfiEntity,
    out: Out<'_, FfiTransform2D>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(
        out,
        global_transform_2d(entity).map(ffi_transform_2d_from_global),
    )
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_transform_2d_batch(
    entities: *const FfiEntity,
    out: *mut FfiTransform2D,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    // SAFETY: C# passes `entities` as `count` readable entities.
    let entities = match unsafe { slice(entities, count) } {
        Ok(entities) => entities,
        Err(err) => return report("entities", err),
    };
    // SAFETY: C# passes `out` as `count` writable transforms.
    let out = match unsafe { out_slice(out, count) } {
        Ok(out) => out,
        Err(err) => return report("out", err),
    };
    // SAFETY: C# passes `statuses` as `count` writable statuses, or null for none.
    let statuses = match unsafe { query_out_slice(statuses, count) } {
        Ok(statuses) => statuses,
        Err(err) => return report("statuses", err),
    };
    let items = entities.iter().copied().zip(out);
    each_status(items, statuses, |(entity, slot)| {
        write_result(
            Out::from(slot),
            global_transform_2d(entity).map(ffi_transform_2d_from_global),
        )
    })
}

/// Read the entity's world-space 2D position.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_global_position_2d(
    entity: FfiEntity,
    out: Out<'_, FfiVec2>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(out, global_position_2d(entity))
}

/// Read the entity's world-space 2D rotation (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_global_rotation_2d(
    entity: FfiEntity,
    out: Out<'_, f32>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(out, global_rotation_2d(entity))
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_position_2d_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec2,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    // SAFETY: C# passes `entities` as `count` readable entities.
    let entities = match unsafe { slice(entities, count) } {
        Ok(entities) => entities,
        Err(err) => return report("entities", err),
    };
    // SAFETY: C# passes `out` as `count` writable positions.
    let out = match unsafe { out_slice(out, count) } {
        Ok(out) => out,
        Err(err) => return report("out", err),
    };
    // SAFETY: C# passes `statuses` as `count` writable statuses, or null for none.
    let statuses = match unsafe { query_out_slice(statuses, count) } {
        Ok(statuses) => statuses,
        Err(err) => return report("statuses", err),
    };
    let items = entities.iter().copied().zip(out);
    each_status(items, statuses, |(entity, slot)| {
        write_result(Out::from(slot), global_position_2d(entity))
    })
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_rotation_2d_batch(
    entities: *const FfiEntity,
    out: *mut f32,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    // SAFETY: C# passes `entities` as `count` readable entities.
    let entities = match unsafe { slice(entities, count) } {
        Ok(entities) => entities,
        Err(err) => return report("entities", err),
    };
    // SAFETY: C# passes `out` as `count` writable rotations.
    let out = match unsafe { out_slice(out, count) } {
        Ok(out) => out,
        Err(err) => return report("out", err),
    };
    // SAFETY: C# passes `statuses` as `count` writable statuses, or null for none.
    let statuses = match unsafe { query_out_slice(statuses, count) } {
        Ok(statuses) => statuses,
        Err(err) => return report("statuses", err),
    };
    let items = entities.iter().copied().zip(out);
    each_status(items, statuses, |(entity, slot)| {
        write_result(Out::from(slot), global_rotation_2d(entity))
    })
}
