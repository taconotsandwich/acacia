use std::alloc::Layout;

use acacia_core::ComponentTypeId;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::field_map::FieldMapResource;
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{FfiScriptTypeId, StatusCode};

use super::fields::register_field_blob_layout;

/// Begin one fresh transactional managed script registration set.
#[no_mangle]
pub extern "C" fn acacia_script_registration_begin() -> StatusCode {
    match with_world_mut(|world| {
        if world.get_resource::<ScriptTypeMap>().is_none() {
            world.insert_resource(ScriptTypeMap::new());
        }
        world
            .resource_mut::<ScriptTypeMap>()
            .begin_registration_set();
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Register a C# script type with the ScriptHost so that instances can be
/// attached to entities.
///
/// # Safety
///
/// `name_ptr` must point to valid UTF-8 bytes of length `name_len`. `name_len`
/// must be non-negative.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_register_type(
    type_id: FfiScriptTypeId,
    layout_fingerprint: u64,
    name_ptr: *const u8,
    name_len: i32,
    callback_mask: u8,
) -> StatusCode {
    tracing::trace!(
        "acacia_script_register_type called type_id={:?} layout_fingerprint={:#018x} name_len={} callback_mask={}",
        type_id,
        layout_fingerprint,
        name_len,
        callback_mask
    );
    if layout_fingerprint == 0 {
        set_last_error("script layout fingerprint must be nonzero");
        return StatusCode::InvalidArgument;
    }
    if name_ptr.is_null() || name_len <= 0 {
        set_last_error("invalid or empty name pointer/length");
        return StatusCode::InvalidArgument;
    }

    let name = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(name_ptr, name_len as usize)
    }) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("name is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        if world.get_resource::<ScriptTypeMap>().is_none() {
            world.insert_resource(ScriptTypeMap::new());
        }
        let registration_set_active = world.resource::<ScriptTypeMap>().registration_set_active();

        if !registration_set_active {
            if let Some(field_map) = world.get_resource::<FieldMapResource>() {
                if let Err(error) =
                    field_map.validate_canonical_registration(&name, type_id.0, layout_fingerprint)
                {
                    set_last_error(&format!(
                        "script registration does not match paired metadata: {error}"
                    ));
                    return StatusCode::InvalidArgument;
                }
            }
        }

        let tid = ScriptTypeId::from(type_id);

        let existing_comp_id = world
            .resource::<ScriptTypeMap>()
            .registration_info(tid)
            .map(|info| info.component_id);

        let comp_id = match existing_comp_id {
            Some(id) => id,
            None => {
                let id = ComponentTypeId::next_dynamic();
                if !registration_set_active {
                    world.component_registry_mut().register_by_id(
                        id,
                        Layout::new::<ScriptSlot>(),
                        None,
                        // Clone glue neutralizes the managed handle so cloning an
                        // entity never aliases a live C# instance across two slots.
                        Some(ScriptSlot::clone_into_ptr),
                        "ScriptSlot",
                    );
                }
                id
            }
        };

        world.resource_mut::<ScriptTypeMap>().register(
            tid,
            name.clone(),
            layout_fingerprint,
            CallbackMask(callback_mask),
            comp_id,
        );

        if !registration_set_active {
            let field_layout = world
                .get_resource::<FieldMapResource>()
                .and_then(|fmr| fmr.get_by_id(type_id.0))
                .map(|entry| (entry.blob_size, entry.blob_alignment));

            let status = match field_layout {
                Some((blob_size, blob_alignment)) => register_field_blob_layout(
                    world,
                    tid,
                    blob_size as usize,
                    blob_alignment as usize,
                ),
                None => register_field_blob_layout(world, tid, 0, 1),
            };
            if status != StatusCode::Ok {
                return status;
            }

            // Register name -> type_id mapping in unsealed programmatic maps.
            if let Some(fmr) = world.get_resource_mut::<FieldMapResource>() {
                fmr.register_name(name, type_id.0);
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

/// Set the execution order for a registered script type.
///
/// Lower values execute first. Types with equal order run in unspecified order.
/// If the type has not been registered, this is a no-op.
#[no_mangle]
pub extern "C" fn acacia_script_set_execution_order(
    type_id: FfiScriptTypeId,
    order: i32,
) -> StatusCode {
    tracing::trace!(
        "acacia_script_set_execution_order called type_id={:?} order={}",
        type_id,
        order
    );
    match with_world_mut(|world| {
        let tid = ScriptTypeId::from(type_id);

        if let Some(stm) = world.get_resource_mut::<ScriptTypeMap>() {
            stm.set_execution_order(tid, order);
        }

        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set the required components for a registered script type.
///
/// Each entry in `component_ids` is a `ScriptTypeId` of a script that must
/// already be present on the entity when this script is attached. If any
/// required script is absent, `acacia_script_attach` will return
/// `StatusCode::MissingRequiredComponent` without attaching anything.
///
/// # Safety
///
/// `component_ids` must point to `count` valid `u64` values, or be null if
/// `count` is zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_set_required_components(
    type_id: FfiScriptTypeId,
    component_ids: *const u64,
    count: i32,
) -> StatusCode {
    tracing::trace!(
        "acacia_script_set_required_components called type_id={:?} count={}",
        type_id,
        count
    );

    if count < 0 {
        set_last_error("count must be non-negative");
        return StatusCode::InvalidArgument;
    }

    let ids: Vec<ScriptTypeId> = if count == 0 || component_ids.is_null() {
        Vec::new()
    } else {
        let slice = unsafe { std::slice::from_raw_parts(component_ids, count as usize) };
        slice.iter().map(|&id| ScriptTypeId(id)).collect()
    };

    match with_world_mut(|world| {
        let tid = ScriptTypeId::from(type_id);

        if let Some(stm) = world.get_resource_mut::<ScriptTypeMap>() {
            if !stm.is_registration_registered(tid) {
                set_last_error("script type not registered");
                return StatusCode::ScriptNotFound;
            }
            stm.set_required_components(tid, ids);
        } else {
            set_last_error("script type not registered");
            return StatusCode::ScriptNotFound;
        }

        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set whether a script type disallows multiple instances on the same entity.
///
/// When `disallow` is non-zero, `acacia_script_attach` will return
/// `StatusCode::AlreadyExists` if the entity already has a script of this type.
#[no_mangle]
pub extern "C" fn acacia_script_set_disallow_multiple(
    type_id: FfiScriptTypeId,
    disallow: u8,
) -> StatusCode {
    tracing::trace!(
        "acacia_script_set_disallow_multiple called type_id={:?} disallow={}",
        type_id,
        disallow
    );
    match with_world_mut(|world| {
        let tid = ScriptTypeId::from(type_id);

        if let Some(stm) = world.get_resource_mut::<ScriptTypeMap>() {
            if !stm.is_registration_registered(tid) {
                set_last_error("script type not registered");
                return StatusCode::ScriptNotFound;
            }
            stm.set_disallow_multiple(tid, disallow != 0);
        } else {
            set_last_error("script type not registered");
            return StatusCode::ScriptNotFound;
        }

        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
