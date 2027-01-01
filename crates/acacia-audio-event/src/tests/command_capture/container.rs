//! Containers run on `AudioEvents` on the main thread. A replay holds only the
//! voice commands they sent, and `Run::render` checks that applying those
//! commands and rendering them does not allocate.

use crate::{AudioEvents, EventState};
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioError;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::AudioState;
use acacia_audio_device::command_capture::{AudioCommandCaptureLog, AudioCommandReplay};
use acacia_audio_effects::CurveShape;
use acacia_audio_event_model::AudioEvent;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::SelectionMode;
use acacia_audio_event_model::StealingMode;
use acacia_audio_event_model::layer_crossfade::LayerCrossfade;
use acacia_audio_event_model::schema::SequenceMode;
use acacia_audio_event_model::schema::SequenceSettings;
use acacia_audio_event_model::schema::SwitchCase;
use acacia_audio_event_model::schema::SwitchContainer;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_mixer::{
    event::parameter::AudioEventParameterFlags, event::parameter::AudioEventParameterInfo,
    event::parameter::ParameterKind,
};
use acacia_core::AssetId;
use acacia_loader::Handle;
use std::collections::HashMap;
use std::sync::Arc;

struct Run {
    audio: AudioState,
    rx: crossbeam_channel::Receiver<AudioCommand>,
    mixer: MixerEngine,
    samples: Vec<f32>,
}

impl Run {
    fn configured(config: AudioMixerSettings) -> Self {
        let (tx, rx) = crossbeam_channel::bounded(128);
        let audio = AudioState::new(tx, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        mixer.clock = audio.clock_handle();
        Self {
            audio,
            rx,
            mixer,
            samples: Vec::new(),
        }
    }

    fn render(&mut self, frames: usize) {
        for command in self.rx.try_iter() {
            let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                self.mixer.apply_command(command).unwrap();
            });
            assert_eq!(operations.allocations, 0);
            assert_eq!(operations.deallocations, 0);
        }
        let mut samples = vec![0.0; frames * 2];
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            self.mixer.render(&mut samples, frames, 2, 48000);
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        self.mixer.clock.advance(frames as u64);
        self.mixer.drain_reclaims();
        self.samples.extend(samples);
    }
}

fn replay(log: AudioCommandCaptureLog, chunks: &[usize]) -> Vec<f32> {
    let serialized = serde_json::to_vec(&log).unwrap();
    let restored = serde_json::from_slice(&serialized).unwrap();
    let mut replay = AudioCommandReplay::new(restored, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut samples = Vec::new();
    let mut index = 0;
    while !replay.is_finished() {
        let mut output = vec![99.0; chunks[index % chunks.len()] * usize::from(replay.channels())];
        let frames = replay.render(&mut output).unwrap();
        assert!(frames > 0 || replay.is_finished());
        let used = frames * usize::from(replay.channels());
        assert!(output[used..].iter().all(|sample| *sample == 0.0));
        samples.extend_from_slice(&output[..used]);
        index += 1;
    }
    assert_eq!(replay.position_frames(), replay.total_frames());
    assert_eq!(replay.sample_rate(), 48000);
    samples
}

struct Session {
    run: Run,
    mixer: AudioMixer,
    beat: BeatClock,
    events: AudioEvents,
    clips: HashMap<String, Handle<AudioClip>>,
    definitions: HashMap<String, Handle<AudioEvent>>,
}

impl Session {
    fn new() -> Self {
        let config = AudioMixerSettings {
            buffer_size: 64,
            physical_voices: 16,
            virtual_voices: 16,
            ..Default::default()
        };
        let run = Run::configured(config.clone());
        let mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
        let beat = BeatClock::new(run.mixer.clock_handle());
        let events = AudioEvents::new(&run.audio, 32, 7).unwrap();
        Self {
            run,
            mixer,
            beat,
            events,
            clips: HashMap::new(),
            definitions: HashMap::new(),
        }
    }

    fn clip(&mut self, path: &str, frames: usize, amplitude: f32) {
        let clip = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&clip);
        acacia_loader::engine::handle_set_loaded(
            &clip,
            AudioClip::buffered(
                vec![amplitude; frames].into(),
                48_000,
                1,
                frames as u64,
                frames as f64 / 48_000.0,
            ),
        );
        self.clips.insert(path.into(), clip);
    }

    fn leaf(&mut self, path: &str, amplitude: f32) {
        self.clip(path, 48_000, amplitude);
        self.asset(path, event(Instrument::Single { clip: path.into() }));
    }

    fn asset(&mut self, path: &str, definition: AudioEventDefinition) {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(definition));
        self.definitions.insert(path.into(), handle);
    }

    fn tick(&mut self) {
        let Self {
            run,
            mixer,
            beat,
            events,
            clips,
            definitions,
        } = self;
        events.update(
            &mut run.audio,
            mixer,
            beat,
            |path| {
                clips
                    .get(path)
                    .cloned()
                    .ok_or_else(|| AudioError::InvalidEvent(path.into()))
            },
            |path| {
                definitions
                    .get(path)
                    .cloned()
                    .ok_or_else(|| AudioError::InvalidEvent(path.into()))
            },
            |path| Err(AudioError::InvalidEvent(path.into())),
        );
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
        name: "container".into(),
        bus: "Master".into(),
        priority: acacia_audio_core::AudioPriority::new(128),
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument,
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Default::default(),
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    }
}

