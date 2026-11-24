//! Named triggers. A post remembers the stinger the playing music answers with,
//! and the event's next tick finds its sample and starts it. The stinger plays
//! beside the music, not under it, so neither one ends the other.

use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_device::event::instrument::InstrumentInternal as _;
use std::collections::BTreeMap;

use acacia_loader::{Handle, HandleState};

use super::boundary::music_boundary;
use crate::event::tick::EventTick;
use crate::{event::AudioEvents, event::EventInstance, event::EventState};
use acacia_audio_clock::{Quantization, ScheduledTime};
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::vector::DspVec;
use acacia_audio_device::{
    AudioEventDefinition, Instrument, event::stinger::MusicSync, event::stinger::Stinger,
};
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::voice::fade::Fade;

/// What a trigger posted on an event has done so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TriggerStatus {
    /// A post is waiting for its stinger to load or for the music to resume.
    pub pending: bool,
    /// The sample the stinger last started on.
    pub last_start_sample: Option<u64>,
    /// Why the last post could not start its stinger.
    pub error: Option<String>,
}

/// The triggers posted on one event. Last starts live here, on the event the
/// game holds, so a segment replacing another does not forget them.
#[derive(Default)]
pub(in crate::event) struct TriggerState {
    entries: DspVec<TriggerEntry>,
}

struct TriggerEntry {
    trigger: String,
    post: Option<StingerPost>,
    last_start: Option<u64>,
    /// The stinger last started, to stop if the music stops before it begins.
    started: Option<AudioEventId>,
    error: Option<String>,
}

struct StingerPost {
    stinger: Stinger,
    handle: Option<Handle<AudioEventDefinition>>,
}

fn unknown_event() -> AudioError {
    AudioError::InvalidEvent("unknown or released event".into())
}

/// The stinger for `trigger` in one definition's tables.
fn stinger_in<'a>(definition: &'a AudioEventDefinition, trigger: &str) -> Option<&'a Stinger> {
    let instrument = match &definition.instrument {
        Instrument::Playlist(playlist) => Some(&playlist.stingers),
        Instrument::MusicSwitch(container) => Some(&container.stingers),
        _ => None,
    };
    instrument
        .into_iter()
        .chain(std::iter::once(&definition.timeline.stingers))
        .flat_map(|table| &table.entries)
        .find(|stinger| stinger.trigger == trigger)
}

impl AudioEvents {
    /// Ask the music `id` plays for the stinger of `trigger`. A table on the
    /// segment playing goes before the tables of the events above it. Refused
    /// when the event is not playing or no table in it has the trigger; what
    /// happens after that is in `trigger_status`.
    pub fn post_trigger(&mut self, id: AudioEventId, trigger: &str) -> Result<(), AudioError> {
        let instance = self
            .instance(id)
            .filter(|instance| !instance.released)
            .ok_or_else(unknown_event)?;
        if !matches!(instance.state, EventState::Playing | EventState::Sustaining) {
            return Err(AudioError::InvalidEvent(format!(
                "trigger '{trigger}': the event is not playing"
            )));
        }
        let stinger = self
            .stinger_for(instance, trigger)
            .cloned()
            .ok_or_else(|| {
                AudioError::InvalidEvent(format!("no stinger for trigger '{trigger}'"))
            })?;
        let post = StingerPost {
            stinger,
            handle: None,
        };
        let entries = &mut self
            .instances
            .get_mut(&id)
            .expect("checked above")
            .music
            .triggers
            .entries;
        if let Some(entry) = entries.iter_mut().find(|entry| entry.trigger == trigger) {
            entry.post.get_or_insert(post);
            entry.error = None;
            return Ok(());
        }
        let growth = entries.prepare_growth(1, &self.memory)?;
        entries.commit_growth(growth);
        entries.push_reserved(TriggerEntry {
            trigger: trigger.to_owned(),
            post: Some(post),
            last_start: None,
            started: None,
            error: None,
        });
        Ok(())
    }

    /// What `trigger` has done on `id` since the event started. A trigger never
    /// posted reads as the default.
    pub fn trigger_status(
        &self,
        id: AudioEventId,
        trigger: &str,
    ) -> Result<TriggerStatus, AudioError> {
        let instance = self
            .instance(id)
            .filter(|instance| !instance.released)
            .ok_or_else(unknown_event)?;
        Ok(instance
            .music
            .triggers
            .entries
            .iter()
            .find(|entry| entry.trigger == trigger)
            .map_or_else(TriggerStatus::default, |entry| TriggerStatus {
                pending: entry.post.is_some(),
                last_start_sample: entry.last_start,
                error: entry.error.clone(),
            }))
    }

