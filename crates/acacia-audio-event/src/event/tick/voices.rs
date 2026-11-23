use super::EventTick;
use crate::event::layers::{LayerControl, LayerControls};
use crate::event::update::offset_placement;
use crate::{event::AudioEvents, event::EventInstance, event::EventState};
use acacia_audio_core::AudioError;
use acacia_audio_device::state::play::AudioStateInternal as _;
use acacia_audio_mixer::clock::beat_clock::BeatClockInternal;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::voice::fade::Fade;

/// The controls this tick applied to the live voices of an event. New voices
/// start from the same values.
pub(in crate::event) struct VoiceControls {
    pub volume: f32,
    pub playback_rate: f32,
    pub layers: LayerControls,
    pub ducking: acacia_audio_mixer::command::DuckingRamp,
    pub time_stretch: acacia_audio_mixer::voice::time_stretch::TimeStretchOptions,
    pub paused: bool,
    defer_transition: bool,
}

impl EventInstance {
    /// Nothing can still sound or fire: no voice, transition or timeline action.
    pub(super) fn is_idle(&self) -> bool {
        self.voices.is_empty()
            && self.retiring.is_empty()
            && self.transition.is_none()
            && self.timeline_actions.is_empty()
    }
}

impl AudioEvents {
    /// Advance the event and bring its live voices up to date. None means the
    /// event is not running or is stopping, so this tick has no more to do.
    /// `count` is how many voices the event emits in total.
    pub(super) fn control_voices(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        count: u32,
    ) -> Result<Option<VoiceControls>, AudioError> {
        if matches!(instance.state, EventState::Created | EventState::Stopped) {
            return Ok(None);
        }
        let sample = tick.beat.clock_sample();
        let rate = f64::from(tick.beat.sample_rate());
        self.update_progress(id, instance, tick.mixer, sample, rate, count);
        self.update_timeline_actions(instance, &mut tick.resolve_event, &mut tick.action_budget)?;
        instance
            .voices
            .retain(|voice| !voice.monitor.read().state.is_terminal());
        instance
            .retiring
            .retain(|voice| !voice.monitor.read().state.is_terminal());
        if instance.state == EventState::Stopping {
            self.stop_event_destination(instance)?;
            for voice in instance
                .voices
                .iter_mut()
                .chain(instance.retiring.iter_mut())
            {
                if !voice.stop_sent {
                    tick.audio.stop(voice.id, instance.stop_fade)?;
                    voice.stop_sent = true;
                }
            }
            if instance.voices.is_empty()
                && instance.retiring.is_empty()
                && instance.nested.children.is_empty()
            {
                self.finish_parent(id, instance);
            }
            return Ok(None);
        }
        if self.update_event_transition(id, instance, tick)? {
            return Ok(None);
        }
        self.evaluate_transitions(instance)?;
        let defer_transition = Self::apply_transition_cancellation(instance, tick.audio);
        let (volume, playback_rate) = self.apply_automation(instance, tick.mixer)?;
        let layers = self.layer_controls(instance);
        let ducking = instance
            .ducking_envelope(sample)
            .snapshot(sample, tick.beat.sample_rate());
        let paused = instance.paused();
        let time_stretch = self.effective_time_stretch(instance);
        let placement = instance.inherited.placement.or(instance.placement);
        let listeners = instance.effective_listeners();
        let audio = &mut *tick.audio;
        for voice in instance
            .voices
            .iter_mut()
            .chain(instance.retiring.iter_mut())
            .chain(
                instance
                    .transition
                    .iter_mut()
                    .flat_map(|request| request.source_voices_mut()),
            )
            .filter(|voice| !voice.monitor.read().state.is_terminal())
        {
            if voice.listeners != listeners {
                audio.set_voice_listeners(voice.id, listeners)?;
                voice.listeners = listeners;
            }
            let control = voice
                .layer
                .map_or(LayerControl::NONE, |layer| layers[usize::from(layer)]);
            let volume = (f64::from(volume * control.gain) * f64::from(voice.layer_volume))
                .min(f64::from(f32::MAX)) as f32;
            let playback_rate =
                (playback_rate * control.rate * voice.layer_playback_rate).clamp(1.0 / 16.0, 4.0);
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
            if voice.volume != volume {
                audio.set_volume(voice.id, volume, Fade::NONE)?;
                voice.volume = volume;
            }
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
        Ok(Some(VoiceControls {
            volume,
            playback_rate,
            layers,
            ducking,
            time_stretch,
            paused,
            defer_transition,
        }))
    }

    pub(super) fn prepare_voice_transition(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        controls: &VoiceControls,
    ) -> Result<(), AudioError> {
        if controls.defer_transition {
            return Ok(());
        }
        self.prepare_transition(
            instance,
            tick.audio,
            tick.mixer,
            tick.beat,
            &mut tick.resolve_clip,
            controls,
        )
    }
}
