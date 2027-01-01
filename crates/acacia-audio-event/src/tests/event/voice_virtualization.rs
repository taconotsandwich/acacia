use crate::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_clock::BeatClock;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::{AudioError, AudioVoiceId, clip::AudioClip};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_event_model::Timeline;
use acacia_audio_event_model::{
    AudioEventDefinition, EventLayer, EventTransition, Instrument, Marker, Region, StealingMode, TransitionDestination,
};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioMixerSettings, event::AudioTransitionLatePolicy,
    state::options::AudioPlayOptions,
};
use acacia_audio_mixer::{event::virtual_behavior::VirtualBehavior, event::virtual_behavior::VirtualSettings};
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::{collections::HashMap, sync::Arc};

const SETTINGS: VirtualSettings = VirtualSettings {
    behavior: VirtualBehavior::PlayFromBeginning,
    volume_threshold_db: Some(-30.0),
};

struct Harness {
    events: AudioEvents,
    audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    beat: BeatClock,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    clips: HashMap<String, Handle<AudioClip>>,
}

impl Harness {
    fn new(physical_voices: u32) -> Self {
        let config = AudioMixerSettings {
            physical_voices,
            virtual_voices: 8,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(64);
        let audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        let beat = BeatClock::new(engine.clock_handle());
        let events = AudioEvents::new(&audio, 512, 0x6163_6163_6961).unwrap();
        let mut harness = Self {
            events,
            audio,
            mixer,
            engine,
            beat,
            receiver,
            clips: HashMap::new(),
        };
        for clip in ["short", "long", "sting"] {
            harness.clip(clip);
        }
        harness
    }

    fn clip(&mut self, path: &str) {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(
            &handle,
            AudioClip::buffered(vec![0.5; 48_000].into(), 48_000, 1, 48_000, 1.0),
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
            |path| Err(AudioError::InvalidEvent(path.into())),
            |path| Err(AudioError::InvalidEvent(path.into())),
        );
    }

    fn render(&mut self, frames: usize) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
        let mut output = vec![0.0; frames * 2];
        self.engine.render(&mut output, frames, 2, 48_000);
        self.engine.advance_clock(frames as u64);
        self.engine.drain_reclaims();
    }

    fn begin(&mut self, definition: AudioEventDefinition) -> AudioEventId {
        let id = self.events.create(Arc::new(definition)).unwrap();
        self.events.start(id, Quantization::Immediate).unwrap();
        self.tick();
        self.render(16);
        self.tick();
        id
    }

    fn carried(&self, voice: AudioVoiceId) -> VirtualSettings {
        self.engine
            .active_voices
            .get(&voice)
            .expect("voice is running")
            .virtualization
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
        timeline: Timeline {
            virtualization: SETTINGS,
            ..Timeline::default()
        },
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    }
}

fn single() -> AudioEventDefinition {
    definition(Instrument::Single { clip: "short".into() })
}

fn layer(clip: &str) -> EventLayer {
    EventLayer {
        clip: clip.into(),
        volume: 1.0,
        playback_rate: 1.0,
        ..Default::default()
    }
}

fn layered() -> AudioEventDefinition {
    definition(Instrument::Layered {
        layers: vec![layer("short"), layer("long")],
    })
}

fn with_transition(mut data: AudioEventDefinition, sting: bool) -> AudioEventDefinition {
    data.timeline.markers = vec![Marker {
        name: "chorus".into(),
        position_seconds: 0.75,
    }];
    data.timeline.regions = vec![Region {
        name: "verse".into(),
        start: 0.0,
        end: 0.5,
    }];
    data.timeline.transitions = vec![EventTransition {
        name: "to-chorus".into(),
        instrument: sting.then(|| layer("sting")),
        bridge_seconds: None,
        destination: TransitionDestination::Marker {
            name: "chorus".into(),
            offset_seconds: 0.0,
        },
        source_region: Some("verse".into()),
        conditions: Vec::new(),
        automatic: false,
        quantization: Quantization::NextTick,
        fade: AudioFade::linear(0.002),
        late_policy: AudioTransitionLatePolicy::default(),
    }];
    data
}

