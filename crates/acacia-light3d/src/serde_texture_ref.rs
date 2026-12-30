//! Serde adapter for authored [`TextureRef`] asset fields on 3D lights.
//!
//! Runtime and render texture handles are ephemeral and omitted when saving;
//! asset references serialize as UUID strings matching `FieldType::AssetRef`.

use acacia_core::engine::{TextureRefParts, texture_ref_from_parts, texture_ref_parts};
use acacia_core::{AssetId, TextureRef};
use serde::{Deserialize, Deserializer, Serializer};

pub(crate) fn is_omitted(value: &TextureRef) -> bool {
    !matches!(
        texture_ref_parts(*value),
        TextureRefParts::Asset(_) | TextureRefParts::RenderAsset(_)
    )
}

pub(crate) fn serialize<S: Serializer>(value: &TextureRef, serializer: S) -> Result<S::Ok, S::Error> {
    match texture_ref_parts(*value) {
        TextureRefParts::Asset(id) | TextureRefParts::RenderAsset(id) => serializer.serialize_str(&id.to_string()),
        TextureRefParts::Nil | TextureRefParts::Runtime(_) | TextureRefParts::Render(_) => serializer.serialize_str(""),
    }
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<TextureRef, D::Error> {
    let raw = Option::<String>::deserialize(deserializer)?;
    let Some(text) = raw else {
        return Ok(TextureRef::nil());
    };
    if text.is_empty() {
        return Ok(TextureRef::nil());
    }
    let id: AssetId = text.parse().map_err(serde::de::Error::custom)?;
    if id == AssetId::NIL {
        return Ok(TextureRef::nil());
    }
    Ok(texture_ref_from_parts(TextureRefParts::Asset(id)))
}
