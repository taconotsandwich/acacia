use crate::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_core::AssetId;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToScript;

use acacia_audio_clock::BeatClock;
use acacia_audio_core::{AudioError, clip::AudioClip};
use acacia_audio_device::notices::{AudioEventStoppedNotice, AudioMarkerNotice, AudioProgrammerRequest, PendingNotice};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_event_model::Timeline;
use acacia_audio_event_model::{AudioEvent, AudioEventDefinition, Instrument, Marker, SelectionMode, StealingMode};

use acacia_audio_clock::Quantization;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::AudioPlacement;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioMixerSettings, event::automation::Automation,
    event::automation::AutomationTarget, event::snapshot::AudioSnapshot,
};
use acacia_audio_mixer::{
    event::parameter::AudioEventParameterFlags, event::parameter::AudioEventParameterInfo,
    event::parameter::ParameterKind,
};
use acacia_loader::Handle;
use std::{collections::HashMap, sync::Arc};

#[path = "runtime/banks.rs"]
mod banks;

#[path = "runtime/commands.rs"]
mod commands;
#[path = "runtime/concurrency.rs"]
mod concurrency;
#[path = "runtime/container.rs"]
mod container;
#[path = "runtime/ducking.rs"]
mod ducking;
#[path = "runtime/effects.rs"]
mod effects;
#[path = "runtime/every_instrument.rs"]
mod every_instrument;
#[path = "runtime/language.rs"]
mod language;
#[path = "runtime/layer_seek.rs"]
mod layer_seek;
#[path = "runtime/layer_stream_seek.rs"]
mod layer_stream_seek;
#[path = "runtime/layers.rs"]
mod layers;
#[path = "runtime/listeners.rs"]
mod listeners;
#[path = "runtime/loop_progress.rs"]
mod loop_progress;
#[path = "runtime/modulation.rs"]
mod modulation;
#[path = "runtime/music.rs"]
mod music;
#[path = "runtime/musical_starts.rs"]
mod musical_starts;
#[path = "runtime/nested.rs"]
mod nested;
#[path = "../parity.rs"]
mod parity;
#[path = "runtime/registered_effects.rs"]
mod registered_effects;
#[path = "runtime/routing.rs"]
mod routing;
#[path = "runtime/snapshots.rs"]
mod snapshots;
#[path = "runtime/time_stretch.rs"]
mod time_stretch;
#[path = "runtime/timeline_actions.rs"]
mod timeline_actions;
#[path = "runtime/timing.rs"]
mod timing;
#[path = "runtime/transition_schedule.rs"]
mod transition_schedule;
#[path = "runtime/transitions.rs"]
mod transitions;
#[path = "runtime/transposition_mapping.rs"]
mod transposition_mapping;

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

#[test]
fn completion_emits_markers_only_through_the_audible_end_and_releases() {
    let mut h = Harness::new(32);
    h.clip("tone", 480);
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.timeline.markers = vec![
        Marker {
            name: "start".into(),
            position_seconds: 0.0,
        },
        Marker {
            name: "middle".into(),
            position_seconds: 0.005,
        },
        Marker {
            name: "beyond-end".into(),
            position_seconds: 0.5,
        },
    ];
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.events.release(id).unwrap();
    h.render(48_000);
    h.tick();
    assert!(h.events.instance(id).is_none());
    let notices: Vec<_> = h.events.drain_notices().collect();
    assert!(notices.contains(&PendingNotice::Marker(AudioMarkerNotice {
        event: id,
        index: 0,
        dsp_sample: 0
    })));
    assert!(notices.contains(&PendingNotice::Marker(AudioMarkerNotice {
        event: id,
        index: 1,
        dsp_sample: 240
    })));
    assert!(
        !notices
            .iter()
            .any(|notice| matches!(notice, PendingNotice::Marker(AudioMarkerNotice { index: 2, .. })))
    );
    assert_eq!(
        notices
            .iter()
            .filter(|notice| **notice == PendingNotice::EventStopped(AudioEventStoppedNotice { event: id }))
            .count(),
        1
    );
    let mut queue = acacia_events::EngineEventQueue::new();
    let expected_published = notices
        .iter()
        .filter(|notice| match notice {
            PendingNotice::Marker(AudioMarkerNotice {
                event, index: marker, ..
            }) => h.events.marker(*event, *marker).is_some(),
            PendingNotice::ProgrammerRequest(AudioProgrammerRequest { event, .. }) => {
                h.events.instance(*event).is_some_and(|i| !i.is_released())
            }
            _ => true,
        })
        .count();
    let published = notices
        .iter()
        .filter(|notice| {
            h.events
                .publish_notice_to_engine_queue(&mut queue, notice, h.beat.sample_rate())
        })
        .count();
    assert_eq!(published, expected_published);
}

