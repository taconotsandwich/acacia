//! Element-level FFI over a woven single-dimension array field, backed by the
//! native array/list payload in `DynamicScriptFields`.
//!
//! The woven `arr[i]` / `arr[i] = v` / `arr.Length` hot path calls straight
//! through these three exports instead of materialising the whole array on the
//! managed heap: [`acacia_script_get_array_length`] reads the element count,
//! [`acacia_script_get_array_element`] copies one element out (two-call
//! count/fill), and [`acacia_script_set_array_element`] overwrites one element in
//! place and restamps the field. A whole-array assignment (`arr = new T[n]`)
//! goes through the existing `acacia_script_set_dynamic_field` instead.
//!
//! `element_tag` is supplied by the managed caller, which derives it from the
//! same field type the generator classified into the field map, so it always
//! matches the tag the payload was seeded with (the array/list codec needs it to
//! walk variable-width string elements).
//!
//! Null semantics mirror a C# array reference: an absent field or a stored
//! null-collection payload (`count == -1`) reports length `-1` and refuses
//! element access with [`StatusCode::ComponentNotFound`], which the managed side
//! raises as `NullReferenceException`; an in-bounds failure past a present array
//! is [`StatusCode::InvalidArgument`], raised as `IndexOutOfRangeException`.

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::field_map::{
    array_get_element_slice, array_len, array_set_element, validate_dynamic_role_payload,
    DynamicFieldEntry, DynamicFieldKind, FieldMapResource,
};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{DynamicFieldValue, DynamicScriptFields};
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, StatusCode};

use super::{ensure_dynamic_script_fields, reject_generic_reference_write};

/// Verify that the field baked into the managed sequence accessor still agrees
/// with the runtime field map. Array element/length FFI is shared by arrays and
/// lists, so `expected_kind == None` accepts either sequence kind; list-only
/// structural operations pass `Some(List)`.
pub(super) fn validate_declared_sequence_field<'a>(
    world: &'a acacia_ecs::World,
    type_id: u64,
    field_name: &str,
    expected_kind: Option<DynamicFieldKind>,
    element_tag: Option<u8>,
) -> Result<&'a DynamicFieldEntry, StatusCode> {
    let Some(entry) = world
        .get_resource::<FieldMapResource>()
        .and_then(|map| map.get_by_id(type_id))
    else {
        set_last_error("script sequence field has no field-map entry");
        return Err(StatusCode::InternalError);
    };
    let Some(field) = entry
        .dynamic_fields
        .iter()
        .find(|field| field.name == field_name)
    else {
        set_last_error("script sequence field is absent from the field map");
        return Err(StatusCode::InvalidArgument);
    };

    let kind_matches = expected_kind.map_or_else(
        || matches!(field.kind, DynamicFieldKind::Array | DynamicFieldKind::List),
        |kind| field.kind == kind,
    );
    if !kind_matches || element_tag.is_some_and(|tag| field.element_tag != tag) {
        set_last_error("script sequence kind or element tag does not match the field map");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(field)
}

