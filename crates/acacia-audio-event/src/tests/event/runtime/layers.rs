use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AssetReferences;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::engine::Validate;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::Region;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::modulation::{AudioModulationCombination, AudioModulationTarget, AudioModulator};
use acacia_audio_voice::voice::stream::StreamingVoiceConsumerInternal;
use acacia_audio_voice::voice::stream::streaming_voice_with_latency;

fn layered() -> AudioEventDefinition {
    definition(Instrument::Layered {
        layers: vec![
            EventLayer {
                clip: "short".into(),
                volume: 0.25,
                playback_rate: 1.0,
                ..Default::default()
            },
            EventLayer {
                clip: "long".into(),
                volume: 0.5,
                playback_rate: 2.0,
                ..Default::default()
            },
        ],
    })
}

fn start(h: &mut Harness, definition: AudioEventDefinition) -> AudioEventId {
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    id
}

fn level(output: &[f32], gain: f32) {
    let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * gain;
    assert!(
        output.iter().all(|value| (value - expected).abs() < 1e-5),
        "{output:?} != {expected}"
    );
}

#[test]
fn layered_definition_roundtrips_validates_and_rewrites_assets() {
    let definition = layered();
    assert_eq!(
        toml::from_str::<AudioEventDefinition>(&toml::to_string(&definition).unwrap()).unwrap(),
        definition
    );
    assert_eq!(
        AudioEventDefinition::from_value(acacia_binary::to_value(&definition).unwrap()).unwrap(),
        definition
    );
    let mut edited = definition.clone();
    let references = edited.asset_references_mut();
    assert_eq!(
        references.iter().map(|value| value.as_str()).collect::<Vec<_>>(),
        ["short", "long"]
    );
    for value in references {
        *value = "resolved".into();
    }
    assert!(
        edited
            .asset_references_mut()
            .iter()
            .all(|value| value.as_str() == "resolved")
    );
    for count in [0, 17] {
        let mut invalid = definition.clone();
        invalid.instrument = Instrument::Layered {
            layers: vec![
                EventLayer {
                    clip: "tone".into(),
                    volume: 1.0,
                    playback_rate: 1.0,
                    ..Default::default()
                };
                count
            ],
        };
        assert!(invalid.validate().is_err());
    }
    for (volume, playback_rate) in [
        (f32::NAN, 1.0),
        (-1.0, 1.0),
        (1.0, 0.0),
        (1.0, f32::INFINITY),
        (1.0, 4.1),
    ] {
        let mut invalid = definition.clone();
        let Instrument::Layered { layers } = &mut invalid.instrument else {
            unreachable!()
        };
        layers[0].volume = volume;
        layers[0].playback_rate = playback_rate;
        assert!(invalid.validate().is_err());
    }
}

#[test]
fn queue_saturation_retries_the_whole_group_without_partial_starts() {
    let mut h = Harness::new(1);
    h.clip("short", 1000);
    h.clip("long", 2000);
    h.audio.try_send(AudioCommand::SetMasterVolume { volume: 1.0 }).unwrap();
    let id = start(&mut h, layered());
    h.tick();
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
    assert!(h.events.instance(id).unwrap().voices.is_empty());
    level(&h.render(7), 0.0);
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_eq!(h.events.instance(id).unwrap().voices.len(), 2);
    level(&h.render(8), 0.75);
    let voices = &h.events.instance(id).unwrap().voices;
    assert_eq!(voices[0].monitor.read().dsp_sample, voices[1].monitor.read().dsp_sample);
    assert!((voices[1].monitor.position_seconds() - 2.0 * voices[0].monitor.position_seconds()).abs() < 1e-8);
    h.events.set_volume(id, 0.5).unwrap();
    h.events.set_playback_rate(id, 0.5).unwrap();
    for _ in 0..4 {
        h.tick();
        h.render(1);
    }
    level(&h.render(8), 0.375);
    h.events.pause(id).unwrap();
    for _ in 0..2 {
        h.tick();
        h.render(1);
    }
    level(&h.render(8), 0.0);
    h.events.resume(id).unwrap();
    for _ in 0..2 {
        h.tick();
        h.render(1);
    }
    level(&h.render(8), 0.375);
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    for _ in 0..3 {
        h.tick();
        h.render(1);
    }
    assert_eq!(h.events.state(id), EventState::Stopped);
    h.render(240);
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    level(&h.render(8), 0.375);
}

