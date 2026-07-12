use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::field_map::{
    validate_dynamic_field_payload, FieldMapResource, DYNAMIC_TAG_AGGREGATE,
};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{DynamicFieldEncoding, DynamicFieldValue, DynamicScriptFields};
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, StatusCode};

use super::{ensure_dynamic_script_fields, reject_generic_reference_write};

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

        let field = world
            .get_resource::<FieldMapResource>()
            .and_then(|map| map.get_by_id(tid.0))
            .and_then(|entry| {
                entry
                    .dynamic_fields
                    .iter()
                    .find(|field| field.name == field_name)
            });
        if let Some(field) = field {
            if let Err(status) = reject_generic_reference_write(field) {
                return status;
            }
            let carries_aggregate = field.element_tag == DYNAMIC_TAG_AGGREGATE
                || field.key_tag == DYNAMIC_TAG_AGGREGATE
                || field.value_tag == DYNAMIC_TAG_AGGREGATE;
            if carries_aggregate && !validate_dynamic_field_payload(&bytes, field) {
                set_last_error("dynamic script field payload violates its field-map wire layout");
                return StatusCode::InvalidArgument;
            }
        }

        ensure_dynamic_script_fields(world, e);
        let fields = world
            .get_component_mut::<DynamicScriptFields>(e)
            .expect("DynamicScriptFields was just inserted");
        fields.set(
            tid.0,
            field_name,
            DynamicFieldValue {
                encoding,
                bytes,
                // `set` overwrites this with a fresh monotonic stamp.
                version: 0,
            },
        );

        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the change stamp of one variable-size serialized field for a script
/// instance -- a cheap probe the managed string-field cache polls to decide
/// whether it may return its cached `string` without re-materialising the bytes.
///
/// Writes the field's current stamp to `out_version`. A script that is attached
/// but has no stored value for `field_name` yields the reserved `0` stamp with
/// [`StatusCode::Ok`], which the managed getter maps to `null`. The script not
/// being attached ([`StatusCode::ScriptNotFound`]) or the node being dead
/// ([`StatusCode::EntityDead`]) is a hard access failure -- distinct from an
/// absent value -- so the managed side raises the same access exception its blob
/// accessors raise.
///
/// # Safety
///
/// `field_name_ptr` must point to valid UTF-8 of length `field_name_len`.
/// `out_version` must be a valid pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_get_dynamic_field_version(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    out_version: *mut u64,
) -> StatusCode {
    if field_name_ptr.is_null() || field_name_len < 0 || out_version.is_null() {
        set_last_error("invalid dynamic field version argument");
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

        // Absent-but-attached collapses to the reserved 0 sentinel: the field
        // simply has no stored value yet, which the managed getter reads as null.
        let version = world
            .get_component::<DynamicScriptFields>(e)
            .and_then(|fields| fields.get_version(tid.0, field_name))
            .unwrap_or(0);

        unsafe {
            *out_version = version;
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
