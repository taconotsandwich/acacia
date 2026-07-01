use std::alloc::Layout;

use acacia_core::ComponentTypeId;
use acacia_ecs::script_host::ScriptTypeId;
use acacia_ecs::script_type_map::ScriptTypeMap;
use acacia_ecs::{
    DynamicFieldEncoding, DynamicFieldValue, DynamicScriptFields, PendingScriptFields,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::field_map::FieldMapResource;
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, StatusCode};

pub(super) fn align_up(value: usize, align: usize) -> Option<usize> {
    debug_assert!(align.is_power_of_two());
    value.checked_add(align - 1).map(|v| v & !(align - 1))
}

pub(super) fn register_field_blob_layout(
    world: &mut acacia_ecs::World,
    type_id: ScriptTypeId,
    user_field_size: usize,
    requested_alignment: usize,
) -> StatusCode {
    if requested_alignment == 0 || !requested_alignment.is_power_of_two() {
        set_last_error("blob_alignment must be a non-zero power of two");
        return StatusCode::InvalidArgument;
    }

    let total_blob_size = match align_up(user_field_size, requested_alignment) {
        Some(size) => size,
        None => {
            set_last_error("blob layout overflow");
            return StatusCode::InvalidArgument;
        }
    };
    if total_blob_size > u32::MAX as usize {
        set_last_error("blob layout exceeds FFI size range");
        return StatusCode::InvalidArgument;
    }

    // Scripts with no serialized user fields need no field blob component.
    if total_blob_size == 0 {
        return StatusCode::Ok;
    }

    let layout = match Layout::from_size_align(total_blob_size, requested_alignment) {
        Ok(l) => l,
        Err(_) => {
            set_last_error("invalid blob layout");
            return StatusCode::InvalidArgument;
        }
    };

    let blob_comp_id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        blob_comp_id,
        layout,
        None,
        None,
        "ScriptFieldBlob",
    );

    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        type_id,
        blob_comp_id,
        total_blob_size,
        user_field_size,
    );

    StatusCode::Ok
}

pub(super) fn ensure_dynamic_script_fields(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
) {
    world.register_component::<DynamicScriptFields>("DynamicScriptFields");
    if world.get_component::<DynamicScriptFields>(entity).is_none() {
        world.add_component(entity, DynamicScriptFields::default());
    }
}

pub(super) fn script_has_dynamic_fields(world: &acacia_ecs::World, type_id: ScriptTypeId) -> bool {
    world
        .get_resource::<FieldMapResource>()
        .and_then(|fmr| fmr.get_by_id(type_id.0))
        .is_some_and(|entry| !entry.dynamic_fields.is_empty())
}

/// Register a field blob `ComponentTypeId` for a script type's ECS-backed
/// serialized fields.
///
/// Called during engine init after `field_map.bin` is loaded. Allocates a new
/// dynamic `ComponentTypeId` for the blob and registers it with both the ECS
/// `ComponentRegistry` and `ScriptTypeMap`. `blob_size` is the user serialized
/// field size; the registered blob is that size rounded up to `blob_alignment`.
/// A `blob_size` of zero registers no component.
#[no_mangle]
pub extern "C" fn acacia_script_register_field_blob(
    type_id: FfiScriptTypeId,
    blob_size: u32,
    blob_alignment: u32,
) -> StatusCode {
    tracing::trace!(
        "acacia_script_register_field_blob called type_id={:?} blob_size={} blob_alignment={}",
        type_id,
        blob_size,
        blob_alignment
    );

    let user_field_size = blob_size as usize;
    let requested_alignment = blob_alignment as usize;

    match with_world_mut(|world| {
        let tid = ScriptTypeId::from(type_id);

        if world
            .get_resource::<ScriptTypeMap>()
            .and_then(|m| m.component_id(tid))
            .is_none()
        {
            set_last_error("script type not registered");
            return StatusCode::ScriptNotFound;
        }

        register_field_blob_layout(world, tid, user_field_size, requested_alignment)
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Store one variable-size serialized field for a script instance.
///
/// # Safety
///
/// `field_name_ptr` must point to valid UTF-8 of length `field_name_len`.
/// `data_ptr` must point to `data_len` bytes, or may be null when
/// `data_len == 0`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_set_dynamic_field(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    encoding: u8,
    data_ptr: *const u8,
    data_len: i32,
) -> StatusCode {
    if field_name_ptr.is_null() || field_name_len < 0 || data_len < 0 {
        set_last_error("invalid field name pointer or length");
        return StatusCode::InvalidArgument;
    }
    if data_len > 0 && data_ptr.is_null() {
        set_last_error("invalid dynamic field data pointer");
        return StatusCode::InvalidArgument;
    }

    let field_name = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(field_name_ptr, field_name_len as usize)
    }) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("field name is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let encoding = match DynamicFieldEncoding::from_u8(encoding) {
        Some(encoding) => encoding,
        None => {
            set_last_error("unsupported dynamic field encoding");
            return StatusCode::InvalidArgument;
        }
    };

    let bytes = if data_len == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(data_ptr, data_len as usize) }.to_vec()
    };

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let tid = ScriptTypeId::from(type_id);
        let script_component_id = match world
            .get_resource::<ScriptTypeMap>()
            .and_then(|stm| stm.component_id(tid))
        {
            Some(id) => id,
            None => {
                set_last_error("script type not registered");
                return StatusCode::ScriptNotFound;
            }
        };
        if !world.has_component_by_id(e, script_component_id) {
            set_last_error("script not found on entity");
            return StatusCode::ScriptNotFound;
        }

        ensure_dynamic_script_fields(world, e);
        let fields = world
            .get_component_mut::<DynamicScriptFields>(e)
            .expect("DynamicScriptFields was just inserted");
        fields.set(tid.0, field_name, DynamicFieldValue { encoding, bytes });

        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read one variable-size serialized field for a script instance.
