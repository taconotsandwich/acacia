//! The script entry points of authored audio events on `Audio`, the notices
//! a script's callbacks receive about an instance, and what a script reads
//! and controls of an installed modulator.

use std::sync::Arc;

use acacia_audio_core::AudioError;
use acacia_audio_device::Audio;
use acacia_audio_device::engine::access::{
    loader_handle, read_audio, read_mixer, resolve_loaded_asset, write_audio, write_mixer,
};
use acacia_audio_event_model::AudioEvent;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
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

/// A marker an event instance crossed on its timeline, as
/// [`AudioEventInstance::on_marker`] hands it to a script.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct AudioMarker {
    /// The marker's authored name.
    pub name: String,
    /// The marker's place on the timeline, in seconds.
    pub position: f64,
}

/// An event instance stopped and plays no more, as
/// [`AudioEventInstance::on_stopped`] hands it to a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
/// `call_read` or `call_write` of `AudioVoice` or of `AudioBus`.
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
        AudioModulatorOwner::Voice => write_audio(ctx, |state| {
            if release {
                state.release_modulator(handle)
            } else {
                state.restart_modulator(handle)
            }
        }),
        AudioModulatorOwner::Bus => write_mixer(ctx, |mixer| {
            if release {
                mixer.release_modulator(handle)
            } else {
                mixer.restart_modulator(handle)
            }
        }),
    }
}

impl AudioModulationScriptExt for AudioModulation {
    fn definition(&self, ctx: &ScriptCtx<'_>) -> Result<AudioModulator, AudioError> {
        match self.owner() {
            AudioModulatorOwner::Event => {
                let events = ctx.resource::<AudioEvents>().ok_or_else(missing_events)?;
                events.modulator(*self)
            }
            AudioModulatorOwner::Voice => read_audio(ctx, |state| state.modulator(*self)),
            AudioModulatorOwner::Bus => read_mixer(ctx, |mixer| mixer.modulator(*self)),
        }
    }

    fn restart(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        control_modulator(ctx, *self, false)
    }

    fn release(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        control_modulator(ctx, *self, true)
    }
}
