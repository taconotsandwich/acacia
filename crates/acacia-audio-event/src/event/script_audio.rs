//! The script entry points of authored audio events on `Audio`, the notices
//! a script receives about an instance, and the script controls of an
//! installed modulator.

use std::sync::Arc;

use acacia_audio_core::AudioError;
use acacia_audio_device::notices::{AudioEventStoppedNotice, AudioMarkerNotice, AudioProgrammerRequest, PendingNotice};
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_event_model::AudioEvent;
use acacia_audio_voice::voice::modulation::{AudioModulation, AudioModulatorOwner};
use acacia_script_host::ctx::{AssetHandle, Events, ScriptCtx};

use super::script_instance::AudioEventInstance;
use super::{AudioEventPlayOptions, AudioEvents};
use crate::engine::AudioMarkerCrossed;

pub(super) fn missing_events() -> AudioError {
    AudioError::InvalidEvent("AudioEvents resource is not installed".into())
}

pub(super) fn unknown_or_released() -> AudioError {
    AudioError::InvalidEvent("unknown or released event".into())
}

pub(super) fn resolve_loaded_asset<T: acacia_core::Asset>(
    asset: &AssetHandle<T>,
    label: &str,
) -> Result<Arc<T>, AudioError> {
    let mut handle = acacia_loader::Handle::<T>::new(asset.asset_ref().id());
    acacia_script_host::engine::store_loader_handle(asset, &mut handle)
        .map_err(|error| AudioError::InvalidEvent(format!("{label} handle is unavailable: {error}")))?;
    handle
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

/// An event instance stopped and plays no more.
/// [`AudioEventInstance::on_stopped`] hands it to a script, which also reads
/// it as an engine event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioEventStopped {
    /// The instance that stopped. When the engine released it with the stop,
    /// the handle names no live instance.
    pub event: AudioEventInstance,
}

impl acacia_ecs::Event for AudioEventStopped {}

/// What a script is told of one [`PendingNotice`].
pub(crate) enum ScriptNotice {
    Marker(AudioMarkerCrossed),
    Stopped(AudioEventStopped),
}

impl AudioEvents {
    /// The script form of `notice`, resolved while the definition of a
    /// released instance is still kept: none for a notice scripts read as it
    /// is, and for a marker whose definition is gone.
    pub(crate) fn script_notice(&self, notice: &PendingNotice) -> Option<ScriptNotice> {
        match notice {
            PendingNotice::Marker(AudioMarkerNotice { event, index, .. }) => {
                let marker = self.marker(*event, *index)?;
                Some(ScriptNotice::Marker(AudioMarkerCrossed {
                    event: AudioEventInstance::of(self, *event),
                    marker: AudioMarker {
                        name: marker.name.clone(),
                        position: f64::from(marker.position_seconds),
                    },
                }))
            }
            PendingNotice::EventStopped(AudioEventStoppedNotice { event }) => {
                Some(ScriptNotice::Stopped(AudioEventStopped {
                    event: AudioEventInstance::of(self, *event),
                }))
            }
            _ => None,
        }
    }
}

/// Script-facing entry points on [`Audio`] for authored [`AudioEvent`]s: the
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

    /// Runs `callback` for each instance of `asset` that reached a programmer
    /// instrument with no clip, so the callback answers with
    /// [`AudioEventInstance::set_programmer_clip`]. A script calls it every
    /// frame from a callback it already has, as it reads any engine event: a
    /// request is there for the one frame after the audio update that raised
    /// it. Instances the engine owns are handed over as well.
    fn register_programmer_callback(
        ctx: &mut ScriptCtx<'_>,
        asset: &AssetHandle<AudioEvent>,
        callback: impl FnMut(&mut ScriptCtx<'_>, AudioEventInstance),
    ) -> Result<(), AudioError>;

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
        let definition = resolve_loaded_asset(asset, "audio event asset")?;
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        let id = events.create(definition)?;
        Ok(AudioEventInstance::of(&events, id))
    }

    fn play_event(
        ctx: &mut ScriptCtx<'_>,
        asset: &AssetHandle<AudioEvent>,
        options: &AudioEventPlayOptions,
    ) -> Result<AudioEventInstance, AudioError> {
        let definition = resolve_loaded_asset(asset, "audio event asset")?;
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        let id = events.play_event(definition, options)?;
        Ok(AudioEventInstance::of(&events, id))
    }

    fn register_programmer_callback(
        ctx: &mut ScriptCtx<'_>,
        asset: &AssetHandle<AudioEvent>,
        mut callback: impl FnMut(&mut ScriptCtx<'_>, AudioEventInstance),
    ) -> Result<(), AudioError> {
        let definition = resolve_loaded_asset(asset, "audio event asset")?;
        let requested: Vec<AudioEventInstance> = {
            let events = ctx.resource::<AudioEvents>().ok_or_else(missing_events)?;
            Events::read::<AudioProgrammerRequest>(ctx)
                .iter()
                .filter(|request| {
                    events.instance(request.event).is_some_and(|instance| {
                        !instance.is_released() && std::ptr::eq(instance.definition(), Arc::as_ptr(&definition))
                    })
                })
                .map(|request| AudioEventInstance::of(&events, request.event))
                .collect()
        };
        for instance in requested {
            callback(ctx, instance);
        }
        Ok(())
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

/// The script controls of an installed modulator, the twins of C#
/// `AudioModulation.Restart` and `AudioModulation.Release`.
///
/// `call_write(AudioEventInstance)` covers a modulator an event owns, the one
/// [`AudioEventInstance::get_modulator`] answers. A declared-access script
/// that controls a voice's or a bus's modulator also declares
/// `resource_write` of `Audio` or of `AudioMixer`.
pub trait AudioModulationScriptExt: crate::engine::Sealed {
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
            let mut audio = ctx
                .resource_mut::<Audio>()
                .ok_or_else(|| AudioError::InvalidEvent("Audio resource is not installed".into()))?;
            let state = AudioState::of_mut(&mut audio);
            if release {
                state.release_modulator(handle)
            } else {
                state.restart_modulator(handle)
            }
        }
        AudioModulatorOwner::Bus => {
            let mut mixer = ctx
                .resource_mut::<AudioMixer>()
                .ok_or_else(|| AudioError::InvalidBus("AudioMixer resource is not installed".into()))?;
            if release {
                mixer.release_modulator(handle)
            } else {
                mixer.restart_modulator(handle)
            }
        }
    }
}

impl AudioModulationScriptExt for AudioModulation {
    fn restart(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        control_modulator(ctx, *self, false)
    }

    fn release(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        control_modulator(ctx, *self, true)
    }
}
