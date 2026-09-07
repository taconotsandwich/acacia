//! The binding slots of a mounted document, addressed by authored name.
//!
//! A slot is a name the document was compiled against, so nothing here names an
//! element: one write drives every element that bound the name. Updates are
//! applied as one transaction, so a batch either lands whole or changes
//! nothing, and a refusal is an answer the managed `Try` surface turns into
//! `false` rather than a fault.
//!
//! Collection keys are the one kind this surface does not carry. Nothing in the
//! FFI selects records by key at all, so a slot compiled for keys is reported
//! as holding keys on a read and refused on a write, instead of being spelled
//! as something it is not.

use super::presentation::{mounted_state, mounted_state_mut, read_flag};
use super::*;

/// A slot nothing has committed into. Only a read answers this.
pub(super) const KIND_NONE: u8 = 0;
/// A true or false state.
pub(super) const KIND_BOOLEAN: u8 = 1;
/// A whole number, such as a selected position.
pub(super) const KIND_INTEGER: u8 = 2;
/// A finite real number, such as a slider's value.
pub(super) const KIND_NUMBER: u8 = 3;
/// Text.
pub(super) const KIND_TEXT: u8 = 4;
/// An asset, as sixteen UUID bytes.
pub(super) const KIND_ASSET: u8 = 5;
/// One or several collection keys, which this surface names but does not carry.
pub(super) const KIND_KEYS: u8 = 6;

/// One value written into one binding slot.
///
/// The record carries a place for every kind and says with `kind` which one it
/// means, because a C ABI cannot describe a tagged union. Only the payload the
/// kind names is read; the rest is ignored.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiUiBindingWrite {
    /// UTF-8 bytes of the authored binding name.
    pub name_ptr: *const u8,
    /// Length of the binding name in bytes.
    pub name_len: i32,
    /// Which payload this record carries.
    pub kind: u8,
    /// The payload of a boolean write, which is zero or one.
    pub boolean: u8,
    /// The payload of an integer write.
    pub integer: i64,
    /// The payload of a number write.
    pub number: f64,
    /// UTF-8 bytes of a text write.
    pub text_ptr: *const u8,
    /// Length of the text in bytes.
    pub text_len: i32,
    /// The sixteen UUID bytes of an asset write.
    pub asset: [u8; 16],
}

/// What one binding slot holds.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiUiBindingValue {
    /// Which payload the slot holds, or `0` when nothing has been committed.
    pub kind: u8,
    /// The boolean the slot holds.
    pub boolean: u8,
    /// The integer the slot holds.
    pub integer: i64,
    /// The number the slot holds.
    pub number: f64,
    /// The sixteen UUID bytes of the asset the slot holds.
    pub asset: [u8; 16],
    /// The whole length in bytes of the text the slot holds.
    pub text_len: i32,
}

