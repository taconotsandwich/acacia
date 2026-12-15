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

use super::arena::{UIMessageArena, arena_slice, arena_str};
use acacia_ui_mount::mounted::UISelectionKey;
use acacia_ui_mount::presentation::UIBindingValue;

/// The mounted key `key` names, reading its text out of `arena`.
pub(super) fn selection_key(key: UiCollectionKey, arena: &[u8]) -> Result<UISelectionKey, UiCommandError> {
    match key.kind {
        UiCollectionKeyKind::Integer => Ok(UISelectionKey::Integer(key.integer)),
        UiCollectionKeyKind::Text => arena_str(arena, key.text)
            .map(|text| UISelectionKey::Text(text.to_owned()))
            .ok_or(UiCommandError::WrongValueKind),
    }
}

/// The wire key for `key`, writing its text into `arena`.
pub(super) fn collection_key(key: &UISelectionKey, arena: &mut UIMessageArena) -> UiCollectionKey {
    match key {
        UISelectionKey::Integer(value) => UiCollectionKey::integer(*value),
        UISelectionKey::Text(text) => UiCollectionKey::text(arena.push_str(text)),
    }
}

/// The binding value `value` names, reading anything variable out of `arena`.
///
/// A value spelling no binding slot holds -- nothing, or a colour -- is refused
/// rather than mapped onto the nearest slot that would take it.
pub(super) fn binding_value(value: UiValue, arena: &[u8]) -> Result<UIBindingValue, UiCommandError> {
    let data = value.data().map_err(|_| UiCommandError::WrongValueKind)?;
    Ok(match data {
        UiValueData::Boolean(value) => UIBindingValue::boolean(bool::from(value)),
        UiValueData::Integer(value) => UIBindingValue::integer(value),
        UiValueData::Number(value) => UIBindingValue::number(value),
        UiValueData::Text(text) => {
            UIBindingValue::text(arena_str(arena, text).ok_or(UiCommandError::WrongValueKind)?.to_owned())
        }
        UiValueData::AssetId(bytes) => UIBindingValue::asset(AssetId::from_uuid(Uuid::from_bytes(bytes))),
        UiValueData::CollectionKey(key) => UIBindingValue::CollectionKey(selection_key(key, arena)?),
        UiValueData::CollectionKeys(keys) => UIBindingValue::CollectionKeys(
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
pub(super) fn wire_value(value: &UIBindingValue, arena: &mut UIMessageArena) -> UiValue {
    match value {
        UIBindingValue::Value(Value::Bool(value)) => UiValue::boolean(*value),
        UIBindingValue::Value(Value::Int(value)) => UiValue::integer(*value),
        UIBindingValue::Value(Value::Float(value)) => UiValue::number(*value),
        UIBindingValue::Value(Value::String(text)) => UiValue::text(arena.push_str(text)),
        UIBindingValue::Value(Value::Asset(id)) => UiValue::asset(id.value().into_bytes()),
        UIBindingValue::Value(_) => UiValue::none(),
        UIBindingValue::CollectionKey(key) => UiValue::new(UiValueData::CollectionKey(collection_key(key, arena))),
        UIBindingValue::CollectionKeys(keys) => {
            let keys: Vec<UiCollectionKey> = keys.iter().map(|key| collection_key(key, arena)).collect::<Vec<_>>();
            UiValue::new(UiValueData::CollectionKeys(arena.push_slice(&keys)))
        }
    }
}

/// Text `reference` names in `arena`, or the empty string when it names none.
pub(super) fn arena_text(arena: &[u8], reference: UiStringRef) -> Result<&str, UiCommandError> {
    arena_str(arena, reference).ok_or(UiCommandError::WrongValueKind)
}
