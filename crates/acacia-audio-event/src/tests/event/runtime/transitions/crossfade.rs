use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioRenderState;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;
use acacia_audio_mixer::event::transition_status::AudioTransitionPhase;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::modulation::{AudioModulationCombination, AudioModulationTarget, AudioModulator};
use acacia_audio_voice::voice::stream::StreamingVoiceConsumerInternal;
use acacia_audio_voice::voice::stream::streaming_voice_with_latency;

fn near(value: f32, expected: f32) {
    assert!((value - expected).abs() < 1e-6, "{value} != {expected}");
}

fn phase(h: &Harness, id: AudioEventId) -> AudioTransitionPhase {
    h.events.transition_status(id).unwrap().unwrap().phase
}

#[test]
fn authored_fades_overlap_on_the_boundary_without_a_dip_or_render_allocation() {
    for layered in [false, true] {
        let mut h = Harness::new(16);
        let id = begin(&mut h, with_transition(layered));
        let old: Vec<_> = h
            .events
            .instance(id)
            .unwrap()
            .voices
            .iter()
            .map(|voice| voice.monitor.clone())
            .collect();
        let count = old.len();
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        assert_eq!(h.audio.voice_pool.virtual_count(), count * 2);
        let level = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * count as f32;
        for value in h.render(24_000 - 16) {
            near(value, level);
        }
        assert_eq!(phase(&h, id), AudioTransitionPhase::Scheduled);
        let mut output = [0.0; 96];
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            h.engine.render(&mut output, 48, 2, 48_000);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        h.engine.advance_clock(48);
        assert_eq!(h.engine.active_voices.len(), count * 2);
        for value in output {
            near(value, level);
        }
        h.tick();
        assert_eq!(phase(&h, id), AudioTransitionPhase::Started);
        assert_eq!(
            h.events.transition_status(id).unwrap().unwrap().start_sample,
            Some(24_000)
        );
        assert_eq!(h.events.instance(id).unwrap().retiring.len(), count);
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            h.engine.render(&mut output, 48, 2, 48_000);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        h.engine.advance_clock(48);
        h.engine.drain_reclaims();
        for value in output {
            near(value, level);
        }
        h.tick();
        assert_eq!(h.engine.active_voices.len(), count);
        assert_eq!(h.audio.voice_pool.virtual_count(), count);
        assert!(h.events.instance(id).unwrap().retiring.is_empty());
        assert!(
            old.iter()
                .all(|monitor| monitor.read().state == AudioRenderState::Stopped && monitor.read().dsp_sample == 24_096)
        );
    }
}

#[test]
fn overlapping_sources_follow_pause_volume_resume_and_stop() {
    for stop in [false, true] {
        let mut h = Harness::new(32);
        let id = begin(&mut h, with_transition(true));
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        h.render(24_048 - 16);
        h.tick();
        h.events.pause(id).unwrap();
        h.events.set_volume(id, 0.25).unwrap();
        h.tick();
        assert!(h.render(256).iter().all(|value| *value == 0.0));
        h.tick();
        assert_eq!(h.engine.active_voices.len(), 4);
        if stop {
            h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
        } else {
            h.events.resume(id).unwrap();
        }
        h.tick();
        let output = h.render(48);
        h.tick();
        if stop {
            assert!(output.iter().all(|value| *value == 0.0));
            assert_eq!(h.events.state(id), EventState::Stopped);
            assert_eq!(h.engine.active_voices.len(), 0);
        } else {
            for value in output {
                near(value, std::f32::consts::FRAC_1_SQRT_2 * 0.25);
            }
            assert_eq!(h.engine.active_voices.len(), 2);
            assert!((h.events.timeline_position(id) - 0.752).abs() < 1e-8);
        }
    }
}

#[test]
fn crossfade_keeps_its_deadline_when_a_destination_must_be_virtual() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            physical_voices: 2,
            ..Default::default()
        },
        16,
    );
    let mut data = with_transition(false);
    data.timeline.transitions[0].quantization = Quantization::NextTick;
    let id = begin(&mut h, data);
    let original = h.events.instance(id).unwrap().voices[0].id;
    let clip = h.clips["short"].get().unwrap();
    let unrelated = h
        .audio
        .play(
            &*clip,
            &AudioPlayOptions {
                volume: 0.0,
                priority: acacia_audio_core::AudioPriority::new(255),
                ..Default::default()
            },
        )
        .unwrap();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(200);
    h.tick();
    assert_eq!(phase(&h, id), AudioTransitionPhase::Started);
    assert!(!h.engine.active_voices.contains_key(&original));
    assert!(h.engine.active_voices.contains_key(&unrelated));
    assert_eq!(h.events.transition_status(id).unwrap().unwrap().start_sample, Some(50));
    assert!((h.events.timeline_position(id) - (0.75 + 166.0 / 48_000.0)).abs() < 1e-8);
    h.audio.stop_at(unrelated, 0.into(), AudioFade::IMMEDIATE).unwrap();
    for value in h.render(96) {
        near(value, 0.5 * std::f32::consts::FRAC_1_SQRT_2);
    }
    assert_eq!(h.engine.active_voices.len(), 1);
}