/// Decode the field name argument, which callers have already checked is a
/// non-null pointer to `len` bytes. Shared with the sibling `list` structural FFI.
pub(super) unsafe fn field_name_from_raw<'a>(
    ptr: *const u8,
    len: i32,
) -> Result<&'a str, StatusCode> {
    match std::str::from_utf8(unsafe { std::slice::from_raw_parts(ptr, len as usize) }) {
        Ok(s) => Ok(s),
        Err(_) => {
            set_last_error("field name is not valid UTF-8");
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// Validate that `entity` is alive and has script `type_id` attached, returning
/// the resolved [`ScriptTypeId`]. On failure the error buffer is set and the
/// hard-access status (`EntityDead` / `ScriptNotFound`) is returned so the
/// managed side raises the same access exception its blob accessors raise.
/// Shared with the sibling `list` structural FFI.
pub(super) fn resolve_attached_script(
    world: &acacia_ecs::World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
) -> Result<ScriptTypeId, StatusCode> {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }

    let tid = ScriptTypeId::from(type_id);
    let script_component_id = match world
        .get_resource::<ScriptTypeMap>()
        .and_then(|stm| stm.component_id(tid))
    {
        Some(id) => id,
        None => {
            set_last_error("script type not registered");
            return Err(StatusCode::ScriptNotFound);
        }
    };
    if !world.has_component_by_id(e, script_component_id) {
        set_last_error("script not found on entity");
        return Err(StatusCode::ScriptNotFound);
    }

    Ok(tid)
}

/// Read the element count of a woven single-dimension array field.
///
/// Writes the count to `out_len`, or `-1` when the array is null (either no value
/// is stored yet or the stored payload is an explicit null collection), which the
/// managed getter maps to a `NullReferenceException` on `.Length`. The script not
/// being attached or the node being dead is a hard access failure, distinct from
/// a null array.
///
/// # Safety
///
/// `field_name_ptr` must point to valid UTF-8 of length `field_name_len`.
/// `out_len` must be a valid pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_get_array_length(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    out_len: *mut i32,
) -> StatusCode {
    if field_name_ptr.is_null() || field_name_len < 0 || out_len.is_null() {
        set_last_error("invalid array length argument");
        return StatusCode::InvalidArgument;
    }

    let field_name = match unsafe { field_name_from_raw(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        if let Err(status) = validate_declared_sequence_field(world, tid.0, field_name, None, None)
        {
            return status;
        }

        let len = world
            .get_component::<DynamicScriptFields>(acacia_core::Entity::from(entity))
            .and_then(|fields| fields.get(tid.0, field_name))
            .and_then(|value| array_len(&value.bytes))
            .unwrap_or(-1);

        unsafe {
            *out_len = len;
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

/// Read one element of a woven single-dimension array field (two-call
/// count/fill, like `acacia_script_get_dynamic_field`).
///
/// Writes the element's serialized byte length to `out_len`; if `out_buf` is null
/// or too small no bytes are copied. A null array yields
/// [`StatusCode::ComponentNotFound`] (managed `NullReferenceException`); an
/// out-of-range index on a present array yields [`StatusCode::InvalidArgument`]
/// (managed `IndexOutOfRangeException`) — both are reported on the first
/// (`out_buf`-null) call, before the managed forwarder sizes and re-calls.
///
/// # Safety
///
/// `field_name_ptr` must point to valid UTF-8 of length `field_name_len`.
/// `out_len` must be a valid pointer; `out_buf` may be null when sizing.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_get_array_element(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    index: i32,
    element_tag: u8,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: *mut i32,
) -> StatusCode {
    if field_name_ptr.is_null() || field_name_len < 0 || out_len.is_null() || buf_len < 0 {
        set_last_error("invalid array element argument");
        return StatusCode::InvalidArgument;
    }

    let field_name = match unsafe { field_name_from_raw(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        if let Err(status) =
            validate_declared_sequence_field(world, tid.0, field_name, None, Some(element_tag))
        {
            return status;
        }

        let e = acacia_core::Entity::from(entity);
        let Some(value) = world
            .get_component::<DynamicScriptFields>(e)
            .and_then(|fields| fields.get(tid.0, field_name))
        else {
            set_last_error("array field is null");
            unsafe {
                *out_len = 0;
            }
            return StatusCode::ComponentNotFound;
        };

        // A stored null collection is a null reference too.
        if array_len(&value.bytes) == Some(-1) {
            set_last_error("array field is null");
            unsafe {
                *out_len = 0;
            }
            return StatusCode::ComponentNotFound;
        }

        let Some(element) = array_get_element_slice(&value.bytes, element_tag, index) else {
            set_last_error("array element index out of range");
            unsafe {
                *out_len = 0;
            }
            return StatusCode::InvalidArgument;
        };

        let required_len = match i32::try_from(element.len()) {
            Ok(len) => len,
            Err(_) => {
                set_last_error("array element is too large for FFI");
                return StatusCode::InternalError;
            }
        };

        unsafe {
            *out_len = required_len;
        }

        if !out_buf.is_null() {
            if (buf_len as usize) < element.len() {
                set_last_error("array element output buffer is too small");
                return StatusCode::InvalidArgument;
            }
            unsafe {
                std::ptr::copy_nonoverlapping(element.as_ptr(), out_buf, element.len());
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

/// Overwrite one element of a woven single-dimension array field in place with
/// the already-encoded `element` bytes, restamping the field's change stamp.
///
/// A null array yields [`StatusCode::ComponentNotFound`] (managed
/// `NullReferenceException`); an out-of-range index or an ill-formed replacement
/// yields [`StatusCode::InvalidArgument`] (managed `IndexOutOfRangeException`).
/// The element count is unchanged — resizing goes through a whole-array
/// assignment.
///
/// # Safety
///
/// `field_name_ptr` must point to valid UTF-8 of length `field_name_len`.
/// `data_ptr` must point to `data_len` bytes, or may be null when
/// `data_len == 0`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_set_array_element(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    index: i32,
    element_tag: u8,
    data_ptr: *const u8,
    data_len: i32,
) -> StatusCode {
    if field_name_ptr.is_null() || field_name_len < 0 || data_len < 0 {
        set_last_error("invalid array element argument");
        return StatusCode::InvalidArgument;
    }
    if data_len > 0 && data_ptr.is_null() {
        set_last_error("invalid array element data pointer");
        return StatusCode::InvalidArgument;
    }

    let field_name = match unsafe { field_name_from_raw(field_name_ptr, field_name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };

    let new_element = if data_len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(data_ptr, data_len as usize) }
    };

    match with_world_mut(|world| {
        let tid = match resolve_attached_script(world, entity, type_id) {
            Ok(tid) => tid,
            Err(status) => return status,
        };
        let declared = match validate_declared_sequence_field(
            world,
            tid.0,
            field_name,
            None,
            Some(element_tag),
        ) {
            Ok(field) => field,
            Err(status) => return status,
        };
        if let Err(status) = reject_generic_reference_write(declared) {
            return status;
        }
        if !validate_dynamic_role_payload(new_element, element_tag, &declared.element_layout) {
            set_last_error("array element violates its field-map wire layout");
            return StatusCode::InvalidArgument;
        }

        let e = acacia_core::Entity::from(entity);
        let Some(value) = world
            .get_component::<DynamicScriptFields>(e)
            .and_then(|fields| fields.get(tid.0, field_name))
        else {
            set_last_error("array field is null");
            return StatusCode::ComponentNotFound;
        };

        if array_len(&value.bytes) == Some(-1) {
            set_last_error("array field is null");
            return StatusCode::ComponentNotFound;
        }

        let encoding = value.encoding;
        let Some(updated) = array_set_element(&value.bytes, element_tag, index, new_element) else {
            set_last_error("array element index out of range or malformed element");
            return StatusCode::InvalidArgument;
        };

        ensure_dynamic_script_fields(world, e);
        let fields = world
            .get_component_mut::<DynamicScriptFields>(e)
            .expect("DynamicScriptFields present after ensure");
        fields.set(
            tid.0,
            field_name.to_owned(),
            DynamicFieldValue {
                encoding,
                bytes: updated,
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
