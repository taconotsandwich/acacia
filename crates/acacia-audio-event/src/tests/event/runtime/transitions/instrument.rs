use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AssetReferences;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::Validate;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Region;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::transition_status::AudioTransitionPhase;

fn authored(layered: bool) -> AudioEventDefinition {
    let mut data = with_transition(layered);
    data.timeline.transitions[0].instrument = Some(EventLayer {
        clip: "sting".into(),
        volume: 0.25,
        playback_rate: 1.0,
        ..Default::default()
    });
    data
}

fn near(value: f32, mono: f32) {
    let expected = mono * std::f32::consts::FRAC_1_SQRT_2;
    assert!((value - expected).abs() < 1e-6, "{value} != {expected}");
}

#[test]
fn transition_instrument_starts_from_zero_on_the_destination_boundary() {
    for layered in [false, true] {
        let mut h = Harness::new(32);
        h.clip("sting", 6000);
        let mut data = authored(layered);
        data.timeline.transitions[0].fade = AudioFade::IMMEDIATE;
        let id = begin(&mut h, data);
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        let instrument = h
            .events
            .instance(id)
            .unwrap()
            .transition
            .as_ref()
            .unwrap()
            .instrument_voice
            .as_ref()
            .unwrap()
            .monitor
            .clone();
        let base = if layered { 1.0 } else { 0.5 };
        for value in h.render(24_000 - 16) {
            near(value, base);
        }
        let mut output = [0.0; 128];
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            h.engine.render(&mut output, 64, 2, 48_000);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        for value in output {
            near(value, base + 0.125);
        }
        h.engine.advance_clock(64);
        h.tick();
        assert_eq!(h.events.instance(id).unwrap().retiring.len(), 1);
        assert!((instrument.position_seconds() - 64.0 / 48_000.0).abs() < 1e-8);
        h.render(5936);
        h.tick();
        assert_eq!(instrument.read().state, AudioRenderState::Finished);
        assert_eq!(instrument.read().dsp_sample, 30_000);
        assert!((h.events.timeline_position(id) - 0.875).abs() < 1e-8);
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
        assert_eq!(markers, [(0, 4800), (1, 24_000), (2, 24_048)]);
    }
}

#[test]
fn transition_instrument_tail_follows_controls_and_never_inherits_event_loops() {
    let mut h = Harness::new(32);
    h.clip("sting", 192);
    let mut data = authored(false);
    data.timeline.transitions[0].quantization = Quantization::Immediate;
    data.timeline.transitions[0].fade = AudioFade::IMMEDIATE;
    data.timeline.loop_region = Some(Region {
        name: "loop".into(),
        start: 0.0,
        end: 0.5,
    });
    let id = begin(&mut h, data);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    let instrument = h
        .events
        .instance(id)
        .unwrap()
        .transition
        .as_ref()
        .unwrap()
        .instrument_voice
        .as_ref()
        .unwrap()
        .monitor
        .clone();
    h.render(48);
    h.tick();
    h.events.pause(id).unwrap();
    h.events.set_volume(id, 0.5).unwrap();
    h.tick();
    assert!(h.render(128).iter().all(|value| *value == 0.0));
    h.events.resume(id).unwrap();
    h.tick();
    for value in h.render(144) {
        near(value, 0.3125);
    }
    assert_eq!(instrument.read().state, AudioRenderState::Finished);
    h.tick();
    assert!(h.events.instance(id).unwrap().retiring.is_empty());
    for value in h.render(256) {
        near(value, 0.25);
    }
}

#[test]
fn cancellation_and_supersession_release_every_prepared_instrument_slot() {
    for supersede in [false, true] {
        let mut h = Harness::with_config(
            AudioMixerSettings {
                virtual_voices: 3,
                ..Default::default()
            },
            16,
        );
        h.clip("sting", 192);
        let mut data = authored(false);
        let mut next = data.timeline.transitions[0].clone();
        next.name = "now".into();
        next.quantization = Quantization::Immediate;
        data.timeline.transitions.push(next);
        let id = begin(&mut h, data);
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        let instrument = h
            .events
            .instance(id)
            .unwrap()
            .transition
            .as_ref()
            .unwrap()
            .instrument_voice
            .as_ref()
            .unwrap()
            .monitor
            .clone();
        h.render(16);
        if supersede {
            h.events.trigger_transition(id, "now", None).unwrap();
        } else {
            assert!(h.events.cancel_transition(id).unwrap());
        }
        h.tick();
        h.render(256);
        h.tick();
        assert_eq!(instrument.read().state, AudioRenderState::Stopped);
        assert_eq!(h.audio.voice_pool.virtual_count(), 1);
        assert_eq!(h.engine.active_voices.len(), 1);
        assert_eq!(
            h.events.transition_status(id).unwrap().unwrap().phase,
            if supersede {
                AudioTransitionPhase::Started
            } else {
                AudioTransitionPhase::Cancelled
            }
        );
    }
}