#[test]
fn crossfade_admission_counts_both_groups_against_virtual_capacity() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            virtual_voices: 2,
            ..Default::default()
        },
        16,
    );
    let id = begin(&mut h, with_transition(true));
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    assert_eq!(phase(&h, id), AudioTransitionPhase::Preparing);
    assert_eq!(h.receiver.len(), 0);
    for value in h.render(128) {
        near(value, std::f32::consts::FRAC_1_SQRT_2);
    }
    assert!(h.events.cancel_transition(id).unwrap());
    h.tick();
    assert_eq!(phase(&h, id), AudioTransitionPhase::Cancelled);
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
}

#[test]
fn cancelling_a_prepared_crossfade_keeps_owned_sources_and_releases_destination_slots() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            virtual_voices: 4,
            ..Default::default()
        },
        16,
    );
    let id = begin(&mut h, with_transition(true));
    let original: Vec<_> = h
        .events
        .instance(id)
        .unwrap()
        .voices
        .iter()
        .map(|voice| voice.id)
        .collect();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(16);
    assert_eq!(h.audio.voice_pool.virtual_count(), 4);
    assert!(h.events.cancel_transition(id).unwrap());
    h.tick();
    assert_eq!(phase(&h, id), AudioTransitionPhase::Cancelled);
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
    assert_eq!(
        h.events
            .instance(id)
            .unwrap()
            .voices
            .iter()
            .map(|voice| voice.id)
            .collect::<Vec<_>>(),
        original
    );
    let mut output = [0.0; 1024];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.render(&mut output, 512, 2, 48_000)
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for value in output {
        near(value, std::f32::consts::FRAC_1_SQRT_2);
    }
}

#[test]
fn superseding_an_uncommitted_crossfade_reuses_its_capacity_and_starts_only_the_latest_target() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            virtual_voices: 4,
            ..Default::default()
        },
        16,
    );
    let mut data = with_transition(true);
    let mut next = data.timeline.transitions[0].clone();
    next.name = "immediate".into();
    next.quantization = Quantization::Immediate;
    next.destination = TransitionDestination::Marker {
        name: "intro".into(),
        offset_seconds: 0.0,
    };
    data.timeline.transitions.push(next);
    let id = begin(&mut h, data);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    let discarded: Vec<_> = h
        .events
        .instance(id)
        .unwrap()
        .voices
        .iter()
        .map(|voice| voice.monitor.clone())
        .collect();
    h.events.trigger_transition(id, "immediate", None).unwrap();
    h.tick();
    assert_eq!(h.audio.voice_pool.virtual_count(), 4);
    for value in h.render(96) {
        near(value, std::f32::consts::FRAC_1_SQRT_2);
    }
    h.tick();
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
    assert!(
        discarded
            .iter()
            .all(|voice| voice.read().state == AudioRenderState::Stopped)
    );
    assert!((h.events.timeline_position(id) - (f64::from(0.1_f32) + 0.002)).abs() < 1e-8);
    assert!(h.events.drain_notices().any(|notice| notice
        == PendingNotice::Marker(AudioMarkerNotice {
            event: id,
            index: 0,
            dsp_sample: 16
        })));
}

#[test]
fn retiring_sources_do_not_fire_departed_markers_or_advance_parameters_twice() {
    for layered in [false, true] {
        let mut h = Harness::new(16);
        let mut data = with_transition(layered);
        data.timeline.markers.push(Marker {
            name: "departed".into(),
            position_seconds: 0.5005,
        });
        data.parameters.push(AudioEventParameterInfo {
            name: "elapsed".into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 10.0,
                default: 0.0,
            },
            flags: AudioEventParameterFlags::VELOCITY,
        });
        let id = begin(&mut h, data);
        h.events.set_parameter(id, "elapsed", 10.0).unwrap();
        h.events.set_parameter_velocity(id, "elapsed", 1.0).unwrap();
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        h.render(24_096 - 16);
        h.tick();
        assert!(
            (h.events.parameter(id, "elapsed").unwrap() - (24_096.0 - 16.0) / 48_000.0).abs() < 1e-6,
            "layered={layered} elapsed={:?} error={:?}",
            h.events.parameter(id, "elapsed"),
            h.events.instance(id).unwrap().error()
        );
        let notices: Vec<_> = h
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
        assert_eq!(notices, [(0, 4800), (1, 24_000), (2, 24_048)]);
    }
}