    /// Start what the event's posts ask for. A failure belongs to its trigger,
    /// and the music goes on.
    pub(in crate::event) fn update_triggers(
        &mut self,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) {
        if instance.music.triggers.entries.is_empty() {
            return;
        }
        let mut triggers = std::mem::take(&mut instance.music.triggers);
        if instance.state == EventState::Stopping {
            self.drop_waiting_stingers(&mut triggers, tick.beat.clock_sample());
        } else if matches!(instance.state, EventState::Playing | EventState::Sustaining)
            && !instance.paused()
        {
            for entry in triggers.entries.iter_mut() {
                if entry.post.is_none() {
                    continue;
                }
                if let Err(error) = self.start_stinger(instance, tick, entry) {
                    entry.error = Some(error.to_string());
                    entry.post = None;
                }
            }
        }
        instance.music.triggers = triggers;
    }

    fn start_stinger(
        &mut self,
        instance: &EventInstance,
        tick: &mut EventTick<'_>,
        entry: &mut TriggerEntry,
    ) -> Result<(), AudioError> {
        let post = entry.post.as_mut().expect("a waiting trigger has its post");
        if post.handle.is_none() {
            post.handle = Some((tick.resolve_event)(&post.stinger.event)?);
        }
        let handle = post.handle.as_ref().expect("resolved stinger");
        if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
            return Err(AudioError::InvalidEvent(handle.error().map_or_else(
                || format!("stinger event '{}' is missing", post.stinger.event),
                |error| error.to_string(),
            )));
        }
        let Some(definition) = handle.get() else {
            return Ok(());
        };
        let Some(at) = self.stinger_boundary(instance, &post.stinger.sync, tick)? else {
            return Ok(());
        };
        let sample = at.dsp_sample();
        let quiet =
            f64::from(post.stinger.dont_repeat_seconds) * f64::from(tick.beat.sample_rate());
        let repeats = entry.last_start.is_some_and(|last| {
            sample == last || sample < last.saturating_add(quiet.round() as u64)
        });
        if !repeats {
            let child = self.start_referenced(
                instance,
                definition,
                &post.stinger.event,
                &BTreeMap::new(),
                Some(at),
            )?;
            self.instances
                .get_mut(&child)
                .expect("started stinger")
                .auto_release = true;
            entry.last_start = Some(sample);
            entry.started = Some(child);
        }
        entry.post = None;
        Ok(())
    }

    /// The sample `sync` falls on in the segment playing. None means not yet: a
    /// container between segments has nothing to wait for until the next one.
    fn stinger_boundary(
        &self,
        instance: &EventInstance,
        sync: &MusicSync,
        tick: &mut EventTick<'_>,
    ) -> Result<Option<ScheduledTime>, AudioError> {
        let segment = self.playing_segment(instance);
        let instrument = &segment.definition.instrument;
        if matches!(sync, MusicSync::NextCue { .. } | MusicSync::ExitCue)
            && !instrument.has_clip_timeline()
        {
            if instrument.owns_voices() {
                return Err(AudioError::InvalidEvent(
                    "a stinger on a cue needs a segment with a clip timeline".into(),
                ));
            }
            return Ok(None);
        }
        music_boundary(
            segment,
            sync,
            Quantization::Immediate,
            tick.audio,
            tick.beat,
        )
    }

    /// A stopped event's posts go with it, and so does a stinger still waiting
    /// for its sample. One already sounding plays out.
    fn drop_waiting_stingers(&mut self, triggers: &mut TriggerState, clock: u64) {
        for entry in triggers.entries.iter_mut() {
            entry.post = None;
            let Some(child) = entry.started.take() else {
                continue;
            };
            let waiting = entry.last_start.is_some_and(|start| start > clock);
            if waiting
                && self.instances.contains_key(&child)
                && let Err(error) = self.stop(child, Fade::NONE)
            {
                entry.error = Some(error.to_string());
            }
        }
    }

    /// The stinger for `trigger`, deepest table first.
    fn stinger_for<'a>(
        &'a self,
        instance: &'a EventInstance,
        trigger: &str,
    ) -> Option<&'a Stinger> {
        let mut found = stinger_in(&instance.definition, trigger);
        let mut segment = instance;
        while let Some(child) = self.playing_child(segment) {
            found = stinger_in(&child.definition, trigger).or(found);
            segment = child;
        }
        found
    }

    pub(super) fn playing_segment<'a>(&'a self, instance: &'a EventInstance) -> &'a EventInstance {
        let mut segment = instance;
        while let Some(child) = self.playing_child(segment) {
            segment = child;
        }
        segment
    }

    /// The child that is sounding. A destination held for its boundary is not
    /// yet: its source is still the music.
    fn playing_child(&self, instance: &EventInstance) -> Option<&EventInstance> {
        let child = instance.nested.children.current?;
        self.instances.get(&child).filter(|child| !child.music.held)
    }
}
