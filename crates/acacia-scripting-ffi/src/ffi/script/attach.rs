use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::DynamicScriptFields;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiGCHandle, FfiScriptTypeId, StatusCode};

use super::fields::{
    hydrate_resolved_dynamic_fields, resolve_pending_script_fields, script_has_dynamic_fields,
    validate_existing_native_script_storage,
};

struct AttachDispatch {
    bits: u64,
    gc: u64,
    on_awake: Option<acacia_scripting_core::dispatch::OnAwakeFn>,
    on_enable: Option<acacia_scripting_core::dispatch::OnEnableFn>,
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
    let tid = ScriptTypeId::from(type_id);

    let (comp_id, field_blob_comp_id, field_blob_size, mask, disallow_multiple, required_comp_ids) = {
        let stm = match world.get_resource::<ScriptTypeMap>() {
            Some(m) => m,
            None => {
                set_last_error("script type not registered");
                return Err(StatusCode::ScriptNotFound);
            }
        };
        match stm.component_id(tid) {
            Some(cid) => (
                cid,
                stm.field_blob_component_id(tid),
                stm.field_blob_size(tid),
                stm.callback_mask(tid).unwrap_or(CallbackMask::ALL),
                stm.disallow_multiple(tid),
                stm.required_components(tid)
                    .iter()
                    .filter_map(|req_tid| stm.component_id(*req_tid))
                    .collect::<Vec<_>>(),
            ),
            None => {
                set_last_error("script type not registered");
                return Err(StatusCode::ScriptNotFound);
            }
        }
    };

    // Check disallow_multiple: if entity already has this component, reject.
    if disallow_multiple && world.has_component_by_id(e, comp_id) {
        set_last_error(
            "entity already has a script of this type and DisallowMultipleComponent is set",
        );
        return Err(StatusCode::AlreadyExists);
    }

    // Validate RequireComponent: all required scripts must already be attached.
    for req_comp_id in &required_comp_ids {
        if !world.has_component_by_id(e, *req_comp_id) {
            set_last_error(
                "a required component is missing; attach all required \
                 components before this script",
            );
            return Err(StatusCode::MissingRequiredComponent);
        }
    }

    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_awake = dispatcher.on_awake;
    let on_enable = dispatcher.on_enable;

    let bits = (e.generation() as u64) << 32 | e.index() as u64;
    let gc = gc_handle.0;

    validate_existing_native_script_storage(world, e, tid)?;

    let fixed_blob_size = field_blob_comp_id
        .filter(|blob_cid| !world.has_component_by_id(e, *blob_cid))
        .map(|_| field_blob_size);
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
    let (resolved_blob, resolved_dynamic) = match resolved_fields {
        Some(resolved) => (resolved.fixed_blob, resolved.dynamic),
        None => (None, None),
    };

    let slot = ScriptSlot::new(GCHandle::from(gc_handle), bits, mask);
    unsafe {
        let _ = world.add_component_by_id(
            e,
            comp_id,
            &slot as *const ScriptSlot as *const u8,
            std::mem::size_of::<ScriptSlot>(),
        );
    }

    if let Some(resolved) = resolved_dynamic {
        hydrate_resolved_dynamic_fields(world, e, tid, resolved);
    }

    if let (Some(blob_cid), Some(blob)) = (field_blob_comp_id, resolved_blob) {
        unsafe {
            let _ = world.add_component_by_id(e, blob_cid, blob.as_ptr(), field_blob_size);
        }
    }

    Ok(AttachDispatch {
        bits,
        gc,
        on_awake,
        on_enable,
        call_awake: mask.has(CallbackMask::CB_AWAKE),
        call_enable: mask.has(CallbackMask::CB_ON_ENABLE),
    })
}

unsafe fn dispatch_attached_script(dispatch: AttachDispatch) -> StatusCode {
    if dispatch.call_awake {
        if let Some(f) = dispatch.on_awake {
            unsafe { f(dispatch.gc, dispatch.bits) };
        }
    }
    if dispatch.call_enable {
        if let Some(f) = dispatch.on_enable {
            unsafe { f(dispatch.gc, dispatch.bits) };
        }
    }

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

    unsafe { dispatch_attached_script(dispatch) }
}