#[test]
fn quantized_event_waits_until_the_beat_sample() {
    let mut h = Harness::new(32);
    h.clip("tone", 480);
    h.engine.advance_clock(100);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single { clip: "tone".into() })))
        .unwrap();
    h.events.start(id, Quantization::NextBeat).unwrap();
    h.tick();
    let output = h.render(24_010);
    assert!(output[..23_900 * 2].iter().all(|sample| *sample == 0.0));
    assert!(output[23_900 * 2..].iter().any(|sample| *sample > 0.0));
}

#[test]
fn programmer_requests_once_then_plays_the_supplied_clip() {
    let mut h = Harness::new(32);
    h.clip("tone", 480);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Programmer {
            name: "dialogue".into(),
        })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.tick();
    assert_eq!(
        h.events
            .drain_notices()
            .filter(|notice| matches!(notice, PendingNotice::ProgrammerRequest(_)))
            .count(),
        1
    );
    let clip = h.clips["tone"].get().unwrap();
    h.events.set_programmer_clip(id, &clip).unwrap();
    h.tick();
    assert!(h.render(480).iter().any(|sample| *sample > 0.0));
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn parameters_enforce_labels_readonly_globals_and_velocity() {
    let mut h = Harness::new(32);
    let mut definition = definition(Instrument::Programmer { name: "pending".into() });
    definition.parameters = vec![
        AudioEventParameterInfo {
            name: "speed".into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 10.0,
                default: 0.0,
            },
            flags: AudioEventParameterFlags::GLOBAL | AudioEventParameterFlags::VELOCITY,
        },
        AudioEventParameterInfo {
            name: "surface".into(),
            kind: ParameterKind::Labeled {
                labels: vec!["wood".into(), "stone".into()],
                default: 0,
            },
            flags: AudioEventParameterFlags::empty(),
        },
        AudioEventParameterInfo {
            name: "engine".into(),
            kind: ParameterKind::Discrete {
                min: 0,
                max: 2,
                default: 1,
            },
            flags: AudioEventParameterFlags::READ_ONLY,
        },
    ];
    let definition = Arc::new(definition);
    let first = h.events.create(definition.clone()).unwrap();
    let second = h.events.create(definition).unwrap();
    h.events.set_parameter(first, "speed", 20.0).unwrap();
    h.events.set_parameter_velocity(first, "speed", 4.0).unwrap();
    h.events.set_parameter_label(first, "surface", "stone").unwrap();
    assert_eq!(h.events.parameter_label(first, "surface"), Some("stone"));
    assert!(h.events.set_parameter(first, "engine", 2.0).is_err());
    assert!(h.events.set_parameter(first, "Distance", 1.0).is_err());
    h.tick();
    h.engine.advance_clock(24_000);
    h.tick();
    assert_eq!(h.events.parameter(second, "speed"), Some(2.0));
    assert_eq!(h.events.parameter(second, "surface"), Some(0.0));
}

