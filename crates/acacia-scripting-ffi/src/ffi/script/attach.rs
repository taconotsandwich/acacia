use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::managed_dispatch::{
    dispatch_controls, dispatch_or_defer_controls, DispatchControlBatch,
};
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_packet::{
    DispatchAttachmentEntry, DispatchLifecycleEntry, ScriptDispatchControl,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiGCHandle, FfiScriptTypeId, StatusCode};
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore, ManagedScriptStoreError};

use super::fields::{
    hydrate_resolved_dynamic_fields_value, pending_script_enabled, resolve_pending_script_fields,
    script_has_dynamic_fields, validate_existing_native_script_storage,
};
use super::handles::collect_live_gc_handles;

struct AttachDispatch {
    bits: u64,
    gc: u64,
    script_type_id: u64,
    attachment_identity: u64,
    enabled: bool,
    call_awake: bool,
    call_enable: bool,
}

fn attach_script_storage(
    world: &mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    gc_handle: FfiGCHandle,
) -> Result<AttachDispatch, StatusCode> {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if gc_handle.0 == 0 {
        set_last_error("script GC handle must be nonzero");
        return Err(StatusCode::InvalidArgument);
    }
    let tid = ScriptTypeId::from(type_id);

    let (type_name, field_blob_size, mask, required_types) = {
        let stm = match world.get_resource::<ScriptTypeMap>() {
            Some(m) => m,
            None => {
                set_last_error("script type not registered");
                return Err(StatusCode::ScriptNotFound);
            }
        };
        if stm.is_registered(tid) {
            (
                stm.type_name(tid)
                    .expect("registered script type has a canonical name")
                    .to_owned(),
                stm.field_blob_size(tid),
                stm.callback_mask(tid).unwrap_or(CallbackMask::ALL),
                stm.required_components(tid).to_vec(),
            )
        } else {
            set_last_error("script type not registered");
            return Err(StatusCode::ScriptNotFound);
        }
    };

    let already_attached = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.get(e, tid))
        .is_some_and(|entry| entry.slot().gc_handle != 0);
    if already_attached {
        set_last_error("entity already has a script of this type");
        return Err(StatusCode::AlreadyExists);
    }

    for required_type in &required_types {
        let present = world
            .get_resource::<ManagedScriptStore>()
            .and_then(|store| store.get(e, *required_type))
            .is_some_and(|entry| entry.slot().gc_handle != 0);
        if !present {
            set_last_error(
                "a required component is missing; attach all required \
                 components before this script",
            );
            return Err(StatusCode::MissingRequiredComponent);
        }
    }

    let live_handles = collect_live_gc_handles(world).map_err(|error| {
        set_last_error(&format!("invalid live GC-handle ownership: {error}"));
        StatusCode::InvalidHandle
    })?;
    if live_handles.contains(&gc_handle.0) {
        set_last_error("script GC handle is already owned by another live managed object");
        return Err(StatusCode::InvalidHandle);
    }

    let bits = (e.generation() as u64) << 32 | e.index() as u64;
    let gc = gc_handle.0;

    validate_existing_native_script_storage(world, e, tid)?;

    if world.get_resource::<ManagedScriptStore>().is_none() {
        world.insert_resource(ManagedScriptStore::new());
    }

    let fixed_blob_size = (field_blob_size != 0).then_some(field_blob_size);
    let has_dynamic_fields = script_has_dynamic_fields(world, tid);
    let has_field_map_entry = world
        .get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
        .and_then(|field_map| field_map.get_by_id(tid.0))
        .is_some();
    let resolved_fields = if fixed_blob_size.is_some() || has_dynamic_fields || has_field_map_entry
    {
        Some(resolve_pending_script_fields(
            world,
            e,
            tid,
            fixed_blob_size,
            has_dynamic_fields,
        )?)
    } else {
        None
    };
    let (resolved_blob, mut resolved_dynamic) = match resolved_fields {
        Some(resolved) => (resolved.fixed_blob, resolved.dynamic),
        None => (None, None),
    };

    let mut slot = ScriptSlot::new(GCHandle::from(gc_handle), bits, mask);
    slot.enabled = u8::from(pending_script_enabled(world, e, &type_name));
    let fixed = resolved_blob.unwrap_or_default();
    let (inserted, revisions_before) = {
        let store = world.resource_mut::<ManagedScriptStore>();
        let revisions_before = store.revisions();
        let inserted = match store.adopt_neutralized(e, tid, slot, field_blob_size) {
            Ok(true) => false,
            Ok(false) => {
                store
                    .insert(
                        e,
                        tid,
                        ManagedScriptEntry::new(slot, fixed),
                        field_blob_size,
                    )
                    .map_err(|error| {
                        set_last_error(&format!(
                            "could not attach managed script storage: {error:?}"
                        ));
                        StatusCode::InternalError
                    })?;
                true
            }
            Err(ManagedScriptStoreError::AlreadyAttached) => {
                set_last_error("entity already has a script of this type");
                return Err(StatusCode::AlreadyExists);
            }
            Err(error) => {
                set_last_error(&format!(
                    "could not adopt managed script storage: {error:?}"
                ));
                return Err(StatusCode::InternalError);
            }
        };
        (inserted, revisions_before)
    };
    if inserted {
        if let Some(resolved) = resolved_dynamic.take() {
            let fields = world
                .resource_mut::<ManagedScriptStore>()
                .dynamic_fields_mut(e)
                .expect("new script entry owns dynamic storage");
            hydrate_resolved_dynamic_fields_value(fields, tid, resolved);
        }
    }
    let authoritative_slot = *world
        .resource::<ManagedScriptStore>()
        .get(e, tid)
        .expect("attached script storage is present")
        .slot();
    let lifecycle_active = authoritative_slot.is_enabled() && world.is_active_in_hierarchy(e);
    world
        .resource_mut::<ManagedScriptStore>()
        .set_lifecycle_active(e, tid, lifecycle_active)
        .expect("attached script storage is present");
    crate::systems::index_attached_script(world, e, tid, revisions_before);
    let attachment_identity = world
        .resource::<ManagedScriptStore>()
        .get(e, tid)
        .expect("attached script storage is present")
        .attachment_identity();
    assert_ne!(attachment_identity, 0);

    Ok(AttachDispatch {
        bits,
        gc,
        script_type_id: tid.0,
        attachment_identity,
        enabled: authoritative_slot.is_enabled(),
        call_awake: mask.has(CallbackMask::CB_AWAKE),
        call_enable: lifecycle_active,
    })
}

