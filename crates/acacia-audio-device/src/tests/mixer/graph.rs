use crate::{AudioMixer, AudioState};
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioVoiceId, RenderLimits};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::mixer::graph::BusGraph;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_mixer::{command::AudioCommand, command::VoiceStart};
use acacia_audio_mixer::{
    config::AudioBusConfig, config::AudioMasterConfig, config::AudioMixerSettings, config::AudioSendConfig,
    config::AudioSidechainConfig, config::AudioVcaConfig,
};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use std::sync::Arc;

#[path = "solo.rs"]
mod solo;

#[path = "ducking.rs"]
mod ducking;
#[path = "profile.rs"]
mod profile;

fn config(buses: Vec<AudioBusConfig>) -> AudioMixerSettings {
    AudioMixerSettings {
        sample_rate: 1000,
        buffer_size: 4,
        buses,
        ..Default::default()
    }
}
fn bus(name: &str) -> AudioBusConfig {
    AudioBusConfig {
        name: name.into(),
        ..Default::default()
    }
}
fn graph(config: &AudioMixerSettings) -> Box<BusGraph> {
    BusGraph::from_config(
        config,
        &RenderLimits::new(4, 1),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
}
fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}

#[test]
fn nested_paths_route_children_before_parents_with_explicit_ids() {
    let config = config(vec![
        AudioBusConfig {
            id: Some(42),
            volume_db: -6.0206,
            ..bus("Music")
        },
        bus("Music/Ambient"),
    ]);
    let mut graph = graph(&config);
    assert_eq!(graph.buses[2].parent, Some(AudioBusId::from_raw(42)));
    graph.buses[2].mix_buffer.fill(1.0);
    graph.process(4, 1, 1000, 0, None);
    for sample in graph.buses[0].mix_buffer.iter() {
        close(*sample, 0.5);
    }
}

#[test]
fn graph_rejects_bad_parents_ids_effect_capacity_and_cycles() {
    for buses in [
        vec![AudioBusConfig {
            parent: Some("Missing".into()),
            ..bus("A")
        }],
        vec![AudioBusConfig {
            id: Some(0),
            ..bus("A")
        }],
        vec![
            AudioBusConfig {
                id: Some(3),
                ..bus("A")
            },
            AudioBusConfig {
                id: Some(3),
                ..bus("B")
            },
        ],
        vec![
            AudioBusConfig {
                parent: Some("B".into()),
                ..bus("A")
            },
            AudioBusConfig {
                parent: Some("A".into()),
                ..bus("B")
            },
        ],
        vec![AudioBusConfig {
            effects: vec![AudioEffectConfig::Gain { gain_db: 0.0 }; 9],
            ..bus("A")
        }],
    ] {
        assert!(
            BusGraph::from_config(
                &config(buses),
                &RenderLimits::new(4, 1),
                &acacia_audio_core::AudioMemory::default()
            )
            .is_err()
        );
    }
    let config = config((0..64).map(|i| bus(&format!("B{i}"))).collect());
    assert!(
        BusGraph::from_config(
            &config,
            &RenderLimits::new(4, 1),
            &acacia_audio_core::AudioMemory::default()
        )
        .is_err()
    );
}

#[test]
fn sends_tap_after_effects_and_on_the_requested_side_of_fader() {
    for (tap, expected) in [(AudioSendTap::PreFader, 1.0), (AudioSendTap::PostFader, 0.5)] {
        let mut config = config(vec![
            AudioBusConfig {
                volume_db: -6.0206,
                effects: vec![AudioEffectConfig::Gain { gain_db: 6.0206 }],
                ..bus("A")
            },
            bus("Aux"),
        ]);
        config.sends.push(AudioSendConfig {
            source: "A".into(),
            target: "Aux".into(),
            level: 0.5,
            tap,
        });
        let mut graph = graph(&config);
        graph.buses[1].mix_buffer.fill(1.0);
        graph.process(4, 1, 1000, 0, None);
        close(graph.buses[2].mix_buffer[0], expected);
        close(graph.buses[0].mix_buffer[0], 1.0 + expected);
    }
}

#[test]
fn master_fader_and_effects_are_applied() {
    let mut config = config(vec![bus("A")]);
    config.master = AudioMasterConfig {
        volume_db: -6.0206,
        effects: vec![AudioEffectConfig::Gain { gain_db: -6.0206 }],
        ..Default::default()
    };
    let mut graph = graph(&config);
    graph.buses[1].mix_buffer.fill(1.0);
    graph.process(4, 1, 1000, 0, None);
    close(graph.buses[0].mix_buffer[0], 0.25);
}

