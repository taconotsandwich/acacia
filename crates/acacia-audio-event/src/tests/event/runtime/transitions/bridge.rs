use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_device::AudioNotice;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::event::transition_status::TransitionPhase;

fn authored() -> AudioEventDefinition {
    let mut data = with_transition(false);
    let transition = &mut data.timeline.transitions[0];
    transition.instrument = Some(EventLayer {
        clip: "bridge".into(),
        volume: 0.25,
        playback_rate: 1.0,
        ..Default::default()
    });
    transition.bridge_seconds = Some(0.002);
    transition.quantization = Quantization::NextTick;
    transition.fade = Fade::NONE;
    data
}

fn near(value: f32, mono: f32) {
    let expected = mono * std::f32::consts::FRAC_1_SQRT_2;
    assert!((value - expected).abs() < 1e-6, "{value} != {expected}");
}

#[test]
fn bridge_plays_between_departure_and_destination_on_exact_samples() {
    let mut h = Harness::with_config(
        AudioConfig {
            physical_voices: 2,
            virtual_voices: 3,
            ..Default::default()
        },
        16,
    );
    h.clip("bridge", 1000);
    let id = begin(&mut h, authored());
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    assert_eq!(
        h.events
            .transition_status(id)
            .unwrap()
            .unwrap()
            .start_sample,
        Some(146)
    );
    while let Ok(command) = h.receiver.try_recv() {
        h.engine.apply_command(command).unwrap();
    }
    let mut output = [0.0; 512];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.render(&mut output, 256, 2, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for (frame, pair) in output.as_chunks::<2>().0.iter().enumerate() {
        for value in pair {
            near(
                *value,
                if (50..146).contains(&(16 + frame)) {
                    0.125
                } else {
                    0.5
                },
            );
        }
    }
    h.engine.advance_clock(256);
    h.tick();
    assert_eq!(
        h.events
            .transition_status(id)
            .unwrap()
            .unwrap()
            .start_sample,
        Some(146)
    );
    assert!((h.events.timeline_position(id) - (0.75 + 126.0 / 48_000.0)).abs() < 1e-8);
    let markers: Vec<_> = h
        .events
        .drain_notices()
        .filter_map(|notice| match notice {
            AudioNotice::Marker {
                marker, dsp_sample, ..
            } => Some((marker, dsp_sample)),
            _ => None,
        })
        .collect();
    assert_eq!(markers, [(1, 146), (2, 194)]);
    assert_eq!(h.audio.voice_pool.virtual_count(), 1);
}

#[test]
fn pause_during_a_bridge_holds_the_destination_and_freezes_its_duration() {
    for bus_pause in [false, true] {
        let mut h = Harness::new(16);
        h.clip("bridge", 1000);
        let id = begin(&mut h, authored());
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        h.render(82 - 16);
        h.tick();
        assert_eq!(
            h.events.transition_status(id).unwrap().unwrap().phase,
            TransitionPhase::Fading
        );
        assert!((h.events.timeline_position(id) - 50.0 / 48_000.0).abs() < 1e-8);
        if bus_pause {
            let bus = h.mixer.find_bus("Master").unwrap();
            h.mixer.set_bus_paused(bus, true).unwrap();
        } else {
            h.events.pause(id).unwrap();
        }
        h.tick();
        assert!(h.render(200).iter().all(|value| *value == 0.0));
        if bus_pause {
            let bus = h.mixer.find_bus("Master").unwrap();
            h.mixer.set_bus_paused(bus, false).unwrap();
        } else {
            h.events.resume(id).unwrap();
        }
        h.tick();
        for value in h.render(64) {
            near(value, 0.125);
        }
        for value in h.render(48) {
            near(value, 0.5);
        }
        h.tick();
        assert_eq!(
            h.events
                .transition_status(id)
                .unwrap()
                .unwrap()
                .start_sample,
            Some(346)
        );
        assert!((h.events.timeline_position(id) - 0.751).abs() < 1e-8);
    }
}

#[test]
fn stopping_during_a_bridge_cancels_the_prepared_destination() {
    let mut h = Harness::new(16);
    h.clip("bridge", 1000);
    let id = begin(&mut h, authored());
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(64);
    h.tick();
    assert!(!h.events.cancel_transition(id).unwrap());
    h.events.stop(id, Fade::NONE).unwrap();
    h.tick();
    assert!(h.render(512).iter().all(|value| *value == 0.0));
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
    assert!(h.engine.active_voices.is_empty());
}

#[test]
fn a_bridge_requires_an_instrument_and_a_positive_finite_duration() {
    for duration in [0.0, -0.1, f64::INFINITY, f64::NAN] {
        let mut data = authored();
        data.timeline.transitions[0].bridge_seconds = Some(duration);
        assert!(data.validate().is_err());
    }
    let mut data = authored();
    data.timeline.transitions[0].instrument = None;
    assert!(data.validate().is_err());
    let data = authored();
    assert_eq!(
        toml::from_str::<AudioEventDefinition>(&toml::to_string(&data).unwrap()).unwrap(),
        data
    );
}

#[test]
fn seeking_during_a_bridge_preserves_live_control_of_the_departing_instrument() {
    let mut h = Harness::new(16);
    h.clip("bridge", 1000);
    let id = begin(&mut h, authored());
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(82 - 16);
    h.tick();
    h.events.set_timeline_position(id, 0.125).unwrap();
    h.tick();
    h.render(16);
    h.tick();
    assert_eq!(h.events.instance(id).unwrap().retiring.len(), 1);
    h.events.set_volume(id, 0.5).unwrap();
    h.tick();
    near(h.render(16)[0], 0.0625 * 79.0 / 96.0);
    h.render(160);
    h.tick();
    assert!(h.events.instance(id).unwrap().error().is_none());
    assert!((h.events.timeline_position(id) - (0.125 + 96.0 / 48_000.0)).abs() < 1e-8);
    assert!(
        !h.events
            .drain_notices()
            .any(|notice| matches!(notice, AudioNotice::Marker { marker: 1, .. }))
    );
}

#[test]
fn both_bridge_edges_overlap_for_the_authored_fade_duration() {
    let mut h = Harness::with_config(
        AudioConfig {
            physical_voices: 2,
            virtual_voices: 3,
            ..Default::default()
        },
        16,
    );
    h.clip("bridge", 2000);
    let mut data = authored();
    data.timeline.transitions[0].bridge_seconds = Some(0.004);
    data.timeline.transitions[0].fade = Fade::linear(0.002);
    let id = begin(&mut h, data);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    for (frame, pair) in h.render(512).as_chunks::<2>().0.iter().enumerate() {
        let sample = 16 + frame;
        let expected = if (50..146).contains(&sample) {
            0.5 - 0.375 * (sample - 49) as f32 / 96.0
        } else if (146..242).contains(&sample) {
            0.125
        } else if (242..338).contains(&sample) {
            0.125 + 0.375 * (sample - 241) as f32 / 96.0
        } else {
            0.5
        };
        for value in pair {
            near(*value, expected);
        }
    }
    h.tick();
    assert_eq!(
        h.events
            .transition_status(id)
            .unwrap()
            .unwrap()
            .start_sample,
        Some(242)
    );
    assert_eq!(h.audio.voice_pool.virtual_count(), 1);
}

#[test]
fn late_bridge_and_destination_data_follow_the_selected_policy() {
    use TransitionLatePolicy::{KeepDeadline, WaitForReady};
    for member in [0, 1] {
        for policy in [WaitForReady, KeepDeadline] {
            let mut h = Harness::new(16);
            h.clip("bridge", 2000);
            let id = begin(&mut h, authored());
            h.events
                .trigger_transition(id, "to-chorus", Some(policy))
                .unwrap();
            h.tick();
            let mut producer =
                super::super::layer_stream_seek::delay_replacement(&mut h, id, member);
            for (frame, pair) in h.render(256).as_chunks::<2>().0.iter().enumerate() {
                let sample = frame + 16;
                let expected = if policy == WaitForReady || sample < 50 {
                    0.5
                } else if member == 0 && sample < 146 {
                    0.125
                } else {
                    0.0
                };
                for value in pair {
                    near(*value, expected);
                }
            }
            h.tick();
            let source_end = if policy == WaitForReady { 272.0 } else { 50.0 };
            assert!((h.events.timeline_position(id) - source_end / 48_000.0).abs() < 1e-8);
            producer.write_interleaved(&[0.5; 1400]);
            let destination = if policy == KeepDeadline && member == 0 {
                272
            } else {
                368
            };
            for (frame, pair) in h.render(200).as_chunks::<2>().0.iter().enumerate() {
                let expected = if 272 + frame < destination {
                    0.125
                } else {
                    0.5
                };
                for value in pair {
                    near(*value, expected);
                }
            }
            h.tick();
            assert_eq!(
                h.events
                    .transition_status(id)
                    .unwrap()
                    .unwrap()
                    .start_sample,
                Some(destination as u64)
            );
        }
    }
}

#[test]
fn tempo_edits_retime_departure_then_leave_the_bridge_duration_fixed() {
    let mut h = Harness::new(16);
    h.clip("bridge", 2000);
    let mut data = authored();
    data.timeline.transitions[0].quantization = Quantization::NextBeat;
    let id = begin(&mut h, data);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(32);
    h.beat.set_bpm(240.0).unwrap();
    let departure = h.beat.sample_for_beat(1.0);
    let frames = (departure - h.beat.clock_sample()) as usize;
    h.render(frames + 32);
    h.tick();
    assert_eq!(
        h.events
            .transition_status(id)
            .unwrap()
            .unwrap()
            .start_sample,
        Some(departure + 96)
    );
    h.beat.set_bpm(60.0).unwrap();
    for value in h.render(64) {
        near(value, 0.125);
    }
    for value in h.render(48) {
        near(value, 0.5);
    }
    h.tick();
    assert_eq!(
        h.events
            .transition_status(id)
            .unwrap()
            .unwrap()
            .start_sample,
        Some(departure + 96)
    );
    assert!(h.events.drain_notices().any(|notice| notice
        == AudioNotice::Marker {
            event: id,
            marker: 1,
            dsp_sample: departure + 96,
        }));
}

#[test]
fn cancelling_before_departure_preserves_source_and_releases_bridge_resources() {
    let mut h = Harness::with_config(
        AudioConfig {
            physical_voices: 2,
            virtual_voices: 3,
            ..Default::default()
        },
        16,
    );
    h.clip("bridge", 1000);
    let id = begin(&mut h, authored());
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(1);
    assert!(h.events.cancel_transition(id).unwrap());
    h.tick();
    let status = h.events.transition_status(id).unwrap().unwrap();
    assert_eq!(status.phase, TransitionPhase::Cancelled);
    assert_eq!(status.start_sample, Some(146));
    for value in h.render(512) {
        near(value, 0.5);
    }
    h.tick();
    assert_eq!(h.audio.voice_pool.virtual_count(), 1);
    assert_eq!(h.engine.active_voices.len(), 1);
}