fn dispatch_attached_script(world: &mut acacia_ecs::World, dispatch: AttachDispatch) -> StatusCode {
    let attachment = DispatchAttachmentEntry {
        gc_handle: dispatch.gc,
        entity_bits: dispatch.bits,
        script_type_id: dispatch.script_type_id,
        attachment_identity: dispatch.attachment_identity,
        enabled: u8::from(dispatch.enabled),
    };
    let entry = DispatchLifecycleEntry {
        gc_handle: dispatch.gc,
        entity_bits: dispatch.bits,
        script_type_id: dispatch.script_type_id,
    };
    let mut controls = Vec::with_capacity(3);
    controls.push(DispatchControlBatch::Attachments {
        entries: vec![attachment],
    });
    if dispatch.call_awake {
        controls.push(DispatchControlBatch::Lifecycle {
            control: ScriptDispatchControl::Awake,
            entries: vec![entry],
        });
    }
    if dispatch.call_enable {
        controls.push(DispatchControlBatch::Lifecycle {
            control: ScriptDispatchControl::Enable,
            entries: vec![entry],
        });
    }
    dispatch_controls(world, &controls);

    StatusCode::Ok
}

/// Attach a script from Rust code that already owns the world.
///
/// # Safety
///
/// `world` must be non-null and valid for the duration of the call. If script
/// callbacks re-enter FFI, the caller must already have installed the same
/// world pointer in the scripting dispatch context.
pub unsafe fn acacia_script_attach_to_world(
    world: *mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    gc_handle: FfiGCHandle,
) -> StatusCode {
    if world.is_null() {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    }

    let dispatch = {
        let world_ref = unsafe { &mut *world };
        match attach_script_storage(world_ref, entity, type_id, gc_handle) {
            Ok(dispatch) => dispatch,
            Err(status) => return status,
        }
    };

    dispatch_attached_script(unsafe { &mut *world }, dispatch)
}