#[test]
fn loading_waits_for_all_layers_and_keeps_the_quantized_start() {
    let mut h = Harness::new(1);
    h.clip("short", 1000);
    let pending = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&pending);
    h.clips.insert("long".into(), pending.clone());
    let id = h.events.create(Arc::new(layered())).unwrap();
    h.events.start(id, Quantization::NextBeat).unwrap();
    h.tick();
    assert!(h.receiver.is_empty());
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
    h.render(100);
    acacia_loader::engine::handle_set_loaded(
        &pending,
        AudioClip::buffered(vec![0.5; 2000].into(), 48_000, 1, 2000, 2000.0 / 48_000.0),
    );
    h.tick();
    let start = h.beat.quantize(Quantization::NextBeat);
    assert!(start > 100);
    level(&h.render((start - 100) as usize), 0.0);
    level(&h.render(8), 0.75);
}

#[test]
fn delayed_stream_priming_rebases_the_shared_timeline_and_marker_samples() {
    let mut h = Harness::new(8);
    h.clip("short", 1000);
    h.clip("long", 2000);
    let mut definition = layered();
    definition.timeline.markers = vec![
        Marker {
            name: "start".into(),
            position_seconds: 0.0,
        },
        Marker {
            name: "cue".into(),
            position_seconds: 0.0005,
        },
    ];
    let id = start(&mut h, definition);
    h.tick();
    let AudioCommand::PlayGroup(mut group) = h.receiver.recv().unwrap() else {
        panic!("layer group");
    };
    // Model a decoder that has opened its stream but has not primed it yet.
    let (mut producer, stream) = streaming_voice_with_latency(48_000, 1, 100).unwrap();
    let gate = Arc::new(
        acacia_audio_voice::voice::group::GroupStart::new(
            vec![stream.priming_signal()],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    let AudioCommand::PlayVoice { voice_id, start, .. } = group.commands[1].take().unwrap() else {
        panic!("second layer");
    };
    group.commands[1] = Some(AudioCommand::PlayStream {
        voice_id,
        stream,
        release: None,
        start,
    });
    group.start = Arc::clone(&gate);
    h.events.instance_mut(id).unwrap().layer_start = Some(gate);
    h.engine.apply_command(AudioCommand::PlayGroup(group)).unwrap();
    level(&h.render(480), 0.0);
    h.tick();
    assert_eq!(h.events.timeline_position(id), 0.0);
    assert!(
        !h.events
            .drain_notices()
            .any(|notice| matches!(notice, PendingNotice::Marker(_)))
    );
    producer.write_interleaved(&[0.5; 1400]);
    level(&h.render(48), 0.75);
    h.tick();
    assert!((h.events.timeline_position(id) - 0.001).abs() < 1e-8);
    let markers: Vec<_> = h
        .events
        .drain_notices()
        .filter_map(|notice| match notice {
            PendingNotice::Marker(AudioMarkerNotice {
                index: marker,
                dsp_sample,
                ..
            }) => Some((marker, dsp_sample)),
            _ => None,
        })
        .collect();
    assert_eq!(markers, vec![(0, 480), (1, 504)]);
}

#[test]
fn failed_preparation_restores_an_evicted_voice_and_queues_nothing() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            physical_voices: 1,
            virtual_voices: 1,
            ..Default::default()
        },
        1,
    );
    h.clip("short", 1000);
    h.clip("long", 2000);
    let clip = h.clips["short"].get().unwrap();
    let voice = h
        .audio
        .play(
            &clip,
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(1),
                ..Default::default()
            },
        )
        .unwrap();
    h.render(1);
    let id = start(&mut h, layered());
    h.tick();
    assert!(h.receiver.is_empty());
    assert_eq!(h.audio.voice_pool.virtual_count(), 1);
    assert_eq!(h.audio.voice_pool.virtual_voices[0].id, voice);
    assert!(h.events.instance(id).unwrap().voices.is_empty());
    level(&h.render(8), 1.0);
    h.audio.voice_pool.max_virtual_voices = 2;
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_eq!(h.events.instance(id).unwrap().voices.len(), 2);
}

