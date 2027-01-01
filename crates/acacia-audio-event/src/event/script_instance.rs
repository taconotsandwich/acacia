//! The script handle of an authored audio event, `AudioEventInstance`.

use acacia_audio_core::engine::RawId as _;
use acacia_audio_effects::AudioEffectParameterIdInternal as _;
use acacia_audio_effects::engine::effect_parameter;
use std::sync::atomic::{AtomicU32, Ordering};

use acacia_audio_clock::{AudioFade, AudioSendTap, Quantization};
use acacia_audio_core::{AudioClip, AudioError, AudioEventId, AudioOwnerId};
use acacia_audio_device::AudioMixer;
use acacia_audio_device::engine::access::{read_mixer, resolve_loaded_asset};
use acacia_audio_device::engine::bus_handle;
use acacia_audio_device::handles::AudioBus;
use acacia_audio_effects::effects::{
    AudioEffectKind, AudioEffectParameterId, AudioEffectParameterInfo, AudioEffectParameterValue,
};
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::transition_status::AudioTransitionStatus;
use acacia_audio_mixer::state::options::AudioPlacement;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
use acacia_audio_spatial::spatial::listeners::AudioListenerSelection;
use acacia_audio_voice::voice::modulation::AudioModulation;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::{AssetHandle, ScriptCtx};
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use super::script_audio::{AudioEventStopped, AudioMarker, missing_events, unknown_or_released};
use super::script_callbacks::{AudioSubscription, bind};
use super::{AudioEvents, AudioMusicTriggerStatus, EventInstance, EventState};

/// The scope of the next `AudioEvents`. Zero is the scope of no
/// `AudioEvents`, the one a default handle carries.
static NEXT_SCOPE: AtomicU32 = AtomicU32::new(1);

pub(super) fn next_scope() -> u32 {
    NEXT_SCOPE.fetch_add(1, Ordering::Relaxed)
}

/// A handle to an authored audio event instance, the Rust twin of C#
/// `AudioEventInstance`.
///
/// The handle is plain data: a script stores it in a field and copies it
/// freely, and every copy names the same instance. Dropping a handle does
/// nothing; [`release`](Self::release) gives the instance back, as C#
/// `Dispose` does. The default handle names no instance, as does one whose
/// instance was released or that another world made: every call on it
/// answers the released error, and [`is_released`](Self::is_released) is true.
///
/// Declared-access scripts declare `call_read(AudioEventInstance)` for reads
/// and `call_write(AudioEventInstance)` for creation, writes and registering
/// or releasing a callback.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct AudioEventInstance {
    id: u32,
    scope: u32,
}

