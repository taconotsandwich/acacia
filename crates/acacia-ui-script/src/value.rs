//! Moving one value between the canonical wire shape and the mounted one.
//!
//! A wire value is a fixed record whose variable parts name a byte arena; a
//! mounted value owns its text. Neither is convertible into the other in
//! general -- a wire value can carry a colour, which no binding slot holds, and
//! it can name arena bytes that are not there -- so every conversion here
//! answers the same closed `UICommandError` set the commands themselves answer
//! with, and none of them guesses.

use acacia_core::AssetId;
use acacia_ui_api::{UICollectionKey, UICollectionKeyKind, UICommandError, UIStringRef, UIValue, UIValueData};
use acacia_value::Value;
use uuid::Uuid;

use super::arena::{UIMessageArena, arena_slice, arena_str};
use acacia_ui_mount::mounted::UISelectionKey;
use acacia_ui_mount::presentation::UIBindingValue;

/// The mounted key `key` names, reading its text out of `arena`.
pub(super) fn selection_key(key: UICollectionKey, arena: &[u8]) -> Result<UISelectionKey, UICommandError> {
    match key.kind {
        UICollectionKeyKind::Integer => Ok(UISelectionKey::Integer(key.integer)),
        UICollectionKeyKind::Text => arena_str(arena, key.text)
            .map(|text| UISelectionKey::Text(text.to_owned()))
            .ok_or(UICommandError::WrongValueKind),
    }
}

/// The wire key for `key`, writing its text into `arena`.
pub(super) fn collection_key(key: &UISelectionKey, arena: &mut UIMessageArena) -> UICollectionKey {
    match key {
        UISelectionKey::Integer(value) => UICollectionKey::integer(*value),
        UISelectionKey::Text(text) => UICollectionKey::text(arena.push_str(text)),
    }
}

/// The binding value `value` names, reading anything variable out of `arena`.
///
/// A value spelling no binding slot holds -- nothing, or a colour -- is refused
/// rather than mapped onto the nearest slot that would take it.
pub(super) fn binding_value(value: UIValue, arena: &[u8]) -> Result<UIBindingValue, UICommandError> {
    let data = value.data().map_err(|_| UICommandError::WrongValueKind)?;
    Ok(match data {
        UIValueData::Boolean(value) => UIBindingValue::boolean(bool::from(value)),
        UIValueData::Integer(value) => UIBindingValue::integer(value),
        UIValueData::Number(value) => UIBindingValue::number(value),
        UIValueData::Text(text) => {
            UIBindingValue::text(arena_str(arena, text).ok_or(UICommandError::WrongValueKind)?.to_owned())
        }
        UIValueData::AssetId(bytes) => UIBindingValue::asset(AssetId::from_uuid(Uuid::from_bytes(bytes))),
        UIValueData::CollectionKey(key) => UIBindingValue::CollectionKey(selection_key(key, arena)?),
        UIValueData::CollectionKeys(keys) => UIBindingValue::CollectionKeys(
            arena_slice(arena, keys)
                .ok_or(UICommandError::WrongValueKind)?
                .into_iter()
                .map(|key| selection_key(key, arena))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        UIValueData::None
        | UIValueData::Color(_)
        | UIValueData::Vec2(_)
        | UIValueData::Vec3(_)
        | UIValueData::Vec4(_) => return Err(UICommandError::WrongValueKind),
    })
}

/// The wire value for `value`, writing anything variable into `arena`.
pub(super) fn wire_value(value: &UIBindingValue, arena: &mut UIMessageArena) -> UIValue {
    match value {
        UIBindingValue::Value(Value::Bool(value)) => UIValue::boolean(*value),
        UIBindingValue::Value(Value::Int(value)) => UIValue::integer(*value),
        UIBindingValue::Value(Value::Float(value)) => UIValue::number(*value),
        UIBindingValue::Value(Value::String(text)) => UIValue::text(arena.push_str(text)),
        UIBindingValue::Value(Value::Asset(id)) => UIValue::asset(id.value().into_bytes()),
        UIBindingValue::Value(_) => UIValue::none(),
        UIBindingValue::CollectionKey(key) => UIValue::new(UIValueData::CollectionKey(collection_key(key, arena))),
        UIBindingValue::CollectionKeys(keys) => {
            let keys: Vec<UICollectionKey> = keys.iter().map(|key| collection_key(key, arena)).collect::<Vec<_>>();
            UIValue::new(UIValueData::CollectionKeys(arena.push_slice(&keys)))
        }
    }
}

/// Text `reference` names in `arena`, or the empty string when it names none.
pub(super) fn arena_text(arena: &[u8], reference: UIStringRef) -> Result<&str, UICommandError> {
    arena_str(arena, reference).ok_or(UICommandError::WrongValueKind)
}
