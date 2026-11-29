/// The entity's `LocalTransform2D`. During deferred dispatch this script's own
/// pending writes are merged over the live component field-wise, so it
/// observes its own writes.
fn local_transform_2d(entity: FfiEntity) -> Result<LocalTransform2D, StatusCode> {
    access::with_world_status(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let Some(lt) = world.get_component::<LocalTransform2D>(e) else {
            set_last_error("entity has no LocalTransform2D");
            return Err(StatusCode::ComponentNotFound);
        };
        let mut lt = *lt;
        if crate::script_commands::is_deferred()
            && let Some(pending) = crate::script_commands::overlay_get_2d(e)
        {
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
        Ok(lt)
    })
}

fn local_position_2d(entity: FfiEntity) -> Result<FfiVec2, StatusCode> {
    local_transform_2d(entity).map(|lt| ffi_vec2(lt.position))
}

fn local_rotation_2d(entity: FfiEntity) -> Result<f32, StatusCode> {
    local_transform_2d(entity).map(|lt| lt.rotation)
}

/// Copy the entity's `LocalTransform2D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_transform_2d(
    entity: FfiEntity,
    out: Out<'_, FfiTransform2D>,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_transform_2d called entity={:?}", entity);
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(out, local_transform_2d(entity).map(ffi_transform_2d))
}

/// Overwrite the entity's `LocalTransform2D`. Adds the component if absent.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_set_transform_2d(
    entity: FfiEntity,
    transform: In<'_, FfiTransform2D>,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_transform_2d called entity={:?}", entity);
    match required(transform) {
        Ok(&transform) => set_transform_2d(entity, transform),
        Err(err) => report("transform", err),
    }
}

fn set_transform_2d(entity: FfiEntity, ffi_t: FfiTransform2D) -> StatusCode {
    let e = acacia_core::Entity::from(entity);

    // The dimension marker is authoritative: refuse to insert a 2D transform
    // onto a general or 3D node.
    if let Some(status) = access::guard_transform_insert(e, acacia_script_fields::node_guard::DIMENSION_2D) {
        return status;
    }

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

/// Overwrite a batch of entities' `LocalTransform2D` components.
///
/// Each item follows [`acacia_entity_set_transform_2d`] semantics, including
/// deferred read-through overlay recording and node-dimension guards. When
/// `statuses` is non-null, it receives one status per item. The return value is
/// `Ok` only when every item succeeds; otherwise it is the first failing item
/// status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `transforms` must point to `count` readable
/// `FfiTransform2D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_transform_2d_batch(
    entities: *const FfiEntity,
    transforms: *const FfiTransform2D,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    // SAFETY: C# passes `entities` as `count` readable entities.
    let entities = match unsafe { slice(entities, count) } {
        Ok(entities) => entities,
        Err(err) => return report("entities", err),
    };
    // SAFETY: C# passes `transforms` as `count` readable transforms.
    let transforms = match unsafe { slice(transforms, count) } {
        Ok(transforms) => transforms,
        Err(err) => return report("transforms", err),
    };
    // SAFETY: C# passes `statuses` as `count` writable statuses, or null for none.
    let statuses = match unsafe { query_out_slice(statuses, count) } {
        Ok(statuses) => statuses,
        Err(err) => return report("statuses", err),
    };
    let items = entities.iter().copied().zip(transforms.iter().copied());
    each_status(items, statuses, |(entity, transform)| {
        set_transform_2d(entity, transform)
    })
}

/// Read the position component of the entity's `LocalTransform2D`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_position_2d(
    entity: FfiEntity,
    out: Out<'_, FfiVec2>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(out, local_position_2d(entity))
}

/// Write the position component of the entity's `LocalTransform2D`. The entity
/// must already have a `LocalTransform2D` component.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_set_position_2d(
    entity: FfiEntity,
    position: In<'_, FfiVec2>,
) -> StatusCode {
    match required(position) {
        Ok(&position) => set_position_2d(entity, position),
        Err(err) => report("position", err),
    }
}

fn set_position_2d(entity: FfiEntity, position: FfiVec2) -> StatusCode {
    let pos = vec2_from_ffi(position);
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
        w.get_component::<LocalTransform2D>(e).map(|value| *value)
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

/// Read local 2D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_get_position_2d`] semantics. When
/// `statuses` is non-null, it receives one status per item. Failed items leave
/// the corresponding output position unchanged. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec2`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_position_2d_batch(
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
    // SAFETY: C# passes `out` as `count` writable values.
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
        write_result(Out::from(slot), local_position_2d(entity))
    })
}

