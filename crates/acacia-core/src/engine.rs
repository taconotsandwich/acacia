//! Cross-crate engine helpers for `acacia-core` types.
//!
//! Holds raw FFI/wire conversions, backend constructors and the texture and
//! mesh asset seals that engine crates need without exposing them on the game-facing
//! `script` surface.

mod glam_bridge;
mod mesh_ref;
mod shapes;

pub use crate::entity::EntityBits;
pub use glam_bridge::{SameLayout, ToGlam, ToScript, glam_slice, script_size, script_slice, unsigned_size};
pub use mesh_ref::{
    MeshAssetType, MeshRefParts, MeshRefWireError, mesh_ref_from_parts, mesh_ref_from_wire, mesh_ref_parts,
    mesh_ref_to_wire,
};
pub use shapes::{aabb3d, checked_color, color, frustum, frustum_planes, ray, rect, rect_between};

use alloc::string::String;

use crate::persistence::{OptionsChangedHandle, PersistenceError, SaveDocument, SaveReadResult, SaveSlotInfo};
use crate::playback::{PlaybackOwner, PlaybackStop};
use crate::{
    Asset, AssetId, AssetState, BodyType, CombineMode, CursorLockMode, FilterMode, ShadowCastingMode, Task, TaskHandle,
    TextureKind, TextureRef, TextureWrapMode, WindowId,
};

/// Half-depth around the z = 0 plane covered by 2D orthographic views, so
/// world z spans `[-VIEW_2D_DEPTH, VIEW_2D_DEPTH]`.
pub const VIEW_2D_DEPTH: f32 = 1000.0;

/// The save `data` a typed read decoded, which a type at `data_version` wrote.
pub fn save_read_result<T>(data: T, data_version: i32) -> SaveReadResult<T> {
    SaveReadResult::new(data, data_version)
}

/// What the slot named `name` lists of the save `document` it holds. A
/// timestamp the platform's clock cannot hold is invalid data.
pub fn save_slot_info(name: String, document: SaveDocument) -> Result<SaveSlotInfo, PersistenceError> {
    SaveSlotInfo::from_document(name, document)
}

/// The handle of the options subscription a store numbers `raw`.
pub const fn options_changed_handle(raw: u64) -> OptionsChangedHandle {
    OptionsChangedHandle::new(raw)
}

/// The byte `error` crosses the C ABI as, which C# `PersistenceError` gives
/// its twin.
pub fn persistence_error_code(error: &PersistenceError) -> u8 {
    error.code()
}

/// The asset types a typed asset reference may turn into a [`TextureRef`],
/// and the kind each names. Only `acacia_image::Texture` (`Asset`) and
/// acacia-render's `RenderTexture` (`RenderAsset`) implement it; games
/// cannot name it, so they cannot turn another asset's id into a texture.
pub trait TextureAssetType: Asset {
    /// The kind of texture this asset type names: `Asset` or `RenderAsset`.
    const KIND: TextureKind;
}

/// What a [`TextureRef`] holds, for the host crates that resolve it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureRefParts {
    /// No texture.
    #[default]
    Nil,
    /// An imported texture asset.
    Texture(AssetId),
    /// An authored render texture asset.
    RenderTexture(AssetId),
    /// The generational handle bits of a `RuntimeTextureRegistry` entry.
    RuntimeTexture(u64),
    /// The generational handle bits of a `RuntimeRenderTextureRegistry` entry.
    RuntimeRenderTexture(u64),
}

/// Split a [`TextureRef`] into what it names.
#[inline]
pub const fn texture_ref_parts(texture: TextureRef) -> TextureRefParts {
    texture.parts()
}

/// Build the [`TextureRef`] that names `parts`. The C ABI decoder builds
/// asset kinds from ids C# already typed, and the GPU owners build runtime
/// and render kinds from their handles.
#[inline]
pub const fn texture_ref_from_parts(parts: TextureRefParts) -> TextureRef {
    TextureRef::from_parts(parts)
}

// The kind byte of each `TextureRef` form on the wire: the values of C#
// `TextureKind`, with 0 for nil.
const TEXTURE_WIRE_NIL: u8 = 0;
const TEXTURE_WIRE_TEXTURE: u8 = 1;
const TEXTURE_WIRE_RENDER_TEXTURE: u8 = 2;
const TEXTURE_WIRE_RUNTIME_TEXTURE: u8 = 3;
const TEXTURE_WIRE_RUNTIME_RENDER_TEXTURE: u8 = 4;

/// Why the wire fields of a texture reference name no [`TextureRef`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TextureRefWireError {
    #[error("{0} is not a texture kind")]
    UnknownKind(u8),
    #[error("an empty texture carries no handle or id")]
    EmptyWithPayload,
    #[error("a texture asset carries no handle")]
    AssetWithHandle,
    #[error("a texture asset needs a non-nil id")]
    AssetWithoutId,
    #[error("a runtime or render texture needs a non-zero handle")]
    MissingHandle,
    #[error("a runtime or render texture carries no asset id")]
    HandleWithAssetId,
}

