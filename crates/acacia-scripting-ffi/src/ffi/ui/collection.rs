//! The collections a mounted document projects, addressed by authored name.
//!
//! A collection is a list of keyed records; the document says which template
//! each record is projected through, so nothing here names an element either.
//! A write is one transaction: the whole list it would leave behind is checked
//! before any of it is stored, and a refusal is an answer the managed surface
//! turns into `false` rather than a fault.
//!
//! Records and their fields travel as two flat arrays rather than as nested
//! ones: each field says which record it belongs to. That keeps every record a
//! C caller writes a fixed-size record with no pointers into pointers, which is
//! the same shape every other surface here uses.

use super::binding::{read_payload, FfiValuePayload};
use super::presentation::{mounted_state, mounted_state_mut};
use super::*;

/// A key naming no record. Only an optional key answers this.
const KEY_NONE: u8 = 0;
/// A stable integer key.
const KEY_INTEGER: u8 = 1;
/// A stable text key.
const KEY_TEXT: u8 = 2;

/// Insert a record after a sibling.
const CHANGE_INSERT: u8 = 0;
/// Replace some fields of a record.
const CHANGE_UPDATE: u8 = 1;
/// Move a record after a sibling.
const CHANGE_MOVE: u8 = 2;
/// Remove a record.
const CHANGE_REMOVE: u8 = 3;
/// Remove every record.
const CHANGE_CLEAR: u8 = 4;

/// One record's stable identity.
///
/// The record carries a place for each spelling and says with `kind` which one
/// it means; only the payload the kind names is read.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiUiCollectionKey {
    /// Which spelling this key carries, or `0` for no key at all.
    pub kind: u8,
    /// The integer key.
    pub integer: i64,
    /// UTF-8 bytes of the text key.
    pub text_ptr: *const u8,
    /// Length of the text key in bytes.
    pub text_len: i32,
}

/// One field of one record.
///
/// `record` is the position of the record or the change this field belongs to,
/// which is what makes a flat array of fields describe a list of records.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiUiCollectionField {
    /// Position of the record or change this field belongs to.
    pub record: i32,
    /// UTF-8 bytes of the authored field name.
    pub name_ptr: *const u8,
    /// Length of the field name in bytes.
    pub name_len: i32,
    /// Which payload this field carries.
    pub kind: u8,
    /// The payload of a boolean field, which is zero or one.
    pub boolean: u8,
    /// The payload of an integer field.
    pub integer: i64,
    /// The payload of a number field.
    pub number: f64,
    /// UTF-8 bytes of a text field.
    pub text_ptr: *const u8,
    /// Length of the text in bytes.
    pub text_len: i32,
    /// The sixteen UUID bytes of an asset field.
    pub asset: [u8; 16],
}

/// One change in a collection diff.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiUiCollectionChange {
    /// Which change this is.
    pub kind: u8,
    /// The record this change names; unused by a clear.
    pub key: FfiUiCollectionKey,
    /// The sibling an insert or a move places the record after; a key of kind
    /// `0` places it at the start.
    pub after: FfiUiCollectionKey,
}

/// Replace everything one collection of a mounted document holds.
///
/// The replacement is checked whole -- every key unique, every field one the
/// document declares, every value the kind that field carries -- before any of
/// it is stored, so a refused call leaves the collection and the canvas exactly
/// as they were. An empty replacement empties the collection.
///
/// # Safety
///
/// `keys` must point to `key_count` readable records and `fields` to
/// `field_count`, and every pointer inside each record must be valid for its
/// declared length.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_collection_replace(
    canvas_entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    keys: *const FfiUiCollectionKey,
    key_count: i32,
    fields: *const FfiUiCollectionField,
    field_count: i32,
) -> StatusCode {
    if let Err(status) =
        counted(keys, key_count, "record").and(counted(fields, field_count, "field"))
    {
        return status;
    }
    let name = match read_collection_name(name_ptr, name_len) {
        Ok(name) => name,
        Err(status) => return status,
    };
    let records = match unsafe { read_records(keys, key_count, fields, field_count) } {
        Ok(records) => records,
        Err(status) => return status,
    };
    in_world_mut(canvas_entity, |state| {
        acacia_ui::replace_presentation_collection(
            state,
            acacia_ui::UiCollectionId::from_name(&name),
            records,
        )
        .map_or_else(|error| refused(&name, error), |_| StatusCode::Ok)
    })
}