impl CallAccess for AudioEventInstance {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<AudioEvents>("AudioEvents", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<AudioMixer>("AudioMixer", CLAIM_AXIS_RESOURCE_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[layout_claim::<AudioEvents>("AudioEvents", CLAIM_AXIS_RESOURCE_WRITE)];
}

impl AudioEventInstance {
    /// The handle of event `id` of `events`.
    pub(super) fn of(events: &AudioEvents, id: AudioEventId) -> Self {
        Self {
            id: id.raw(),
            scope: events.script_scope,
        }
    }

    /// The event this handle names in `events`: none for the default handle
    /// and for a handle another `AudioEvents` made.
    pub(super) fn id_in(&self, events: &AudioEvents) -> Result<AudioEventId, AudioError> {
        if self.scope == 0 || self.scope != events.script_scope {
            return Err(unknown_or_released());
        }
        Ok(AudioEventId::from_raw(self.id))
    }

    /// The live event this handle names in `events`: [`id_in`](Self::id_in),
    /// and the instance is neither gone nor released.
    fn live_id_in(&self, events: &AudioEvents) -> Result<AudioEventId, AudioError> {
        let id = self.id_in(events)?;
        if events.instance(id).is_none_or(EventInstance::is_released) {
            return Err(unknown_or_released());
        }
        Ok(id)
    }

    fn read_events<R>(
        &self,
        ctx: &ScriptCtx<'_>,
        read: impl FnOnce(&AudioEvents, AudioEventId) -> Result<R, AudioError>,
    ) -> Result<R, AudioError> {
        let events = ctx.resource::<AudioEvents>().ok_or_else(missing_events)?;
        let id = self.live_id_in(&events)?;
        read(&events, id)
    }

    fn read_instance<R>(
        &self,
        ctx: &ScriptCtx<'_>,
        read: impl FnOnce(&AudioEvents, AudioEventId, &EventInstance) -> Result<R, AudioError>,
    ) -> Result<R, AudioError> {
        self.read_events(ctx, |events, id| {
            let instance = events.instance(id).ok_or_else(unknown_or_released)?;
            read(events, id, instance)
        })
    }

    fn write_events<R>(
        &self,
        ctx: &mut ScriptCtx<'_>,
        write: impl FnOnce(&mut AudioEvents, AudioEventId) -> Result<R, AudioError>,
    ) -> Result<R, AudioError> {
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        let id = self.live_id_in(&events)?;
        write(&mut events, id)
    }

    /// Registers `callback`, a method of the calling script, for each marker
    /// this instance crosses, as C# `OnMarker` does. It is registered once
    /// and called for every crossing, in the order they were crossed, in the
    /// frame after the audio update that raised them and before any `Update`.
    /// The markers of an instance the engine released since are still
    /// delivered. The callback may call any audio API, release this instance
    /// and register or release callbacks.
    ///
    /// The registration ends with [`AudioSubscription::release`], when a
    /// script releases the instance, when the engine does, and when the
    /// script instance that registered it is destroyed.
    pub fn on_marker<S: 'static>(
        &self,
        ctx: &mut ScriptCtx<'_>,
        callback: fn(&mut S, &mut ScriptCtx<'_>, &AudioMarker),
    ) -> Result<AudioSubscription, AudioError> {
        self.read_events(ctx, |_, _| Ok(()))?;
        let callback = bind(
            ctx,
            "audio marker callback",
            move |script: &mut S, ctx: &mut ScriptCtx<'_>, marker: &mut AudioMarker| callback(script, ctx, marker),
        )?;
        self.write_events(ctx, |events, id| Ok(events.subscribe_marker(id, callback)))
    }

    /// Registers `callback`, a method of the calling script, for each time
    /// this instance stops and plays no more, as C# `OnStopped` does:
    /// registered, delivered and ended as [`on_marker`](Self::on_marker) is.
    /// When the engine released the instance with the stop, the callback
    /// still runs, and the registration ends after it.
    pub fn on_stopped<S: 'static>(
        &self,
        ctx: &mut ScriptCtx<'_>,
        callback: fn(&mut S, &mut ScriptCtx<'_>, &AudioEventStopped),
    ) -> Result<AudioSubscription, AudioError> {
        self.read_events(ctx, |_, _| Ok(()))?;
        let callback = bind(
            ctx,
            "audio stopped callback",
            move |script: &mut S, ctx: &mut ScriptCtx<'_>, stopped: &mut AudioEventStopped| {
                callback(script, ctx, stopped);
            },
        )?;
        self.write_events(ctx, |events, id| Ok(events.subscribe_stopped(id, callback)))
    }

    /// The active nested child, or `None` when none is loaded. The engine
    /// owns a child: releasing its handle does nothing.
    pub fn child(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioEventInstance>, AudioError> {
        self.read_events(ctx, |events, id| {
            Ok(events.child(id)?.map(|child| Self::of(events, child)))
        })
    }

    /// The parent that owns this nested instance, or `None` for a root event.
    /// The handle is the parent's own: releasing it releases the parent.
    pub fn parent(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioEventInstance>, AudioError> {
        self.read_instance(ctx, |events, _, instance| {
            Ok(instance.parent().map(|parent| Self::of(events, parent)))
        })
    }

    /// Asset reference used by a nested or command instrument; empty for a root.
    pub fn asset_reference(&self, ctx: &ScriptCtx<'_>) -> Result<String, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.asset_reference().to_owned()))
    }

    /// Effective playback and bus-automation destination, inherited or authored.
    pub fn bus(&self, ctx: &ScriptCtx<'_>) -> Result<AudioBus, AudioError> {
        let bus_name = self.read_instance(ctx, |_, _, instance| Ok(instance.bus().to_owned()))?;
        read_mixer(ctx, |mixer| {
            mixer
                .find_bus(&bus_name)
                .map(bus_handle)
                .ok_or(AudioError::InvalidBus(bus_name))
        })
    }

    /// Whether a nested instrument routes its child through this event's
    /// effective bus.
    pub fn inherit_bus(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        self.read_events(ctx, |events, id| events.inherit_bus(id))
    }

    /// Choose whether a nested instrument routes its child through this
    /// event's effective bus. Change before starting or after stopping.
    pub fn set_inherit_bus(&self, ctx: &mut ScriptCtx<'_>, enabled: bool) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_inherit_bus(id, enabled))
    }

    /// Whether a nested instrument passes matching local parameters to its
    /// child.
    pub fn inherit_parameters(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        self.read_events(ctx, |events, id| events.inherit_parameters(id))
    }

    /// Enable or disable nested parameter inheritance on the next event update.
    pub fn set_inherit_parameters(&self, ctx: &mut ScriptCtx<'_>, enabled: bool) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_inherit_parameters(id, enabled))
    }

    /// Desired local listener selection, or `None` to inherit.
    pub fn listeners(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioListenerSelection>, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.listeners()))
    }

    /// Update the desired listener selection for this event instance.
    pub fn set_listeners(
        &self,
        ctx: &mut ScriptCtx<'_>,
        selection: Option<AudioListenerSelection>,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_listeners(id, selection))
    }