/// Attach a script instance (identified by its GC handle) to an entity.
///
/// Fails with `StatusCode::EntityDead` if the entity is not alive,
/// `StatusCode::ScriptNotFound` if the type has not been registered via
/// `acacia_script_register_type`, `StatusCode::AlreadyExists` if the entity
/// already has this script type and `DisallowMultipleComponent` is set, or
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
    let dispatch =
        match with_world_mut(|world| attach_script_storage(world, entity, type_id, gc_handle)) {
            Some(Ok(dispatch)) => dispatch,
            Some(Err(status)) => return status,
            None => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        };

    if dispatch.call_awake {
        if let Some(f) = dispatch.on_awake {
            unsafe { f(dispatch.gc, dispatch.bits) };
        }
    }
    if dispatch.call_enable {
        if let Some(f) = dispatch.on_enable {
            unsafe { f(dispatch.gc, dispatch.bits) };
        }
    }

    StatusCode::Ok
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

    let (comp_id, mask) = {
        let stm = match world.get_resource::<ScriptTypeMap>() {
            Some(m) => m,
            None => {
                set_last_error("script not found on entity");
                return StatusCode::ScriptNotFound;
            }
        };
        match stm.component_id(tid) {
            Some(cid) => (cid, stm.callback_mask(tid).unwrap_or(CallbackMask::ALL)),
            None => {
                set_last_error("script not found on entity");
                return StatusCode::ScriptNotFound;
            }
        }
    };

    let (gc, was_enabled) = unsafe {
        match world.get_component_ptr_mut_by_id(e, comp_id) {
            Some(ptr) => {
                let slot = &*(ptr as *const ScriptSlot);
                (slot.gc_handle, slot.enabled != 0)
            }
            None => {
                set_last_error("script not found on entity");
                return StatusCode::ScriptNotFound;
            }
        }
    };
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_disable = dispatcher.on_disable;
    let on_destroy = dispatcher.on_destroy;
    let bits = (e.generation() as u64) << 32 | e.index() as u64;

    if was_enabled && mask.has(CallbackMask::CB_ON_DISABLE) {
        if let Some(f) = on_disable {
            unsafe { f(gc, bits) };
        }
    }

    if mask.has(CallbackMask::CB_DESTROY) {
        if let Some(f) = on_destroy {
            unsafe { f(gc, bits) };
        }
    }

    let field_blob_comp_id = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|m| m.field_blob_component_id(tid));

    let _ = world.remove_component_by_id(e, comp_id);
    if remove_native_fields {
        if let Some(blob_cid) = field_blob_comp_id {
            let _ = world.remove_component_by_id(e, blob_cid);
        }
        let remove_dynamic_component =
            if let Some(dynamic) = world.get_component_mut::<DynamicScriptFields>(e) {
                dynamic.remove_script(tid.0);
                dynamic.is_empty()
            } else {
                false
            };
        if remove_dynamic_component {
            let _ = world.remove_component::<DynamicScriptFields>(e);
        }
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
    enabled: FfiBool,
) -> StatusCode {
    tracing::trace!(
        "acacia_script_set_enabled called entity={:?} type_id={:?} enabled={:?}",
        entity,
        type_id,
        enabled
    );
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let tid = ScriptTypeId::from(type_id);

        let (comp_id, mask) = {
            let stm = match world.get_resource::<ScriptTypeMap>() {
                Some(m) => m,
                None => {
                    set_last_error("no scripts on entity");
                    return StatusCode::ScriptNotFound;
                }
            };
            match stm.component_id(tid) {
                Some(cid) => (cid, stm.callback_mask(tid).unwrap_or(CallbackMask::ALL)),
                None => {
                    set_last_error("script type not found on entity");
                    return StatusCode::ScriptNotFound;
                }
            }
        };

        let new_enabled = bool::from(enabled);
        let (gc, old_enabled) = unsafe {
            match world.get_component_ptr_mut_by_id(e, comp_id) {
                Some(ptr) => {
                    let slot = &mut *(ptr as *mut ScriptSlot);
                    let old = slot.enabled != 0;
                    slot.enabled = if new_enabled { 1 } else { 0 };
                    (slot.gc_handle, old)
                }
                None => {
                    set_last_error("script not found on entity");
                    return StatusCode::ScriptNotFound;
                }
            }
        };

        if old_enabled == new_enabled {
            return StatusCode::Ok;
        }
        let dispatcher = world.resource::<ScriptDispatcher>();
        let on_enable = dispatcher.on_enable;
        let on_disable = dispatcher.on_disable;
        let bits = (e.generation() as u64) << 32 | e.index() as u64;

        if old_enabled && !new_enabled && mask.has(CallbackMask::CB_ON_DISABLE) {
            if let Some(f) = on_disable {
                unsafe { f(gc, bits) };
            }
        } else if !old_enabled && new_enabled && mask.has(CallbackMask::CB_ON_ENABLE) {
            if let Some(f) = on_enable {
                unsafe { f(gc, bits) };
            }
        }

        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