#[test]
fn a_single_event_voice_carries_the_timeline_settings() {
    let mut h = Harness::new(4);
    let id = h.begin(single());
    let voices = &h.events.instance(id).unwrap().voices;
    assert_eq!(voices.len(), 1);
    assert_eq!(h.carried(voices[0].id), SETTINGS);
}

#[test]
fn every_layer_voice_carries_the_timeline_settings() {
    let mut h = Harness::new(4);
    let id = h.begin(layered());
    let voices = &h.events.instance(id).unwrap().voices;
    assert_eq!(voices.len(), 2);
    for voice in voices {
        assert_eq!(h.carried(voice.id), SETTINGS);
    }
}

#[test]
fn transition_destination_voices_carry_the_timeline_settings() {
    for (data, count) in [(single(), 1), (layered(), 2)] {
        let mut h = Harness::new(8);
        let id = h.begin(with_transition(data, false));
        let before: Vec<_> = h
            .events
            .instance(id)
            .unwrap()
            .voices
            .iter()
            .map(|voice| voice.id)
            .collect();
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        h.render(4_800);
        h.tick();
        let voices = &h.events.instance(id).unwrap().voices;
        assert_eq!(voices.len(), count);
        for voice in voices {
            assert!(!before.contains(&voice.id), "the destination is a new voice");
            assert_eq!(h.carried(voice.id), SETTINGS);
        }
    }
}

#[test]
fn a_transition_instrument_voice_carries_the_timeline_settings() {
    let mut h = Harness::new(8);
    let id = h.begin(with_transition(single(), true));
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    let sting = h
        .events
        .instance(id)
        .unwrap()
        .transition
        .as_ref()
        .unwrap()
        .instrument_voice
        .as_ref()
        .unwrap()
        .id;
    h.render(4_800);
    assert_eq!(h.carried(sting), SETTINGS);
}

#[test]
fn default_timeline_settings_reach_the_voice_as_continue() {
    let mut h = Harness::new(4);
    let mut data = single();
    data.timeline.virtualization = VirtualSettings::default();
    let id = h.begin(data);
    let voice = h.events.instance(id).unwrap().voices[0].id;
    assert!(h.carried(voice).is_default());
}

#[test]
fn kill_ends_the_event_when_its_only_voice_loses_its_slot() {
    let mut h = Harness::new(1);
    let mut data = single();
    data.timeline.virtualization = VirtualSettings {
        behavior: VirtualBehavior::Kill,
        volume_threshold_db: None,
    };
    let id = h.begin(data);
    let monitor = h.events.instance(id).unwrap().voices[0].monitor.clone();
    h.audio
        .play_oscillator(
            AudioOscillatorOptions::default(),
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(255),
                ..Default::default()
            },
        )
        .unwrap();
    h.render(16);
    h.tick();
    assert_eq!(monitor.read().state, AudioRenderState::Evicted);
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn a_bare_event_voice_reserves_its_modulator_table_and_one_float_per_marker() {
    let mut h = Harness::new(1);
    let mut marked = definition(Instrument::Single { clip: "short".into() });
    marked.timeline.markers = (0..3)
        .map(|index| Marker {
            name: format!("m{index}"),
            position_seconds: index as f32 * 0.1,
        })
        .collect();
    let id = h.events.create(Arc::new(marked)).unwrap();
    let instance = h.events.instance(id).unwrap();
    let table = acacia_audio_voice::voice::modulation::MAX_MODULATORS
        * size_of::<Option<acacia_audio_voice::voice::modulation::AudioModulator>>();

    assert_eq!(super::storage_bytes(instance, false).unwrap(), table as u64);
    assert_eq!(
        super::storage_bytes(instance, true).unwrap(),
        (table + 3 * size_of::<f32>()) as u64
    );
}