/// Apply an ordered diff to one collection of a mounted document.
///
/// The changes are folded in order onto what the collection holds and the
/// result is checked whole, so a change naming a record the fold does not hold
/// rejects the batch instead of being skipped.
///
/// # Safety
///
/// `changes` must point to `change_count` readable records and `fields` to
/// `field_count`, and every pointer inside each record must be valid for its
/// declared length.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_collection_apply(
    canvas_entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    changes: *const FfiUiCollectionChange,
    change_count: i32,
    fields: *const FfiUiCollectionField,
    field_count: i32,
) -> StatusCode {
    if let Err(status) =
        counted(changes, change_count, "change").and(counted(fields, field_count, "field"))
    {
        return status;
    }
    let name = match read_collection_name(name_ptr, name_len) {
        Ok(name) => name,
        Err(status) => return status,
    };
    let changes = match unsafe { read_changes(changes, change_count, fields, field_count) } {
        Ok(changes) => changes,
        Err(status) => return status,
    };
    in_world_mut(canvas_entity, |state| {
        acacia_ui::apply_presentation_collection_diff(
            state,
            acacia_ui::UiCollectionId::from_name(&name),
            &changes,
        )
        .map_or_else(|error| refused(&name, error), |_| StatusCode::Ok)
    })
}

/// Report how many records one collection of a mounted document holds.
///
/// # Safety
///
/// The name pointer must be valid for its declared length and `out_count` must
/// be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_collection_count(
    canvas_entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_count: *mut i32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("invalid UI collection count output");
        return StatusCode::InvalidArgument;
    }
    let name = match read_collection_name(name_ptr, name_len) {
        Ok(name) => name,
        Err(status) => return status,
    };
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let held = match acacia_ui::presentation_collection(
            &state,
            acacia_ui::UiCollectionId::from_name(&name),
        ) {
            Ok(held) => held,
            Err(error) => return refused(&name, error),
        };
        let Ok(count) = i32::try_from(held.len()) else {
            set_last_error("UI collection holds more records than the FFI can report");
            return StatusCode::InternalError;
        };
        unsafe { *out_count = count };
        StatusCode::Ok
    })
    .unwrap_or_else(no_world)
}

/// Run `write` against the mount of `canvas_entity`.
fn in_world_mut(
    canvas_entity: FfiEntity,
    write: impl FnOnce(&mut acacia_ui::MountedUiInstance) -> StatusCode,
) -> StatusCode {
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        match mounted_state_mut(world, canvas) {
            Ok(state) => write(state),
            Err(status) => status,
        }
    })
    .unwrap_or_else(no_world)
}

/// The status a call with no world behind it answers.
fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

