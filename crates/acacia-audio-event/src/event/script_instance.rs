//! Owning RAII script handle for authored audio events (`AudioEventInstance`)
//! and the sealed `AudioEventScriptExt` entry points on `Audio`.

use std::fmt;
use std::sync::Arc;

use acacia_audio_clock::{AudioFade, AudioSendTap, Quantization};
use acacia_audio_core::{AudioBusId, AudioClip, AudioError, AudioEventId};
use acacia_audio_device::notices::AudioMarker;
use acacia_audio_device::{Audio, AudioMixer};
use acacia_audio_effects::effects::{AudioEffectKind, AudioEffectParameterInfo, AudioEffectParameterValue};
use acacia_audio_event_model::AudioEvent;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::transition_status::AudioTransitionStatus;
use acacia_audio_mixer::state::options::AudioPlacement;
use acacia_audio_spatial::spatial::listeners::AudioListenerSelection;
use acacia_audio_voice::voice::modulation::AudioModulation;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::{AssetHandle, ScriptCtx};
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use super::dropped::DroppedAudioEvents;
use super::{AudioEventPlayOptions, AudioEvents, EventInstance, EventState};

fn missing_events() -> AudioError {
    AudioError::InvalidEvent("AudioEvents resource is not installed".into())
}

fn unknown_or_released() -> AudioError {
    AudioError::InvalidEvent("unknown or released event".into())
}

fn resolve_loaded_asset<T: acacia_core::Asset>(asset: &AssetHandle<T>, label: &str) -> Result<Arc<T>, AudioError> {
    let mut handle = acacia_loader::Handle::<T>::new(asset.asset_ref().id());
    acacia_script_host::engine::store_loader_handle(asset, &mut handle)
        .map_err(|error| AudioError::InvalidEvent(format!("{label} handle is unavailable: {error}")))?;
    handle
        .get()
        .ok_or_else(|| AudioError::InvalidEvent(format!("{label} is not loaded")))
}