#[test]
fn vca_fade_advances_once_per_frame_across_all_member_buses() {
    let mut config = config(vec![
        AudioBusConfig {
            vca: Some("Group".into()),
            ..bus("A")
        },
        AudioBusConfig {
            vca: Some("Group".into()),
            ..bus("B")
        },
    ]);
    config.vcas.push(AudioVcaConfig {
        name: "Group".into(),
        volume_db: 0.0,
    });
    let mut graph = graph(&config);
    graph.vcas[0].fade =
        acacia_audio_capture_api::FadeState::new_transition(0.0, 1.0, 4, acacia_audio_effects::CurveShape::EaseIn);
    graph.buses[1].mix_buffer.fill(1.0);
    graph.buses[2].mix_buffer.fill(1.0);
    graph.process(4, 1, 1000, 0, None);
    assert_eq!(&*graph.buses[1].mix_buffer, &*graph.buses[2].mix_buffer);
    assert_eq!(&*graph.buses[0].mix_buffer, &[0.125, 0.5, 1.125, 2.0]);
}

#[test]
fn live_send_and_sidechain_cycles_leave_previous_routing_intact() {
    let mut graph = graph(&config(vec![bus("A"), bus("B")]));
    assert!(graph.layout.set_send(
        AudioBusId::from_raw(1),
        AudioBusId::from_raw(2),
        1.0,
        AudioSendTap::PostFader
    ));
    let order = graph.layout.order;
    let sends = graph.layout.sends.to_vec();
    assert!(!graph.layout.set_send(
        AudioBusId::from_raw(2),
        AudioBusId::from_raw(1),
        1.0,
        AudioSendTap::PostFader
    ));
    assert_eq!(graph.layout.order, order);
    assert_eq!(&*graph.layout.sends, sends.as_slice());
    let duck = acacia_audio_mixer::config::SidechainDuck {
        key_bus: AudioBusId::from_raw(2),
        threshold_db: -20.0,
        ratio: 4.0,
        attack_ms: 0.0,
        release_ms: 0.0,
    };
    assert!(!graph.layout.set_sidechain(AudioBusId::from_raw(1), Some(duck)));
    assert!(graph.layout.routes[1].sidechain.is_none());
}

#[test]
fn sidechain_reads_key_post_fader_rms_before_processing_ducked_bus() {
    let config = config(vec![
        AudioBusConfig {
            sidechain: Some(AudioSidechainConfig {
                key_bus: "Key".into(),
                threshold_db: -20.0,
                ratio: 2.0,
                attack_seconds: 0.0,
                release_seconds: 0.0,
            }),
            ..bus("Music")
        },
        bus("Key"),
    ]);
    let mut graph = graph(&config);
    graph.buses[1].mix_buffer.fill(1.0);
    graph.buses[2].mix_buffer.fill(1.0);
    graph.process(4, 1, 1000, 0, None);
    close(graph.buses[1].mix_buffer[0], 10.0_f32.powf(-0.5));
    let meter = graph.buses[1].meter.read();
    close(meter.rms[0], graph.buses[1].mix_buffer[0]);
    assert_eq!(meter.channels, 1);
    close(meter.peak[1], 0.0);
}

#[test]
fn paused_ancestor_freezes_voice_position_and_resume_continues() {
    let config = config(vec![bus("Music"), bus("Music/Ambient")]);
    let mut engine = MixerEngine::new_from_config(&config);
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([1.0; 16]),
            clip_sample_rate: 1000,
            clip_channels: 1,
            start: VoiceStart {
                bus: AudioBusId::from_raw(2),
                ..Default::default()
            },
        })
        .unwrap();
    engine
        .apply_command(AudioCommand::SetBusPause {
            bus_id: AudioBusId::from_raw(1),
            paused: true,
        })
        .unwrap();
    let mut output = [0.0; 8];
    engine.render(&mut output, 4, 2, 1000);
    assert_eq!(output, [0.0; 8]);
    assert_eq!(
        engine
            .active_voices
            .get(&AudioVoiceId::from_raw(1))
            .unwrap()
            .playback_position,
        0
    );
    engine
        .apply_command(AudioCommand::SetBusPause {
            bus_id: AudioBusId::from_raw(1),
            paused: false,
        })
        .unwrap();
    engine.render(&mut output, 4, 2, 1000);
    assert!(output.iter().all(|v| *v > 0.0));
    assert_eq!(
        engine
            .active_voices
            .get(&AudioVoiceId::from_raw(1))
            .unwrap()
            .playback_position,
        4
    );
}