/// Attach a script instance (identified by its GC handle) to an entity.
///
/// Fails with `StatusCode::EntityDead` if the entity is not alive,
/// `StatusCode::ScriptNotFound` if the type has not been registered via
/// `acacia_script_register_type`, `StatusCode::AlreadyExists` if the entity
/// already has this script type, or
/// `StatusCode::MissingRequiredComponent` if any required component
/// (declared via `acacia_script_set_required_components`) is absent.
#[no_mangle]
pub extern "C" fn acacia_script_attach(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    gc_handle: FfiGCHandle,
) -> StatusCode {
    tracing::trace!(
        "acacia_script_attach called entity={:?} type_id={:?}",
        entity,
        type_id
    );
    let (world, dispatch) = match with_world_mut(|world| {
        attach_script_storage(world, entity, type_id, gc_handle)
            .map(|dispatch| (world as *mut acacia_ecs::World, dispatch))
    }) {
        Some(Ok(result)) => result,
        Some(Err(status)) => return status,
        None => {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        }
    };

    dispatch_attached_script(unsafe { &mut *world }, dispatch)
}

/// Remove a script instance from an entity by type id.
///
/// Returns `StatusCode::ScriptNotFound` if the entity has no script of that type.
#[no_mangle]
pub extern "C" fn acacia_script_detach(entity: FfiEntity, type_id: FfiScriptTypeId) -> StatusCode {
    tracing::trace!(
        "acacia_script_detach called entity={:?} type_id={:?}",
        entity,
        type_id
    );
    match with_world_mut(|world| detach_script_storage(world, entity, type_id, true)) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

pub unsafe fn acacia_script_detach_for_reload_from_world(
    world: *mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
) -> StatusCode {
    if world.is_null() {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    }
    detach_script_storage(unsafe { &mut *world }, entity, type_id, false)
}

pub unsafe fn acacia_script_remove_placeholder_from_world(
    world: *mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
) -> StatusCode {
    if world.is_null() {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    }
    let world = unsafe { &mut *world };
    let entity = acacia_core::Entity::from(entity);
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return StatusCode::EntityDead;
    }
    let script_type_id = ScriptTypeId::from(type_id);
    let Some(entry) = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.get(entity, script_type_id))
    else {
        set_last_error("script placeholder not found on entity");
        return StatusCode::ScriptNotFound;
    };
    if entry.slot().gc_handle != 0 {
        set_last_error("live managed script must use the detach path");
        return StatusCode::InvalidHandle;
    }
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type_id);
    crate::systems::remove_indexed_script(world, entity, script_type_id, revisions_before);
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    if let Err(error) = super::packet::script_owner_removed(world, entity_bits, script_type_id.0) {
        set_last_error(&format!(
            "script storage epoch exhausted while removing placeholder: {error}"
        ));
        return StatusCode::InternalError;
    }
    StatusCode::Ok
}

fn detach_script_storage(
    world: &mut acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    remove_native_fields: bool,
) -> StatusCode {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        set_last_error("entity is not alive");
        return StatusCode::EntityDead;
    }
    let tid = ScriptTypeId::from(type_id);

    let (gc, was_lifecycle_active) = {
        let Some(entry) = world
            .get_resource::<ManagedScriptStore>()
            .and_then(|store| store.get(e, tid))
        else {
            set_last_error("script not found on entity");
            return StatusCode::ScriptNotFound;
        };
        let slot = entry.slot();
        if slot.gc_handle == 0 {
            set_last_error("script not found on entity");
            return StatusCode::ScriptNotFound;
        }
        (slot.gc_handle, entry.is_lifecycle_active())
    };
    let bits = (e.generation() as u64) << 32 | e.index() as u64;
    let entry = DispatchLifecycleEntry {
        gc_handle: gc,
        entity_bits: bits,
        script_type_id: tid.0,
    };
    let mut controls = Vec::with_capacity(2);
    if was_lifecycle_active {
        controls.push(DispatchControlBatch::Lifecycle {
            control: ScriptDispatchControl::Disable,
            entries: vec![entry],
        });
    }
    controls.push(DispatchControlBatch::Lifecycle {
        control: ScriptDispatchControl::Destroy,
        entries: vec![entry],
    });
    dispatch_controls(world, &controls);

    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    if remove_native_fields {
        world.resource_mut::<ManagedScriptStore>().remove(e, tid);
    } else {
        world
            .resource_mut::<ManagedScriptStore>()
            .neutralize(e, tid);
    }
    crate::systems::remove_indexed_script(world, e, tid, revisions_before);

    if let Err(error) = super::packet::script_owner_removed(world, bits, tid.0) {
        let message = format!("script storage epoch exhausted during detach: {error}");
        set_last_error(&message);
        acacia_scripting_core::script_fatal::report(
            acacia_scripting_core::script_fatal::EngineAccessFatal {
                violation: acacia_scripting_core::script_fatal::EngineAccessViolation::Unknown,
                entity_bits: bits,
                script_type_id: tid.0,
                message,
            },
        );
        return StatusCode::InternalError;
    }

    StatusCode::Ok
}

