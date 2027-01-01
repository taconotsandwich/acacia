use acacia_audio_clock::{AudioFade, BeatClock};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioError, clip::AudioClip};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_event::AudioEvents;
use acacia_audio_event_model::{AudioEvent, AudioEventDefinition, Instrument, StealingMode, Timeline};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, event::snapshot::AudioSnapshot};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::collections::HashMap;

#[path = "runtime/commands.rs"]
mod commands;
#[path = "runtime/ffi_notices.rs"]
mod ffi_notices;
#[path = "runtime/nested.rs"]
mod nested;
#[path = "runtime/nested_parameters.rs"]
mod nested_parameters;
#[path = "runtime/nested_routing.rs"]
mod nested_routing;
#[path = "runtime/registered_effects.rs"]
mod registered_effects;
#[path = "runtime/timeline_actions.rs"]
mod timeline_actions;

struct Harness {
    events: AudioEvents,
    queue: acacia_events::EngineEventQueue,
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
    fn new(queue_capacity: usize) -> Self {
        Self::with_config(AudioMixerSettings::default(), queue_capacity)
    }
    fn with_config(config: AudioMixerSettings, queue_capacity: usize) -> Self {
        let (sender, receiver) = crossbeam_channel::bounded(queue_capacity);
        let audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        let beat = BeatClock::new(engine.clock_handle());
        let events = AudioEvents::new(&audio, 512, 0x6163_6163_6961).unwrap();
        Self {
            events,
            queue: acacia_events::EngineEventQueue::new(),
            audio,
            mixer,
            engine,
            beat,
            receiver,
            clips: HashMap::new(),
            definitions: HashMap::new(),
            snapshots: HashMap::new(),
        }
    }
    fn clip(&mut self, path: &str, frames: usize) {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(
            &handle,
            AudioClip::buffered(
                vec![0.5; frames].into(),
                48_000,
                1,
                frames as u64,
                frames as f64 / 48_000.0,
            ),
        );
        self.clips.insert(path.into(), handle);
    }
    fn tick(&mut self) {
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
        self.flush_notices_to_queue();
    }
    fn flush_notices_to_queue(&mut self) {
        let rate = self.beat.sample_rate();
        let notices: Vec<_> = self.events.drain_notices().collect();
        for notice in notices {
            self.events
                .publish_notice_to_engine_queue(&mut self.queue, &notice, rate);
        }
    }
    fn render(&mut self, frames: usize) -> Vec<f32> {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
        let mut output = vec![0.0; frames * 2];
        self.engine.render(&mut output, frames, 2, 48_000);
        self.engine.advance_clock(frames as u64);
        self.engine.drain_reclaims();
        output
    }
}

fn definition(instrument: Instrument) -> AudioEventDefinition {
    AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "test".into(),
        bus: "Master".into(),
        priority: acacia_audio_core::AudioPriority::new(128),
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument,
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    }
}
