//! Indexed Dictionary/HashSet operations over native `DynamicScriptFields`.
//!
//! The serialized payload stays flat and save-compatible. `DynamicScriptFields`
//! owns a lazy, non-serialized hash index for lookup; structural operations update
//! the flat payload, invalidate/rebuild the index, and restamp only real mutations.

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::field_map::{
    validate_dynamic_role_payload, DynamicFieldEntry, DynamicFieldKind, FieldMapResource,
};
use acacia_scripting_core::{
    DictionaryUpsertOutcome, DynamicScriptFields, FfiBool, FfiEntity, FfiScriptTypeId,
    HashCollectionError, StatusCode,
};

use super::array::{field_name_from_raw, resolve_attached_script};
use super::reject_generic_reference_write;

fn validate_declared_field<'a>(
    world: &'a acacia_ecs::World,
    type_id: u64,
    field_name: &str,
    expected_kind: DynamicFieldKind,
    element_tag: u8,
    key_tag: u8,
    value_tag: u8,
) -> Result<&'a DynamicFieldEntry, StatusCode> {
    let Some(entry) = world
        .get_resource::<FieldMapResource>()
        .and_then(|map| map.get_by_id(type_id))
    else {
        set_last_error("script collection field has no field-map entry");
        return Err(StatusCode::InternalError);
    };
    let Some(field) = entry
        .dynamic_fields
        .iter()
        .find(|field| field.name == field_name)
    else {
        set_last_error("script collection field is absent from the field map");
        return Err(StatusCode::InvalidArgument);
    };
    if field.kind != expected_kind
        || field.element_tag != element_tag
        || field.key_tag != key_tag
        || field.value_tag != value_tag
    {
        set_last_error("script collection kind or element tags do not match the field map");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(field)
}

fn validate_role(
    bytes: &[u8],
    tag: u8,
    layout: &[acacia_scripting_core::field_map::AggregateLeaf],
    label: &str,
) -> Result<(), StatusCode> {
    if validate_dynamic_role_payload(bytes, tag, layout) {
        return Ok(());
    }
    set_last_error(&format!("{label} violates its field-map wire layout"));
    Err(StatusCode::InvalidArgument)
}

fn collection_error(error: HashCollectionError, collection: &str) -> StatusCode {
    match error {
        HashCollectionError::FieldNotFound | HashCollectionError::NullCollection => {
            set_last_error(&format!("{collection} field is null"));
            StatusCode::ComponentNotFound
        }
        other => {
            set_last_error(&format!("malformed {collection} field: {other}"));
            StatusCode::InvalidArgument
        }
    }
}

unsafe fn input_bytes<'a>(ptr: *const u8, len: i32, label: &str) -> Result<&'a [u8], StatusCode> {
    if len < 0 || (len > 0 && ptr.is_null()) {
        set_last_error(&format!("invalid {label} bytes"));
        return Err(StatusCode::InvalidArgument);
    }
    if len == 0 {
        Ok(&[])
    } else {
        Ok(unsafe { std::slice::from_raw_parts(ptr, len as usize) })
    }
}

unsafe fn copy_sized(
    bytes: &[u8],
    out_buf: *mut u8,
    buf_len: i32,
    out_len: *mut i32,
    label: &str,
) -> StatusCode {
    let required = match i32::try_from(bytes.len()) {
        Ok(required) => required,
        Err(_) => {
            set_last_error(&format!("{label} is too large for FFI"));
            return StatusCode::InternalError;
        }
    };
    unsafe {
        *out_len = required;
    }
    if out_buf.is_null() {
        return StatusCode::Ok;
    }
    if buf_len < required {
        set_last_error(&format!("{label} output buffer is too small"));
        return StatusCode::InvalidArgument;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
    }
    StatusCode::Ok
}

unsafe fn decode_field_name<'a>(ptr: *const u8, len: i32) -> Result<&'a str, StatusCode> {
    if ptr.is_null() || len < 0 {
        set_last_error("invalid collection field name");
        return Err(StatusCode::InvalidArgument);
    }
    unsafe { field_name_from_raw(ptr, len) }
}

