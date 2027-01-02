use super::*;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::RenderLimits;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_mixer::config::AudioSendConfig;
use acacia_audio_mixer::config::AudioSidechainConfig;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationInternal;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_voice::voice::source::VoiceSource;

fn play(engine: &mut MixerEngine, id: u32, bus: u32, value: f32) {
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(id),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([value; 128]),
            clip_sample_rate: 1000,
            clip_channels: 1,
            start: VoiceStart {
                bus: AudioBusId::from_raw(bus),
                ..Default::default()
            },
        })
        .unwrap();
}

fn solo(engine: &mut MixerEngine, bus: u32, soloed: bool) {
    engine
        .apply_command(AudioCommand::SetBusSolo {
            bus_id: AudioBusId::from_raw(bus),
            soloed,
        })
        .unwrap();
}

fn render(engine: &mut MixerEngine, expected: f32) {
    let mut output = [0.0; 4];
    engine.render(&mut output, 4, 1, 1000);
    engine.advance_clock(4);
    for sample in output {
        close(sample, expected);
    }
}

#[test]
fn additive_solo_keeps_subtrees_sends_and_return_inputs_without_leaking_shared_parent_inputs() {
    let mut config = config(vec![bus("A"), bus("A/Child"), bus("B"), bus("Return")]);
    config.sends = vec![
        AudioSendConfig {
            source: "A/Child".into(),
            target: "Return".into(),
            level: 0.5,
            tap: AudioSendTap::PreFader,
        },
        AudioSendConfig {
            source: "B".into(),
            target: "Return".into(),
            level: 0.25,
            tap: AudioSendTap::PostFader,
        },
    ];
    let mut engine = MixerEngine::new_from_config(&config);
    for (id, value) in [(1, 0.01), (2, 0.02), (3, 0.04), (4, 0.08), (0, 0.16)] {
        play(&mut engine, id, id, value);
    }
    render(&mut engine, 0.33);
    solo(&mut engine, 1, true);
    render(&mut engine, 0.04);
    assert_eq!(
        engine
            .active_voices
            .get(&AudioVoiceId::from_raw(3))
            .unwrap()
            .playback_position,
        8
    );
    solo(&mut engine, 3, true);
    render(&mut engine, 0.09);
    solo(&mut engine, 1, false);
    solo(&mut engine, 3, false);
    solo(&mut engine, 4, true);
    render(&mut engine, 0.10);
    engine
        .apply_command(AudioCommand::SetBusMute {
            bus_id: AudioBusId::from_raw(4),
            muted: true,
        })
        .unwrap();
    render(&mut engine, 0.0);
    engine
        .apply_command(AudioCommand::SetBusMute {
            bus_id: AudioBusId::from_raw(4),
            muted: false,
        })
        .unwrap();
    solo(&mut engine, 0, true);
    render(&mut engine, 0.33);
    solo(&mut engine, 0, false);
    solo(&mut engine, 4, false);
    render(&mut engine, 0.33);
}

#[test]
fn voice_sends_keep_selected_returns_and_live_changes_rebuild_the_solo_paths() {
    let config = config(vec![bus("A"), bus("B"), bus("Return")]);
    let mut engine = MixerEngine::new_from_config(&config);
    play(&mut engine, 1, 1, 0.1);
    play(&mut engine, 2, 2, 0.2);
    play(&mut engine, 3, 3, 0.4);
    for id in [1, 2] {
        engine
            .apply_command(AudioCommand::SetVoiceSend {
                voice_id: AudioVoiceId::from_raw(id),
                send: acacia_audio_voice::voice::routing::VoiceSend {
                    bus: AudioBusId::from_raw(3),
                    level: 0.5,
                    tap: AudioSendTap::PostFader,
                },
            })
            .unwrap();
    }
    solo(&mut engine, 1, true);
    render(&mut engine, 0.15);
    solo(&mut engine, 1, false);
    solo(&mut engine, 3, true);
    render(&mut engine, 0.55);
    engine
        .apply_command(AudioCommand::SetVoiceSend {
            voice_id: AudioVoiceId::from_raw(2),
            send: acacia_audio_voice::voice::routing::VoiceSend {
                bus: AudioBusId::from_raw(3),
                level: 0.0,
                tap: AudioSendTap::PostFader,
            },
        })
        .unwrap();
    render(&mut engine, 0.45);
    solo(&mut engine, 3, false);
    solo(&mut engine, 1, true);
    engine
        .apply_command(AudioCommand::SetBusSend {
            source: AudioBusId::from_raw(1),
            target: AudioBusId::from_raw(2),
            level: 0.5,
            tap: AudioSendTap::PostFader,
        })
        .unwrap();
    // B is now a return for A; B's own voice must not leak into the selected mix.
    render(&mut engine, 0.20);
}

#[test]
fn unsoloed_sidechain_keys_keep_processing_and_solo_does_not_pause_sources() {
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
    let mut engine = MixerEngine::new_from_config(&config);
    play(&mut engine, 1, 1, 1.0);
    play(&mut engine, 2, 2, 1.0);
    solo(&mut engine, 1, true);
    render(&mut engine, 10.0_f32.powf(-0.5));
    assert_eq!(
        engine
            .active_voices
            .get(&AudioVoiceId::from_raw(2))
            .unwrap()
            .playback_position,
        4
    );
}

#[test]
fn solo_uses_layout_indices_for_sparse_ids_and_the_last_supported_bus() {
    let config = config(
        (0..63)
            .map(|index| AudioBusConfig {
                id: Some(1000 + index),
                ..bus(&format!("Bus{index}"))
            })
            .collect(),
    );
    let mut engine = MixerEngine::new_from_config(&config);
    play(&mut engine, 1, 1000, 0.1);
    play(&mut engine, 2, 1062, 0.2);
    solo(&mut engine, 1062, true);
    render(&mut engine, 0.2);
    solo(&mut engine, 1062, false);
    render(&mut engine, 0.3);
}

#[test]
fn solo_discards_excluded_delay_history_and_callback_changes_do_not_allocate() {
    let config = config(vec![bus("A")]);
    let mut engine = MixerEngine::new_from_config(&config);
    engine.prepare_render(RenderLimits::new(4, 1), 1000).unwrap();
    let compensation = acacia_audio_mixer::mixer::compensation::LatencyCompensation::new(
        8,
        &acacia_audio_core::AudioSpeakerLayout::mono(),
        engine.graph.limits.max_frames,
        1000,
        config.physical_voices as usize,
        &engine.graph.layout,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    engine
        .apply_command(AudioCommand::SetLatencyCompensation {
            compensation: Some(compensation),
        })
        .unwrap();
    play(&mut engine, 1, 1, 0.1);
    let mut impulse = [0.0; 128];
    impulse[0] = 1.0;
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(2),
            source: VoiceSource::Buffer,
            clip_data: Arc::from(impulse),
            clip_sample_rate: 1000,
            clip_channels: 1,
            start: VoiceStart::default(),
        })
        .unwrap();
    render(&mut engine, 0.0);
    let mut output = [0.0; 8];
    let operations = measure_memory_operations(|| {
        solo(&mut engine, 1, true);
        engine.render(&mut output, 8, 1, 1000);
        engine.advance_clock(8);
        solo(&mut engine, 1, false);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(&output[..4], &[0.0; 4]);
    for sample in &output[4..] {
        close(*sample, 0.1);
    }
    for _ in 0..4 {
        render(&mut engine, 0.1);
    }
    solo(&mut engine, 1, true);
    engine.reset_runtime_generation();
    assert!(engine.graph.buses.iter().all(|bus| !bus.soloed));
}