#[test]
fn parent_markers_fire_once_and_timeline_ends_with_the_longest_layer() {
    let mut h = Harness::new(8);
    h.clip("short", 48);
    h.clip("long", 192);
    let mut definition = layered();
    definition.timeline.markers = vec![
        Marker {
            name: "start".into(),
            position_seconds: 0.0,
        },
        Marker {
            name: "tail".into(),
            position_seconds: 0.0015,
        },
        Marker {
            name: "past".into(),
            position_seconds: 0.003,
        },
    ];
    let id = start(&mut h, definition);
    h.tick();
    h.render(48);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Playing);
    h.render(256);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    let notices: Vec<_> = h.events.drain_notices().collect();
    assert_eq!(
        notices
            .iter()
            .filter_map(|notice| match notice {
                PendingNotice::Marker(AudioMarkerNotice {
                    index: marker,
                    dsp_sample,
                    ..
                }) => Some((*marker, *dsp_sample)),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [(0, 0), (1, 72)]
    );
    assert_eq!(
        notices
            .iter()
            .filter(|notice| matches!(notice, PendingNotice::EventStopped(_)))
            .count(),
        1
    );
    assert!((h.events.timeline_position(id) - 0.002).abs() < 1e-8);
}

#[test]
fn group_admission_and_render_neither_allocate_nor_free_memory() {
    let mut h = Harness::new(1);
    h.clip("short", 1000);
    let mut definition = layered();
    definition.instrument = Instrument::Layered {
        layers: vec![
            EventLayer {
                clip: "short".into(),
                volume: 0.1,
                playback_rate: 1.0,
                ..Default::default()
            };
            16
        ],
    };
    start(&mut h, definition);
    h.tick();
    let command = h.receiver.recv().unwrap();
    let mut output = [0.0; 128];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.apply_command(command).unwrap();
        h.engine.render(&mut output, 64, 2, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    level(&output, 1.6);
    assert!(h.engine.drain_reclaims() > 0);
}

#[test]
fn group_backpressure_leaves_every_start_pending_until_reclamation_catches_up() {
    let mut h = Harness::new(1);
    h.clip("short", 1000);
    h.clip("long", 2000);
    let id = start(&mut h, layered());
    h.tick();
    let mut group = Some(h.receiver.recv().unwrap());
    for _ in 0..10_000 {
        let command = AudioCommand::SetVoiceEffect {
            voice_id: AudioVoiceId::from_raw(u32::MAX),
            slot: 0,
            bypass: false,
            effect: Some(
                acacia_audio_mixer::effects::chain::PreparedEffect::new(
                    AudioEffectConfig::Gain { gain_db: 0.0 }
                        .build(64, 2, 48_000, &acacia_audio_core::AudioMemory::default())
                        .unwrap(),
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap(),
            ),
        };
        if h.engine.apply_command(command).is_err() {
            break;
        }
    }
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        group = Some(h.engine.apply_command(group.take().unwrap()).unwrap_err());
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let mut silent = [0.0; 8];
    h.engine.render(&mut silent, 4, 2, 48_000);
    level(&silent, 0.0);
    h.engine.drain_reclaims();
    h.engine.apply_command(group.take().unwrap()).unwrap();
    h.engine.render(&mut silent, 4, 2, 48_000);
    level(&silent, 0.75);
    assert!(h.events.instance(id).unwrap().error().is_none());
}

#[test]
fn effects_modulators_and_key_off_apply_to_every_layer() {
    let mut h = Harness::new(8);
    h.clip("short", 480);
    h.clip("long", 960);
    let mut definition = layered();
    definition.effects = vec![AudioEffectConfig::Gain { gain_db: -6.0 }.into()];
    definition.modulators = vec![AudioModulator::Random {
        min: 0.5,
        max: 0.5,
        rate_hz: 0.0,
        seed: 42,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }];
    definition.timeline.loop_region = Some(Region {
        name: "hold".into(),
        start: 0.002,
        end: 0.004,
    });
    let id = start(&mut h, definition);
    h.tick();
    level(&h.render(1200), 0.375 * 10.0_f32.powf(-6.0 / 20.0));
    h.tick();
    assert_eq!(h.events.state(id), EventState::Sustaining);
    h.events.set_effect_bypass(id, 0, true).unwrap();
    h.tick();
    level(&h.render(8), 0.375);
    h.events.key_off(id).unwrap();
    h.tick();
    h.render(1200);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn invalid_later_clip_does_not_submit_the_valid_first_layer() {
    let mut h = Harness::new(1);
    h.clip("short", 1000);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, AudioClip::buffered(vec![0.5; 8].into(), 0, 1, 8, 0.0));
    h.clips.insert("long".into(), handle);
    let id = start(&mut h, layered());
    h.tick();
    assert!(h.receiver.is_empty());
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
    assert!(h.events.instance(id).unwrap().error().is_some());
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
}