/// Check that an array of `count` records at `ptr` may be read.
fn counted<T>(ptr: *const T, count: i32, what: &str) -> Result<(), StatusCode> {
    if count < 0 || (count > 0 && ptr.is_null()) {
        set_last_error(&format!("invalid UI collection {what} array"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

/// The collection name at `ptr`, or the status saying it names none.
fn read_collection_name(ptr: *const u8, len: i32) -> Result<String, StatusCode> {
    let value = unsafe { read_utf8(ptr, len, "UI collection name") }?;
    if value.trim().is_empty() {
        set_last_error("UI collection name must not be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(value)
}

/// Report a refused collection call. A document that projects no such
/// collection is the same "no such thing" the element surface reports for an
/// element it does not hold; anything else says what the write refused.
fn refused(name: &str, error: acacia_ui::UiCommandError) -> StatusCode {
    match error {
        acacia_ui::UiCommandError::UnknownElement | acacia_ui::UiCommandError::StaleGeneration => {
            set_last_error(&format!(
                "mounted UI document projects no collection named `{name}`"
            ));
            StatusCode::InvalidHandle
        }
        error => {
            set_last_error(&format!("the collection `{name}` was refused: {error:?}"));
            StatusCode::InvalidArgument
        }
    }
}

/// The mounted records `keys` and `fields` describe.
///
/// # Safety
///
/// Both arrays must be readable for their counts, and every pointer inside
/// each record must be valid for its declared length.
unsafe fn read_records(
    keys: *const FfiUiCollectionKey,
    key_count: i32,
    fields: *const FfiUiCollectionField,
    field_count: i32,
) -> Result<Vec<acacia_ui::UiCollectionRecord>, StatusCode> {
    let grouped = unsafe { read_fields(fields, field_count, key_count) }?;
    let mut records = Vec::with_capacity(key_count as usize);
    for (position, fields) in grouped.into_iter().enumerate() {
        let key =
            unsafe { read_key(&*keys.add(position)) }?.ok_or_else(|| missing_key("a record"))?;
        records.push(acacia_ui::UiCollectionRecord::new(key, fields));
    }
    Ok(records)
}

/// The mounted changes `changes` and `fields` describe.
///
/// # Safety
///
/// Both arrays must be readable for their counts, and every pointer inside
/// each record must be valid for its declared length.
unsafe fn read_changes(
    changes: *const FfiUiCollectionChange,
    change_count: i32,
    fields: *const FfiUiCollectionField,
    field_count: i32,
) -> Result<Vec<acacia_ui::UiCollectionChange>, StatusCode> {
    let grouped = unsafe { read_fields(fields, field_count, change_count) }?;
    let mut decoded = Vec::with_capacity(change_count as usize);
    for (position, fields) in grouped.into_iter().enumerate() {
        let change = unsafe { &*changes.add(position) };
        let key = unsafe { read_key(&change.key) }?;
        let after = unsafe { read_key(&change.after) }?;
        decoded.push(match change.kind {
            CHANGE_INSERT => acacia_ui::UiCollectionChange::Insert {
                after,
                record: acacia_ui::UiCollectionRecord::new(
                    key.ok_or_else(|| missing_key("an insert"))?,
                    fields,
                ),
            },
            CHANGE_UPDATE => acacia_ui::UiCollectionChange::Update {
                key: key.ok_or_else(|| missing_key("an update"))?,
                fields,
            },
            CHANGE_MOVE => acacia_ui::UiCollectionChange::Move {
                key: key.ok_or_else(|| missing_key("a move"))?,
                after,
            },
            CHANGE_REMOVE => acacia_ui::UiCollectionChange::Remove {
                key: key.ok_or_else(|| missing_key("a remove"))?,
            },
            CHANGE_CLEAR => acacia_ui::UiCollectionChange::Clear,
            kind => {
                set_last_error(&format!("`{kind}` is not a UI collection change kind"));
                return Err(StatusCode::InvalidArgument);
            }
        });
    }
    Ok(decoded)
}

/// The status a change or record missing the key it needs answers.
fn missing_key(what: &str) -> StatusCode {
    set_last_error(&format!("{what} needs a collection key"));
    StatusCode::InvalidArgument
}

/// The fields of each of `owners` records, in the order the caller wrote them.
///
/// A field naming a record outside the list describes nothing, so it is
/// refused rather than dropped.
///
/// # Safety
///
/// `fields` must point to `count` readable records, and every pointer inside
/// each must be valid for its declared length.
#[allow(clippy::type_complexity)]
unsafe fn read_fields(
    fields: *const FfiUiCollectionField,
    count: i32,
    owners: i32,
) -> Result<Vec<Vec<(acacia_ui::UiCollectionFieldId, acacia_ui::UiBindingValue)>>, StatusCode> {
    let mut grouped = vec![Vec::new(); owners.max(0) as usize];
    for position in 0..count {
        let field = unsafe { &*fields.add(position as usize) };
        let Some(owner) = usize::try_from(field.record)
            .ok()
            .filter(|owner| *owner < grouped.len())
        else {
            set_last_error("a UI collection field names no record of this call");
            return Err(StatusCode::InvalidArgument);
        };
        let name =
            unsafe { read_utf8(field.name_ptr, field.name_len, "UI collection field name") }?;
        if name.trim().is_empty() {
            set_last_error("UI collection field name must not be empty");
            return Err(StatusCode::InvalidArgument);
        }
        let value = unsafe {
            read_payload(
                FfiValuePayload {
                    kind: field.kind,
                    boolean: field.boolean,
                    integer: field.integer,
                    number: field.number,
                    text_ptr: field.text_ptr,
                    text_len: field.text_len,
                    asset: field.asset,
                },
                "collection field",
            )
        }?;
        grouped[owner].push((acacia_ui::UiCollectionFieldId::from_name(&name), value));
    }
    Ok(grouped)
}

/// The mounted key one record names, or `None` when it names none.
///
/// # Safety
///
/// The key's text pointer must be valid for its declared length.
unsafe fn read_key(
    key: &FfiUiCollectionKey,
) -> Result<Option<acacia_ui::UiSelectionKey>, StatusCode> {
    match key.kind {
        KEY_NONE => Ok(None),
        KEY_INTEGER => Ok(Some(acacia_ui::UiSelectionKey::Integer(key.integer))),
        KEY_TEXT => {
            let text = unsafe { read_utf8(key.text_ptr, key.text_len, "UI collection key") }?;
            Ok(Some(acacia_ui::UiSelectionKey::Text(text)))
        }
        kind => {
            set_last_error(&format!("`{kind}` is not a UI collection key kind"));
            Err(StatusCode::InvalidArgument)
        }
    }
}