    /// Effective listener selection after inheritance and defaults.
    pub fn effective_listeners(&self, ctx: &ScriptCtx<'_>) -> Result<AudioListenerSelection, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.effective_listeners()))
    }

    /// The id notices, the inspector and the live edits know this instance by.
    /// The default handle holds the one of no instance.
    pub fn id(&self) -> AudioEventId {
        AudioEventId::from_raw(self.id)
    }

    /// Whether this handle names no live instance: it was released by a script
    /// or by the engine, is the default handle, or belongs to another world.
    pub fn is_released(&self, ctx: &ScriptCtx<'_>) -> bool {
        self.read_instance(ctx, |_, _, _| Ok(())).is_err()
    }

    /// Whether the engine retains ownership of this instance until playback ends.
    pub fn is_runtime_owned(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.is_runtime_owned()))
    }

    /// Current playback lifecycle state of this event instance.
    pub fn state(&self, ctx: &ScriptCtx<'_>) -> Result<EventState, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.state()))
    }

    /// Current linear volume multiplier.
    pub fn volume(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.volume()))
    }

    /// Set the linear volume multiplier (finite and non-negative).
    pub fn set_volume(&self, ctx: &mut ScriptCtx<'_>, volume: f32) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_volume(id, volume))
    }

    /// Desired local weight in `0.0..=1.0` for a snapshot instrument.
    pub fn snapshot_intensity(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        self.read_events(ctx, |events, id| events.snapshot_intensity(id))
    }

    /// Set the target snapshot weight in `0.0..=1.0` at once.
    pub fn set_snapshot_intensity(&self, ctx: &mut ScriptCtx<'_>, intensity: f32) -> Result<(), AudioError> {
        self.set_snapshot_intensity_fade(ctx, intensity, AudioFade::IMMEDIATE)
    }

    /// Set the target snapshot weight in `0.0..=1.0`, reached over `fade`.
    pub fn set_snapshot_intensity_fade(
        &self,
        ctx: &mut ScriptCtx<'_>,
        intensity: f32,
        fade: AudioFade,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_snapshot_intensity(id, intensity, fade))
    }

    /// Current playback rate multiplier.
    pub fn playback_rate(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.playback_rate()))
    }

    /// Set the playback rate multiplier (finite and positive).
    pub fn set_playback_rate(&self, ctx: &mut ScriptCtx<'_>, playback_rate: f32) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_playback_rate(id, playback_rate))
    }

    /// Desired local time-stretch controls.
    pub fn time_stretch(&self, ctx: &ScriptCtx<'_>) -> Result<AudioTimeStretchOptions, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.time_stretch()))
    }

    /// Update time-stretch tempo, transposition, and quality.
    pub fn set_time_stretch(
        &self,
        ctx: &mut ScriptCtx<'_>,
        options: AudioTimeStretchOptions,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_time_stretch(id, options))
    }

    /// Desired local tempo multiplier.
    pub fn tempo(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        Ok(self.time_stretch(ctx)?.tempo)
    }

    /// Set the desired local tempo multiplier in `0.25..=4.0`.
    pub fn set_tempo(&self, ctx: &mut ScriptCtx<'_>, tempo: f32) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_tempo(id, tempo))
    }

    /// Desired local musical transposition in semitones.
    pub fn transpose_semitones(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        Ok(self.time_stretch(ctx)?.transpose_semitones)
    }

    /// Set the desired local musical transposition in `-24.0..=24.0` semitones.
    pub fn set_transpose_semitones(&self, ctx: &mut ScriptCtx<'_>, semitones: f32) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_transpose_semitones(id, semitones))
    }

    /// Whether this instance is currently paused (directly or through a parent).
    pub fn is_paused(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.paused()))
    }

    /// The game object this instance belongs to, which groups that limit per
    /// owner count it for.
    pub fn concurrency_owner(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioOwnerId>, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.concurrency_owner()))
    }

    /// Set the game object this instance belongs to, before starting or after
    /// stopping.
    pub fn set_concurrency_owner(
        &self,
        ctx: &mut ScriptCtx<'_>,
        owner: Option<AudioOwnerId>,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_concurrency_owner(id, owner))
    }

    /// Current timeline cursor position in seconds.
    pub fn timeline_position(&self, ctx: &ScriptCtx<'_>) -> Result<f64, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.timeline_position()))
    }

    /// Move the timeline cursor to `seconds` (finite and non-negative).
    pub fn set_timeline_position(&self, ctx: &mut ScriptCtx<'_>, seconds: f64) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_timeline_position(id, seconds))
    }

    /// Latest accepted transition or live seek status, if any.
    pub fn transition(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioTransitionStatus>, AudioError> {
        self.read_events(ctx, |events, id| events.transition_status(id))
    }

    /// Last runtime error recorded on this instance, if any.
    pub fn error(&self, ctx: &ScriptCtx<'_>) -> Result<Option<String>, AudioError> {
        self.read_instance(ctx, |_, _, instance| Ok(instance.error().map(str::to_owned)))
    }

    /// Start playback with the requested musical quantization.
    pub fn start(&self, ctx: &mut ScriptCtx<'_>, quantization: Quantization) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.start(id, quantization))
    }

    /// Stop playback with the requested fade.
    pub fn stop(&self, ctx: &mut ScriptCtx<'_>, fade: AudioFade) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.stop(id, fade))
    }

    /// Stop playback with the default fade, linear over a tenth of a second.
    pub fn stop_default(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        self.stop(ctx, AudioFade::linear(0.1))
    }

    /// Trigger an authored transition by name. `None` uses the event's
    /// authored late-stream policy.
    pub fn trigger_transition(
        &self,
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        late_policy: Option<AudioTransitionLatePolicy>,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.trigger_transition(id, name, late_policy))
    }

    /// Request cancellation of a pending transition or live seek before its
    /// outgoing fade commits.
    pub fn cancel_transition(&self, ctx: &mut ScriptCtx<'_>) -> Result<bool, AudioError> {
        self.write_events(ctx, |events, id| events.cancel_transition(id))
    }

    /// Release sustain loops and AHDSR modulators on this event instance.
    pub fn key_off(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.key_off(id))
    }

    /// Pause playback of this event instance.
    pub fn pause(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.pause(id))
    }

    /// Resume playback of a paused event instance.
    pub fn resume(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.resume(id))
    }

    /// Read an authored modulator handle in `slot`, or `None` when empty.
    pub fn get_modulator(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<Option<AudioModulation>, AudioError> {
        self.read_events(ctx, |events, id| events.modulator_handle(id, slot))
    }

    /// Read the send level routed to `bus` at `tap`.
    pub fn get_send_level(&self, ctx: &ScriptCtx<'_>, bus: AudioBus, tap: AudioSendTap) -> Result<f32, AudioError> {
        self.read_events(ctx, |events, id| events.send_level(id, bus.id(), tap))
    }

    /// Ask the music this instance plays for the stinger of `trigger`. Refused
    /// when the instance is not playing or no stinger table in it has the
    /// trigger.
    pub fn post_music_trigger(&self, ctx: &mut ScriptCtx<'_>, trigger: &str) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.post_trigger(id, trigger))
    }

    /// What `trigger` has done on this instance since it started. A trigger
    /// never posted reads as the default status.
    pub fn get_music_trigger_status(
        &self,
        ctx: &ScriptCtx<'_>,
        trigger: &str,
    ) -> Result<AudioMusicTriggerStatus, AudioError> {
        self.read_events(ctx, |events, id| events.trigger_status(id, trigger))
    }

    /// Set a local, global, or owner parameter by name.
    pub fn set_parameter(&self, ctx: &mut ScriptCtx<'_>, name: &str, value: f32) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_parameter(id, name, value))
    }

    /// Read a local, global, owner, or built-in parameter by name.
    pub fn get_parameter(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<f32, AudioError> {
        self.read_instance(ctx, |events, id, _| {
            events
                .parameter(id, name)
                .ok_or_else(|| AudioError::InvalidEvent("unknown parameter".into()))
        })
    }

    /// Set a labeled parameter by its label name.
    pub fn set_parameter_label(&self, ctx: &mut ScriptCtx<'_>, name: &str, label: &str) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_parameter_label(id, name, label))
    }

    /// Update the spatial placement of this event instance.
    pub fn set_placement(&self, ctx: &mut ScriptCtx<'_>, placement: AudioPlacement) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_placement(id, placement))
    }

    /// Supply a loaded [`AudioClip`] to a programmer instrument on this event.
    pub fn set_programmer_clip(
        &self,
        ctx: &mut ScriptCtx<'_>,
        clip: &AssetHandle<AudioClip>,
    ) -> Result<(), AudioError> {
        self.read_events(ctx, |_, _| Ok(()))?;
        let loaded = resolve_loaded_asset(clip, "audio clip asset")?;
        self.write_events(ctx, |events, id| events.set_programmer_clip(id, &loaded))
    }

    /// Number of authored effect slots on this event instance.
    pub fn effect_count(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError> {
        self.read_events(ctx, |events, id| events.effect_count(id))
    }

    /// Kind of the authored effect in `slot`.
    pub fn get_effect_kind(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<AudioEffectKind, AudioError> {
        self.read_events(ctx, |events, id| events.effect_kind(id, slot))
    }

    /// Every parameter of the effect in `slot`, in the order of its parameter
    /// enum. A custom effect lists the ones its processor declares.
    pub fn get_effect_parameters(
        &self,
        ctx: &ScriptCtx<'_>,
        slot: usize,
    ) -> Result<Vec<AudioEffectParameterId>, AudioError> {
        self.read_events(ctx, |events, id| {
            let kind = events.effect_kind(id, slot)?;
            Ok((0..events.effect_param_count(id, slot)?)
                .map(|index| effect_parameter(kind, index))
                .collect())
        })
    }

    /// The parameter called `name` of the effect in `slot`, or `None` when it
    /// has no such one.
    pub fn find_effect_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        slot: usize,
        name: &str,
    ) -> Result<Option<AudioEffectParameterId>, AudioError> {
        self.read_events(ctx, |events, id| {
            let kind = events.effect_kind(id, slot)?;
            for index in 0..events.effect_param_count(id, slot)? {
                if events.effect_param_info(id, slot, index)?.name == name {
                    return Ok(Some(effect_parameter(kind, index)));
                }
            }
            Ok(None)
        })
    }

    /// Metadata describing `parameter` of the effect in `slot`.
    pub fn get_effect_parameter_info(
        &self,
        ctx: &ScriptCtx<'_>,
        slot: usize,
        parameter: impl Into<AudioEffectParameterId>,
    ) -> Result<AudioEffectParameterInfo, AudioError> {
        self.read_events(ctx, |events, id| {
            let index = parameter.into().index_on(events.effect_kind(id, slot)?)?;
            events.effect_param_info(id, slot, index).cloned()
        })
    }

    /// Current value of `parameter` of the effect in `slot`.
    pub fn get_effect_parameter(
        &self,
        ctx: &ScriptCtx<'_>,
        slot: usize,
        parameter: impl Into<AudioEffectParameterId>,
    ) -> Result<AudioEffectParameterValue<'static>, AudioError> {
        self.read_events(ctx, |events, id| {
            let index = parameter.into().index_on(events.effect_kind(id, slot)?)?;
            Ok(events.effect_param(id, slot, index)?.into_owned())
        })
    }

    /// Set `parameter` of the effect in `slot`.
    pub fn set_effect_parameter<'a>(
        &self,
        ctx: &mut ScriptCtx<'_>,
        slot: usize,
        parameter: impl Into<AudioEffectParameterId>,
        value: impl Into<AudioEffectParameterValue<'a>>,
    ) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| {
            let index = parameter.into().index_on(events.effect_kind(id, slot)?)?;
            events.set_effect_param(id, slot, index, value)
        })
    }

    /// Whether the effect in `slot` is bypassed.
    pub fn get_effect_bypass(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<bool, AudioError> {
        self.read_events(ctx, |events, id| events.effect_bypass(id, slot))
    }

    /// Bypass or unbypass the effect in `slot`.
    pub fn set_effect_bypass(&self, ctx: &mut ScriptCtx<'_>, slot: usize, bypass: bool) -> Result<(), AudioError> {
        self.write_events(ctx, |events, id| events.set_effect_bypass(id, slot, bypass))
    }

    /// Give the instance back, as C# `Dispose` does: a playing instance plays
    /// out and is then gone, and its callbacks are called no more. Releasing
    /// a handle that names no live instance, or an instance the engine owns,
    /// does nothing.
    pub fn release(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        let mut events = ctx.resource_mut::<AudioEvents>().ok_or_else(missing_events)?;
        let Ok(id) = self.live_id_in(&events) else {
            return Ok(());
        };
        if events.instance(id).is_some_and(EventInstance::is_runtime_owned) {
            return Ok(());
        }
        events.release(id)?;
        events.script_callbacks.forget_event(id);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/event/script_instance.rs"]
mod tests;