#[test]
fn replay_of_a_switch_reselect_matches_the_live_render() {
    let mut session = Session::new();
    session.leaf("grass", 0.5);
    session.leaf("stone", 0.25);
    let mut definition = event(Instrument::Switch(SwitchContainer {
        parameter: "surface".into(),
        cases: vec![
            SwitchCase {
                label: "grass".into(),
                event: "grass".into(),
            },
            SwitchCase {
                label: "stone".into(),
                event: "stone".into(),
            },
        ],
        default_event: None,
        crossfade: AudioFade::linear(0.05),
        child: Default::default(),
    }));
    definition.parameters = vec![AudioEventParameterInfo {
        name: "surface".into(),
        kind: ParameterKind::Labeled {
            labels: vec!["grass".into(), "stone".into()],
            default: 0,
        },
        flags: AudioEventParameterFlags::empty(),
    }];
    let capture = session.run.audio.capture_commands(Default::default()).unwrap();
    let root = session.events.create(Arc::new(definition)).unwrap();
    session.events.start(root, Quantization::Immediate).unwrap();
    session.tick();
    session.run.render(128);
    session.events.set_parameter_label(root, "surface", "stone").unwrap();
    for _ in 0..50 {
        session.tick();
        session.run.render(64);
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let expected = std::mem::take(&mut session.run.samples);
    let settled = 0.25 * std::f32::consts::FRAC_1_SQRT_2;
    assert!((expected[expected.len() - 2] - settled).abs() < 1e-5);
    assert_eq!(replay(log.clone(), &[1, 17, 200]), expected);
    assert_eq!(replay(log, &[1024]), expected);
}

#[test]
fn replay_of_a_nested_blend_matches_the_live_render() {
    let mut session = Session::new();
    session.leaf("low", 0.25);
    session.leaf("high", 0.125);
    session.asset(
        "blend",
        event(Instrument::Layered {
            layers: vec![
                EventLayer {
                    event: Some("low".into()),
                    ..Default::default()
                },
                EventLayer {
                    clip: "high".into(),
                    ..Default::default()
                },
            ],
        }),
    );
    let capture = session.run.audio.capture_commands(Default::default()).unwrap();
    let root = session
        .events
        .create(Arc::new(event(Instrument::Multi {
            clips: Vec::new(),
            selection: SelectionMode::Random,
            events: vec!["blend".into()],
            sequence: None,
        })))
        .unwrap();
    session.events.start(root, Quantization::Immediate).unwrap();
    for _ in 0..8 {
        session.tick();
        session.run.render(64);
    }
    session.events.stop(root, AudioFade::linear(0.01)).unwrap();
    for _ in 0..16 {
        session.tick();
        session.run.render(64);
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let expected = std::mem::take(&mut session.run.samples);
    let blend = 0.375 * std::f32::consts::FRAC_1_SQRT_2;
    assert!((expected[0] - blend).abs() < 1e-5);
    assert_eq!(expected[expected.len() - 2], 0.0);
    assert_eq!(replay(log.clone(), &[1, 17, 200]), expected);
    assert_eq!(replay(log, &[1024]), expected);
}

/// Entries start and fade out on samples the main thread chose ahead of time, so
/// a replay in any block size lands on the same samples.
#[test]
fn replay_of_a_crossfaded_sequence_matches_the_live_render() {
    let mut session = Session::new();
    session.clip("first", 4_800, 0.5);
    session.clip("second", 4_800, 0.25);
    let capture = session.run.audio.capture_commands(Default::default()).unwrap();
    let root = session
        .events
        .create(Arc::new(event(Instrument::Multi {
            clips: vec!["first".into(), "second".into()],
            selection: SelectionMode::Sequential,
            events: Vec::new(),
            sequence: Some(SequenceSettings {
                mode: SequenceMode::Continuous,
                loop_count: 2,
                item_crossfade: AudioFade::linear(0.025),
            }),
        })))
        .unwrap();
    session.events.start(root, Quantization::Immediate).unwrap();
    for _ in 0..256 {
        session.tick();
        session.run.render(64);
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(session.events.state(root), EventState::Stopped);
    let expected = std::mem::take(&mut session.run.samples);
    assert!((expected[0] - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
    // 4,800 frames less the 1,200 frame overlap per item, then the last clip's end.
    assert!(expected[2 * (3 * 3_600 + 4_800 - 1)] != 0.0);
    assert_eq!(expected[2 * (3 * 3_600 + 4_800)], 0.0);
    assert_eq!(replay(log.clone(), &[1, 17, 200]), expected);
    assert_eq!(replay(log, &[1024]), expected);
}

/// A sweep reaches the voices as volume commands, so a replay in any block size
/// applies them on the samples the live render did.
#[test]
fn replay_of_a_parameter_sweep_over_a_blend_matches_the_live_render() {
    let mut session = Session::new();
    session.clip("first", 48_000, 0.5);
    session.clip("second", 48_000, 0.25);
    let range = |fade_in, fade_out| LayerCrossfade {
        parameter: "mix".into(),
        start: 0.0,
        end: 1.0,
        fade_in,
        fade_out,
        shape: CurveShape::Linear,
    };
    let mut blend = event(Instrument::Layered {
        layers: vec![
            EventLayer {
                clip: "first".into(),
                crossfade: Some(range(0.0, 0.5)),
                ..Default::default()
            },
            EventLayer {
                clip: "second".into(),
                crossfade: Some(range(0.5, 0.0)),
                ..Default::default()
            },
        ],
    });
    blend.parameters = vec![AudioEventParameterInfo {
        name: "mix".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.0,
        },
        flags: AudioEventParameterFlags::empty(),
    }];
    let capture = session.run.audio.capture_commands(Default::default()).unwrap();
    let root = session.events.create(Arc::new(blend)).unwrap();
    session.events.start(root, Quantization::Immediate).unwrap();
    for step in 0..=8 {
        session.events.set_parameter(root, "mix", step as f32 / 8.0).unwrap();
        session.tick();
        session.run.render(64);
    }
    session.events.stop(root, AudioFade::linear(0.01)).unwrap();
    for _ in 0..16 {
        session.tick();
        session.run.render(64);
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let expected = std::mem::take(&mut session.run.samples);
    let scale = std::f32::consts::FRAC_1_SQRT_2;
    assert!((expected[0] - 0.5 * scale).abs() < 1e-5);
    // The middle of the sweep holds both tones, and its end only the second.
    assert!((expected[2 * 4 * 64] - 0.75 * scale).abs() < 1e-5);
    assert!((expected[2 * 8 * 64] - 0.25 * scale).abs() < 1e-5);
    assert_eq!(replay(log.clone(), &[1, 17, 200]), expected);
    assert_eq!(replay(log, &[1024]), expected);
}