#[test]
fn stopping_retries_after_command_backpressure() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single { clip: "tone".into() })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopping);
    h.render(1);
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
}

#[test]
fn scatterer_schedules_each_emission_and_finishes_after_its_last_voice() {
    let mut h = Harness::new(32);
    h.clip("tone", 4);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Scatterer {
            clips: vec!["tone".into()],
            interval_seconds: (0.01, 0.01),
            spread: 0.0,
            count: 3,
        })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.audio.voice_pool.virtual_count(), 3);
    h.render(1_000);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn scatterer_without_spread_starts_every_voice_at_the_event_position() {
    let mut h = Harness::new(32);
    h.clip("tone", 4);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Scatterer {
            clips: vec!["tone".into()],
            interval_seconds: (0.01, 0.01),
            spread: 0.0,
            count: 3,
        })))
        .unwrap();
    let at = glam::Vec3::new(2.0, 0.5, 0.0);
    h.events
        .set_placement(id, AudioPlacement::At3D(at.to_script()))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let positions: Vec<_> = h
        .receiver
        .try_iter()
        .filter_map(|command| match command {
            AudioCommand::PlayVoice { start, .. } => start.spatial.map(|spatial| spatial.position),
            _ => None,
        })
        .collect();
    assert_eq!(positions, [at; 3]);
}

#[test]
fn sequential_multi_keeps_selection_between_instances() {
    let mut h = Harness::new(32);
    h.clip("one", 4);
    h.clip("two", 8);
    let definition = Arc::new(definition(Instrument::Multi {
        clips: vec!["one".into(), "two".into()],
        selection: SelectionMode::Sequential,
        events: Vec::new(),
        sequence: None,
    }));
    for expected_frames in [4, 8, 4] {
        let id = h.events.create(definition.clone()).unwrap();
        h.events.start(id, Quantization::Immediate).unwrap();
        h.tick();
        let AudioCommand::PlayVoice { clip_data, .. } = h.receiver.recv().unwrap() else {
            panic!("buffered event play");
        };
        assert_eq!(clip_data.len(), expected_frames);
    }
}

#[test]
fn missing_clip_reports_failure_and_does_not_leave_an_active_event() {
    let mut h = Harness::new(32);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single { clip: "missing".into() })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(h.events.instance(id).unwrap().error().unwrap().contains("missing"));
}

#[test]
fn pause_freezes_timeline_and_resume_continues_from_it() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single { clip: "tone".into() })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    let position = h.events.timeline_position(id);
    h.events.pause(id).unwrap();
    h.tick();
    assert!(h.render(480).iter().all(|sample| *sample == 0.0));
    h.tick();
    assert_eq!(h.events.timeline_position(id), position);
    h.events.resume(id).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    assert!((h.events.timeline_position(id) - position - 0.01).abs() < 1e-8);
}

#[test]
fn quietest_stealing_stops_the_selected_instance() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.max_instances = 2;
    definition.stealing = StealingMode::Quietest;
    let definition = Arc::new(definition);
    let loud = h.events.create(definition.clone()).unwrap();
    let quiet = h.events.create(definition.clone()).unwrap();
    let third = h.events.create(definition).unwrap();
    h.events.set_volume(quiet, 0.1).unwrap();
    h.events.start(loud, Quantization::Immediate).unwrap();
    h.events.start(quiet, Quantization::Immediate).unwrap();
    h.tick();
    h.render(1);
    h.events.start(third, Quantization::Immediate).unwrap();
    assert_eq!(h.events.state(loud), EventState::Playing);
    assert_eq!(h.events.state(quiet), EventState::Stopping);
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.state(quiet), EventState::Stopped);
}