/// Write local 2D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_set_position_2d`] semantics, including
/// deferred read-through overlay recording. When `statuses` is non-null, it
/// receives one status per item. The return value is `Ok` only when every item
/// succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `positions` must point to `count` readable `FfiVec2`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_position_2d_batch(
    entities: *const FfiEntity,
    positions: *const FfiVec2,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    // SAFETY: C# passes `entities` as `count` readable entities.
    let entities = match unsafe { slice(entities, count) } {
        Ok(entities) => entities,
        Err(err) => return report("entities", err),
    };
    // SAFETY: C# passes `positions` as `count` readable values.
    let positions = match unsafe { slice(positions, count) } {
        Ok(values) => values,
        Err(err) => return report("positions", err),
    };
    // SAFETY: C# passes `statuses` as `count` writable statuses, or null for none.
    let statuses = match unsafe { query_out_slice(statuses, count) } {
        Ok(statuses) => statuses,
        Err(err) => return report("statuses", err),
    };
    let items = entities.iter().copied().zip(positions.iter().copied());
    each_status(items, statuses, |(entity, value)| {
        set_position_2d(entity, value)
    })
}

/// Read the entity's local 2D rotation (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_rotation_2d(
    entity: FfiEntity,
    out: Out<'_, f32>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(out, local_rotation_2d(entity))
}

/// Write the entity's local 2D rotation (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_set_rotation_2d(
    entity: FfiEntity,
    rotation: In<'_, f32>,
) -> StatusCode {
    match required(rotation) {
        Ok(&rotation) => set_rotation_2d(entity, rotation),
        Err(err) => report("rotation", err),
    }
}

fn set_rotation_2d(entity: FfiEntity, new_rot: f32) -> StatusCode {
    let e = acacia_core::Entity::from(entity);

    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_rotation_2d(e, new_rot);
        access::enqueue(crate::script_commands::CoreCommand::SetRotation2D {
            entity: e,
            rotation: new_rot,
        });
        return StatusCode::Ok;
    }

    if let Some(lt) =
        with_world(|w| w.get_component::<LocalTransform2D>(e).map(|value| *value)).flatten()
    {
        let mut updated = lt;
        updated.rotation = new_rot;
        access::insert_component(e, updated)
    } else {
        set_last_error("entity has no LocalTransform2D");
        StatusCode::ComponentNotFound
    }
}

/// Read local 2D rotations for a batch of entities.
///
/// Each item follows [`acacia_entity_get_rotation_2d`] semantics. When
/// `statuses` is non-null, it receives one status per item. Failed items leave
/// the corresponding output rotation unchanged. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `f32` values.
/// `statuses`, when non-null, must point to `count` writable `StatusCode`
/// values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_rotation_2d_batch(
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
    // SAFETY: C# passes `out` as `count` writable values.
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
        write_result(Out::from(slot), local_rotation_2d(entity))
    })
}

/// Write local 2D rotations for a batch of entities.
///
/// Each item follows [`acacia_entity_set_rotation_2d`] semantics, including
/// deferred read-through overlay recording. When `statuses` is non-null, it
/// receives one status per item. The return value is `Ok` only when every item
/// succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `rotations` must point to `count` readable `f32`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_rotation_2d_batch(
    entities: *const FfiEntity,
    rotations: *const f32,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    // SAFETY: C# passes `entities` as `count` readable entities.
    let entities = match unsafe { slice(entities, count) } {
        Ok(entities) => entities,
        Err(err) => return report("entities", err),
    };
    // SAFETY: C# passes `rotations` as `count` readable values.
    let rotations = match unsafe { slice(rotations, count) } {
        Ok(values) => values,
        Err(err) => return report("rotations", err),
    };
    // SAFETY: C# passes `statuses` as `count` writable statuses, or null for none.
    let statuses = match unsafe { query_out_slice(statuses, count) } {
        Ok(statuses) => statuses,
        Err(err) => return report("statuses", err),
    };
    let items = entities.iter().copied().zip(rotations.iter().copied());
    each_status(items, statuses, |(entity, value)| {
        set_rotation_2d(entity, value)
    })
}
