//! The single on-disk encoding for every baked animation asset.
//!
//! `.acaciadata` is the envelope and extension for skeletons, clips, skins,
//! morph targets, montage and graph descriptors, and motion-matching databases.
//! Producers (`acacia-import`, `acacia-model-import`) and the asset loaders in
//! this crate both go through here so stable declared type names and the typed
//! payload envelope are shared by every producer and consumer.

use acacia_binary::{BinaryError, typed_payload};
use acacia_core::Asset;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Encode a baked animation asset.
#[cfg(any(feature = "authoring", test))]
pub fn encode<T: Asset + Serialize>(value: &T) -> Result<Vec<u8>, BinaryError> {
    Ok(typed_payload::encode(T::TYPE_NAME, value))
}

/// Decode a baked animation asset.
pub fn decode<T: Asset + DeserializeOwned>(bytes: &[u8]) -> Result<T, BinaryError> {
    typed_payload::decode(T::TYPE_NAME, bytes)
}