#[test]
fn delayed_instrument_data_holds_the_whole_destination_group() {
    let mut h = Harness::new(16);
    h.clip("sting", 4096);
    let mut data = authored(false);
    data.timeline.transitions[0].quantization = Quantization::NextTick;
    let id = begin(&mut h, data);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    let mut producer = super::super::layer_stream_seek::delay_replacement(&mut h, id, 1);
    for value in h.render(256) {
        near(value, 0.5);
    }
    h.tick();
    assert_eq!(
        h.events.transition_status(id).unwrap().unwrap().phase,
        AudioTransitionPhase::WaitingForData
    );
    producer.write_interleaved(&[0.5; 1200]);
    let output = h.render(128);
    near(output[254], 0.625);
    h.tick();
    assert_eq!(h.events.transition_status(id).unwrap().unwrap().start_sample, Some(272));
    assert!((h.events.timeline_position(id) - (0.75 + 128.0 / 48_000.0)).abs() < 1e-8);
}

#[test]
fn loading_instrument_assets_preserves_the_source_and_selected_deadline() {
    let mut h = Harness::new(16);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    h.clips.insert("sting".into(), handle.clone());
    let id = begin(&mut h, authored(false));
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    for value in h.render(25_000) {
        near(value, 0.5);
    }
    h.tick();
    let status = h.events.transition_status(id).unwrap().unwrap();
    assert_eq!(status.phase, AudioTransitionPhase::Preparing);
    assert_eq!(status.start_sample, Some(24_000));
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(vec![0.5; 192].into(), 48_000, 1, 192, 0.004),
    );
    h.tick();
    h.render(128);
    h.tick();
    assert_eq!(
        h.events.transition_status(id).unwrap().unwrap().start_sample,
        Some(25_016)
    );
}

#[test]
fn sixteen_destination_layers_can_start_with_one_instrument() {
    let mut h = Harness::new(64);
    h.clip("sting", 192);
    let mut data = authored(true);
    data.instrument = Instrument::Layered {
        layers: vec![
            EventLayer {
                clip: "short".into(),
                volume: 1.0 / 16.0,
                playback_rate: 1.0,
                ..Default::default()
            };
            16
        ],
    };
    data.timeline.transitions[0].quantization = Quantization::Immediate;
    let id = begin(&mut h, data);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    assert_eq!(h.audio.voice_pool.virtual_count(), 33);
    let output = h.render(128);
    near(output[254], 0.625);
    h.tick();
    assert_eq!(h.engine.active_voices.len(), 17);
}

#[test]
fn instrument_asset_paths_and_values_roundtrip_and_validate() {
    let data = authored(true);
    let encoded = toml::to_string(&data).unwrap();
    assert_eq!(toml::from_str::<AudioEventDefinition>(&encoded).unwrap(), data);
    assert_eq!(
        AudioEventDefinition::from_value(acacia_binary::to_value(&data).unwrap()).unwrap(),
        data
    );
    let mut rewritten = data.clone();
    for reference in rewritten.asset_references_mut() {
        *reference = format!("audio/{reference}");
    }
    assert_eq!(
        rewritten.timeline.transitions[0].instrument.as_ref().unwrap().clip,
        "audio/sting"
    );
    for change in 0..3 {
        let mut invalid = data.clone();
        let instrument = invalid.timeline.transitions[0].instrument.as_mut().unwrap();
        match change {
            0 => instrument.clip.clear(),
            1 => instrument.volume = f32::NAN,
            _ => instrument.playback_rate = 0.0,
        }
        assert!(invalid.validate().is_err());
    }
}

#[test]
fn a_stale_format_rejects_the_instrument_group_without_stopping_the_source() {
    let mut h = Harness::new(16);
    h.clip("sting", 192);
    let id = begin(&mut h, authored(false));
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    let instrument = h
        .events
        .instance(id)
        .unwrap()
        .transition
        .as_ref()
        .unwrap()
        .instrument_voice
        .as_ref()
        .unwrap()
        .monitor
        .clone();
    let AudioCommand::TransitionGroup(mut group) = h.receiver.recv().unwrap() else {
        panic!("transition group");
    };
    group.rate = 44_100;
    let mut output = [0.0; 256];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.apply_command(AudioCommand::TransitionGroup(group)).unwrap();
        h.engine.render(&mut output, 128, 2, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for value in output {
        near(value, 0.5);
    }
    h.engine.advance_clock(128);
    h.tick();
    assert_eq!(instrument.read().state, AudioRenderState::Rejected);
    assert_eq!(
        h.events.transition_status(id).unwrap().unwrap().phase,
        AudioTransitionPhase::Rejected
    );
    assert_eq!(h.events.state(id), EventState::Playing);
    assert_eq!(h.audio.voice_pool.virtual_count(), 1);
}
