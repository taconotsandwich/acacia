//! Variable-length structural FFI over a woven `List<T>` field, backed by the
//! same native array/list payload in `DynamicScriptFields` the array element
//! accessors use.
//!
//! A woven `List<T>` shares the array codec for element get/set (through
//! [`super::array`]) and its whole-field assignment path (through
//! `acacia_script_set_dynamic_field`). What a list adds over a fixed-length array
//! is the two structural primitives here — [`acacia_script_list_insert_element`]
//! grows the payload by one element (`List<T>.Add` / `List<T>.Insert`) and
//! [`acacia_script_list_remove_element`] shrinks it by one
//! (`List<T>.RemoveAt` / `List<T>.Remove`). Both splice the flat native payload in
//! place and restamp the field's change stamp so a live enumeration observes the
//! mutation.
//!
//! Null semantics match the array element accessors and a null `List<T>`
//! reference: an absent field or a stored null-collection payload (`count == -1`)
//! reports [`StatusCode::ComponentNotFound`], which the managed shim raises as
//! `NullReferenceException` (calling `.Add`/`.RemoveAt` through a null list). An
//! out-of-range index on a present list is [`StatusCode::InvalidArgument`], raised
//! as `ArgumentOutOfRangeException` by the shim.

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::field_map::{
    array_insert_element, array_len, array_remove_element, validate_dynamic_role_payload,
    DynamicFieldKind,
};
use acacia_scripting_core::{DynamicFieldValue, DynamicScriptFields};
use acacia_scripting_core::{FfiEntity, FfiScriptTypeId, StatusCode};

use super::array::{
    field_name_from_raw, resolve_attached_script, validate_declared_sequence_field,
};
use super::{ensure_dynamic_script_fields, reject_generic_reference_write};

/// The sentinel `index` that means "append at the current end" — the woven
/// `List<T>.Add` passes it so a single FFI call can grow the list without first
/// reading its length. Any non-negative index is an explicit insertion position
/// validated against `0..=count` by the codec.
const APPEND_AT_END: i32 = -1;

/// Insert one already-encoded element into a woven `List<T>` field, growing the
/// list by one and restamping the field.
///
/// `index` is the insertion position in `0..=count`, or [`APPEND_AT_END`]
/// (`-1`) to append. A null list (absent field or a stored null collection)
/// yields [`StatusCode::ComponentNotFound`] (managed `NullReferenceException`); an
/// out-of-range index or an ill-formed element yields
/// [`StatusCode::InvalidArgument`].
///
/// # Safety
///
/// `field_name_ptr` must point to valid UTF-8 of length `field_name_len`.
/// `data_ptr` must point to `data_len` bytes, or may be null when `data_len == 0`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_list_insert_element(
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
        set_last_error("invalid list element argument");
        return StatusCode::InvalidArgument;
    }
    if data_len > 0 && data_ptr.is_null() {
        set_last_error("invalid list element data pointer");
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
            Some(DynamicFieldKind::List),
            Some(element_tag),
        ) {
            Ok(field) => field,
            Err(status) => return status,
        };
        if let Err(status) = reject_generic_reference_write(declared) {
            return status;
        }
        if !validate_dynamic_role_payload(new_element, element_tag, &declared.element_layout) {
            set_last_error("list element violates its field-map wire layout");
            return StatusCode::InvalidArgument;
        }

        let e = acacia_core::Entity::from(entity);
        let Some(value) = world
            .get_component::<DynamicScriptFields>(e)
            .and_then(|fields| fields.get(tid.0, field_name))
        else {
            set_last_error("list field is null");
            return StatusCode::ComponentNotFound;
        };

        let count = match array_len(&value.bytes) {
            Some(count) if count >= 0 => count,
            _ => {
                set_last_error("list field is null");
                return StatusCode::ComponentNotFound;
            }
        };

        let effective_index = if index == APPEND_AT_END { count } else { index };

        let encoding = value.encoding;
        let Some(updated) =
            array_insert_element(&value.bytes, element_tag, effective_index, new_element)
        else {
            set_last_error("list insert index out of range or malformed element");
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

/// Remove element `index` from a woven `List<T>` field, shrinking the list by one
/// and restamping the field.
///
/// A null list yields [`StatusCode::ComponentNotFound`] (managed
/// `NullReferenceException`); an out-of-range index (outside `0..count`) yields
/// [`StatusCode::InvalidArgument`].
///
/// # Safety
///
/// `field_name_ptr` must point to valid UTF-8 of length `field_name_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_script_list_remove_element(
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
    field_name_ptr: *const u8,
    field_name_len: i32,
    index: i32,
    element_tag: u8,
) -> StatusCode {
    if field_name_ptr.is_null() || field_name_len < 0 {
        set_last_error("invalid list element argument");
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
        let declared = match validate_declared_sequence_field(
            world,
            tid.0,
            field_name,
            Some(DynamicFieldKind::List),
            Some(element_tag),
        ) {
            Ok(field) => field,
            Err(status) => return status,
        };
        if let Err(status) = reject_generic_reference_write(declared) {
            return status;
        }

        let e = acacia_core::Entity::from(entity);
        let Some(value) = world
            .get_component::<DynamicScriptFields>(e)
            .and_then(|fields| fields.get(tid.0, field_name))
        else {
            set_last_error("list field is null");
            return StatusCode::ComponentNotFound;
        };

        if !matches!(array_len(&value.bytes), Some(count) if count >= 0) {
            set_last_error("list field is null");
            return StatusCode::ComponentNotFound;
        }

        let encoding = value.encoding;
        let Some(updated) = array_remove_element(&value.bytes, element_tag, index) else {
            set_last_error("list remove index out of range");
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