/// Script-facing entry points on [`Audio`] for creating and playing authored
/// [`AudioEvent`]s, reading and writing global parameters, and resolving
/// [`AudioMarker`] names.
///
/// Mirrors C#'s `Audio.CreateEvent`, `Audio.PlayEvent`,
/// `Audio.SetGlobalParameter`, and `Audio.GetGlobalParameter`, plus marker name
/// lookup for [`AudioMarker`] notices.
///
/// Declared-access scripts declare `call_read(AudioEventInstance)` for reads
/// (`get_global_parameter`, `marker_name`) and `call_write(AudioEventInstance)`
/// for creation and writes (`create_event`, `play_event`,
/// `set_global_parameter`).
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

    /// Set a global audio parameter shared across authored events.
    fn set_global_parameter(ctx: &mut ScriptCtx<'_>, parameter: &str, value: f32) -> Result<(), AudioError>;

    /// Read the current value of a global audio parameter.
    fn get_global_parameter(ctx: &ScriptCtx<'_>, parameter: &str) -> Result<f32, AudioError>;

    /// Look up the authored name of an [`AudioMarker`] notice.
    ///
    /// Works while the event instance is unreleased, and for auto-released
    /// nested or command children while their pending marker notices remain.
    fn marker_name(ctx: &ScriptCtx<'_>, marker: AudioMarker) -> Result<String, AudioError>;
}

impl AudioEventScriptExt for Audio {
    fn create_event(
        ctx: &mut ScriptCtx<'_>,
        asset: &AssetHandle<AudioEvent>,
    ) -> Result<AudioEventInstance, AudioError> {
        let definition = resolve_loaded_asset(asset, "audio event asset")?;
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        let id = events.create(definition)?;
        Ok(AudioEventInstance::owned(id, events.dropped_queue()))
    }

    fn play_event(
        ctx: &mut ScriptCtx<'_>,
        asset: &AssetHandle<AudioEvent>,
        options: &AudioEventPlayOptions,
    ) -> Result<AudioEventInstance, AudioError> {
        let definition = resolve_loaded_asset(asset, "audio event asset")?;
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        let id = events.play_event(definition, options)?;
        Ok(AudioEventInstance::owned(id, events.dropped_queue()))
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

    fn marker_name(ctx: &ScriptCtx<'_>, marker: AudioMarker) -> Result<String, AudioError> {
        let events = ctx.resource::<AudioEvents>().ok_or_else(missing_events)?;
        events
            .marker(marker.event, marker.index)
            .map(|def| def.name.clone())
            .ok_or_else(|| AudioError::InvalidEvent("unknown marker".into()))
    }
}

/// An owning handle (or borrowed nested view) to a live authored audio event
/// instance, the Rust twin of C# `AudioEventInstance`.
///
/// Dropping an owning handle queues its release for the next audio event
/// update, allowing already-started voices to finish their fade without leaking
/// the instance slot. Borrowed views returned by [`child`](Self::child) and
/// [`parent`](Self::parent) never release the underlying instance on drop.
///
/// Declared-access scripts declare `call_read(AudioEventInstance)` for reads
/// and `call_write(AudioEventInstance)` for creation and writes.
pub struct AudioEventInstance {
    id: AudioEventId,
    owns_instance: bool,
    released: bool,
    dropped: DroppedAudioEvents,
}

impl fmt::Debug for AudioEventInstance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioEventInstance")
            .field("id", &self.id)
            .field("owns_instance", &self.owns_instance)
            .field("released", &self.released)
            .finish()
    }
}

impl CallAccess for AudioEventInstance {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<AudioEvents>("AudioEvents", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<AudioMixer>("AudioMixer", CLAIM_AXIS_RESOURCE_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<AudioEvents>("AudioEvents", CLAIM_AXIS_RESOURCE_WRITE)];
}

impl Drop for AudioEventInstance {
    fn drop(&mut self) {
        if self.owns_instance && !self.released {
            self.dropped.push(self.id);
        }
    }
}

impl AudioEventInstance {
    fn owned(id: AudioEventId, dropped: DroppedAudioEvents) -> Self {
        Self {
            id,
            owns_instance: true,
            released: false,
            dropped,
        }
    }

    fn borrowed(id: AudioEventId, dropped: DroppedAudioEvents) -> Self {
        Self {
            id,
            owns_instance: false,
            released: false,
            dropped,
        }
    }

    fn read_events<R>(
        &self,
        ctx: &ScriptCtx<'_>,
        read: impl FnOnce(&AudioEvents) -> Result<R, AudioError>,
    ) -> Result<R, AudioError> {
        if self.released {
            return Err(unknown_or_released());
        }
        let events = ctx.resource::<AudioEvents>().ok_or_else(missing_events)?;
        read(&events)
    }

    fn read_instance<R>(
        &self,
        ctx: &ScriptCtx<'_>,
        read: impl FnOnce(&AudioEvents, &EventInstance) -> Result<R, AudioError>,
    ) -> Result<R, AudioError> {
        self.read_events(ctx, |events| {
            let instance = events
                .instance(self.id)
                .filter(|instance| !instance.is_released())
                .ok_or_else(unknown_or_released)?;
            read(events, instance)
        })
    }

    fn write_events<R>(
        &self,
        ctx: &mut ScriptCtx<'_>,
        write: impl FnOnce(&mut AudioEvents) -> Result<R, AudioError>,
    ) -> Result<R, AudioError> {
        if self.released {
            return Err(unknown_or_released());
        }
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        write(&mut events)
    }

    /// Event identifier for matching [`AudioMarker`], [`AudioEventStopped`],
    /// and [`AudioProgrammerRequest`] notices.
    pub fn id(&self) -> AudioEventId {
        self.id
    }

    /// A borrowed view of the active nested child, or `None` when none is
    /// loaded yet. Dropping the view does not release the child.
    pub fn child(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioEventInstance>, AudioError> {
        self.read_events(ctx, |events| {
            Ok(events
                .child(self.id)?
                .map(|child| Self::borrowed(child, events.dropped_queue())))
        })
    }

    /// A borrowed view of the parent owning this nested instance, or `None`
    /// for a root event. Dropping the view does not release the parent.
    pub fn parent(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioEventInstance>, AudioError> {
        self.read_instance(ctx, |events, instance| {
            Ok(instance
                .parent()
                .map(|parent| Self::borrowed(parent, events.dropped_queue())))
        })
    }

    /// Asset reference used by a nested or command instrument; empty for a root.
    pub fn asset_reference(&self, ctx: &ScriptCtx<'_>) -> Result<String, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.asset_reference().to_owned()))
    }

    /// Effective playback and bus-automation destination, inherited or authored.
    pub fn bus(&self, ctx: &ScriptCtx<'_>) -> Result<AudioBusId, AudioError> {
        let bus_name = self.read_instance(ctx, |_, instance| Ok(instance.bus().to_owned()))?;
        let mixer = ctx
            .resource::<AudioMixer>()
            .ok_or_else(|| AudioError::InvalidBus("AudioMixer resource is not installed".into()))?;
        mixer.find_bus(&bus_name).ok_or(AudioError::InvalidBus(bus_name))
    }

    /// Whether a nested instrument routes its child through this event's
    /// effective bus.
    pub fn inherit_bus(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        self.read_events(ctx, |events| events.inherit_bus(self.id))
    }

    /// Choose whether a nested instrument routes its child through this
    /// event's effective bus. Change before starting or after stopping.
    pub fn set_inherit_bus(&self, ctx: &mut ScriptCtx<'_>, enabled: bool) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_inherit_bus(self.id, enabled))
    }

    /// Whether a nested instrument passes matching local parameters to its
    /// child.
    pub fn inherit_parameters(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        self.read_events(ctx, |events| events.inherit_parameters(self.id))
    }

    /// Enable or disable nested parameter inheritance on the next event update.
    pub fn set_inherit_parameters(&self, ctx: &mut ScriptCtx<'_>, enabled: bool) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_inherit_parameters(self.id, enabled))
    }

    /// Desired local listener selection, or `None` to inherit.
    pub fn listeners(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioListenerSelection>, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.listeners()))
    }

    /// Update the desired listener selection for this event instance.
    pub fn set_listeners(
        &self,
        ctx: &mut ScriptCtx<'_>,
        selection: Option<AudioListenerSelection>,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_listeners(self.id, selection))
    }

    /// Effective listener selection after inheritance and defaults.
    pub fn effective_listeners(&self, ctx: &ScriptCtx<'_>) -> Result<AudioListenerSelection, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.effective_listeners()))
    }

    /// Whether this instance has been released locally or by the engine.
    pub fn is_released(&self, ctx: &ScriptCtx<'_>) -> bool {
        if self.released {
            return true;
        }
        ctx.resource::<AudioEvents>()
            .is_none_or(|events| events.instance(self.id).is_none_or(EventInstance::is_released))
    }

    /// Whether the engine retains ownership of this instance until playback ends.
    pub fn is_runtime_owned(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.is_runtime_owned()))
    }

    /// Current playback lifecycle state of this event instance.
    pub fn state(&self, ctx: &ScriptCtx<'_>) -> Result<EventState, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.state()))
    }

    /// Current linear volume multiplier.
    pub fn volume(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.volume()))
    }

    /// Set the linear volume multiplier (finite and non-negative).
    pub fn set_volume(&self, ctx: &mut ScriptCtx<'_>, volume: f32) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_volume(self.id, volume))
    }

    /// Desired local weight in `0.0..=1.0` for a snapshot instrument.
    pub fn snapshot_intensity(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        self.read_events(ctx, |events| events.snapshot_intensity(self.id))
    }

    /// Set the target snapshot weight in `0.0..=1.0` with the given fade.
    pub fn set_snapshot_intensity(
        &self,
        ctx: &mut ScriptCtx<'_>,
        intensity: f32,
        fade: AudioFade,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_snapshot_intensity(self.id, intensity, fade))
    }

    /// Current playback rate multiplier.
    pub fn playback_rate(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.playback_rate()))
    }

    /// Set the playback rate multiplier (finite and positive).
    pub fn set_playback_rate(&self, ctx: &mut ScriptCtx<'_>, playback_rate: f32) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_playback_rate(self.id, playback_rate))
    }

    /// Desired local time-stretch controls.
    pub fn time_stretch(&self, ctx: &ScriptCtx<'_>) -> Result<AudioTimeStretchOptions, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.time_stretch()))
    }

    /// Update time-stretch tempo, transposition, and quality.
    pub fn set_time_stretch(
        &self,
        ctx: &mut ScriptCtx<'_>,
        options: AudioTimeStretchOptions,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_time_stretch(self.id, options))
    }

    /// Desired local tempo multiplier.
    pub fn tempo(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        Ok(self.time_stretch(ctx)?.tempo)
    }

    /// Set the desired local tempo multiplier in `0.25..=4.0`.
    pub fn set_tempo(&self, ctx: &mut ScriptCtx<'_>, tempo: f32) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_tempo(self.id, tempo))
    }

    /// Desired local musical transposition in semitones.
    pub fn transpose_semitones(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        Ok(self.time_stretch(ctx)?.transpose_semitones)
    }

    /// Set the desired local musical transposition in `-24.0..=24.0` semitones.
    pub fn set_transpose_semitones(&self, ctx: &mut ScriptCtx<'_>, semitones: f32) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_transpose_semitones(self.id, semitones))
    }

    /// Whether this instance is currently paused (directly or through a parent).
    pub fn is_paused(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.paused()))
    }

    /// Owner identity used for owner-scoped concurrency.
    pub fn concurrency_owner(&self, ctx: &ScriptCtx<'_>) -> Result<u64, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.concurrency_owner()))
    }

    /// Set the owner identity for owner-scoped concurrency before starting or
    /// after stopping.
    pub fn set_concurrency_owner(&self, ctx: &mut ScriptCtx<'_>, owner: u64) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_concurrency_owner(self.id, owner))
    }

    /// Current timeline cursor position in seconds.
    pub fn timeline_position(&self, ctx: &ScriptCtx<'_>) -> Result<f64, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.timeline_position()))
    }

    /// Move the timeline cursor to `seconds` (finite and non-negative).
    pub fn set_timeline_position(&self, ctx: &mut ScriptCtx<'_>, seconds: f64) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_timeline_position(self.id, seconds))
    }

    /// Latest accepted transition or live seek status, if any.
    pub fn transition(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioTransitionStatus>, AudioError> {
        self.read_events(ctx, |events| events.transition_status(self.id))
    }

    /// Last runtime error recorded on this instance, if any.
    pub fn error(&self, ctx: &ScriptCtx<'_>) -> Result<Option<String>, AudioError> {
        self.read_instance(ctx, |_, instance| Ok(instance.error().map(str::to_owned)))
    }

    /// Start playback with the requested musical quantization.
    pub fn start(&self, ctx: &mut ScriptCtx<'_>, quantization: Quantization) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.start(self.id, quantization))
    }

    /// Stop playback with the requested fade.
    pub fn stop(&self, ctx: &mut ScriptCtx<'_>, fade: AudioFade) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.stop(self.id, fade))
    }

    /// Trigger an authored transition by name. `None` uses the event's
    /// authored late-stream policy.
    pub fn trigger_transition(
        &self,
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        late_policy: Option<AudioTransitionLatePolicy>,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.trigger_transition(self.id, name, late_policy))
    }

    /// Request cancellation of a pending transition or live seek before its
    /// outgoing fade commits.
    pub fn cancel_transition(&self, ctx: &mut ScriptCtx<'_>) -> Result<bool, AudioError> {
        self.write_events(ctx, |events| events.cancel_transition(self.id))
    }

    /// Release sustain loops and AHDSR modulators on this event instance.
    pub fn key_off(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.key_off(self.id))
    }

    /// Pause playback of this event instance.
    pub fn pause(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.pause(self.id))
    }

    /// Resume playback of a paused event instance.
    pub fn resume(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.resume(self.id))
    }

    /// Read an authored modulator handle in `slot`, or `None` when empty.
    pub fn get_modulator(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<Option<AudioModulation>, AudioError> {
        self.read_events(ctx, |events| events.modulator_handle(self.id, slot))
    }

    /// Read the send level routed to `bus` at the pre- or post-fader tap.
    pub fn get_send_level(&self, ctx: &ScriptCtx<'_>, bus: AudioBusId, pre_fader: bool) -> Result<f32, AudioError> {
        let tap = if pre_fader {
            AudioSendTap::PreFader
        } else {
            AudioSendTap::PostFader
        };
        self.read_events(ctx, |events| events.send_level(self.id, bus, tap))
    }

    /// Set a local, global, or owner parameter by name.
    pub fn set_parameter(&self, ctx: &mut ScriptCtx<'_>, name: &str, value: f32) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_parameter(self.id, name, value))
    }

    /// Read a local, global, owner, or built-in parameter by name.
    pub fn get_parameter(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<f32, AudioError> {
        self.read_instance(ctx, |events, _| {
            events
                .parameter(self.id, name)
                .ok_or_else(|| AudioError::InvalidEvent("unknown parameter".into()))
        })
    }

    /// Set a labeled parameter by its label name.
    pub fn set_parameter_label(&self, ctx: &mut ScriptCtx<'_>, name: &str, label: &str) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_parameter_label(self.id, name, label))
    }

    /// Update the spatial placement of this event instance.
    pub fn set_placement(&self, ctx: &mut ScriptCtx<'_>, placement: AudioPlacement) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_placement(self.id, placement))
    }

    /// Supply a loaded [`AudioClip`] to a programmer instrument on this event.
    pub fn set_programmer_clip(
        &self,
        ctx: &mut ScriptCtx<'_>,
        clip: &AssetHandle<AudioClip>,
    ) -> Result<(), AudioError> {
        if self.released {
            return Err(unknown_or_released());
        }
        let loaded = resolve_loaded_asset(clip, "audio clip asset")?;
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        events.set_programmer_clip(self.id, &loaded)
    }

    /// Number of authored effect slots on this event instance.
    pub fn effect_count(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError> {
        self.read_events(ctx, |events| events.effect_count(self.id))
    }

    /// Kind of the authored effect in `slot`.
    pub fn get_effect_kind(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<AudioEffectKind, AudioError> {
        self.read_events(ctx, |events| events.effect_kind(self.id, slot))
    }

    /// Number of parameters on the effect in `slot`.
    pub fn get_effect_parameter_count(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<usize, AudioError> {
        self.read_events(ctx, |events| events.effect_param_count(self.id, slot))
    }

    /// Metadata describing parameter `index` of the effect in `slot`.
    pub fn get_effect_parameter_info(
        &self,
        ctx: &ScriptCtx<'_>,
        slot: usize,
        index: usize,
    ) -> Result<AudioEffectParameterInfo, AudioError> {
        self.read_events(ctx, |events| events.effect_param_info(self.id, slot, index).cloned())
    }

    /// Current value of parameter `index` of the effect in `slot`.
    pub fn get_effect_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        slot: usize,
        index: usize,
    ) -> Result<AudioEffectParameterValue<'static>, AudioError> {
        self.read_events(ctx, |events| {
            Ok(events.effect_param(self.id, slot, index)?.into_owned())
        })
    }

    /// Set parameter `index` of the effect in `slot`.
    pub fn set_effect_parameter<'a>(
        &self,
        ctx: &mut ScriptCtx<'_>,
        slot: usize,
        index: usize,
        value: impl Into<AudioEffectParameterValue<'a>>,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_effect_param(self.id, slot, index, value))
    }

    /// Whether the effect in `slot` is bypassed.
    pub fn get_effect_bypass(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<bool, AudioError> {
        self.read_events(ctx, |events| events.effect_bypass(self.id, slot))
    }

    /// Bypass or unbypass the effect in `slot`.
    pub fn set_effect_bypass(&self, ctx: &mut ScriptCtx<'_>, slot: usize, bypass: bool) -> Result<(), AudioError> {
        self.write_events(ctx, |events| events.set_effect_bypass(self.id, slot, bypass))
    }

    /// Look up the authored name of marker `index` on this event's timeline.
    pub fn marker_name(&self, ctx: &ScriptCtx<'_>, index: u32) -> Result<String, AudioError> {
        self.read_events(ctx, |events| {
            events
                .marker(self.id, index)
                .map(|def| def.name.clone())
                .ok_or_else(|| AudioError::InvalidEvent("unknown marker".into()))
        })
    }

    /// Explicitly release this event instance immediately rather than waiting
    /// for [`Drop`]. Calling `release` on a borrowed [`child`](Self::child) or
    /// [`parent`](Self::parent) view drops the view without releasing the
    /// underlying instance.
    pub fn release(mut self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        if self.released {
            return Err(unknown_or_released());
        }
        if !self.owns_instance {
            self.released = true;
            return Ok(());
        }
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        events.release(self.id)?;
        self.released = true;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/event/script_instance.rs"]
mod tests;
