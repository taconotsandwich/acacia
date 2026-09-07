//! Moving one collection write between the wire shape and the mounted one.
//!
//! A wire record names its key, its fields and their values in a byte arena; a
//! mounted record owns all of it. Decoding is where a batch that cannot be read
//! is refused, and it is refused as a whole: a record whose field list is not
//! there, a field named twice, or a key whose text the arena does not hold
//! rejects the write before the presentation surface is asked to check what it
//! would leave behind.

use acacia_core::Entity;
use acacia_ui_api::{
    UiCollectionChange as WireChange, UiCollectionChangeData, UiCollectionFieldId,
    UiCollectionFieldValue, UiCollectionId, UiCollectionRecord as WireRecord, UiCommandError,
    UiCommandResultValue, UiSliceRef,
};

use super::arena::arena_slice;
use super::value::{binding_value, selection_key};
use crate::mounted::{UiCollectionChange, UiCollectionRecord, UiDocumentStore};
use crate::presentation::{
    apply_presentation_collection_diff, replace_presentation_collection, UiBindingValue,
};

/// Replace everything one collection holds.
pub(super) fn replace_collection(
    store: &mut UiDocumentStore,
    document_instance: acacia_ui_api::UiDocumentInstanceId,
    collection: UiCollectionId,
    records: UiSliceRef<WireRecord>,
    arena: &[u8],
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = collection_owner(store, document_instance, collection)?;
    let records = decode_records(records, arena)?;
    let state = store
        .get_mut(canvas)
        .ok_or(UiCommandError::UnknownElement)?;
    replace_presentation_collection(state, collection, records)
        .map(|_| UiCommandResultValue::none())
}

/// Apply an ordered diff to one collection.
pub(super) fn apply_collection_diff(
    store: &mut UiDocumentStore,
    document_instance: acacia_ui_api::UiDocumentInstanceId,
    collection: UiCollectionId,
    changes: UiSliceRef<WireChange>,
    arena: &[u8],
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = collection_owner(store, document_instance, collection)?;
    let changes = arena_slice(arena, changes).ok_or(UiCommandError::TransactionRejected)?;
    let changes: Vec<UiCollectionChange> = changes
        .into_iter()
        .map(|change| decode_change(change, arena))
        .collect::<Result<_, _>>()
        .map_err(|_| UiCommandError::TransactionRejected)?;
    let state = store
        .get_mut(canvas)
        .ok_or(UiCommandError::UnknownElement)?;
    apply_presentation_collection_diff(state, collection, &changes)
        .map(|_| UiCommandResultValue::none())
}

/// The canvas whose mount projects `collection`.
fn collection_owner(
    store: &UiDocumentStore,
    document_instance: acacia_ui_api::UiDocumentInstanceId,
    collection: UiCollectionId,
) -> Result<Entity, UiCommandError> {
    store
        .iter()
        .find(|(_, state)| {
            state.document_instance() == document_instance
                && state.document.declares_collection(collection)
        })
        .map(|(&canvas, _)| canvas)
        .ok_or(UiCommandError::UnknownElement)
}

/// The mounted records a wire record list names.
fn decode_records(
    records: UiSliceRef<WireRecord>,
    arena: &[u8],
) -> Result<Vec<UiCollectionRecord>, UiCommandError> {
    arena_slice(arena, records)
        .ok_or(UiCommandError::TransactionRejected)?
        .into_iter()
        .map(|record| decode_record(record, arena))
        .collect::<Result<_, _>>()
        .map_err(|_| UiCommandError::TransactionRejected)
}

/// The mounted record `record` names.
///
/// A record naming a parent describes a tree, and a flat projection would show
/// it as a sibling of the record it hangs under. That is a shape this runtime
/// does not project, so it is refused rather than flattened.
fn decode_record(record: WireRecord, arena: &[u8]) -> Result<UiCollectionRecord, UiCommandError> {
    if record.parent.get().is_some() {
        return Err(UiCommandError::TransactionRejected);
    }
    Ok(UiCollectionRecord::new(
        selection_key(record.key, arena)?,
        decode_fields(record.fields, arena)?,
    ))
}

/// The mounted field values a wire field list names.
fn decode_fields(
    fields: UiSliceRef<UiCollectionFieldValue>,
    arena: &[u8],
) -> Result<Vec<(UiCollectionFieldId, UiBindingValue)>, UiCommandError> {
    let fields = arena_slice(arena, fields).ok_or(UiCommandError::WrongValueKind)?;
    let mut decoded = Vec::with_capacity(fields.len());
    for field in fields {
        if decoded.iter().any(|(known, _)| *known == field.field) {
            return Err(UiCommandError::WrongValueKind);
        }
        decoded.push((field.field, binding_value(field.value, arena)?));
    }
    Ok(decoded)
}

/// The mounted change `change` names.
fn decode_change(change: WireChange, arena: &[u8]) -> Result<UiCollectionChange, UiCommandError> {
    let data = change.data().map_err(|_| UiCommandError::WrongValueKind)?;
    Ok(match data {
        UiCollectionChangeData::Insert(insert) => UiCollectionChange::Insert {
            after: insert
                .after_key
                .get()
                .map(|key| selection_key(key, arena))
                .transpose()?,
            record: decode_record(insert.record, arena)?,
        },
        UiCollectionChangeData::Update(update) => UiCollectionChange::Update {
            key: selection_key(update.key, arena)?,
            fields: decode_fields(update.fields, arena)?,
        },
        UiCollectionChangeData::Move(moved) => UiCollectionChange::Move {
            key: selection_key(moved.key, arena)?,
            after: moved
                .after_key
                .get()
                .map(|key| selection_key(key, arena))
                .transpose()?,
        },
        UiCollectionChangeData::Remove(key) => UiCollectionChange::Remove {
            key: selection_key(key, arena)?,
        },
        UiCollectionChangeData::Clear => UiCollectionChange::Clear,
    })
}
