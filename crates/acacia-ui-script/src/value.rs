//! Moving one value between the canonical wire shape and the mounted one.
//!
//! A wire value is a fixed record whose variable parts name a byte arena; a
//! mounted value owns its text. Neither is convertible into the other in
//! general -- a wire value can carry a colour, which no binding slot holds, and
//! it can name arena bytes that are not there -- so every conversion here
//! answers the same closed `UiCommandError` set the commands themselves answer
//! with, and none of them guesses.

use acacia_core::AssetId;
use acacia_ui_api::{UiCollectionKey, UiCollectionKeyKind, UiCommandError, UiStringRef, UiValue, UiValueData};
use acacia_value::Value;
use uuid::Uuid;

use super::arena::{UiMessageArena, arena_slice, arena_str};
use acacia_ui_mount::mounted::UiSelectionKey;
use acacia_ui_mount::presentation::UiBindingValue;

/// The mounted key `key` names, reading its text out of `arena`.
pub(super) fn selection_key(key: UiCollectionKey, arena: &[u8]) -> Result<UiSelectionKey, UiCommandError> {
    match key.kind {
        UiCollectionKeyKind::Integer => Ok(UiSelectionKey::Integer(key.integer)),
        UiCollectionKeyKind::Text => arena_str(arena, key.text)
            .map(|text| UiSelectionKey::Text(text.to_owned()))
            .ok_or(UiCommandError::WrongValueKind),
    }
}

/// The wire key for `key`, writing its text into `arena`.
pub(super) fn collection_key(key: &UiSelectionKey, arena: &mut UiMessageArena) -> UiCollectionKey {
    match key {
        UiSelectionKey::Integer(value) => UiCollectionKey::integer(*value),
        UiSelectionKey::Text(text) => UiCollectionKey::text(arena.push_str(text)),
    }
}

/// The binding value `value` names, reading anything variable out of `arena`.
///
/// A value spelling no binding slot holds -- nothing, or a colour -- is refused
/// rather than mapped onto the nearest slot that would take it.
pub(super) fn binding_value(value: UiValue, arena: &[u8]) -> Result<UiBindingValue, UiCommandError> {
    let data = value.data().map_err(|_| UiCommandError::WrongValueKind)?;
    Ok(match data {
        UiValueData::Boolean(value) => UiBindingValue::boolean(bool::from(value)),
        UiValueData::Integer(value) => UiBindingValue::integer(value),
        UiValueData::Number(value) => UiBindingValue::number(value),
        UiValueData::Text(text) => {
            UiBindingValue::text(arena_str(arena, text).ok_or(UiCommandError::WrongValueKind)?.to_owned())
        }
        UiValueData::AssetId(bytes) => UiBindingValue::asset(AssetId::from_uuid(Uuid::from_bytes(bytes))),
        UiValueData::CollectionKey(key) => UiBindingValue::CollectionKey(selection_key(key, arena)?),
        UiValueData::CollectionKeys(keys) => UiBindingValue::CollectionKeys(
            arena_slice(arena, keys)
                .ok_or(UiCommandError::WrongValueKind)?
                .into_iter()
                .map(|key| selection_key(key, arena))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        UiValueData::None
        | UiValueData::Color(_)
        | UiValueData::Vec2(_)
        | UiValueData::Vec3(_)
        | UiValueData::Vec4(_) => return Err(UiCommandError::WrongValueKind),
    })
}

/// The wire value for `value`, writing anything variable into `arena`.
pub(super) fn wire_value(value: &UiBindingValue, arena: &mut UiMessageArena) -> UiValue {
    match value {
        UiBindingValue::Value(Value::Bool(value)) => UiValue::boolean(*value),
        UiBindingValue::Value(Value::Int(value)) => UiValue::integer(*value),
        UiBindingValue::Value(Value::Float(value)) => UiValue::number(*value),
        UiBindingValue::Value(Value::String(text)) => UiValue::text(arena.push_str(text)),
        UiBindingValue::Value(Value::Asset(id)) => UiValue::asset(id.value().into_bytes()),
        UiBindingValue::Value(_) => UiValue::none(),
        UiBindingValue::CollectionKey(key) => UiValue::new(UiValueData::CollectionKey(collection_key(key, arena))),
        UiBindingValue::CollectionKeys(keys) => {
            let keys: Vec<UiCollectionKey> = keys.iter().map(|key| collection_key(key, arena)).collect::<Vec<_>>();
            UiValue::new(UiValueData::CollectionKeys(arena.push_slice(&keys)))
        }
    }
}

/// Text `reference` names in `arena`, or the empty string when it names none.
pub(super) fn arena_text(arena: &[u8], reference: UiStringRef) -> Result<&str, UiCommandError> {
    arena_str(arena, reference).ok_or(UiCommandError::WrongValueKind)
}