/// Apply `count` updates to a mounted document as one transaction.
///
/// Every update is checked against the mounted document before any of it is
/// applied, so a batch one update refuses leaves every slot and every element
/// exactly as they were. Naming one slot twice commits the last value written
/// to it. An empty batch is a call that changes nothing, not a mistake.
///
/// # Safety
///
/// `updates` must point to `count` readable records, and every pointer inside
/// each record must be valid for its declared length.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_bindings_apply(
    canvas_entity: FfiEntity,
    updates: *const FfiUiBindingWrite,
    count: i32,
) -> StatusCode {
    if count < 0 || (count > 0 && updates.is_null()) {
        set_last_error("invalid UI binding update array");
        return StatusCode::InvalidArgument;
    }
    let staged = match unsafe { read_updates(updates, count) } {
        Ok(staged) => staged,
        Err(status) => return status,
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state_mut(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        match acacia_ui::apply_presentation_bindings(state, &staged) {
            Ok(_) => StatusCode::Ok,
            Err(error) => {
                set_last_error(&format!(
                    "the UI binding transaction was rejected: {error:?}"
                ));
                StatusCode::InvalidArgument
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Report what one binding slot holds and, when the buffer is large enough,
/// copy the text of a text slot into it.
///
/// `out_value.text_len` always ends up holding the whole length, so a caller
/// that passed too small a buffer learns the size to retry with from the same
/// answer that tells it the slot holds text at all. A document that declares no
/// such slot is refused; a slot nothing has written answers the kind `0`, which
/// is a different answer from an empty text.
///
/// # Safety
///
/// The name pointer must be valid for its declared length, `out_value` must be
/// writable, and `out_text` must point to `out_text_capacity` writable bytes
/// when the capacity is greater than zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_bindings_read(
    canvas_entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_value: *mut FfiUiBindingValue,
    out_text: *mut u8,
    out_text_capacity: i32,
) -> StatusCode {
    if out_value.is_null() || out_text_capacity < 0 || (out_text_capacity > 0 && out_text.is_null())
    {
        set_last_error("invalid UI binding value output buffer");
        return StatusCode::InvalidArgument;
    }
    let name = match read_binding_name(name_ptr, name_len) {
        Ok(name) => name,
        Err(status) => return status,
    };
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let held = match acacia_ui::presentation_binding(&state, binding_id(&name)) {
            Ok(held) => held,
            Err(error) => return refused_binding(&name, error),
        };
        let (value, text) = match held {
            Some(value) => describe(value),
            None => (empty_value(), String::new()),
        };
        let Ok(len) = i32::try_from(text.len()) else {
            set_last_error("UI binding text is larger than the FFI can report");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_value = FfiUiBindingValue {
                text_len: len,
                ..value
            };
        }
        if len > 0 && len <= out_text_capacity {
            unsafe {
                core::ptr::copy_nonoverlapping(text.as_ptr(), out_text, text.len());
            }
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// The identity an authored binding name derives.
fn binding_id(name: &str) -> acacia_ui::UiBindingId {
    acacia_ui::UiBindingId::from_name(name)
}

/// The binding name at `ptr`, or the status saying it names none.
fn read_binding_name(ptr: *const u8, len: i32) -> Result<String, StatusCode> {
    let value = unsafe { read_utf8(ptr, len, "UI binding name") }?;
    if value.trim().is_empty() {
        set_last_error("UI binding name must not be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(value)
}

/// Report a refused binding read. A document that declares no such slot is the
/// same "no such thing" the element surface reports for an element it does not
/// hold; anything else says what the slot refused.
fn refused_binding(name: &str, error: acacia_ui::UiCommandError) -> StatusCode {
    match error {
        acacia_ui::UiCommandError::UnknownElement | acacia_ui::UiCommandError::StaleGeneration => {
            set_last_error(&format!(
                "mounted UI document declares no binding named `{name}`"
            ));
            StatusCode::InvalidHandle
        }
        error => {
            set_last_error(&format!("the binding `{name}` was refused: {error:?}"));
            StatusCode::InvalidArgument
        }
    }
}

/// A value record carrying nothing.
fn empty_value() -> FfiUiBindingValue {
    FfiUiBindingValue {
        kind: KIND_NONE,
        boolean: 0,
        integer: 0,
        number: 0.0,
        asset: [0; 16],
        text_len: 0,
    }
}

/// Spell one committed value as a record and, for a text value, the bytes the
/// caller copies separately.
fn describe(value: acacia_ui::UiBindingValue) -> (FfiUiBindingValue, String) {
    let empty = empty_value();
    match value {
        acacia_ui::UiBindingValue::Boolean(held) => (
            FfiUiBindingValue {
                kind: KIND_BOOLEAN,
                boolean: u8::from(held),
                ..empty
            },
            String::new(),
        ),
        acacia_ui::UiBindingValue::Integer(held) => (
            FfiUiBindingValue {
                kind: KIND_INTEGER,
                integer: held,
                ..empty
            },
            String::new(),
        ),
        acacia_ui::UiBindingValue::Number(held) => (
            FfiUiBindingValue {
                kind: KIND_NUMBER,
                number: held,
                ..empty
            },
            String::new(),
        ),
        acacia_ui::UiBindingValue::Text(held) => (
            FfiUiBindingValue {
                kind: KIND_TEXT,
                ..empty
            },
            held,
        ),
        acacia_ui::UiBindingValue::Asset(held) => (
            FfiUiBindingValue {
                kind: KIND_ASSET,
                asset: *held.uuid().as_bytes(),
                ..empty
            },
            String::new(),
        ),
        // A key is a record's identity in a collection, which no entry point
        // here hands out or takes. The slot is named rather than spelled.
        acacia_ui::UiBindingValue::CollectionKey(_)
        | acacia_ui::UiBindingValue::CollectionKeys(_) => (
            FfiUiBindingValue {
                kind: KIND_KEYS,
                ..empty
            },
            String::new(),
        ),
    }
}

/// Read `count` staged updates, in the order the caller wrote them.
///
/// # Safety
///
/// `updates` must point to `count` readable records, and every pointer inside
/// each record must be valid for its declared length.
unsafe fn read_updates(
    updates: *const FfiUiBindingWrite,
    count: i32,
) -> Result<Vec<acacia_ui::UiBindingWrite>, StatusCode> {
    let mut staged = Vec::with_capacity(count as usize);
    for position in 0..count {
        let record = unsafe { &*updates.add(position as usize) };
        let name = read_binding_name(record.name_ptr, record.name_len)?;
        let value = unsafe { read_value(record) }?;
        staged.push(acacia_ui::UiBindingWrite {
            binding: binding_id(&name),
            value,
        });
    }
    Ok(staged)
}

/// One typed value as a C caller spells it: a kind and a place for every
/// payload the kind may name.
///
/// A binding write and a collection field carry the same seven pieces, so the
/// reading of them is stated once here rather than in each record.
#[derive(Clone, Copy)]
pub(super) struct FfiValuePayload {
    /// Which payload this value carries.
    pub(super) kind: u8,
    /// The payload of a boolean value, which is zero or one.
    pub(super) boolean: u8,
    /// The payload of an integer value.
    pub(super) integer: i64,
    /// The payload of a number value.
    pub(super) number: f64,
    /// UTF-8 bytes of a text value.
    pub(super) text_ptr: *const u8,
    /// Length of the text in bytes.
    pub(super) text_len: i32,
    /// The sixteen UUID bytes of an asset value.
    pub(super) asset: [u8; 16],
}

/// The mounted value one payload carries.
///
/// # Safety
///
/// Every pointer inside `payload` must be valid for its declared length.
pub(super) unsafe fn read_payload(
    payload: FfiValuePayload,
    what: &str,
) -> Result<acacia_ui::UiBindingValue, StatusCode> {
    match payload.kind {
        KIND_BOOLEAN => Ok(acacia_ui::UiBindingValue::Boolean(read_flag(
            what,
            payload.boolean,
        )?)),
        KIND_INTEGER => Ok(acacia_ui::UiBindingValue::Integer(payload.integer)),
        KIND_NUMBER => Ok(acacia_ui::UiBindingValue::Number(payload.number)),
        KIND_TEXT => {
            let text = unsafe { read_utf8(payload.text_ptr, payload.text_len, "UI value text") }?;
            Ok(acacia_ui::UiBindingValue::Text(text))
        }
        KIND_ASSET => Ok(acacia_ui::UiBindingValue::Asset(
            acacia_core::AssetId::from_uuid(uuid::Uuid::from_bytes(payload.asset)),
        )),
        KIND_KEYS => {
            set_last_error("this UI surface cannot write a collection key value");
            Err(StatusCode::InvalidArgument)
        }
        kind => {
            set_last_error(&format!("`{kind}` is not a UI value kind"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// The value one staged record carries.
///
/// # Safety
///
/// Every pointer inside `record` must be valid for its declared length.
unsafe fn read_value(record: &FfiUiBindingWrite) -> Result<acacia_ui::UiBindingValue, StatusCode> {
    unsafe {
        read_payload(
            FfiValuePayload {
                kind: record.kind,
                boolean: record.boolean,
                integer: record.integer,
                number: record.number,
                text_ptr: record.text_ptr,
                text_len: record.text_len,
                asset: record.asset,
            },
            "binding",
        )
    }
}
