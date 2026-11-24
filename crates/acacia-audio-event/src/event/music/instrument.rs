//! What a transition into another event plays on the way: its instrument, over a
//! bridge or beside the destination. The instrument belongs to the source, which
//! keeps it after the hand-over as the tail of a shell.

use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use acacia_audio_device::event::instrument::InstrumentInternal as _;
use acacia_audio_device::state::play::AudioStateInternal as _;
use acacia_loader::HandleState;

use super::jump::inherited_controls;
use crate::event::instance::EventVoice;
use crate::event::layers::LayerControl;
use crate::event::tick::EventTick;
use crate::event::transition_runtime::PendingTransition;
use crate::event::update::offset_placement;
use crate::event::voice_options::EventVoiceOptions;
use crate::{event::AudioEvents, event::EventInstance, event::EventState};
use acacia_audio_clock::ScheduledTime;
use acacia_audio_core::AudioError;
use acacia_audio_device::AudioMixer;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::voice::fade::Fade;

/// Where the destination starts: after the bridge, when there is one.
pub(super) fn destination_start(request: &PendingTransition, rate: u32) -> ScheduledTime {
    let at = request.at.as_ref().expect("selected boundary");
    at.offset_frames(request.bridge_frames(rate).unwrap_or(0))
}

/// Whether the request's instrument has loaded, when it has one. A clip that
/// cannot load refuses the transition with the source still playing.
pub(super) fn instrument_ready(
    instance: &mut EventInstance,
    tick: &mut EventTick<'_>,
) -> Result<bool, AudioError> {
    let request = instance.transition.as_mut().expect("pending transition");
    let Some(instrument) = &request.instrument else {
        return Ok(true);
    };
    if request.pending_instrument.is_none() {
        request.pending_instrument = Some((tick.resolve_clip)(&instrument.clip)?);
    }
    let handle = request
        .pending_instrument
        .as_ref()
        .expect("requested instrument");
    if matches!(handle.state(), HandleState::Missing | HandleState::Failed) {
        return Err(AudioError::InvalidEvent(
            "transition instrument clip is unavailable".into(),
        ));
    }
    Ok(handle.get().is_some())
}

/// Whether a pause holds the event's voices, by the event or by any bus they
/// mix through.
fn held_by_pause(instance: &EventInstance, mixer: &AudioMixer) -> bool {
    let mut paused = instance.paused();
    let mut bus = mixer.find_bus(instance.bus());
    while let Some(id) = bus {
        let Some(control) = mixer.buses().iter().find(|bus| bus.id == id) else {
            break;
        };
        paused |= control.paused;
        bus = control.parent;
    }
    paused
}