#[test]
fn parameter_automation_changes_the_rendered_voice_gain() {
    let mut h = Harness::new(32);
    h.clip("tone", 480);
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.parameters.push(AudioEventParameterInfo {
        name: "gain".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 1.0,
        },
        flags: AudioEventParameterFlags::empty(),
    });
    definition
        .automation
        .push(Automation::new("gain", AutomationTarget::Volume, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap());
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let loud = h.render(10)[0];
    h.events.set_parameter(id, "gain", 0.25).unwrap();
    h.tick();
    let quiet = h.render(10)[0];
    assert!((quiet / loud - 0.25).abs() < 1e-6);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn attached_event_follows_a_transform_without_an_audio_source_component() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single { clip: "tone".into() })))
        .unwrap();
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    h.events.set_placement(id, AudioPlacement::Attached3D(entity)).unwrap();
    h.events.update_spatial(0.01, |_| Some(glam::Vec3::Z));
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(1);
    h.events.update_spatial(0.01, |_| Some(glam::Vec3::X));
    h.tick();
    h.render(1);
    let voice = h.engine.active_voices.iter().next().unwrap();
    assert_eq!(voice.spatial.as_ref().unwrap().position, glam::Vec3::X);
    h.events.update_spatial(0.01, |_| None);
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
#[cfg(feature = "dimension-3d")]
fn event_spatializer_overrides_the_runtime_default_and_survives_asset_roundtrip() {
    use acacia_audio_spatial::spatial::hrtf::PanningSpatializer;
    let mut h = Harness::new(32);
    h.clip("tone", 4);
    h.audio
        .register_spatializer("unusable-default", |_| Err(AudioError::InvalidClipMetadata))
        .unwrap();
    h.audio
        .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("unusable-default")))
        .unwrap();
    h.audio
        .register_spatializer("event-pan", |_| Ok(Box::new(PanningSpatializer::default())))
        .unwrap();
    let mut event = definition(Instrument::Single { clip: "tone".into() });
    event.spatializer = Some(acacia_audio_spatial::AudioSpatializer::new("event-pan"));
    let event = AudioEventDefinition::from_value(acacia_binary::to_value(&event).unwrap()).unwrap();
    let id = h.events.create(Arc::new(event)).unwrap();
    h.events
        .set_placement(id, AudioPlacement::At3D(-Vector3::UNIT_X))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let output = h.render(4);
    assert!(
        output
            .as_chunks::<2>()
            .0
            .iter()
            .all(|frame| frame[0].abs() < 1e-6 && frame[1] > 0.49)
    );
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[path = "runtime/parameter_storage.rs"]
mod parameter_storage;

#[path = "runtime/instance_storage.rs"]
mod instance_storage;

#[path = "runtime/global_storage.rs"]
mod global_storage;

#[path = "runtime/nested_storage.rs"]
mod nested_storage;

#[path = "runtime/voice_storage.rs"]
mod voice_storage;

#[test]
#[cfg(feature = "dimension-3d")]
fn play_event_applies_options_and_placement_and_cleans_up_on_error() {
    let mut h = Harness::new(32);
    h.clip("tone", 4);
    let event = Arc::new(definition(Instrument::Single { clip: "tone".into() }));
    let id = h
        .events
        .play_event(
            Arc::clone(&event),
            &crate::AudioEventPlayOptions {
                volume: Some(0.5),
                playback_rate: Some(1.25),
                placement: Some(AudioPlacement::At3D(Vector3::new(1.0, 2.0, 3.0))),
                ..Default::default()
            },
        )
        .unwrap();
    let instance = h.events.instance(id).unwrap();
    assert_eq!(instance.state(), EventState::Playing);
    assert_eq!(instance.volume(), 0.5);
    assert_eq!(instance.playback_rate(), 1.25);
    assert_eq!(
        instance.placement,
        Some(AudioPlacement::At3D(Vector3::new(1.0, 2.0, 3.0)))
    );

    let err = h.events.play_event(
        event,
        &crate::AudioEventPlayOptions {
            placement: Some(AudioPlacement::At3D(glam::Vec3::NAN.to_script())),
            ..Default::default()
        },
    );
    assert!(err.is_err());
}
