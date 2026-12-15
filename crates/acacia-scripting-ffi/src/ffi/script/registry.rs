use acacia_script_fields::field_map::FieldMapResource;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{write_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::managed_lifecycle::{
    ManagedLifecycleAccessMode, ManagedLifecycleDescriptor, ManagedLifecycleRegistry,
};
use acacia_scripting_core::native_script_claims::NativeScriptClaims;
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{FfiScriptTypeId, StatusCode};

use super::fields::{commit_registration_with_installed_field_map, register_field_blob_layout};

/// Begin one fresh transactional managed script registration set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_registration_begin() -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match with_world_mut(|world| {
            if world.get_resource::<ScriptTypeMap>().is_none() {
                world.insert_resource(ScriptTypeMap::new());
            }
            if world.get_resource::<ManagedLifecycleRegistry>().is_none() {
                world.insert_resource(ManagedLifecycleRegistry::new());
            }
            world.resource_mut::<ScriptTypeMap>().begin_registration_set();
            world
                .resource_mut::<ManagedLifecycleRegistry>()
                .begin_registration_set();
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_registration_commit() -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match with_world_mut(|world| {
            let registration_set_active = world
                .get_resource::<ScriptTypeMap>()
                .is_some_and(|types| types.registration_set_active());
            if !registration_set_active {
                if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
                    script_types.abort_registration_set();
                }
                if let Some(lifecycle) = world.get_resource_mut::<ManagedLifecycleRegistry>() {
                    lifecycle.abort_registration_set();
                }
                set_last_error("no staged script registration set to commit");
                return StatusCode::InvalidArgument;
            }

            commit_registration_with_installed_field_map(world)
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// # Safety
///
/// `read_keys` and `write_keys` must each point to `read_key_count * 2` and
/// `write_key_count * 2` readable `u64` values respectively, or be null when
/// the paired count is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_set_lifecycle_descriptor(
    type_id: FfiScriptTypeId,
    callback_bit: u16,
    access_mode: u8,
    read_keys: *const u64,
    read_key_count: i32,
    write_keys: *const u64,
    write_key_count: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let access_mode = match ManagedLifecycleAccessMode::try_from(access_mode) {
            Ok(mode) => mode,
            Err(_) => {
                set_last_error("managed lifecycle access mode is invalid");
                return StatusCode::InvalidArgument;
            }
        };
        // SAFETY: `decode_logical_keys` only reads `read_keys` when `read_key_count` is positive and
        // the pointer is non-null, and this export's `# Safety` contract says such a `read_keys` points
        // to `read_key_count * 2` readable, aligned u64 values for the call. Negative counts and null
        // pointers are rejected before any read.
        let reads = match unsafe { decode_logical_keys(read_keys, read_key_count, "read") } {
            Ok(keys) => keys,
            Err(status) => return status,
        };
        // SAFETY: `decode_logical_keys` only reads `write_keys` when `write_key_count` is positive and
        // the pointer is non-null, and this export's `# Safety` contract says such a `write_keys`
        // points to `write_key_count * 2` readable, aligned u64 values for the call. Negative counts
        // and null pointers are rejected before any read.
        let writes = match unsafe { decode_logical_keys(write_keys, write_key_count, "write") } {
            Ok(keys) => keys,
            Err(status) => return status,
        };
        let descriptor = match access_mode {
            ManagedLifecycleAccessMode::WorldExclusive => {
                if !reads.is_empty() || !writes.is_empty() {
                    set_last_error("world-exclusive managed lifecycle descriptor cannot declare keys");
                    return StatusCode::InvalidArgument;
                }
                ManagedLifecycleDescriptor::world_exclusive()
            }
            ManagedLifecycleAccessMode::Declared => match ManagedLifecycleDescriptor::declared(reads, writes) {
                Ok(descriptor) => descriptor,
                Err(error) => {
                    set_last_error(&format!(
                        "managed lifecycle descriptor has invalid logical access: {error:?}"
                    ));
                    return StatusCode::InvalidArgument;
                }
            },
        };

        match with_world_mut(|world| {
            let script_type_id = ScriptTypeId::from(type_id);
            let info = world
                .get_resource::<ScriptTypeMap>()
                .and_then(|types| types.registration_info(script_type_id).map(|info| info.callback_mask));
            let Some(callback_mask) = info else {
                set_last_error("script type must be registered before its lifecycle descriptor");
                return StatusCode::ScriptNotFound;
            };
            if !callback_mask.has(callback_bit) {
                set_last_error("lifecycle descriptor names a callback not implemented by the script");
                return StatusCode::InvalidArgument;
            }
            if world.get_resource::<ManagedLifecycleRegistry>().is_none() {
                world.insert_resource(ManagedLifecycleRegistry::new());
            }
            let registry = world.resource_mut::<ManagedLifecycleRegistry>();
            if registry.register(script_type_id, callback_bit, descriptor).is_err() {
                set_last_error("managed lifecycle callback bit is invalid");
                return StatusCode::InvalidArgument;
            }
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

unsafe fn decode_logical_keys(
    keys: *const u64,
    count: i32,
    kind: &str,
) -> Result<Vec<acacia_ecs::LogicalAccessKey>, StatusCode> {
    if count < 0 {
        set_last_error(&format!("managed lifecycle {kind} key count must be non-negative"));
        return Err(StatusCode::InvalidArgument);
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    if keys.is_null() {
        set_last_error(&format!("managed lifecycle {kind} key pointer is null"));
        return Err(StatusCode::InvalidArgument);
    }
    let pair_count = match (count as usize).checked_mul(2) {
        Some(pair_count) => pair_count,
        None => {
            set_last_error("managed lifecycle logical key count overflows");
            return Err(StatusCode::InvalidArgument);
        }
    };
    // SAFETY: `count` is positive and `keys` non-null here (both checked above), and every caller
    // passes the pointer/count pair from `acacia_script_set_lifecycle_descriptor`, whose `# Safety`
    // contract gives `count * 2` readable, aligned u64 values. `pair_count` is that product,
    // computed with `checked_mul`, and the pairs are copied into owned keys before return.
    let pairs = unsafe { std::slice::from_raw_parts(keys, pair_count) };
    Ok(pairs
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| acacia_ecs::LogicalAccessKey::new(pair[0], pair[1]))
        .collect())
}

#[cfg(test)]
#[path = "../../tests/ffi/script/registry/mod.rs"]
mod tests;

/// Register a C# script type with the ScriptHost so that instances can be
/// attached to entities.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes when it is non-null and
/// `name_len` is positive.
///
/// A null `name_ptr` or a `name_len` of 0 or less is refused with the last
/// error set, and so is a name that is not UTF-8.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_register_type(
    type_id: FfiScriptTypeId,
    layout_fingerprint: u64,
    name_ptr: *const u8,
    name_len: i32,
    callback_mask: u16,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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

        // SAFETY: `name_ptr` was checked non-null and `name_len` positive just above, and the
        // `# Safety` contract says `name_ptr` points to `name_len` readable bytes kept alive for this
        // call. u8 needs no alignment, the positive i32 converts to usize losslessly, and the borrowed
        // bytes are copied into an owned String before return.
        let name = match std::str::from_utf8(unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) }) {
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
            let tid = ScriptTypeId::from(type_id);

            // The other half of the shared cross-language identity space: a Rust
            // script already holding this id makes the managed name a collision no
            // matter which language wired first. Refused ahead of `register` - and
            // regardless of the staging above - so the id never enters a reload's
            // registration set, which the managed loader then abandons uncommitted
            // rather than half-applying.
            let rust_name = world
                .get_resource::<NativeScriptClaims>()
                .and_then(|claims| claims.claimant(tid).map(str::to_owned));
            if let Some(rust_name) = rust_name {
                set_last_error(&format!(
                    "C# script `{name}` collides with Rust script `{rust_name}`: \
                 both claim script id {}",
                    tid.0
                ));
                return StatusCode::InvalidArgument;
            }

            if !registration_set_active
                && let Some(field_map) = world.get_resource::<FieldMapResource>()
                && let Err(error) = field_map.validate_canonical_registration(&name, type_id.0, layout_fingerprint)
            {
                set_last_error(&format!("script registration does not match paired metadata: {error}"));
                return StatusCode::InvalidArgument;
            }

            world.resource_mut::<ScriptTypeMap>().register(
                tid,
                name.clone(),
                layout_fingerprint,
                CallbackMask(callback_mask),
            );

            if !registration_set_active {
                let field_layout = world.get_resource::<FieldMapResource>().and_then(|fmr| {
                    fmr.get_by_id(type_id.0)
                        .map(|entry| (entry.blob_size, entry.blob_alignment))
                });

                let status = match field_layout {
                    Some((blob_size, blob_alignment)) => {
                        register_field_blob_layout(world, tid, blob_size as usize, blob_alignment as usize)
                    }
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
    })
}

/// Set the execution order for a registered script type.
///
/// Lower values execute first. Types with equal order use registration order.
/// If the type has not been registered, this is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_set_execution_order(type_id: FfiScriptTypeId, order: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        tracing::trace!(
            "acacia_script_set_execution_order called type_id={:?} order={}",
            type_id,
            order
        );
        match write_resource_optional::<ScriptTypeMap, _>(|stm| {
            let tid = ScriptTypeId::from(type_id);
            stm.set_execution_order(tid, order);
            StatusCode::Ok
        }) {
            Some(Some(s)) => s,
            Some(None) => StatusCode::Ok,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Set the native components a registered script type requires.
///
/// `keys_ptr` holds `keys_len` bytes of UTF-8: the descriptor keys of the
/// required components, one per line. A key naming a group is met by any of
/// its members. The pending-script pass adds a missing one with its defaults
/// before it attaches the script; `acacia_script_attach` refuses with
/// `StatusCode::MissingRequiredComponent` while one is still missing.
///
/// # Safety
///
/// `keys_ptr` must point to `keys_len` readable bytes, or be null if
/// `keys_len` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_set_required_native_components(
    type_id: FfiScriptTypeId,
    keys_ptr: *const u8,
    keys_len: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        tracing::trace!(
            "acacia_script_set_required_native_components called type_id={:?} keys_len={}",
            type_id,
            keys_len
        );
        if keys_len < 0 || (keys_len > 0 && keys_ptr.is_null()) {
            set_last_error("invalid required native component keys pointer/length");
            return StatusCode::InvalidArgument;
        }
        let bytes = if keys_len == 0 {
            &[][..]
        } else {
            // SAFETY: this branch runs only for a positive `keys_len`, and a positive length with a
            // null `keys_ptr` was rejected above, so the `# Safety` contract gives `keys_len` readable
            // bytes at `keys_ptr` for this call. u8 needs no alignment, and the keys are copied into
            // owned Strings before return.
            unsafe { std::slice::from_raw_parts(keys_ptr, keys_len as usize) }
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            set_last_error("required native component keys are not valid UTF-8");
            return StatusCode::InvalidArgument;
        };
        let keys = if text.is_empty() {
            Vec::new()
        } else {
            text.split('\n').map(str::to_owned).collect::<Vec<_>>()
        };
        if keys.iter().any(|key| key.trim().is_empty() || key.trim() != key) {
            set_last_error("a required native component key is empty or padded");
            return StatusCode::InvalidArgument;
        }

        match write_resource_optional::<ScriptTypeMap, _>(|stm| {
            let tid = ScriptTypeId::from(type_id);
            if !stm.is_registration_registered(tid) {
                set_last_error("script type not registered");
                return StatusCode::ScriptNotFound;
            }
            stm.set_required_native_components(tid, keys);
            StatusCode::Ok
        }) {
            Some(Some(s)) => s,
            Some(None) => {
                set_last_error("script type not registered");
                StatusCode::ScriptNotFound
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Set the required scripts for a registered script type.
///
/// Each entry in `component_ids` is a `ScriptTypeId` of a script that must
/// already be present on the entity when this script is attached. If any
/// required script is absent, `acacia_script_attach` will return
/// `StatusCode::MissingRequiredComponent` without attaching anything. The
/// pending-script pass adds a missing one before it attaches the script.
///
/// # Safety
///
/// `component_ids` must point to `count` valid `u64` values, or be null if
/// `count` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_set_required_components(
    type_id: FfiScriptTypeId,
    component_ids: *const u64,
    count: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
            // SAFETY: this branch runs only for a positive `count` with a non-null `component_ids`, so
            // the `# Safety` contract gives `count` readable, aligned u64 values for this call. The
            // positive i32 converts to usize losslessly, and the ids are copied into an owned Vec
            // before return.
            let slice = unsafe { std::slice::from_raw_parts(component_ids, count as usize) };
            slice.iter().map(|&id| ScriptTypeId(id)).collect()
        };

        match write_resource_optional::<ScriptTypeMap, _>(|stm| {
            let tid = ScriptTypeId::from(type_id);
            if !stm.is_registration_registered(tid) {
                set_last_error("script type not registered");
                return StatusCode::ScriptNotFound;
            }
            stm.set_required_components(tid, ids);
            StatusCode::Ok
        }) {
            Some(Some(s)) => s,
            Some(None) => {
                set_last_error("script type not registered");
                StatusCode::ScriptNotFound
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