impl AudioEvents {
    /// Start the instrument at the departure, once. It plays one pass from its
    /// start and comes in with the fade the source goes out with.
    pub(super) fn start_instrument(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<(), AudioError> {
        let request = instance.transition.as_ref().expect("pending transition");
        if request.instrument_voice.is_some() {
            return Ok(());
        }
        let Some(instrument) = request.instrument.clone() else {
            return Ok(());
        };
        let clip = request
            .pending_instrument
            .as_ref()
            .and_then(|handle| handle.get())
            .expect("the destination waits for the instrument");
        let at = request.at.clone().expect("selected boundary");
        let fade = request.fade;
        let bus = tick
            .mixer
            .find_bus(instance.bus())
            .ok_or_else(|| AudioError::InvalidBus(instance.bus().to_owned()))?;
        let (volume, playback_rate) = self.apply_automation(instance, tick.mixer)?;
        let sample = tick.beat.clock_sample();
        let ducking = instance
            .ducking_envelope(sample)
            .snapshot(sample, tick.beat.sample_rate());
        // The voice ends up in `retiring`, on the hand-over or on a stop.
        let growth = instance.retiring.prepare_growth(1, &self.memory)?;
        let mut options = EventVoiceOptions {
            time_stretch: self.effective_time_stretch(instance),
            bus,
            volume,
            playback_rate,
            seconds: 0.0,
            at,
            fade,
        }
        .build(
            instance,
            &clip,
            Some(&instrument.value),
            glam::Vec3::ZERO,
            false,
            &self.memory,
        )?;
        options.loop_region = None;
        let id = tick
            .audio
            .play_event_voice(&clip, &options, instance.key_off, ducking)?;
        instance.retiring.commit_growth(growth);
        let voice = EventVoice {
            listeners: options.listeners,
            time_stretch: options.time_stretch,
            ducking_gain: ducking.target,
            layer_volume: instrument.volume,
            layer_playback_rate: instrument.playback_rate,
            layer: None,
            sends: instance.sends,
            modulators: instance.modulators,
            id,
            monitor: tick
                .audio
                .voice_monitor(id)
                .expect("accepted voice has a monitor"),
            volume: options.volume,
            playback_rate: options.playback_rate,
            paused: false,
            stop_sent: false,
            key_off_sent: instance.key_off,
            dropped_markers: 0,
            placement: options.placement,
            offset: glam::Vec3::ZERO,
        };
        instance
            .transition
            .as_mut()
            .expect("pending transition")
            .instrument_voice = Some(voice);
        Ok(())
    }

    /// A bridged instrument goes out as the destination comes in.
    pub(super) fn schedule_instrument_stop(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<(), AudioError> {
        let rate = tick.beat.sample_rate();
        let request = instance.transition.as_mut().expect("pending transition");
        if request.bridge_seconds.is_none() {
            return Ok(());
        }
        let (start, fade) = (destination_start(request, rate), request.fade);
        if let Some(voice) = request
            .instrument_voice
            .as_mut()
            .filter(|voice| !voice.stop_sent)
        {
            tick.audio.stop_at(voice.id, start, fade)?;
            voice.stop_sent = true;
        }
        Ok(())
    }

    /// A pause holds what is left of a bridge, which is measured in output the
    /// instrument actually played. Nothing scheduled can move, so the destination
    /// goes and the caller starts it again at its new sample after the resume, and
    /// the stop of the instrument moves with it. True while the pause lasts.
    pub(super) fn hold_bridge(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<bool, AudioError> {
        let rate = tick.beat.sample_rate();
        let clock = tick.beat.clock_sample();
        let paused = held_by_pause(instance, tick.mixer);
        let request = instance.transition.as_mut().expect("pending transition");
        let Some(frames) = request.bridge_frames(rate) else {
            return Ok(false);
        };
        let fade = request.fade;
        let start = request.at.as_ref().map(ScheduledTime::dsp_sample);
        let jump = request.event.as_mut().expect("event jump");
        if !jump.stop_sent {
            return Ok(false);
        }
        let at = start.expect("selected boundary");
        match (paused, jump.paused_at) {
            (false, None) => Ok(false),
            (true, Some(_)) => Ok(true),
            (true, None) if clock >= at.saturating_add(frames) => Ok(false),
            (true, None) => {
                if let Some(voice) = &request.instrument_voice {
                    tick.audio.stop_at(voice.id, u64::MAX.into(), Fade::NONE)?;
                }
                jump.paused_at = Some(clock);
                let held = jump.take_held();
                if let Some(held) = held {
                    self.retire_destination(instance, held)?;
                }
                Ok(true)
            }
            (false, Some(from)) => {
                let moved = clock.max(at) - from.max(at);
                let at = at.saturating_add(moved);
                if let Some(voice) = &request.instrument_voice {
                    tick.audio
                        .stop_at(voice.id, at.saturating_add(frames).into(), fade)?;
                }
                jump.paused_at = None;
                if moved > 0 {
                    request.at = Some(at.into());
                }
                Ok(false)
            }
        }
    }

    /// The tick of an event whose destination took over: it passes its controls
    /// on, and ends after the child and its own tail.
    pub(super) fn tick_shell(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<(), AudioError> {
        if !instance.retiring.is_empty() {
            self.control_tail(instance, tick)?;
        }
        let Some(child) = instance.nested.children.current else {
            if instance.retiring.is_empty() {
                instance.state = EventState::Stopping;
            }
            return Ok(());
        };
        let (volume, playback_rate) = inherited_controls(instance);
        self.project_onto(instance, child, volume, playback_rate);
        for index in 0..instance.nested.children.retiring.len() {
            let member = instance.nested.children.retiring[index];
            if self.playing_tail(member) {
                self.project_onto(instance, member, volume, playback_rate);
            }
        }
        if instance.definition.instrument.timeline_follows_output() {
            // `refresh_nested` leaves these alone for an event with its own timeline.
            let child = self
                .instances
                .get(&child)
                .expect("parent retains its child");
            instance.timeline = child.timeline_position();
            instance.played_seconds = child.played_seconds;
        }
        Ok(())
    }

    /// Whether `id` is an earlier hop of a chain, still playing its own tail.
    fn playing_tail(&self, id: AudioEventId) -> bool {
        self.instances.get(&id).is_some_and(|instance| {
            instance.music.shell
                && !matches!(instance.state, EventState::Stopping | EventState::Stopped)
        })
    }

    /// A stopping chain takes the tails of its earlier hops with it.
    pub(super) fn stop_chain_tails(&mut self, instance: &EventInstance) -> Result<(), AudioError> {
        for member in &instance.nested.children.retiring {
            if self.playing_tail(*member) {
                self.stop(*member, instance.stop_fade)?;
            }
        }
        Ok(())
    }

    /// Keep a shell's own tail following the event's live controls, as the voice
    /// loop does until the hand-over.
    fn control_tail(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<(), AudioError> {
        let (volume, playback_rate) = self.apply_automation(instance, tick.mixer)?;
        let sample = tick.beat.clock_sample();
        let ducking = instance
            .ducking_envelope(sample)
            .snapshot(sample, tick.beat.sample_rate());
        let paused = instance.paused();
        let time_stretch = self.effective_time_stretch(instance);
        let placement = instance.inherited.placement.or(instance.placement);
        let listeners = instance.effective_listeners();
        let audio = &mut *tick.audio;
        for voice in instance
            .retiring
            .iter_mut()
            .filter(|voice| !voice.monitor.read().state.is_terminal())
        {
            if voice.listeners != listeners {
                audio.set_voice_listeners(voice.id, listeners)?;
                voice.listeners = listeners;
            }
            if voice.ducking_gain != ducking.target {
                audio.set_event_ducking(voice.id, ducking)?;
                voice.ducking_gain = ducking.target;
            }
            crate::event::effects::sync_effects(voice.id, &instance.effects, audio)?;
            crate::event::routing::sync_sends(voice, &instance.sends, audio)?;
            if instance.key_off && !voice.key_off_sent {
                audio.key_off(voice.id)?;
                voice.key_off_sent = true;
            }
            crate::event::modulation::sync_modulators(voice, &instance.modulators, audio)?;
            if voice.paused != paused {
                if paused {
                    audio.pause(voice.id)?;
                } else {
                    audio.resume(voice.id)?;
                }
                voice.paused = paused;
            }
            let control = LayerControl::NONE;
            let volume = (f64::from(volume * control.gain) * f64::from(voice.layer_volume))
                .min(f64::from(f32::MAX)) as f32;
            if voice.volume != volume {
                audio.set_volume(voice.id, volume, Fade::NONE)?;
                voice.volume = volume;
            }
            let playback_rate =
                (playback_rate * control.rate * voice.layer_playback_rate).clamp(1.0 / 16.0, 4.0);
            if voice.playback_rate != playback_rate {
                audio.set_playback_rate(voice.id, playback_rate)?;
                voice.playback_rate = playback_rate;
            }
            if voice.time_stretch != time_stretch {
                audio.set_time_stretch(voice.id, time_stretch)?;
                voice.time_stretch = time_stretch;
            }
            let placement = offset_placement(placement, instance.position, voice.offset);
            if voice.placement != placement {
                if let Some(placement) = placement {
                    audio.set_placement(voice.id, placement)?;
                }
                voice.placement = placement;
            }
        }
        Ok(())
    }
}
