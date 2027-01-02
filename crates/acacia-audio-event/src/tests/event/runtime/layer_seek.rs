use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;

pub(super) fn layered() -> AudioEventDefinition {
    let mut data = definition(Instrument::Layered {
        layers: vec![
            EventLayer {
                clip: "short".into(),
                volume: 1.0,
                playback_rate: 1.0,
                ..Default::default()
            },
            EventLayer {
                clip: "long".into(),
                volume: 1.0,
                playback_rate: 1.0,
                ..Default::default()
            },
        ],
    });
    data.timeline.markers = vec![
        Marker {
            name: "zero".into(),
            position_seconds: 0.0,
        },
        Marker {
            name: "cue".into(),
            position_seconds: 0.001,
        },
    ];
    data
}

pub(super) fn begin(h: &mut Harness) -> AudioEventId {
    let id = h.events.create(Arc::new(layered())).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    id
}

pub(super) fn level(value: f32, voices: f32) {
    let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * voices;
    assert!((value - expected).abs() < 1e-5, "{value} != {expected}");
}

#[test]
fn layered_seek_restarts_finished_layers_at_full_voice_capacity_and_rearms_markers() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            physical_voices: 2,
            virtual_voices: 2,
            ..Default::default()
        },
        1,
    );
    h.clip("short", 128);
    h.clip("long", 4096);
    let id = begin(&mut h);
    level(h.render(256)[255 * 2], 1.0);
    h.tick();
    h.events.drain_notices().for_each(drop);
    assert_eq!(h.events.instance(id).unwrap().voices.len(), 1);
    h.events.set_timeline_position(id, 0.0).unwrap();
    h.tick();
    assert_eq!(h.events.instance(id).unwrap().voices.len(), 2);
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
    let output = h.render(256);
    level(output[95 * 2], 0.0);
    level(output[191 * 2], 2.0);
    level(output[255 * 2], 1.0);
    h.tick();
    assert!(h.events.instance(id).unwrap().error().is_none());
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
    assert_eq!(notices, vec![(0, 352), (1, 400)]);
    assert!((h.events.timeline_position(id) - 160.0 / 48_000.0).abs() < 1e-8);
}

#[test]
fn failed_seek_submission_preserves_old_voices_then_retries_as_one_transition() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            physical_voices: 2,
            virtual_voices: 2,
            ..Default::default()
        },
        1,
    );
    h.clip("short", 4096);
    h.clip("long", 4096);
    let id = begin(&mut h);
    h.render(32);
    h.tick();
    let old: Vec<_> = h
        .events
        .instance(id)
        .unwrap()
        .voices
        .iter()
        .map(|voice| voice.id)
        .collect();
    h.audio.try_send(AudioCommand::SetMasterVolume { volume: 1.0 }).unwrap();
    h.events.set_timeline_position(id, 0.01).unwrap();
    h.tick();
    assert_eq!(
        h.events
            .instance(id)
            .unwrap()
            .voices
            .iter()
            .map(|voice| voice.id)
            .collect::<Vec<_>>(),
        old
    );
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
    level(h.render(32)[0], 2.0);
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    h.render(256);
    h.tick();
    assert!(h.events.instance(id).unwrap().error().is_none());
    for voice in &h.events.instance(id).unwrap().voices {
        assert!(
            (voice.monitor.position_seconds() - (480.0 + 160.0) / 48_000.0).abs() < 1e-8,
            "position: {}",
            voice.monitor.position_seconds()
        );
    }
}

#[test]
fn queued_seek_can_be_superseded_paused_edited_and_stopped() {
    let mut h = Harness::new(16);
    h.clip("short", 4800);
    h.clip("long", 4800);
    let id = begin(&mut h);
    h.render(16);
    h.tick();
    h.events.set_timeline_position(id, 0.02).unwrap();
    h.tick();
    h.render(16);
    h.events.set_timeline_position(id, 0.04).unwrap();
    h.tick();
    h.events.pause(id).unwrap();
    h.events.set_volume(id, 0.25).unwrap();
    h.tick();
    assert!(h.render(256).iter().all(|value| *value == 0.0));
    h.tick();
    assert!((h.events.timeline_position(id) - 0.04).abs() < 1e-8);
    h.events.resume(id).unwrap();
    h.tick();
    level(h.render(128)[127 * 2], 0.5);
    h.tick();
    for voice in &h.events.instance(id).unwrap().voices {
        assert!(
            (voice.monitor.position_seconds() - (1920.0 + 128.0) / 48_000.0).abs() < 1e-6,
            "position: {}",
            voice.monitor.position_seconds()
        );
    }
    h.events.set_timeline_position(id, 0.0).unwrap();
    h.tick();
    h.events.stop(id, AudioFade::linear(0.01)).unwrap();
    h.tick();
    h.render(240);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopping);
    h.render(240);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(h.engine.active_voices.is_empty());
}

#[test]
fn pending_transitions_retire_with_scheduled_voices_even_when_reclaims_are_full() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            physical_voices: 4,
            virtual_voices: 8,
            ..Default::default()
        },
        16,
    );
    h.clip("short", 256);
    h.clip("long", 256);
    let first = begin(&mut h);
    let second = begin(&mut h);
    h.render(16);
    for id in [first, second] {
        h.events.set_timeline_position(id, 0.004).unwrap();
    }
    h.tick();
    while let Ok(command) = h.receiver.try_recv() {
        h.engine.apply_command(command).unwrap();
    }
    for _ in 0..4 {
        h.audio
            .play(
                &h.clips["short"].get().unwrap(),
                &AudioPlayOptions {
                    start_at: Some((144).into()),
                    ..Default::default()
                },
            )
            .unwrap();
    }
    while let Ok(command) = h.receiver.try_recv() {
        h.engine.apply_command(command).unwrap();
    }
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
    let mut output = [0.0; 2048];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.render(&mut output, 1024, 2, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(h.engine.active_voices.is_empty());
    assert!(h.engine.scheduled_voices.is_empty());
    h.engine.drain_reclaims();
    h.engine.advance_clock(1024);
    h.tick();
    assert_eq!(h.events.state(first), EventState::Stopped);
    assert_eq!(h.events.state(second), EventState::Stopped);
}

#[test]
fn seeking_before_a_quantized_start_keeps_the_boundary_and_handles_past_end() {
    let mut h = Harness::new(8);
    h.clip("short", 480);
    h.clip("long", 4800);
    h.engine.advance_clock(100);
    let id = h.events.create(Arc::new(layered())).unwrap();
    h.events.start(id, Quantization::NextBeat).unwrap();
    h.tick();
    h.render(1);
    h.events.set_timeline_position(id, 0.02).unwrap();
    h.tick();
    let output = h.render(24_000);
    assert!(output[..23_899 * 2].iter().all(|sample| *sample == 0.0));
    level(output[23_995 * 2], 1.0);
    h.tick();
    h.events.set_timeline_position(id, 1.0).unwrap();
    h.tick();
    h.render(256);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(h.engine.active_voices.is_empty());
}

#[test]
fn transition_submission_swap_and_reclamation_do_not_allocate_on_the_callback() {
    let mut h = Harness::new(8);
    h.clip("short", 4096);
    h.clip("long", 4096);
    let id = begin(&mut h);
    h.render(16);
    h.tick();
    h.events.set_timeline_position(id, 0.01).unwrap();
    h.tick();
    let command = h.receiver.recv().unwrap();
    let mut output = [0.0; 1024];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.apply_command(command).unwrap();
        h.engine.render(&mut output, 512, 2, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(output.iter().any(|value| *value > 0.0));
    h.engine.drain_reclaims();
}
