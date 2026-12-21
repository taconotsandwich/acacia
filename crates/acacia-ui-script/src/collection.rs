//! Moving one collection write between the wire shape and the mounted one.
//!
//! A wire record names its key, its fields and their values in a byte arena; a
//! mounted record owns all of it. Decoding is where a batch that cannot be read
//! is refused, and it is refused as a whole: a record whose field list is not
//! there, a field named twice, or a key whose text the arena does not hold
//! rejects the write before the presentation surface is asked to check what it
//! would leave behind.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{
    UICollectionChange as WireChange, UICollectionChangeData, UICollectionFieldId, UICollectionFieldValue,
    UICollectionId, UICollectionRecord as WireRecord, UICommandError, UICommandResultValue, UISliceRef,
};

use super::arena::arena_slice;
use super::value::{binding_value, selection_key};
use acacia_ui_mount::mounted::{UICollectionChange, UICollectionRecord, UIDocumentStore};
use acacia_ui_mount::presentation::{
    UIBindingValue, apply_presentation_collection_diff, replace_presentation_collection,
};

/// Replace everything one collection holds.
pub(super) fn replace_collection(
    world: &mut World,
    store: &mut UIDocumentStore,
    document_instance: acacia_ui_api::UIDocumentInstanceId,
    collection: UICollectionId,
    records: UISliceRef<WireRecord>,
    arena: &[u8],
) -> Result<UICommandResultValue, UICommandError> {
    let canvas = collection_owner(store, document_instance, collection)?;
    let records = decode_records(records, arena)?;
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    replace_presentation_collection(world, state, collection, records).map(|_| UICommandResultValue::none())
}

/// Apply an ordered diff to one collection.
pub(super) fn apply_collection_diff(
    world: &mut World,
    store: &mut UIDocumentStore,
    document_instance: acacia_ui_api::UIDocumentInstanceId,
    collection: UICollectionId,
    changes: UISliceRef<WireChange>,
    arena: &[u8],
) -> Result<UICommandResultValue, UICommandError> {
    let canvas = collection_owner(store, document_instance, collection)?;
    let changes = arena_slice(arena, changes).ok_or(UICommandError::TransactionRejected)?;
    let changes: Vec<UICollectionChange> = changes
        .into_iter()
        .map(|change| decode_change(change, arena))
        .collect::<Result<_, _>>()
        .map_err(|_| UICommandError::TransactionRejected)?;
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    apply_presentation_collection_diff(world, state, collection, &changes).map(|_| UICommandResultValue::none())
}

/// The canvas whose mount projects `collection`.
fn collection_owner(
    store: &UIDocumentStore,
    document_instance: acacia_ui_api::UIDocumentInstanceId,
    collection: UICollectionId,
) -> Result<Entity, UICommandError> {
    store
        .iter()
        .find(|(_, state)| state.document_instance() == document_instance && state.declares_collection(collection))
        .map(|(&canvas, _)| canvas)
        .ok_or(UICommandError::UnknownElement)
}

/// The mounted records a wire record list names.
fn decode_records(records: UISliceRef<WireRecord>, arena: &[u8]) -> Result<Vec<UICollectionRecord>, UICommandError> {
    arena_slice(arena, records)
        .ok_or(UICommandError::TransactionRejected)?
        .into_iter()
        .map(|record| decode_record(record, arena))
        .collect::<Result<_, _>>()
        .map_err(|_| UICommandError::TransactionRejected)
}

/// The mounted record `record` names.
fn decode_record(record: WireRecord, arena: &[u8]) -> Result<UICollectionRecord, UICommandError> {
    Ok(UICollectionRecord {
        key: selection_key(record.key, arena)?,
        parent: record.parent.get().map(|key| selection_key(key, arena)).transpose()?,
        fields: decode_fields(record.fields, arena)?,
    })
}

/// The mounted field values a wire field list names.
fn decode_fields(
    fields: UISliceRef<UICollectionFieldValue>,
    arena: &[u8],
) -> Result<Vec<(UICollectionFieldId, UIBindingValue)>, UICommandError> {
    let fields = arena_slice(arena, fields).ok_or(UICommandError::WrongValueKind)?;
    let mut decoded = Vec::with_capacity(fields.len());
    for field in fields {
        if decoded.iter().any(|(known, _)| *known == field.field) {
            return Err(UICommandError::WrongValueKind);
        }
        decoded.push((field.field, binding_value(field.value, arena)?));
    }
    Ok(decoded)
}

/// The mounted change `change` names.
fn decode_change(change: WireChange, arena: &[u8]) -> Result<UICollectionChange, UICommandError> {
    let data = change.data().map_err(|_| UICommandError::WrongValueKind)?;
    Ok(match data {
        UICollectionChangeData::Insert(insert) => UICollectionChange::Insert {
            after: insert
                .after_key
                .get()
                .map(|key| selection_key(key, arena))
                .transpose()?,
            record: decode_record(insert.record, arena)?,
        },
        UICollectionChangeData::Update(update) => UICollectionChange::Update {
            key: selection_key(update.key, arena)?,
            fields: decode_fields(update.fields, arena)?,
        },
        UICollectionChangeData::Move(moved) => UICollectionChange::Move {
            key: selection_key(moved.key, arena)?,
            after: moved.after_key.get().map(|key| selection_key(key, arena)).transpose()?,
        },
        UICollectionChangeData::Remove(key) => UICollectionChange::Remove {
            key: selection_key(key, arena)?,
        },
        UICollectionChangeData::Clear => UICollectionChange::Clear,
    })
}
