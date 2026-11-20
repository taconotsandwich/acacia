/// The entity's computed world-space 3D transform. Same-frame read-through
/// reflects this script's own and any ancestor's pending writes, composed
/// exactly as propagation will at flush.
fn global_transform_3d(entity: FfiEntity) -> Result<GlobalTransform3D, StatusCode> {
    access::with_world_status(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        if let Some(gt) = overlaid_global_transform_3d(world, e) {
            return Ok(gt);
        }
        match world.get_component::<GlobalTransform3D>(e) {
            Some(gt) => Ok(*gt),
            None => {
                set_last_error("entity has no GlobalTransform3D");
                Err(StatusCode::ComponentNotFound)
            }
        }
    })
}

fn ffi_global_transform_3d(gt: GlobalTransform3D) -> FfiTransform3D {
    FfiTransform3D {
        position: FfiVec3::from(gt.position),
        rotation: FfiQuat::from(gt.rotation),
        scale: FfiVec3::from(gt.scale),
    }
}

/// Copy the entity's `GlobalTransform3D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_global_transform_3d(
    entity: FfiEntity,
    out: Out<'_, FfiTransform3D>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(
        out,
        global_transform_3d(entity).map(ffi_global_transform_3d),
    )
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_transform_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiTransform3D,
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
            global_transform_3d(entity).map(ffi_global_transform_3d),
        )
    })
}

/// Copy the entity's world-space position (from its `GlobalTransform3D`) into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_global_position_3d(
    entity: FfiEntity,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(
        out,
        global_transform_3d(entity).map(|gt| FfiVec3::from(gt.position)),
    )
}

/// Copy the entity's world-space rotation (from its `GlobalTransform3D`) into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_global_rotation_3d(
    entity: FfiEntity,
    out: Out<'_, FfiQuat>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(
        out,
        global_transform_3d(entity).map(|gt| FfiQuat::from(gt.rotation)),
    )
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_position_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec3,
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
        write_result(
            Out::from(slot),
            global_transform_3d(entity).map(|gt| FfiVec3::from(gt.position)),
        )
    })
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_global_rotation_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiQuat,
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
        write_result(
            Out::from(slot),
            global_transform_3d(entity).map(|gt| FfiQuat::from(gt.rotation)),
        )
    })
}