/// Enable or disable a script instance on an entity.
///
/// Returns `StatusCode::ScriptNotFound` if no script of that type is attached.
#[no_mangle]
pub extern "C" fn acacia_script_set_enabled(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    attachment_identity: u64,
    enabled: FfiBool,
) -> StatusCode {
    tracing::trace!(
        "acacia_script_set_enabled called entity={:?} type_id={:?} attachment_identity={:?} enabled={:?}",
        entity,
        type_id,
        attachment_identity,
        enabled
    );
    match with_world_mut(|world| {
        if attachment_identity == 0 {
            set_last_error("script attachment identity must be nonzero");
            return StatusCode::InvalidArgument;
        }
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let tid = ScriptTypeId::from(type_id);

        {
            let stm = match world.get_resource::<ScriptTypeMap>() {
                Some(m) => m,
                None => {
                    set_last_error("no scripts on entity");
                    return StatusCode::ScriptNotFound;
                }
            };
            if !stm.is_registered(tid) {
                set_last_error("script type not found on entity");
                return StatusCode::ScriptNotFound;
            }
        }

        let new_enabled = bool::from(enabled);
        let new_lifecycle_active = new_enabled && world.is_active_in_hierarchy(e);
        let (gc, old_enabled, old_lifecycle_active, revisions_before) = {
            let Some(store) = world.get_resource_mut::<ManagedScriptStore>() else {
                set_last_error("script not found on entity");
                return StatusCode::ScriptNotFound;
            };
            let Some(entry) = store.get(e, tid) else {
                set_last_error("script not found on entity");
                return StatusCode::ScriptNotFound;
            };
            let slot = entry.slot();
            if slot.gc_handle == 0 {
                set_last_error("script not found on entity");
                return StatusCode::ScriptNotFound;
            }
            if entry.attachment_identity() != attachment_identity {
                set_last_error("script attachment identity is stale");
                return StatusCode::InvalidHandle;
            }
            let gc_handle = slot.gc_handle;
            let old_lifecycle_active = entry.is_lifecycle_active();
            let revisions_before = store.revisions();
            let old_enabled = store
                .set_enabled(e, tid, new_enabled)
                .expect("script entry was checked above");
            if old_enabled != new_enabled {
                store
                    .set_lifecycle_active(e, tid, new_lifecycle_active)
                    .expect("script entry was checked above");
            }
            (
                gc_handle,
                old_enabled,
                old_lifecycle_active,
                revisions_before,
            )
        };

        if old_enabled == new_enabled {
            return StatusCode::Ok;
        }
        crate::systems::set_indexed_enabled(world, e, tid, new_enabled, revisions_before);
        let bits = (e.generation() as u64) << 32 | e.index() as u64;
        let entry = DispatchLifecycleEntry {
            gc_handle: gc,
            entity_bits: bits,
            script_type_id: tid.0,
        };
        let mut controls = vec![DispatchControlBatch::Attachments {
            entries: vec![DispatchAttachmentEntry {
                gc_handle: gc,
                entity_bits: bits,
                script_type_id: tid.0,
                attachment_identity,
                enabled: u8::from(new_enabled),
            }],
        }];
        if old_lifecycle_active && !new_lifecycle_active {
            controls.push(DispatchControlBatch::Lifecycle {
                control: ScriptDispatchControl::Disable,
                entries: vec![entry],
            });
        } else if !old_lifecycle_active && new_lifecycle_active {
            controls.push(DispatchControlBatch::Lifecycle {
                control: ScriptDispatchControl::Enable,
                entries: vec![entry],
            });
        }
        dispatch_or_defer_controls(world, controls);

        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