///
/// Writes the required byte length to `out_len`. If `out_buf` is null or too
/// small, no bytes are copied and `StatusCode::Ok` is still returned.
///
/// # Safety
///
/// `field_name_ptr` must point to valid UTF-8 of length `field_name_len`.
/// `out_encoding` and `out_len` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_get_dynamic_field(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    out_encoding: *mut u8,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: *mut i32,
) -> StatusCode {
    if field_name_ptr.is_null()
        || field_name_len < 0
        || out_encoding.is_null()
        || out_len.is_null()
        || buf_len < 0
    {
        set_last_error("invalid dynamic field argument");
        return StatusCode::InvalidArgument;
    }

    let field_name = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(field_name_ptr, field_name_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("field name is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let tid = ScriptTypeId::from(type_id);
        let script_component_id = match world
            .get_resource::<ScriptTypeMap>()
            .and_then(|stm| stm.component_id(tid))
        {
            Some(id) => id,
            None => {
                set_last_error("script type not registered");
                return StatusCode::ScriptNotFound;
            }
        };
        if !world.has_component_by_id(e, script_component_id) {
            set_last_error("script not found on entity");
            return StatusCode::ScriptNotFound;
        }

        let Some(value) = world
            .get_component::<DynamicScriptFields>(e)
            .and_then(|fields| fields.get(tid.0, field_name))
        else {
            unsafe {
                *out_len = 0;
            }
            return StatusCode::ComponentNotFound;
        };

        let required_len = match i32::try_from(value.bytes.len()) {
            Ok(len) => len,
            Err(_) => {
                set_last_error("dynamic field is too large for FFI");
                return StatusCode::InternalError;
            }
        };

        unsafe {
            *out_encoding = value.encoding as u8;
            *out_len = required_len;
        }

        if !out_buf.is_null() {
            if (buf_len as usize) < value.bytes.len() {
                set_last_error("dynamic field output buffer is too small");
                return StatusCode::InvalidArgument;
            }
            unsafe {
                std::ptr::copy_nonoverlapping(value.bytes.as_ptr(), out_buf, value.bytes.len());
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

/// Load `field_map.bin` and store the parsed data as a `FieldMapResource`.
///
/// Called during engine init before scripts are attached. The resource is
/// used by `acacia_script_attach` to convert pending TOML field data from
/// scene load into field blobs.
///
/// # Safety
///
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_field_map_load(path_ptr: *const u8, path_len: i32) -> StatusCode {
    if path_ptr.is_null() || path_len < 0 {
        set_last_error("invalid path pointer or length");
        return StatusCode::InvalidArgument;
    }

    let path_str = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(path_ptr, path_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("path is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let path = std::path::Path::new(path_str);
    let entries = match acacia_scripting_core::field_map::load_field_map(path) {
        Ok(e) => e,
        Err(e) => {
            set_last_error(&format!("failed to load field_map: {e}"));
            return StatusCode::InternalError;
        }
    };

    match with_world_mut(|world| {
        let fmr = FieldMapResource::from_entries(entries);
        let type_names = world
            .get_resource::<ScriptTypeMap>()
            .map(|stm| {
                stm.iter_script_components()
                    .map(|(_, type_id)| {
                        (
                            *type_id,
                            stm.type_name(*type_id).map(|name| name.to_owned()),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let mut blob_layouts = Vec::new();
        for (type_id, _) in &type_names {
            if let Some(entry) = fmr.get_by_id(type_id.0) {
                blob_layouts.push((
                    *type_id,
                    entry.blob_size as usize,
                    entry.blob_alignment as usize,
                ));
            }
        }

        world.insert_resource(fmr);
        let fmr = world
            .get_resource_mut::<FieldMapResource>()
            .expect("field map should be present after insertion");

        for (type_id, maybe_name) in type_names {
            if fmr.get_by_id(type_id.0).is_some() {
                if let Some(name) = maybe_name {
                    fmr.register_name(name, type_id.0);
                }
            }
        }

        for (type_id, blob_size, blob_alignment) in blob_layouts {
            let status = register_field_blob_layout(world, type_id, blob_size, blob_alignment);
            if status != StatusCode::Ok {
                return status;
            }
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

/// Try to resolve a field blob from `PendingScriptFields` on the entity.
///
/// If the entity has pending script field data (from scene load) and a
/// `FieldMapResource` is available, converts the TOML field values into a
/// blob. Otherwise returns a zeroed blob.
pub(super) fn resolve_pending_blob(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    blob_size: usize,
) -> Vec<u8> {
    // Look up the script type name from ScriptTypeMap.
    let type_name = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|stm| stm.type_name(script_type_id).map(|s| s.to_owned()));

    let type_name = match type_name {
        Some(n) => n,
        None => return vec![0u8; blob_size],
    };

    // Check if entity has PendingScriptFields with data for this script type.
    let blob = pending_script_blob(world, entity, &type_name);

    let blob = match blob {
        Some(b) => b,
        None => return vec![0u8; blob_size],
    };

    // If the stored blob is already the right size, use it directly.
    if blob.len() == blob_size {
        return blob;
    }

    // Otherwise try to interpret as TOML text and convert to blob.
    let toml_str = match String::from_utf8(blob) {
        Ok(s) => s,
        Err(_) => return vec![0u8; blob_size],
    };

    // Look up field entries from FieldMapResource.
    let field_entries = world
        .get_resource::<FieldMapResource>()
        .and_then(|fmr| fmr.get_by_name(&type_name))
        .map(|entry| entry.fields.clone());

    let field_entries = match field_entries {
        Some(f) => f,
        None => return vec![0u8; blob_size],
    };

    // Parse TOML and convert to blob.
    match toml::from_str::<toml::Table>(&toml_str) {
        Ok(table) => {
            acacia_scripting_core::field_map::toml_to_blob(&table, &field_entries, blob_size)
        }
        Err(_) => vec![0u8; blob_size],
    }
}

pub(super) fn pending_script_blob(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    type_name: &str,
) -> Option<Vec<u8>> {
    let pending = world.get_component::<PendingScriptFields>(entity)?;
    if let Some(blob) = pending.scripts.get(type_name) {
        return Some(blob.clone());
    }
    let simple_name = type_name.rsplit('.').next()?;
    pending.scripts.get(simple_name).cloned()
}

pub(super) fn hydrate_pending_dynamic_fields(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
) {
    let Some(type_name) = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|stm| stm.type_name(script_type_id).map(str::to_owned))
    else {
        return;
    };

    let Some(toml_bytes) = pending_script_blob(world, entity, &type_name) else {
        return;
    };

    let Ok(toml_str) = String::from_utf8(toml_bytes) else {
        return;
    };
    let Ok(table) = toml::from_str::<toml::Table>(&toml_str) else {
        return;
    };

    let dynamic_entries = world
        .get_resource::<FieldMapResource>()
        .and_then(|fmr| fmr.get_by_name(&type_name))
        .map(|entry| entry.dynamic_fields.clone())
        .unwrap_or_default();

    if dynamic_entries.is_empty() {
        return;
    }

    ensure_dynamic_script_fields(world, entity);
    let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity) else {
        return;
    };

    for entry in dynamic_entries {
        let Some(value) = table.get(&entry.name) else {
            continue;
        };
        if let Some(bytes) = acacia_scripting_core::field_map::dynamic_toml_to_binary(value, &entry)
        {
            fields.set(
                script_type_id.0,
                entry.name,
                DynamicFieldValue::binary(bytes),
            );
        }
    }
}