/// The wire fields of `texture`: its kind byte (the value of C#
/// `TextureKind`, 0 for nil), its runtime or render handle bits and its
/// asset id. A kind leaves the field it does not use at 0 or
/// [`AssetId::NIL`]. The C ABI's `FfiTextureRef` and the gizmo command
/// stream carry these fields, and [`texture_ref_from_wire`] reads them.
#[inline]
pub const fn texture_ref_to_wire(texture: TextureRef) -> (u8, u64, AssetId) {
    match texture.parts() {
        TextureRefParts::Nil => (TEXTURE_WIRE_NIL, 0, AssetId::NIL),
        TextureRefParts::Texture(id) => (TEXTURE_WIRE_TEXTURE, 0, id),
        TextureRefParts::RenderTexture(id) => (TEXTURE_WIRE_RENDER_TEXTURE, 0, id),
        TextureRefParts::RuntimeTexture(bits) => (TEXTURE_WIRE_RUNTIME_TEXTURE, bits, AssetId::NIL),
        TextureRefParts::RuntimeRenderTexture(bits) => (TEXTURE_WIRE_RUNTIME_RENDER_TEXTURE, bits, AssetId::NIL),
    }
}

/// Read the [`TextureRef`] that [`texture_ref_to_wire`] wrote as `kind`,
/// `handle` and `asset_id`.
///
/// The fields come from a script, so every field a kind does not use must be
/// zero: an asset kind carries a non-nil id and no handle, a runtime or
/// render kind a non-zero handle and a nil id, and nil neither. Whether the
/// texture exists is the host consumer's check, when it resolves the
/// reference.
pub fn texture_ref_from_wire(kind: u8, handle: u64, asset_id: AssetId) -> Result<TextureRef, TextureRefWireError> {
    let parts = match kind {
        TEXTURE_WIRE_NIL if handle == 0 && asset_id == AssetId::NIL => TextureRefParts::Nil,
        TEXTURE_WIRE_NIL => return Err(TextureRefWireError::EmptyWithPayload),
        TEXTURE_WIRE_TEXTURE | TEXTURE_WIRE_RENDER_TEXTURE if handle != 0 => {
            return Err(TextureRefWireError::AssetWithHandle);
        }
        TEXTURE_WIRE_TEXTURE | TEXTURE_WIRE_RENDER_TEXTURE if asset_id == AssetId::NIL => {
            return Err(TextureRefWireError::AssetWithoutId);
        }
        TEXTURE_WIRE_TEXTURE => TextureRefParts::Texture(asset_id),
        TEXTURE_WIRE_RENDER_TEXTURE => TextureRefParts::RenderTexture(asset_id),
        TEXTURE_WIRE_RUNTIME_TEXTURE | TEXTURE_WIRE_RUNTIME_RENDER_TEXTURE if handle == 0 => {
            return Err(TextureRefWireError::MissingHandle);
        }
        TEXTURE_WIRE_RUNTIME_TEXTURE | TEXTURE_WIRE_RUNTIME_RENDER_TEXTURE if asset_id != AssetId::NIL => {
            return Err(TextureRefWireError::HandleWithAssetId);
        }
        TEXTURE_WIRE_RUNTIME_TEXTURE => TextureRefParts::RuntimeTexture(handle),
        TEXTURE_WIRE_RUNTIME_RENDER_TEXTURE => TextureRefParts::RuntimeRenderTexture(handle),
        kind => return Err(TextureRefWireError::UnknownKind(kind)),
    };
    Ok(TextureRef::from_parts(parts))
}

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

/// The [`WindowId`] whose number is `raw`, as the window list gives one out
/// and the C ABI and saved canvases carry it.
#[must_use]
pub const fn window_id_from_raw(raw: u64) -> WindowId {
    WindowId::from_raw(raw)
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

/// Decode a raw `u8` ABI/wire tag into a [`ShadowCastingMode`].
#[inline]
pub const fn shadow_casting_mode_from_u8(value: u8) -> Option<ShadowCastingMode> {
    ShadowCastingMode::from_u8(value)
}

/// Whether `mode` participates in shadow-map passes (`Off` returns `false`).
#[inline]
pub const fn shadow_casting_mode_casts_shadows(mode: ShadowCastingMode) -> bool {
    mode.casts_shadows()
}

/// Whether `mode` draws in camera/scene passes (`ShadowsOnly` returns `false`).
#[inline]
pub const fn shadow_casting_mode_draws_in_scene(mode: ShadowCastingMode) -> bool {
    mode.draws_in_scene()
}

/// Whether `mode` disables face culling in shadow passes (`TwoSided` only).
#[inline]
pub const fn shadow_casting_mode_is_two_sided(mode: ShadowCastingMode) -> bool {
    mode.is_two_sided()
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

/// Wrap a backend [`TaskHandle`] in a pollable [`Task`].
pub fn task_from_handle<T: Send + 'static, E: Send + 'static>(handle: impl TaskHandle<T, E> + 'static) -> Task<T, E> {
    Task::from_handle(handle)
}

/// The values of `block` in schema field order, for evaluation that writes
/// values already checked against the schema.
pub fn setting_block_values_mut(block: &mut crate::SettingBlock) -> &mut [crate::SettingOverride<crate::SettingValue>] {
    block.values_mut()
}