/// Read the number of unique entries in a native-backed dictionary.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_dictionary_get_count(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    key_tag: u8,
    value_tag: u8,
    out_count: *mut i32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("dictionary count output is null");
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_count = 0 };
    let field_name = match unsafe { decode_field_name(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        if let Err(status) = validate_declared_field(
            world,
            tid.0,
            field_name,
            DynamicFieldKind::Dictionary,
            0,
            key_tag,
            value_tag,
        ) {
            return status;
        }
        let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity.into()) else {
            set_last_error("dictionary field is null");
            return StatusCode::ComponentNotFound;
        };
        match fields.dictionary_count(tid.0, field_name, key_tag, value_tag) {
            Ok(count) => match i32::try_from(count) {
                Ok(count) => {
                    unsafe { *out_count = count };
                    StatusCode::Ok
                }
                Err(_) => {
                    set_last_error("dictionary count exceeds the FFI range");
                    StatusCode::InternalError
                }
            },
            Err(error) => collection_error(error, "dictionary"),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Look up one dictionary key. Missing keys return `Ok` with `out_found = false`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_dictionary_try_get(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    key_tag: u8,
    value_tag: u8,
    key_ptr: *const u8,
    key_len: i32,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: *mut i32,
    out_found: *mut FfiBool,
) -> StatusCode {
    if out_len.is_null() || out_found.is_null() || buf_len < 0 {
        set_last_error("invalid dictionary lookup output");
        return StatusCode::InvalidArgument;
    }
    unsafe {
        *out_len = 0;
        *out_found = FfiBool::FALSE;
    }
    let field_name = match unsafe { decode_field_name(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    let key = match unsafe { input_bytes(key_ptr, key_len, "dictionary key") } {
        Ok(key) => key,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        let declared = match validate_declared_field(
            world,
            tid.0,
            field_name,
            DynamicFieldKind::Dictionary,
            0,
            key_tag,
            value_tag,
        ) {
            Ok(field) => field,
            Err(status) => return status,
        };
        if let Err(status) = validate_role(key, key_tag, &declared.key_layout, "dictionary key") {
            return status;
        }
        let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity.into()) else {
            return collection_error(HashCollectionError::FieldNotFound, "dictionary");
        };
        match fields.with_dictionary_value(tid.0, field_name, key_tag, value_tag, key, |value| {
            match value {
                Some(value) => {
                    unsafe { *out_found = FfiBool::TRUE };
                    unsafe { copy_sized(value, out_buf, buf_len, out_len, "dictionary value") }
                }
                None => StatusCode::Ok,
            }
        }) {
            Ok(status) => status,
            Err(error) => collection_error(error, "dictionary"),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Insert or replace a dictionary value. `add_only` rejects an existing key.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_dictionary_upsert(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    key_tag: u8,
    value_tag: u8,
    key_ptr: *const u8,
    key_len: i32,
    value_ptr: *const u8,
    value_len: i32,
    add_only: FfiBool,
    out_inserted: *mut FfiBool,
) -> StatusCode {
    if out_inserted.is_null() {
        set_last_error("dictionary upsert output is null");
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_inserted = FfiBool::FALSE };
    let field_name = match unsafe { decode_field_name(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    let key = match unsafe { input_bytes(key_ptr, key_len, "dictionary key") } {
        Ok(key) => key,
        Err(status) => return status,
    };
    let value = match unsafe { input_bytes(value_ptr, value_len, "dictionary value") } {
        Ok(value) => value,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        let declared = match validate_declared_field(
            world,
            tid.0,
            field_name,
            DynamicFieldKind::Dictionary,
            0,
            key_tag,
            value_tag,
        ) {
            Ok(field) => field,
            Err(status) => return status,
        };
        if let Err(status) = reject_generic_reference_write(declared) {
            return status;
        }
        if let Err(status) = validate_role(key, key_tag, &declared.key_layout, "dictionary key") {
            return status;
        }
        if let Err(status) =
            validate_role(value, value_tag, &declared.value_layout, "dictionary value")
        {
            return status;
        }
        let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity.into()) else {
            return collection_error(HashCollectionError::FieldNotFound, "dictionary");
        };
        match fields.dictionary_upsert(
            tid.0,
            field_name,
            key_tag,
            value_tag,
            key,
            value,
            bool::from(add_only),
        ) {
            Ok(DictionaryUpsertOutcome::Inserted) => {
                unsafe { *out_inserted = FfiBool::TRUE };
                StatusCode::Ok
            }
            Ok(DictionaryUpsertOutcome::Replaced) => StatusCode::Ok,
            Ok(DictionaryUpsertOutcome::AlreadyExists) => {
                set_last_error("dictionary already contains the key");
                StatusCode::AlreadyExists
            }
            Err(error) => collection_error(error, "dictionary"),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Remove a dictionary entry. A missing key is `Ok` with `out_removed = false`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_dictionary_remove(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    key_tag: u8,
    value_tag: u8,
    key_ptr: *const u8,
    key_len: i32,
    out_removed: *mut FfiBool,
) -> StatusCode {
    if out_removed.is_null() {
        set_last_error("dictionary remove output is null");
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_removed = FfiBool::FALSE };
    let field_name = match unsafe { decode_field_name(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    let key = match unsafe { input_bytes(key_ptr, key_len, "dictionary key") } {
        Ok(key) => key,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        let declared = match validate_declared_field(
            world,
            tid.0,
            field_name,
            DynamicFieldKind::Dictionary,
            0,
            key_tag,
            value_tag,
        ) {
            Ok(field) => field,
            Err(status) => return status,
        };
        if let Err(status) = reject_generic_reference_write(declared) {
            return status;
        }
        if let Err(status) = validate_role(key, key_tag, &declared.key_layout, "dictionary key") {
            return status;
        }
        let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity.into()) else {
            return collection_error(HashCollectionError::FieldNotFound, "dictionary");
        };
        match fields.dictionary_remove(tid.0, field_name, key_tag, value_tag, key) {
            Ok(removed) => {
                unsafe { *out_removed = FfiBool::from(removed) };
                StatusCode::Ok
            }
            Err(error) => collection_error(error, "dictionary"),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Enumerate one dictionary entry by stable flat-payload order.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_dictionary_get_entry(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    key_tag: u8,
    value_tag: u8,
    index: i32,
    out_key: *mut u8,
    key_buf_len: i32,
    out_key_len: *mut i32,
    out_value: *mut u8,
    value_buf_len: i32,
    out_value_len: *mut i32,
) -> StatusCode {
    if index < 0
        || key_buf_len < 0
        || value_buf_len < 0
        || out_key_len.is_null()
        || out_value_len.is_null()
    {
        set_last_error("invalid dictionary enumeration argument");
        return StatusCode::InvalidArgument;
    }
    unsafe {
        *out_key_len = 0;
        *out_value_len = 0;
    }
    let field_name = match unsafe { decode_field_name(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        if let Err(status) = validate_declared_field(
            world,
            tid.0,
            field_name,
            DynamicFieldKind::Dictionary,
            0,
            key_tag,
            value_tag,
        ) {
            return status;
        }
        let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity.into()) else {
            return collection_error(HashCollectionError::FieldNotFound, "dictionary");
        };
        match fields.with_dictionary_entry(
            tid.0,
            field_name,
            key_tag,
            value_tag,
            index as usize,
            |entry| {
                let Some((key, value)) = entry else {
                    set_last_error("dictionary enumeration index is out of range");
                    return StatusCode::InvalidArgument;
                };
                let key_required = match i32::try_from(key.len()) {
                    Ok(len) => len,
                    Err(_) => return StatusCode::InternalError,
                };
                let value_required = match i32::try_from(value.len()) {
                    Ok(len) => len,
                    Err(_) => return StatusCode::InternalError,
                };
                unsafe {
                    *out_key_len = key_required;
                    *out_value_len = value_required;
                }
                if (!out_key.is_null() && key_buf_len < key_required)
                    || (!out_value.is_null() && value_buf_len < value_required)
                {
                    set_last_error("dictionary entry output buffer is too small");
                    return StatusCode::InvalidArgument;
                }
                unsafe {
                    if !out_key.is_null() {
                        std::ptr::copy_nonoverlapping(key.as_ptr(), out_key, key.len());
                    }
                    if !out_value.is_null() {
                        std::ptr::copy_nonoverlapping(value.as_ptr(), out_value, value.len());
                    }
                }
                StatusCode::Ok
            },
        ) {
            Ok(status) => status,
            Err(error) => collection_error(error, "dictionary"),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Clear a present dictionary. Clearing an already-empty dictionary is a no-op.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_dictionary_clear(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    key_tag: u8,
    value_tag: u8,
) -> StatusCode {
    let field_name = match unsafe { decode_field_name(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    collection_clear_dictionary(entity, type_id, field_name, key_tag, value_tag)
}

fn collection_clear_dictionary(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name: &str,
    key_tag: u8,
    value_tag: u8,
) -> StatusCode {
    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        let declared = match validate_declared_field(
            world,
            tid.0,
            field_name,
            DynamicFieldKind::Dictionary,
            0,
            key_tag,
            value_tag,
        ) {
            Ok(field) => field,
            Err(status) => return status,
        };
        if let Err(status) = reject_generic_reference_write(declared) {
            return status;
        }
        let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity.into()) else {
            return collection_error(HashCollectionError::FieldNotFound, "dictionary");
        };
        match fields.dictionary_clear(tid.0, field_name, key_tag, value_tag) {
            Ok(_) => StatusCode::Ok,
            Err(error) => collection_error(error, "dictionary"),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the number of unique elements in a native-backed hash set.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_hash_set_get_count(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    element_tag: u8,
    out_count: *mut i32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("hash-set count output is null");
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_count = 0 };
    let field_name = match unsafe { decode_field_name(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        if let Err(status) = validate_declared_field(
            world,
            tid.0,
            field_name,
            DynamicFieldKind::Set,
            element_tag,
            0,
            0,
        ) {
            return status;
        }
        let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity.into()) else {
            return collection_error(HashCollectionError::FieldNotFound, "hash set");
        };
        match fields.hash_set_count(tid.0, field_name, element_tag) {
            Ok(count) => match i32::try_from(count) {
                Ok(count) => {
                    unsafe { *out_count = count };
                    StatusCode::Ok
                }
                Err(_) => StatusCode::InternalError,
            },
            Err(error) => collection_error(error, "hash set"),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

unsafe fn hash_set_membership(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    element_tag: u8,
    element_ptr: *const u8,
    element_len: i32,
    out_value: *mut FfiBool,
    operation: HashSetOperation,
) -> StatusCode {
    if out_value.is_null() {
        set_last_error("hash-set operation output is null");
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_value = FfiBool::FALSE };
    let field_name = match unsafe { decode_field_name(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    let element = match unsafe { input_bytes(element_ptr, element_len, "hash-set element") } {
        Ok(element) => element,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        let declared = match validate_declared_field(
            world,
            tid.0,
            field_name,
            DynamicFieldKind::Set,
            element_tag,
            0,
            0,
        ) {
            Ok(field) => field,
            Err(status) => return status,
        };
        if !matches!(operation, HashSetOperation::Contains) {
            if let Err(status) = reject_generic_reference_write(declared) {
                return status;
            }
        }
        if let Err(status) = validate_role(
            element,
            element_tag,
            &declared.element_layout,
            "hash-set element",
        ) {
            return status;
        }
        let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity.into()) else {
            return collection_error(HashCollectionError::FieldNotFound, "hash set");
        };
        let result = match operation {
            HashSetOperation::Contains => {
                fields.hash_set_contains(tid.0, field_name, element_tag, element)
            }
            HashSetOperation::Add => fields.hash_set_add(tid.0, field_name, element_tag, element),
            HashSetOperation::Remove => {
                fields.hash_set_remove(tid.0, field_name, element_tag, element)
            }
        };
        match result {
            Ok(value) => {
                unsafe { *out_value = FfiBool::from(value) };
                StatusCode::Ok
            }
            Err(error) => collection_error(error, "hash set"),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[derive(Clone, Copy)]
enum HashSetOperation {
    Contains,
    Add,
    Remove,
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_hash_set_contains(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    element_tag: u8,
    element_ptr: *const u8,
    element_len: i32,
    out_contains: *mut FfiBool,
) -> StatusCode {
    unsafe {
        hash_set_membership(
            entity,
            type_id,
            field_name_ptr,
            field_name_len,
            element_tag,
            element_ptr,
            element_len,
            out_contains,
            HashSetOperation::Contains,
        )
    }
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_hash_set_add(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    element_tag: u8,
    element_ptr: *const u8,
    element_len: i32,
    out_added: *mut FfiBool,
) -> StatusCode {
    unsafe {
        hash_set_membership(
            entity,
            type_id,
            field_name_ptr,
            field_name_len,
            element_tag,
            element_ptr,
            element_len,
            out_added,
            HashSetOperation::Add,
        )
    }
}

#[no_mangle]
pub unsafe extern "C" fn acacia_script_hash_set_remove(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    element_tag: u8,
    element_ptr: *const u8,
    element_len: i32,
    out_removed: *mut FfiBool,
) -> StatusCode {
    unsafe {
        hash_set_membership(
            entity,
            type_id,
            field_name_ptr,
            field_name_len,
            element_tag,
            element_ptr,
            element_len,
            out_removed,
            HashSetOperation::Remove,
        )
    }
}

/// Enumerate one set element by stable flat-payload order.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_hash_set_get_element(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    element_tag: u8,
    index: i32,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: *mut i32,
) -> StatusCode {
    if index < 0 || buf_len < 0 || out_len.is_null() {
        set_last_error("invalid hash-set enumeration argument");
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_len = 0 };
    let field_name = match unsafe { decode_field_name(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        if let Err(status) = validate_declared_field(
            world,
            tid.0,
            field_name,
            DynamicFieldKind::Set,
            element_tag,
            0,
            0,
        ) {
            return status;
        }
        let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity.into()) else {
            return collection_error(HashCollectionError::FieldNotFound, "hash set");
        };
        match fields.with_hash_set_element(
            tid.0,
            field_name,
            element_tag,
            index as usize,
            |value| match value {
                Some(value) => unsafe {
                    copy_sized(value, out_buf, buf_len, out_len, "hash-set element")
                },
                None => {
                    set_last_error("hash-set enumeration index is out of range");
                    StatusCode::InvalidArgument
                }
            },
        ) {
            Ok(status) => status,
            Err(error) => collection_error(error, "hash set"),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Clear a present hash set. Clearing an already-empty set is a no-op.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_hash_set_clear(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    element_tag: u8,
) -> StatusCode {
    let field_name = match unsafe { decode_field_name(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        let declared = match validate_declared_field(
            world,
            tid.0,
            field_name,
            DynamicFieldKind::Set,
            element_tag,
            0,
            0,
        ) {
            Ok(field) => field,
            Err(status) => return status,
        };
        if let Err(status) = reject_generic_reference_write(declared) {
            return status;
        }
        let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity.into()) else {
            return collection_error(HashCollectionError::FieldNotFound, "hash set");
        };
        match fields.hash_set_clear(tid.0, field_name, element_tag) {
            Ok(_) => StatusCode::Ok,
            Err(error) => collection_error(error, "hash set"),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
