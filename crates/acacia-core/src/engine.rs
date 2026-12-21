//! Cross-crate engine helpers for `acacia-core` types.
//!
//! Holds raw FFI/wire conversions and backend constructors that engine crates
//! need without exposing them on the game-facing `script` surface.

use crate::playback::{PlaybackOwner, PlaybackStop};
use crate::{
    AssetId, AssetState, BodyType, CombineMode, CursorLockMode, FilterMode, SaveTask, SaveTaskHandle, SkinInfluence,
    TextureWrapMode,
};

/// Reconstruct an [`AssetId`] from its raw big-endian UUID bytes.
#[inline]
pub const fn asset_id_from_bytes(bytes: [u8; 16]) -> AssetId {
    AssetId::from_bytes(bytes)
}

/// Borrow an [`AssetId`]'s raw big-endian UUID bytes.
#[inline]
pub const fn asset_id_as_bytes(id: &AssetId) -> &[u8; 16] {
    id.as_bytes()
}

/// Decode a raw byte discriminant into an [`AssetState`], defaulting unknown values to `NotLoaded`.
#[inline]
pub const fn asset_state_from_u8(value: u8) -> AssetState {
    AssetState::from_u8(value)
}

/// Encode a [`CursorLockMode`] to its raw `u8` ABI value.
#[inline]
pub const fn cursor_lock_mode_as_u8(mode: CursorLockMode) -> u8 {
    mode.as_u8()
}

/// Decode a raw `u8` ABI value into a [`CursorLockMode`], returning `None` for unknown values.
#[inline]
pub const fn cursor_lock_mode_try_from_u8(value: u8) -> Option<CursorLockMode> {
    CursorLockMode::try_from_u8(value)
}

/// Decode a raw `u8` ABI value into a [`CursorLockMode`], defaulting unknown values to `None`.
#[inline]
pub const fn cursor_lock_mode_from_u8(value: u8) -> CursorLockMode {
    CursorLockMode::from_u8(value)
}

/// Decode a raw `u8` ABI/wire tag into a [`FilterMode`].
#[inline]
pub const fn filter_mode_from_u8(value: u8) -> Option<FilterMode> {
    FilterMode::from_u8(value)
}

/// Decode a raw `u8` ABI/wire tag into a [`TextureWrapMode`].
#[inline]
pub const fn texture_wrap_mode_from_u8(value: u8) -> Option<TextureWrapMode> {
    TextureWrapMode::from_u8(value)
}

/// Decode a raw `u8` ABI/wire tag into a [`BodyType`].
#[inline]
pub const fn body_type_from_u8(value: u8) -> Option<BodyType> {
    BodyType::from_u8(value)
}

/// Decode a raw `u8` ABI/wire tag into a [`CombineMode`].
#[inline]
pub const fn combine_mode_from_u8(value: u8) -> Option<CombineMode> {
    CombineMode::from_u8(value)
}

/// Reconstruct a [`PlaybackOwner`] from its raw numeric identifier.
#[inline]
pub const fn playback_owner_from_raw(id: u64) -> PlaybackOwner {
    PlaybackOwner::from_raw(id)
}

/// Decode a raw `u8` ABI/wire tag into a [`PlaybackStop`].
#[inline]
pub const fn playback_stop_from_raw(raw: u8) -> Option<PlaybackStop> {
    PlaybackStop::from_raw(raw)
}

/// Build a [`SkinInfluence`] from packed joint index and blend weight arrays.
#[inline]
pub const fn skin_influence_from_arrays(joints: [u16; 4], weights: [f32; 4]) -> SkinInfluence {
    SkinInfluence::from_arrays(joints, weights)
}

/// Extract a [`SkinInfluence`]'s four joint palette indices as an array.
#[inline]
pub const fn skin_influence_joints(influence: &SkinInfluence) -> [u16; 4] {
    influence.joints()
}

/// Extract a [`SkinInfluence`]'s four blend weights as an array.
#[inline]
pub const fn skin_influence_weights(influence: &SkinInfluence) -> [f32; 4] {
    influence.weights()
}

/// Wrap a backend [`SaveTaskHandle`] in a pollable [`SaveTask`].
pub fn save_task_from_handle<T: Send + 'static>(handle: impl SaveTaskHandle<T> + 'static) -> SaveTask<T> {
    SaveTask::from_handle(handle)
}
