//! How a script call reaches the audio resources and loaded assets.

use std::sync::Arc;

use acacia_audio_core::AudioError;
use acacia_script_host::ctx::{AssetHandle, ScriptCtx};

use crate::{Audio, AudioMixer, AudioState};

/// The error of a script call in a world without `Audio`.
pub fn missing_audio() -> AudioError {
    AudioError::InvalidEvent("Audio resource is not installed".into())
}

/// The error of a script call in a world without `AudioMixer`.
pub fn missing_mixer() -> AudioError {
    AudioError::InvalidBus("AudioMixer resource is not installed".into())
}

/// Read the device state of the world `ctx` runs in.
pub fn read_audio<R>(
    ctx: &ScriptCtx<'_>,
    read: impl FnOnce(&AudioState) -> Result<R, AudioError>,
) -> Result<R, AudioError> {
    let audio = ctx.resource::<Audio>().ok_or_else(missing_audio)?;
    read(AudioState::of(&audio))
}

/// Change the device state of the world `ctx` runs in.
pub fn write_audio<R>(
    ctx: &mut ScriptCtx<'_>,
    write: impl FnOnce(&mut AudioState) -> Result<R, AudioError>,
) -> Result<R, AudioError> {
    let mut audio = ctx.resource_mut::<Audio>().ok_or_else(missing_audio)?;
    write(AudioState::of_mut(&mut audio))
}

/// Read the mixer of the world `ctx` runs in.
pub fn read_mixer<R>(
    ctx: &ScriptCtx<'_>,
    read: impl FnOnce(&AudioMixer) -> Result<R, AudioError>,
) -> Result<R, AudioError> {
    let mixer = ctx.resource::<AudioMixer>().ok_or_else(missing_mixer)?;
    read(&mixer)
}

/// Change the mixer of the world `ctx` runs in.
pub fn write_mixer<R>(
    ctx: &mut ScriptCtx<'_>,
    write: impl FnOnce(&mut AudioMixer) -> Result<R, AudioError>,
) -> Result<R, AudioError> {
    let mut mixer = ctx.resource_mut::<AudioMixer>().ok_or_else(missing_mixer)?;
    write(&mut mixer)
}

/// The loader's handle of `asset`, which answers what the asset holds now.
pub fn loader_handle<T: acacia_core::Asset>(
    asset: &AssetHandle<T>,
    label: &str,
) -> Result<acacia_loader::Handle<T>, AudioError> {
    let mut handle = acacia_loader::Handle::<T>::new(asset.asset_ref().id());
    acacia_script_host::engine::store_loader_handle(asset, &mut handle)
        .map_err(|error| AudioError::InvalidEvent(format!("{label} handle is unavailable: {error}")))?;
    Ok(handle)
}

/// The script's handle of `asset`, the inverse of [`loader_handle`].
pub fn script_handle<T: acacia_core::Asset>(
    ctx: &ScriptCtx<'_>,
    asset: &acacia_loader::Handle<T>,
    label: &str,
) -> Result<AssetHandle<T>, AudioError> {
    let untyped = acacia_loader::UntypedHandle::from_typed(asset);
    acacia_script_host::engine::adopt_loader_handle(ctx, asset.id(), &untyped)
        .map_err(|error| AudioError::InvalidEvent(format!("{label} handle is unavailable: {error}")))
}

/// What `asset` holds, or an error naming `label` while it is not loaded.
pub fn resolve_loaded_asset<T: acacia_core::Asset>(asset: &AssetHandle<T>, label: &str) -> Result<Arc<T>, AudioError> {
    loader_handle(asset, label)?
        .get()
        .ok_or_else(|| AudioError::InvalidEvent(format!("{label} is not loaded")))
}