#[test]
fn control_mirror_changes_only_after_queue_accepts_command() {
    let config = config(vec![bus("A"), bus("B")]);
    let (tx, rx) = crossbeam_channel::bounded(1);
    let state = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
    mixer
        .set_bus_volume(AudioBusId::from_raw(1), 0.5, AudioFade::IMMEDIATE)
        .unwrap();
    assert!(
        mixer
            .set_bus_volume(AudioBusId::from_raw(1), 0.25, AudioFade::IMMEDIATE)
            .is_err()
    );
    assert!(
        mixer
            .set_send(
                AudioBusId::from_raw(1),
                AudioBusId::from_raw(2),
                0.5,
                AudioSendTap::PostFader
            )
            .is_err()
    );
    assert_eq!(mixer.bus(AudioBusId::from_raw(1)).unwrap().volume, 0.5);
    assert_eq!(mixer.sends().count(), 0);
    rx.try_recv().unwrap();
    mixer
        .set_send(
            AudioBusId::from_raw(1),
            AudioBusId::from_raw(2),
            0.5,
            AudioSendTap::PostFader,
        )
        .unwrap();
    assert_eq!(mixer.sends().count(), 1);
}

#[test]
fn rendering_graph_and_retiring_effects_never_allocate_or_free_on_callback() {
    let config = config(vec![
        AudioBusConfig {
            effects: vec![AudioEffectConfig::Gain { gain_db: -3.0 }],
            ..bus("A")
        },
        bus("B"),
    ]);
    let mut engine = MixerEngine::new_from_config(&config);
    let mut output = [0.0; 8];
    let replacement = AudioEffectConfig::Delay {
        time_ms: 1.0,
        feedback: 0.0,
        mix: 0.5,
    }
    .build(4, 2, 1000, &acacia_audio_core::AudioMemory::default())
    .unwrap();
    let replacement = acacia_audio_mixer::effects::chain::PreparedEffect::new(
        replacement,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let operations = measure_memory_operations(|| {
        engine
            .apply_command(AudioCommand::SetBusEffect {
                bypass: false,
                bus: AudioBusId::from_raw(1),
                slot: 0,
                effect: Some(replacement),
            })
            .unwrap();
        engine
            .apply_command(AudioCommand::SetBusSend {
                source: AudioBusId::from_raw(1),
                target: AudioBusId::from_raw(2),
                level: 0.5,
                tap: AudioSendTap::PostFader,
            })
            .unwrap();
        engine.render(&mut output, 4, 2, 1000);
        engine
            .apply_command(AudioCommand::SetBusEffect {
                bypass: false,
                bus: AudioBusId::from_raw(1),
                slot: 0,
                effect: None,
            })
            .unwrap();
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(engine.drain_reclaims(), 2);
}

#[test]
fn bus_fade_commands_reach_the_fader_at_exact_sample_positions() {
    let config = config(vec![bus("A")]);
    let mut engine = MixerEngine::new_from_config(&config);
    engine.prepare_render(RenderLimits::new(4, 1), 1000).unwrap();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([1.0; 16]),
            clip_sample_rate: 1000,
            clip_channels: 1,
            start: VoiceStart {
                bus: AudioBusId::from_raw(1),
                ..Default::default()
            },
        })
        .unwrap();
    engine
        .apply_command(AudioCommand::SetBusVolume {
            bus: AudioBusId::from_raw(1),
            volume: 0.0,
            fade: AudioFade::IMMEDIATE,
        })
        .unwrap();
    engine
        .apply_command(AudioCommand::SetBusVolume {
            bus: AudioBusId::from_raw(1),
            volume: 1.0,
            fade: AudioFade::s_curve(0.004),
        })
        .unwrap();
    let mut output = [0.0; 4];
    engine.render(&mut output, 4, 1, 1000);
    assert_eq!(output, [0.15625, 0.5, 0.84375, 1.0]);
}

#[test]
fn graph_replacement_retires_all_old_effects_without_callback_destruction() {
    let config = config(vec![AudioBusConfig {
        effects: vec![AudioEffectConfig::Gain { gain_db: -3.0 }],
        ..bus("A")
    }]);
    let mut engine = MixerEngine::new_from_config(&config);
    let resources = engine.render_resources().unwrap();
    let replacement = AudioMixer::reset_graph(&config, &resources, &acacia_audio_core::AudioMemory::default()).unwrap();
    let operations = measure_memory_operations(|| {
        engine
            .apply_command(AudioCommand::SetBusGraph { graph: replacement })
            .unwrap();
    });
    assert_eq!(operations, MemoryOperations::default());
    assert!(Arc::ptr_eq(&engine.graph.buses[1].meter, &resources.meters[1]));
    assert_eq!(engine.drain_reclaims(), 1);
}
