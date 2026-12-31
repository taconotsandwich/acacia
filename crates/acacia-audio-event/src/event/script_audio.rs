//! The script entry points of authored audio events on `Audio`, the notices
//! a script's callbacks receive about an instance, and what a script reads
//! and controls of an installed modulator.

use std::sync::Arc;

use acacia_audio_core::AudioError;
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_event_model::AudioEvent;
use acacia_audio_voice::voice::modulation::{AudioModulation, AudioModulator, AudioModulatorOwner};
use acacia_script_host::ctx::{AssetHandle, ScriptCtx};

use super::script_callbacks::{AudioSubscription, bind};
use super::script_instance::AudioEventInstance;
use super::{AudioEventPlayOptions, AudioEvents};

pub(super) fn missing_events() -> AudioError {
    AudioError::InvalidEvent("AudioEvents resource is not installed".into())
}

pub(super) fn unknown_or_released() -> AudioError {
    AudioError::InvalidEvent("unknown or released event".into())
}

fn missing_audio() -> AudioError {
    AudioError::InvalidEvent("Audio resource is not installed".into())
}

fn missing_mixer() -> AudioError {
    AudioError::InvalidBus("AudioMixer resource is not installed".into())
}

/// The loader's handle of `asset`, which answers what the asset holds now.
fn loader_handle<T: acacia_core::Asset>(
    asset: &AssetHandle<T>,
    label: &str,
) -> Result<acacia_loader::Handle<T>, AudioError> {
    let mut handle = acacia_loader::Handle::<T>::new(asset.asset_ref().id());
    acacia_script_host::engine::store_loader_handle(asset, &mut handle)
        .map_err(|error| AudioError::InvalidEvent(format!("{label} handle is unavailable: {error}")))?;
    Ok(handle)
}

pub(super) fn resolve_loaded_asset<T: acacia_core::Asset>(
    asset: &AssetHandle<T>,
    label: &str,
) -> Result<Arc<T>, AudioError> {
    loader_handle(asset, label)?
        .get()
        .ok_or_else(|| AudioError::InvalidEvent(format!("{label} is not loaded")))
}

/// A marker an event instance crossed on its timeline, as
/// [`AudioEventInstance::on_marker`] hands it to a script.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioMarker {
    /// The marker's authored name.
    pub name: String,
    /// The marker's place on the timeline, in seconds.
    pub position: f64,
}

/// An event instance stopped and plays no more, as
/// [`AudioEventInstance::on_stopped`] hands it to a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioEventStopped {
    /// The instance that stopped. When the engine released it with the stop,
    /// the handle names no live instance.
    pub event: AudioEventInstance,
}

