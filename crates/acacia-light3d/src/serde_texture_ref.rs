//! Serde adapters for authored [`TextureRef`] asset fields on 3D lights.
//!
//! Runtime and render texture handles are ephemeral and omitted when saving.
//!
//! - The top-level adapter serializes `cookie` fields as a `{ kind, id }` table
//!   preserving both `Asset` and `RenderAsset` kinds across save/load while
//!   matching `FieldType::Table` with an `AssetRef` subfield so scene asset
//!   discovery tracks both kinds.
//! - [`asset_only`] serializes `ies_profile` fields (which must be imported
//!   `acacia.image.texture` assets) as UUID strings matching
//!   `FieldType::AssetRef`.

use acacia_core::engine::{TextureRefParts, texture_ref_from_parts, texture_ref_parts};
use acacia_core::{AssetId, TextureRef};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum SerializedTextureKind {
    #[default]
    Asset,
    RenderAsset,
}

#[derive(Serialize, Deserialize)]
struct SerializedTextureRef {
    #[serde(default)]
    kind: SerializedTextureKind,
    id: String,
}

pub(crate) fn is_omitted(value: &TextureRef) -> bool {
    !matches!(
        texture_ref_parts(*value),
        TextureRefParts::Texture(_) | TextureRefParts::RenderTexture(_)
    )
}

pub(crate) fn serialize<S: Serializer>(value: &TextureRef, serializer: S) -> Result<S::Ok, S::Error> {
    let encoded = match texture_ref_parts(*value) {
        TextureRefParts::Texture(id) => SerializedTextureRef {
            kind: SerializedTextureKind::Asset,
            id: id.to_string(),
        },
        TextureRefParts::RenderTexture(id) => SerializedTextureRef {
            kind: SerializedTextureKind::RenderAsset,
            id: id.to_string(),
        },
        TextureRefParts::Nil | TextureRefParts::RuntimeTexture(_) | TextureRefParts::RuntimeRenderTexture(_) => {
            SerializedTextureRef {
                kind: SerializedTextureKind::Asset,
                id: String::new(),
            }
        }
    };
    encoded.serialize(serializer)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<TextureRef, D::Error> {
    let raw = Option::<SerializedTextureRef>::deserialize(deserializer)?;
    let Some(entry) = raw else {
        return Ok(TextureRef::nil());
    };
    if entry.id.is_empty() {
        return Ok(TextureRef::nil());
    }
    let id: AssetId = entry.id.parse().map_err(serde::de::Error::custom)?;
    if id == AssetId::NIL {
        return Ok(TextureRef::nil());
    }
    let parts = match entry.kind {
        SerializedTextureKind::Asset => TextureRefParts::Texture(id),
        SerializedTextureKind::RenderAsset => TextureRefParts::RenderTexture(id),
    };
    Ok(texture_ref_from_parts(parts))
}

pub(crate) mod asset_only {
    use super::*;

    pub(crate) fn is_omitted(value: &TextureRef) -> bool {
        !matches!(texture_ref_parts(*value), TextureRefParts::Texture(_))
    }

    pub(crate) fn serialize<S: Serializer>(value: &TextureRef, serializer: S) -> Result<S::Ok, S::Error> {
        match texture_ref_parts(*value) {
            TextureRefParts::Texture(id) => serializer.serialize_str(&id.to_string()),
            TextureRefParts::Nil
            | TextureRefParts::RenderTexture(_)
            | TextureRefParts::RuntimeTexture(_)
            | TextureRefParts::RuntimeRenderTexture(_) => serializer.serialize_str(""),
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
        Ok(texture_ref_from_parts(TextureRefParts::Texture(id)))
    }
}