#[test]
fn prepared_groups_share_virtual_capacity_without_blocking_an_existing_event() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            physical_voices: 2,
            ..Default::default()
        },
        16,
    );
    let id = begin(&mut h, with_transition(false));
    let original = h.events.instance(id).unwrap().voices[0].id;
    let clip = h.clips["short"].get().unwrap();
    let future = AudioPlayOptions {
        start_at: Some(96_000.into()),
        ..Default::default()
    };
    h.audio
        .transition_event_group(
            &[],
            &[(&clip, future.clone()), (&clip, future)],
            false,
            false,
            AudioFade::IMMEDIATE,
            Default::default(),
            AudioTransitionLatePolicy::default(),
            false,
            None,
        )
        .unwrap();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(16);
    h.tick();
    assert_eq!(phase(&h, id), AudioTransitionPhase::Scheduled);
    assert_eq!(h.events.state(id), EventState::Playing);
    assert!(h.engine.active_voices.contains_key(&original));
    for value in h.render(128) {
        near(value, 0.5 * std::f32::consts::FRAC_1_SQRT_2);
    }
    h.render(24_096 - 160);
    h.tick();
    assert_eq!(phase(&h, id), AudioTransitionPhase::Started);
    assert!(!h.engine.active_voices.contains_key(&original));
    assert_eq!(h.engine.active_voices.len(), 1);
}

#[test]
fn departing_unprimed_layers_never_start_after_the_destination() {
    let mut h = Harness::new(16);
    h.clip("short", 48_000);
    h.clip("long", 48_000);
    let mut data = with_transition(true);
    data.timeline.transitions[0].quantization = Quantization::Immediate;
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let AudioCommand::PlayGroup(mut group) = h.receiver.recv().unwrap() else {
        panic!("layer group");
    };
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
    h.events.instance_mut(id).unwrap().layer_start = Some(Arc::clone(&gate));
    h.engine.apply_command(AudioCommand::PlayGroup(group)).unwrap();
    assert!(h.render(16).iter().all(|value| *value == 0.0));
    h.tick();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(96);
    assert!(gate.cancelled());
    assert_eq!(gate.sample(), None);
    producer.write_interleaved(&[0.5; 1400]);
    for value in h.render(128) {
        near(value, std::f32::consts::FRAC_1_SQRT_2);
    }
    h.tick();
    assert_eq!(h.engine.active_voices.len(), 2);
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
    assert!((h.events.timeline_position(id) - (0.75 + 224.0 / 48_000.0)).abs() < 1e-8);
}

#[test]
fn event_completion_waits_for_the_outgoing_tail_when_the_destination_ends_first() {
    let mut h = Harness::new(16);
    let mut data = with_transition(false);
    data.timeline.transitions[0].quantization = Quantization::Immediate;
    data.timeline.markers[1].position_seconds = 0.9995;
    let id = begin(&mut h, data);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(48);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Playing);
    assert!(h.events.instance(id).unwrap().voices.is_empty());
    assert_eq!(h.events.instance(id).unwrap().retiring.len(), 1);
    assert!(h.render(48)[0] > 0.0);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
    assert_eq!(h.engine.active_voices.len(), 0);
}

#[test]
fn a_modulated_retiring_stream_consumes_only_its_audible_fade_frames() {
    let mut h = Harness::new(16);
    let mut data = with_transition(false);
    data.timeline.transitions[0].quantization = Quantization::Immediate;
    data.modulators.push(AudioModulator::Random {
        min: 1.0,
        max: 1.0,
        rate_hz: 0.0,
        seed: 1,
        target: AudioModulationTarget::PlaybackRate,
        combination: AudioModulationCombination::Multiply,
    });
    let id = begin(&mut h, data);
    let old = h.events.instance(id).unwrap().voices[0].id;
    let (mut producer, stream) = streaming_voice_with_latency(48_000, 1, 100).unwrap();
    producer.write_interleaved(&[0.5; 1400]);
    let voice = h.engine.active_voices.get_mut(&old).unwrap();
    voice.sample_source = acacia_audio_mixer::mixer::state::VoiceSampleSource::Stream(stream.claim());
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    for value in h.render(256) {
        near(value, 0.5 * std::f32::consts::FRAC_1_SQRT_2);
    }
    assert_eq!(producer.cursor().unwrap().consumed_frames, 96);
    assert!(!h.engine.active_voices.contains_key(&old));
}
