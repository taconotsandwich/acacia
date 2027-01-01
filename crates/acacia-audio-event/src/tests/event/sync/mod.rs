use crate::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioOwnerId;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_clock::BeatClock;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::{AudioError, clip::AudioClip};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_event_model::Timeline;
use acacia_audio_event_model::{AudioEvent, AudioEventDefinition, Instrument, StealingMode};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioMixerSettings, event::automation::Automation,
    event::automation::AutomationTarget, event::snapshot::AudioSnapshot,
};
use acacia_audio_mixer::{
    event::parameter::AudioEventParameterFlags, event::parameter::AudioEventParameterInfo,
    event::parameter::ParameterKind,
};
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::{collections::HashMap, sync::Arc};

mod bus_bindings;
mod bus_meters;
mod curve_shapes;
mod owners;
mod snapshot_blend;
mod state_groups;

/// Drives one `AudioEvents` through a real mixer, the way a game frame does.
struct Harness {
    events: AudioEvents,
    audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    beat: BeatClock,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    clips: HashMap<String, Handle<AudioClip>>,
    definitions: HashMap<String, Handle<AudioEvent>>,
    snapshots: HashMap<String, Handle<AudioSnapshot>>,
}

impl Harness {
    fn new() -> Self {
        let config = AudioMixerSettings::default();
        let (sender, receiver) = crossbeam_channel::bounded(256);
        let audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        let beat = BeatClock::new(engine.clock_handle());
        let events = AudioEvents::new(&audio, 64, 0x6163_6163_6961).unwrap();
        let mut harness = Self {
            events,
            audio,
            mixer,
            engine,
            beat,
            receiver,
            clips: HashMap::new(),
            definitions: HashMap::new(),
            snapshots: HashMap::new(),
        };
        harness.clip("tone", 480_000);
        harness
    }

    fn clip(&mut self, path: &str, frames: usize) {
        self.clips.insert(path.into(), constant_clip(frames));
    }

    /// One game frame: game syncs, then the event update.
    fn tick(&mut self) {
        self.events.update_game_syncs(&self.audio, &mut self.mixer, |path| {
            self.snapshots
                .get(path)
                .cloned()
                .ok_or_else(|| AudioError::InvalidEvent(path.into()))
        });
        self.events.update(
            &mut self.audio,
            &mut self.mixer,
            &mut self.beat,
            |path| {
                self.clips
                    .get(path)
                    .cloned()
                    .ok_or_else(|| AudioError::InvalidEvent(path.into()))
            },
            |path| {
                self.definitions
                    .get(path)
                    .cloned()
                    .ok_or_else(|| AudioError::InvalidEvent(path.into()))
            },
            |path| {
                self.snapshots
                    .get(path)
                    .cloned()
                    .ok_or_else(|| AudioError::InvalidEvent(path.into()))
            },
        );
        self.mixer.update_snapshots().unwrap();
    }

    fn drain(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }

    fn render(&mut self, frames: usize) -> Vec<f32> {
        self.drain();
        let mut output = vec![0.0; frames * 2];
        self.engine.render(&mut output, frames, 2, 48_000);
        self.engine.advance_clock(frames as u64);
        self.engine.drain_reclaims();
        output
    }

    /// Starts a looping-free instance of `definition` bound to `owner`.
    fn start(&mut self, definition: &Arc<AudioEventDefinition>, owner: AudioOwnerId) -> AudioEventId {
        let id = self.events.create(Arc::clone(definition)).unwrap();
        self.events.set_audio_owner(id, owner).unwrap();
        self.events.start(id, Quantization::Immediate).unwrap();
        id
    }
}

fn constant_audio(frames: usize) -> AudioClip {
    AudioClip::buffered(
        vec![0.5; frames].into(),
        48_000,
        1,
        frames as u64,
        frames as f64 / 48_000.0,
    )
}

fn constant_clip(frames: usize) -> Handle<AudioClip> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, constant_audio(frames));
    handle
}

fn continuous(name: &str, flags: AudioEventParameterFlags, default: f32) -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: name.into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default,
        },
        flags,
    }
}

fn event(instrument: Instrument) -> AudioEventDefinition {
    AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "sync".into(),
        bus: "Master".into(),
        priority: acacia_audio_core::AudioPriority::new(128),
        max_instances: 8,
        stealing: StealingMode::Oldest,
        instrument,
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    }
}

/// A tone whose volume follows `gain`, a parameter with `flags`.
fn gain_event(flags: AudioEventParameterFlags) -> Arc<AudioEventDefinition> {
    let mut definition = event(Instrument::Single { clip: "tone".into() });
    definition.parameters = vec![continuous("gain", flags, 1.0)];
    definition.automation =
        vec![Automation::new("gain", AutomationTarget::Volume, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap()];
    Arc::new(definition)
}

fn close(left: f32, right: f32) -> bool {
    (left - right).abs() < 1e-5
}