/// Script-facing entry points on [`Audio`] for authored [`AudioEventDefinition`]s: the
/// twins of C# `Audio.CreateEvent`, `Audio.PlayEvent`,
/// `Audio.RegisterProgrammerCallback`, `Audio.SetGlobalParameter` and
/// `Audio.GetGlobalParameter`.
///
/// Declared-access scripts declare `call_read(AudioEventInstance)` for
/// `get_global_parameter`, and `call_write(AudioEventInstance)` for the rest.
pub trait AudioEventScriptExt: crate::engine::Sealed {
    /// Create a stopped [`AudioEventInstance`] from a loaded `AudioEvent` asset.
    fn create_event(ctx: &mut ScriptCtx<'_>, asset: &AssetHandle<AudioEvent>)
    -> Result<AudioEventInstance, AudioError>;

    /// Create, configure, and start an [`AudioEventInstance`] from a loaded
    /// `AudioEvent` asset.
    fn play_event(
        ctx: &mut ScriptCtx<'_>,
        asset: &AssetHandle<AudioEvent>,
        options: &AudioEventPlayOptions,
    ) -> Result<AudioEventInstance, AudioError>;

    /// Registers `callback`, a method of the calling script, for each
    /// instance of `asset` that reaches a programmer instrument with no clip,
    /// so the callback answers with
    /// [`AudioEventInstance::set_programmer_clip`]. It is registered once and
    /// called in the frame after the audio update that raised the request,
    /// before any `Update`. Instances the engine owns are handed over as
    /// well; one a script released is not.
    fn register_programmer_callback<S: 'static>(
        ctx: &mut ScriptCtx<'_>,
        asset: &AssetHandle<AudioEvent>,
        callback: fn(&mut S, &mut ScriptCtx<'_>, AudioEventInstance),
    ) -> Result<AudioSubscription, AudioError>;

    /// Set a global audio parameter shared across authored events.
    fn set_global_parameter(ctx: &mut ScriptCtx<'_>, parameter: &str, value: f32) -> Result<(), AudioError>;

    /// Read the current value of a global audio parameter.
    fn get_global_parameter(ctx: &ScriptCtx<'_>, parameter: &str) -> Result<f32, AudioError>;
}

impl AudioEventScriptExt for Audio {
    fn create_event(
        ctx: &mut ScriptCtx<'_>,
        asset: &AssetHandle<AudioEvent>,
    ) -> Result<AudioEventInstance, AudioError> {
        let event = resolve_loaded_asset(asset, "audio event asset")?;
        let definition = Arc::clone(acacia_audio_event_model::engine::event_definition(&event));
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        let id = events.create(definition)?;
        Ok(AudioEventInstance::of(&events, id))
    }

    fn play_event(
        ctx: &mut ScriptCtx<'_>,
        asset: &AssetHandle<AudioEvent>,
        options: &AudioEventPlayOptions,
    ) -> Result<AudioEventInstance, AudioError> {
        let event = resolve_loaded_asset(asset, "audio event asset")?;
        let definition = Arc::clone(acacia_audio_event_model::engine::event_definition(&event));
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        let id = events.play_event(definition, options)?;
        Ok(AudioEventInstance::of(&events, id))
    }

    fn register_programmer_callback<S: 'static>(
        ctx: &mut ScriptCtx<'_>,
        asset: &AssetHandle<AudioEvent>,
        callback: fn(&mut S, &mut ScriptCtx<'_>, AudioEventInstance),
    ) -> Result<AudioSubscription, AudioError> {
        let asset = loader_handle(asset, "audio event asset")?;
        if asset.get().is_none() {
            return Err(AudioError::InvalidEvent("audio event asset is not loaded".into()));
        }
        if ctx.resource::<AudioEvents>().is_none() {
            return Err(missing_events());
        }
        let callback = bind(
            ctx,
            "audio programmer callback",
            move |script: &mut S, ctx: &mut ScriptCtx<'_>, instance: &mut AudioEventInstance| {
                callback(script, ctx, *instance);
            },
        )?;
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        Ok(events.subscribe_programmer(asset, callback))
    }

    fn set_global_parameter(ctx: &mut ScriptCtx<'_>, parameter: &str, value: f32) -> Result<(), AudioError> {
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        events.set_global_parameter(parameter, value)
    }

    fn get_global_parameter(ctx: &ScriptCtx<'_>, parameter: &str) -> Result<f32, AudioError> {
        let events = ctx.resource::<AudioEvents>().ok_or_else(missing_events)?;
        events
            .global_parameter(parameter)
            .ok_or_else(|| AudioError::InvalidEvent("unknown global parameter".into()))
    }
}

/// What a script reads and controls of an installed modulator, the twins of
/// C# `AudioModulation.Definition`, `AudioModulation.Restart` and
/// `AudioModulation.Release`.
///
/// `call_read(AudioEventInstance)` covers reading a modulator an event owns,
/// the one [`AudioEventInstance::get_modulator`] answers, and
/// `call_write(AudioEventInstance)` controlling it. A declared-access script
/// that reads or controls a voice's or a bus's modulator also declares
/// `resource_read` or `resource_write` of `Audio` or of `AudioMixer`.
pub trait AudioModulationScriptExt: crate::engine::Sealed {
    /// The definition the modulator was installed with. A replaced, removed
    /// or retired modulator answers an error.
    fn definition(&self, ctx: &ScriptCtx<'_>) -> Result<AudioModulator, AudioError>;

    /// Reset phase, random seed and sidechain history, and retrigger an AHDSR
    /// source even after key-off. The handle stays valid.
    fn restart(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError>;

    /// Begin the release of an AHDSR source from its current level. Other
    /// source kinds reject it.
    fn release(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError>;
}

/// Restart or release `handle` on what owns it.
fn control_modulator(ctx: &mut ScriptCtx<'_>, handle: AudioModulation, release: bool) -> Result<(), AudioError> {
    match handle.owner() {
        AudioModulatorOwner::Event => {
            let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
            if release {
                events.release_modulator(handle)
            } else {
                events.restart_modulator(handle)
            }
        }
        AudioModulatorOwner::Voice => {
            let mut audio = ctx.resource_mut::<Audio>().ok_or_else(missing_audio)?;
            let state = AudioState::of_mut(&mut audio);
            if release {
                state.release_modulator(handle)
            } else {
                state.restart_modulator(handle)
            }
        }
        AudioModulatorOwner::Bus => {
            let mut mixer = ctx.resource_mut::<AudioMixer>().ok_or_else(missing_mixer)?;
            if release {
                mixer.release_modulator(handle)
            } else {
                mixer.restart_modulator(handle)
            }
        }
    }
}

impl AudioModulationScriptExt for AudioModulation {
    fn definition(&self, ctx: &ScriptCtx<'_>) -> Result<AudioModulator, AudioError> {
        match self.owner() {
            AudioModulatorOwner::Event => {
                let events = ctx.resource::<AudioEvents>().ok_or_else(missing_events)?;
                events.modulator(*self)
            }
            AudioModulatorOwner::Voice => {
                let audio = ctx.resource::<Audio>().ok_or_else(missing_audio)?;
                audio.modulator(*self)
            }
            AudioModulatorOwner::Bus => {
                let mixer = ctx.resource::<AudioMixer>().ok_or_else(missing_mixer)?;
                mixer.modulator(*self)
            }
        }
    }

    fn restart(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        control_modulator(ctx, *self, false)
    }

    fn release(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        control_modulator(ctx, *self, true)
    }
}
