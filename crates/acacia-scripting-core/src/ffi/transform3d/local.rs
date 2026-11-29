/// The entity's `LocalTransform3D`. During deferred dispatch this script's own
/// pending writes are merged over the live component field-wise, so it
/// observes its own writes.
fn local_transform_3d(entity: FfiEntity) -> Result<LocalTransform3D, StatusCode> {
    access::with_world_status(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let Some(lt) = world.get_component::<LocalTransform3D>(e) else {
            set_last_error("entity has no LocalTransform3D");
            return Err(StatusCode::ComponentNotFound);
        };
        let mut lt = *lt;
        if crate::script_commands::is_deferred()
            && let Some(pending) = crate::script_commands::overlay_get(e)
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

/// Copy the entity's `LocalTransform3D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_transform_3d(
    entity: FfiEntity,
    out: Out<'_, FfiTransform3D>,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_transform_3d called entity={:?}", entity);
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(out, local_transform_3d(entity).map(FfiTransform3D::from))
}

/// Overwrite the entity's `LocalTransform3D` with the value at `transform`.
/// If the entity does not have a `LocalTransform3D`, one is added.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_set_transform_3d(
    entity: FfiEntity,
    transform: In<'_, FfiTransform3D>,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_transform_3d called entity={:?}", entity);
    match required(transform) {
        Ok(&transform) => set_transform_3d(entity, transform),
        Err(err) => report("transform", err),
    }
}

fn set_transform_3d(entity: FfiEntity, ffi_t: FfiTransform3D) -> StatusCode {
    let e = acacia_core::Entity::from(entity);

    // The dimension marker is authoritative: refuse to insert a 3D transform
    // onto a general or 2D node. A node entity that already owns a matching
    // transform is unaffected (a mutate-in-place, not an insert).
    if let Some(status) = access::guard_transform_insert(e, acacia_script_fields::node_guard::DIMENSION_3D) {
        return status;
    }

    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_transform(e, ffi_t);
        access::enqueue(crate::script_commands::CoreCommand::SetTransform {
            entity: e,
            transform: ffi_t,
        });
        return StatusCode::Ok;
    }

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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_teleport_transform_3d(
    entity: FfiEntity,
    transform: In<'_, FfiTransform3D>,
) -> StatusCode {
    match required(transform) {
        Ok(&transform) => teleport_transform_3d(entity, transform),
        Err(err) => report("transform", err),
    }
}

fn teleport_transform_3d(entity: FfiEntity, transform: FfiTransform3D) -> StatusCode {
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
    if let Some(status) = access::guard_transform_insert(entity, acacia_script_fields::node_guard::DIMENSION_3D) {
        return status;
    }
    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_transform(entity, transform);
        access::enqueue(crate::script_commands::CoreCommand::TeleportTransform {
            entity,
            transform,
        });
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_transform_3d_batch(
    entities: *const FfiEntity,
    transforms: *const FfiTransform3D,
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
    each_status(items, statuses, |(entity, value)| {
        set_transform_3d(entity, value)
    })
}

/// Copy the entity's position (from its `LocalTransform3D`) into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_get_position_3d(
    entity: FfiEntity,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_position_3d called entity={:?}", entity);
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(
        out,
        local_transform_3d(entity).map(|lt| FfiVec3::from(lt.position)),
    )
}

/// Set only the position field of the entity's `LocalTransform3D`.
/// The entity must already have a `LocalTransform3D` component.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_entity_set_position_3d(
    entity: FfiEntity,
    position: In<'_, FfiVec3>,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_position_3d called entity={:?}", entity);
    match required(position) {
        Ok(&position) => set_position_3d(entity, position),
        Err(err) => report("position", err),
    }
}

fn set_position_3d(entity: FfiEntity, pos: FfiVec3) -> StatusCode {
    let e = acacia_core::Entity::from(entity);
    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_position(e, glam::Vec3::new(pos.x, pos.y, pos.z));
        access::enqueue(crate::script_commands::CoreCommand::SetPosition {
            entity: e,
            position: [pos.x, pos.y, pos.z],
        });
        return StatusCode::Ok;
    }

    let pos: glam::Vec3 = pos.into();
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_get_position_3d_batch(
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
            local_transform_3d(entity).map(|lt| FfiVec3::from(lt.position)),
        )
    })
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_entity_set_position_3d_batch(
    entities: *const FfiEntity,
    positions: *const FfiVec3,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    // SAFETY: C# passes `entities` as `count` readable entities.
    let entities = match unsafe { slice(entities, count) } {
        Ok(entities) => entities,
        Err(err) => return report("entities", err),
    };
    // SAFETY: C# passes `positions` as `count` readable positions.
    let positions = match unsafe { slice(positions, count) } {
        Ok(positions) => positions,
        Err(err) => return report("positions", err),
    };
    // SAFETY: C# passes `statuses` as `count` writable statuses, or null for none.
    let statuses = match unsafe { query_out_slice(statuses, count) } {
        Ok(statuses) => statuses,
        Err(err) => return report("statuses", err),
    };
    let items = entities.iter().copied().zip(positions.iter().copied());
    each_status(items, statuses, |(entity, value)| {
        set_position_3d(entity, value)
    })
}
