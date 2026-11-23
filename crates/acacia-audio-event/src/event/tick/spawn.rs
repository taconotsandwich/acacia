use acacia_audio_device::state::play::AudioStateInternal as _;
use acacia_audio_mixer::clock::deadline::ScheduledTimeInternal;
use std::sync::Arc;

use acacia_loader::HandleState;

use super::EventTick;
use super::voices::VoiceControls;
use crate::event::instance::EventVoice;
use crate::event::voice_options::EventVoiceOptions;
use crate::{event::AudioEvents, event::EventInstance};
use acacia_audio_core::{AudioClip, AudioError};
use acacia_audio_mixer::event::AudioEventId;

impl EventInstance {
    /// Whether the event still owes a voice and its time has come.
    pub(super) fn spawn_due(&self, count: u32) -> bool {
        self.spawned < count
            && !(self.key_off && self.spawned > 0)
            && !(self.start_at.is_some() && self.next_spawn > self.timeline + 0.05)
    }

    /// The pending clip once it has loaded. None means it is still loading.
    pub(super) fn loaded_pending_clip(&self) -> Result<Option<Arc<AudioClip>>, AudioError> {
        let handle = self.pending_clip.as_ref().expect("resolved clip handle");
        if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
            return Err(AudioError::InvalidEvent(handle.error().map_or_else(
                || "event clip is missing".into(),
                |error| error.to_string(),
            )));
        }
        Ok(handle.get())
    }
}

impl AudioEvents {
    /// Controls for a tick that may start clip voices. None means no voice can
    /// start now: the event is stopped, stopping or paused.
    pub(super) fn prepare_spawn(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        count: u32,
    ) -> Result<Option<VoiceControls>, AudioError> {
        let Some(controls) = self.control_voices(id, instance, tick, count)? else {
            return Ok(None);
        };
        if !instance.voices.is_empty() {
            instance.seek = None;
        }
        self.prepare_voice_transition(instance, tick, &controls)?;
        Ok((!controls.paused).then_some(controls))
    }

    /// The tick of an instrument that plays one clip. `next_clip` runs only when
    /// the voice is due and returns None while its clip is unavailable.
    pub(super) fn update_one_voice(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        next_clip: impl FnOnce(
            &mut Self,
            &mut EventInstance,
            &mut EventTick<'_>,
        ) -> Result<Option<Arc<AudioClip>>, AudioError>,
    ) -> Result<(), AudioError> {
        let Some(controls) = self.prepare_spawn(id, instance, tick, 1)? else {
            return Ok(());
        };
        if instance.spawn_due(1)
            && let Some(clip) = next_clip(self, instance, tick)?
        {
            self.spawn_voice(instance, tick, &controls, &clip, true)?;
        }
        self.finish_when_spawned(id, instance, 1);
        Ok(())
    }

    /// Start one voice of `clip` at the instance's next spawn time.
    pub(super) fn spawn_voice(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        controls: &VoiceControls,
        clip: &AudioClip,
        markers: bool,
    ) -> Result<(), AudioError> {
        let start = instance.scheduled_start(tick.audio, tick.beat)?;
        let rate = f64::from(tick.beat.sample_rate());
        let at = start.offset_frames((instance.next_spawn * rate) as u64);
        self.spawn_voice_at(instance, tick, controls, clip, markers, at)?;
        instance.start_at = Some(start);
        Ok(())
    }

    /// Start one voice of `clip` at `at`.
    pub(super) fn spawn_voice_at(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        controls: &VoiceControls,
        clip: &AudioClip,
        markers: bool,
        at: acacia_audio_mixer::clock::ScheduledTime,
    ) -> Result<(), AudioError> {
        let bus = tick
            .mixer
            .find_bus(instance.bus())
            .ok_or_else(|| AudioError::InvalidBus(instance.bus().to_owned()))?;
        let storage = instance.voices.prepare_growth(1, &self.memory)?;
        let options = EventVoiceOptions {
            time_stretch: controls.time_stretch,
            bus,
            volume: controls.volume,
            playback_rate: controls.playback_rate,
            seconds: instance.seek.unwrap_or(0.0),
            at,
            fade: instance.entry_fade(),
        }
        .build(
            instance,
            clip,
            None,
            instance.pending_offset,
            markers,
            &self.memory,
        )?;
        let voice =
            tick.audio
                .play_event_voice(clip, &options, instance.key_off, controls.ducking)?;
        instance.voices.commit_growth(storage);
        instance.voices.push_reserved(EventVoice {
            listeners: options.listeners,
            time_stretch: options.time_stretch,
            ducking_gain: controls.ducking.target,
            layer_volume: 1.0,
            layer_playback_rate: 1.0,
            layer: None,
            sends: instance.sends,
            modulators: instance.modulators,
            id: voice,
            monitor: tick
                .audio
                .voice_monitor(voice)
                .expect("accepted voice has a monitor"),
            volume: controls.volume,
            playback_rate: controls.playback_rate,
            paused: false,
            stop_sent: false,
            key_off_sent: instance.key_off,
            dropped_markers: 0,
            placement: options.placement,
            offset: instance.pending_offset,
        });
        instance.nested.entry_fade = None;
        instance.requested_start = None;
        instance.seek = None;
        instance.spawned += 1;
        Ok(())
    }

    pub(super) fn finish_when_spawned(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        count: u32,
    ) {
        if (instance.spawned >= count || instance.key_off)
            && instance.is_idle()
            && instance.nested.children.is_empty()
            && instance.nested.selection.wanted.is_none()
        {
            self.finish_parent(id, instance);
        }
    }
}
