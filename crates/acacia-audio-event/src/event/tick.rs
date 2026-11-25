//! One update of one event instance. Each instrument owns its tick in a file
//! of its own and the dispatch below only delegates, so a new instrument adds
//! one file and one arm.

use std::sync::Arc;

use acacia_loader::Handle;

use super::{AudioEvents, EventInstance};
use acacia_audio_clock::BeatClock;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::{AudioClip, AudioError};
use acacia_audio_device::{AudioEventDefinition, Instrument, event::sequence::SequenceMode};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::event::snapshot::SnapshotData;

mod dialogue;
mod layered;
mod multi;
mod music_switch;
mod playlist;
mod programmer;
mod scatterer;
mod sequence;
mod single;
mod spawn;
mod switch;
mod voices;

pub(super) use voices::VoiceControls;

/// What every instrument may need during one `AudioEvents::update`.
pub(super) struct EventTick<'a> {
    pub audio: &'a mut AudioState,
    pub mixer: &'a mut AudioMixer,
    pub beat: &'a mut BeatClock,
    pub resolve_clip: &'a mut dyn FnMut(&str) -> Result<Handle<AudioClip>, AudioError>,
    pub resolve_event: &'a mut dyn FnMut(&str) -> Result<Handle<AudioEventDefinition>, AudioError>,
    pub resolve_snapshot: &'a mut dyn FnMut(&str) -> Result<Handle<SnapshotData>, AudioError>,
    pub action_budget: usize,
}

impl AudioEvents {
    pub(super) fn tick_instance(
        &mut self,
        id: AudioEventId,
        instance: &mut EventInstance,
        tick: &mut EventTick<'_>,
    ) -> Result<(), AudioError> {
        self.update_triggers(instance, tick);
        let definition = Arc::clone(&instance.definition);
        match &definition.instrument {
            Instrument::Command { command } => {
                self.update_command_instrument(id, instance, tick, command)
            }
            Instrument::Snapshot {
                snapshot,
                duration_seconds,
            } => self.update_snapshot_instrument(id, instance, tick, snapshot, *duration_seconds),
            Instrument::Nested {
                event, parameters, ..
            } => self.update_nested(id, instance, tick, event, parameters),
            Instrument::Layered { layers } => self.update_layered(id, instance, tick, layers),
            Instrument::Single { clip } => self.update_single(id, instance, tick, clip),
            Instrument::Multi {
                clips,
                events,
                sequence: Some(settings),
                ..
            } if settings.mode == SequenceMode::Continuous => {
                self.update_sequence(id, instance, tick, clips, events, *settings)
            }
            Instrument::Multi {
                clips,
                selection,
                events,
                ..
            } => self.update_multi(id, instance, tick, clips, *selection, events),
            Instrument::Scatterer {
                clips,
                interval_seconds,
                spread,
                count,
            } => self.update_scatterer(
                id,
                instance,
                tick,
                clips,
                *interval_seconds,
                *spread,
                *count,
            ),
            Instrument::Programmer { .. } => self.update_programmer(id, instance, tick),
            Instrument::Switch(switch) => self.update_switch(id, instance, tick, switch),
            Instrument::Playlist(playlist) => self.update_playlist(id, instance, tick, playlist),
            Instrument::MusicSwitch(music_switch) => {
                self.update_music_switch(id, instance, tick, music_switch)
            }
            Instrument::Dialogue(dialogue) => self.update_dialogue(id, instance, tick, dialogue),
        }
    }
}
