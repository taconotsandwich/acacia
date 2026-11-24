//! One start of a continuous sequence playing through its entries. A clip's
//! length, at the rate it starts with, fixes the sample the next entry starts
//! on. An event's length is unknown, so the entry after one starts once it ends.

use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use std::collections::BTreeMap;

use super::EventTick;
use super::voices::VoiceControls;
use crate::event::nested::ChildRequest;
use crate::{event::AudioEvents, event::EventInstance, event::EventState};
use acacia_audio_clock::ScheduledTime;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_device::event::sequence::SequenceSettings;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::voice::fade::Fade;

impl EventInstance {
    /// When the entry due next starts. Before the event's start, the timeline has
    /// not moved. After it, the timeline stops while the event is paused, so an
    /// entry is placed from where the timeline is now.
    fn entry_time(&self, start: &ScheduledTime, now: u64, rate: f64) -> ScheduledTime {
        let ahead = ((self.next_spawn - self.timeline) * rate).round().max(0.0) as u64;
        if start.dsp_sample() >= now {
            start.offset_frames(ahead)
        } else {
            ScheduledTime::from(now).offset_frames(ahead)
        }
    }

    /// Fade the entry due next in over the overlap the clip before it left, and
    /// return that clip's voice and fade out. A first entry keeps its own fade in.
    fn join_previous_entry(&mut self, settings: SequenceSettings) -> Option<(VoiceId, Fade)> {
        if self.spawned == 0 {
            return None;
        }
        let fade = Fade {
            seconds: self.nested.entry_overlap,
            ..settings.item_crossfade
        };
        self.nested.entry_fade = Some(fade);
        let voice = self.voices.last().filter(|_| fade.seconds > 0.0)?;
        Some((voice.id, fade))
    }
}

impl AudioEvents {
    pub(super) fn update_sequence(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        clips: &[String],
        events: &[String],
        settings: SequenceSettings,
    ) -> Result<(), AudioError> {
        let entries = clips.len() + events.len();
        let count = match settings.loop_count {
            0 => u32::MAX,
            passes => passes.saturating_mul(u32::try_from(entries).unwrap_or(u32::MAX)),
        };
        if instance.state == EventState::Stopping {
            self.stop_independent_children(instance)?;
        }
        let Some(controls) = self.control_voices(id, instance, tick, count)? else {
            return Ok(());
        };
        for _ in 0..64 {
            if controls.paused
                || !instance.spawn_due(count)
                || instance.nested.children.current.is_some()
            {
                break;
            }
            let entry = instance.spawned as usize % entries;
            let start = instance.scheduled_start(tick.audio, tick.beat)?;
            let rate = f64::from(tick.beat.sample_rate());
            let at = instance.entry_time(&start, tick.beat.clock_sample(), rate);
            let outgoing = instance.join_previous_entry(settings);
            let started = match clips.get(entry) {
                Some(path) => {
                    self.start_clip_entry(instance, tick, &controls, settings, path, at.clone())?
                }
                None => {
                    let event = &events[entry - clips.len()];
                    self.start_event_entry(id, instance, tick, event, at.clone())?
                }
            };
            if !started {
                break;
            }
            instance.start_at = Some(start);
            if let Some((voice, fade)) = outgoing {
                tick.audio.stop_at(voice, at, fade)?;
            }
        }
        if let Some(child) = instance.nested.children.current {
            self.project_onto(instance, child, controls.volume, controls.playback_rate);
        }
        self.finish_when_spawned(id, instance, count);
        Ok(())
    }

    /// False means the clip is still loading.
    fn start_clip_entry(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        controls: &VoiceControls,
        settings: SequenceSettings,
        path: &str,
        at: ScheduledTime,
    ) -> Result<bool, AudioError> {
        if instance.pending_clip.is_none() {
            instance.pending_clip = Some((tick.resolve_clip)(path)?);
        }
        let Some(clip) = instance.loaded_pending_clip()? else {
            return Ok(false);
        };
        self.spawn_voice_at(instance, tick, controls, &clip, false, at)?;
        instance.pending_clip = None;
        let speed = f64::from(controls.playback_rate) * f64::from(controls.time_stretch.tempo);
        let length = clip.frames as f64 / f64::from(clip.sample_rate) / speed;
        let overlap = f64::from(settings.item_crossfade.seconds).min(length / 2.0);
        let frame = 1.0 / f64::from(tick.beat.sample_rate());
        instance.next_spawn =
            instance.next_spawn.max(instance.timeline) + (length - overlap).max(frame);
        instance.nested.entry_overlap = overlap as f32;
        Ok(true)
    }

    /// False means the event is still loading.
    fn start_event_entry(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
        event: &str,
        at: ScheduledTime,
    ) -> Result<bool, AudioError> {
        let spawned = instance.spawned;
        let request = ChildRequest {
            event,
            parameters: &BTreeMap::new(),
            fade: Fade::NONE,
            at: Some(at),
        };
        if !self.reselect_child(id, instance, tick, request)? {
            return Ok(false);
        }
        instance.spawned = spawned + 1;
        instance.next_spawn = instance.next_spawn.max(instance.timeline);
        instance.nested.entry_overlap = 0.0;
        Ok(true)
    }
}
