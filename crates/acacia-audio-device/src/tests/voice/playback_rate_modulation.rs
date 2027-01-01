use crate::AudioState;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioVoiceId, clip::AudioClip};
use acacia_audio_effects::effects::AudioEffectConfig;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    command::AudioCommand, command::VoiceStart, config::AudioMixerSettings, state::options::AudioPlayOptions,
};
use acacia_audio_voice::voice::granular::engine::GranulatorInternal;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;
use acacia_audio_voice::{
    voice::granular::AudioGranularOptions, voice::modulation::AudioLfoWaveform,
    voice::modulation::AudioModulationCombination, voice::modulation::AudioModulationTarget,
    voice::modulation::AudioModulator, voice::monitor::AudioVoiceMonitor, voice::oscillator::AudioOscillatorOptions,
    voice::preset::AudioPreset, voice::source::VoiceSource, voice::stream::StreamingVoiceProducer,
    voice::stream::streaming_voice_with_latency,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
enum Source {
    Buffer,
    Stream,
    Oscillator,
    Granular,
}

fn fixed(value: f32) -> AudioModulator {
    AudioModulator::Random {
        min: value,
        max: value,
        rate_hz: 0.0,
        seed: 123,
        target: AudioModulationTarget::PlaybackRate,
        combination: AudioModulationCombination::Multiply,
    }
}

fn ramp() -> AudioModulator {
    AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Saw,
        frequency_hz: 1000.0,
        phase: 0.0,
        min: 1.0,
        max: 2.0,
        target: AudioModulationTarget::PlaybackRate,
        combination: AudioModulationCombination::Multiply,
    }
}

fn engine(
    source: Source,
    playback_rate: f32,
    modulator: Option<AudioModulator>,
) -> (MixerEngine, AudioVoiceMonitor, Option<StreamingVoiceProducer>) {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let data: Arc<[f32]> = (0..8192).map(|frame| (frame as f32 * 0.03).sin()).collect();
    let monitor = AudioVoiceMonitor::new(
        &[72.0 / 48_000.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut start = VoiceStart {
        playback_rate,
        monitor: Some(monitor.clone()),
        ..Default::default()
    };
    start.modulators[0] = modulator;
    let voice_id = AudioVoiceId::from_raw(1);
    let mut producer = None;
    let command = match source {
        Source::Buffer => AudioCommand::PlayVoice {
            voice_id,
            source: VoiceSource::Buffer,
            clip_data: data,
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start,
        },
        Source::Stream => {
            let (mut writer, stream) = streaming_voice_with_latency(48_000, 1, 500).unwrap();
            assert_eq!(writer.write_interleaved(&data), data.len());
            writer.finish();
            producer = Some(writer);
            AudioCommand::PlayStream {
                voice_id,
                stream,
                release: None,
                start,
            }
        }
        Source::Granular => AudioCommand::PlayGranular {
            voice_id,
            granular: acacia_audio_voice::voice::granular::Granulator::new(
                &AudioClip::buffered(data, 48_000, 1, 8192, 8192.0 / 48_000.0),
                AudioGranularOptions {
                    grain_seconds: 0.02,
                    grains_per_second: 200.0,
                    position_spread_seconds: 0.01,
                    ..Default::default()
                },
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
            start,
        },
        Source::Oscillator => AudioCommand::PlayOscillator {
            voice_id,
            oscillator: AudioOscillatorOptions::default(),
            start,
        },
    };
    mixer.apply_command(command).unwrap();
    (mixer, monitor, producer)
}

fn rendered(source: Source, playback_rate: f32, modulator: Option<AudioModulator>, chunk: usize) -> Vec<f32> {
    let (mut mixer, _, _producer) = engine(source, playback_rate, modulator);
    let mut output = vec![0.0; 1200];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for block in output.chunks_mut(chunk) {
            mixer.render(block, block.len(), 1, 48_000);
            mixer.advance_clock(block.len() as u64);
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(output.iter().all(|sample| sample.is_finite()));
    assert!(output.iter().any(|sample| sample.abs() > 0.25));
    output
}

#[test]
fn constant_playback_rate_modulation_matches_base_playback_rate_for_all_sources_and_obeys_limits() {
    for source in [Source::Buffer, Source::Stream, Source::Oscillator, Source::Granular] {
        for (base, multiplier, expected_playback_rate) in [(1.0, 1.5, 1.5), (2.0, 16.0, 4.0), (1.0, 0.0, 1.0 / 16.0)] {
            let expected = rendered(source, expected_playback_rate, None, 64);
            let actual = rendered(source, base, Some(fixed(multiplier)), 64);
            assert!(actual.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5));
        }
    }
}

#[test]
fn sample_rate_playback_rate_is_callback_independent_without_render_allocations() {
    for source in [Source::Buffer, Source::Stream, Source::Oscillator, Source::Granular] {
        let expected = rendered(source, 1.0, Some(ramp()), 1);
        for chunk in [3, 48, 64, 512, 1200] {
            assert_eq!(rendered(source, 1.0, Some(ramp()), chunk), expected);
        }
    }
    let buffer = rendered(Source::Buffer, 1.0, Some(ramp()), 64);
    let stream = rendered(Source::Stream, 1.0, Some(ramp()), 64);
    assert!(buffer.iter().zip(stream).all(|(a, b)| (a - b).abs() < 1e-5));
}

#[test]
fn source_position_and_markers_follow_integrated_playback_rate_and_pause_preserves_phase() {
    for source in [Source::Buffer, Source::Stream] {
        let (mut mixer, monitor, _producer) = engine(source, 1.0, Some(ramp()));
        let mut output = [0.0; 48];
        mixer.render(&mut output, 24, 1, 48_000);
        mixer.advance_clock(24);
        mixer
            .apply_command(AudioCommand::PauseVoice {
                voice_id: AudioVoiceId::from_raw(1),
            })
            .unwrap();
        mixer.render(&mut output, 48, 1, 48_000);
        mixer.advance_clock(48);
        assert_eq!(output, [0.0; 48]);
        mixer
            .apply_command(AudioCommand::ResumeVoice {
                voice_id: AudioVoiceId::from_raw(1),
            })
            .unwrap();
        mixer.render(&mut output, 24, 1, 48_000);
        mixer.advance_clock(24);
        let voice = mixer.active_voices.get(&AudioVoiceId::from_raw(1)).unwrap();
        assert!(((voice.playback_position as f64 + voice.resample_phase) - 71.5).abs() < 1e-5);
        assert!(monitor.read_marker().is_none());
        mixer.render(&mut output, 48, 1, 48_000);
        let marker = monitor.read_marker().unwrap();
        assert_eq!(marker.dsp_sample, 97);
        let voice = mixer.active_voices.get(&AudioVoiceId::from_raw(1)).unwrap();
        assert!(((voice.playback_position as f64 + voice.resample_phase) - 143.0).abs() < 1e-5);
    }
}

#[test]
fn gain_and_playback_rate_slots_advance_independently_and_removing_playback_rate_restores_base() {
    let (mut mixer, _, _) = engine(Source::Buffer, 1.0, Some(fixed(2.0)));
    mixer
        .apply_command(AudioCommand::SetVoiceModulator {
            initial_control: None,
            prepared: None,
            voice_id: AudioVoiceId::from_raw(1),
            slot: 1,
            modulator: Some(AudioModulator::Random {
                min: 0.5,
                max: 0.5,
                rate_hz: 0.0,
                seed: 0,
                target: AudioModulationTarget::Volume,
                combination: AudioModulationCombination::Multiply,
            }),
        })
        .unwrap();
    let mut output = [0.0; 32];
    mixer.render(&mut output, 32, 1, 48_000);
    let expected = rendered(Source::Buffer, 2.0, None, 32);
    assert!(output.iter().zip(expected).all(|(a, b)| (a - b * 0.5).abs() < 1e-5));
    assert_eq!(
        mixer
            .active_voices
            .get(&AudioVoiceId::from_raw(1))
            .unwrap()
            .playback_position,
        64
    );
    mixer
        .apply_command(AudioCommand::SetVoiceModulator {
            initial_control: None,
            prepared: None,
            voice_id: AudioVoiceId::from_raw(1),
            slot: 0,
            modulator: None,
        })
        .unwrap();
    mixer.render(&mut output, 32, 1, 48_000);
    assert_eq!(
        mixer
            .active_voices
            .get(&AudioVoiceId::from_raw(1))
            .unwrap()
            .playback_position,
        96
    );
}

#[test]
fn variable_playback_rate_wraps_source_loops_without_resetting_modulator_phase() {
    let render = |chunk: usize| {
        let (mut mixer, _, _) = engine(Source::Buffer, 1.0, Some(ramp()));
        mixer
            .apply_command(AudioCommand::SetVoiceLoop {
                voice_id: AudioVoiceId::from_raw(1),
                looping: true,
                loop_region: Some(4..11),
            })
            .unwrap();
        let mut output = vec![0.0; 384];
        for block in output.chunks_mut(chunk) {
            mixer.render(block, block.len(), 1, 48_000);
            mixer.advance_clock(block.len() as u64);
        }
        let voice = mixer.active_voices.get(&AudioVoiceId::from_raw(1)).unwrap();
        assert!((voice.playback_position as f64 + voice.resample_phase - 5.0).abs() < 1e-4);
        output
    };
    let expected = render(1);
    assert_eq!(render(64), expected);
    assert_eq!(render(384), expected);
}

#[test]
fn modulated_source_end_keeps_the_full_effect_tail_and_exact_finish_clock() {
    let render = |modulated: bool| {
        let config = AudioMixerSettings {
            mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(1);
        let mut audio = AudioState::new(tx, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        let mut data = vec![0.0; 17];
        data[0] = 1.0;
        let clip = AudioClip::buffered(data.into(), 48_000, 1, 17, 17.0 / 48_000.0);
        let voice = audio
            .play(
                &clip,
                &acacia_audio_mixer_control::preset::PresetPlayOptions {
                    options: AudioPlayOptions {
                        playback_rate: if modulated { 1.0 } else { 2.0 },
                        ..Default::default()
                    },
                    preset: Some(AudioPreset {
                        modulators: vec![modulated.then(|| fixed(2.0))],
                        effects: vec![
                            AudioEffectConfig::Delay {
                                time_ms: 1.0,
                                feedback: 0.0,
                                mix: 1.0,
                            }
                            .into(),
                        ],
                        ..Default::default()
                    }),
                },
            )
            .unwrap();
        let monitor = audio.voice_monitor(voice).unwrap();
        mixer.apply_command(rx.recv().unwrap()).unwrap();
        let mut output = [0.0; 128];
        mixer.render(&mut output, 128, 1, 48_000);
        assert_eq!(monitor.read().state, AudioRenderState::Finished);
        (output, monitor.read().dsp_sample)
    };
    let (expected, expected_end) = render(false);
    let (actual, actual_end) = render(true);
    assert!(actual.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5));
    assert_eq!(actual_end, expected_end);
    assert!(actual[48..].iter().any(|sample| sample.abs() > 0.1));
}

#[test]
fn playback_rate_modulation_callbacks_keep_fixed_render_capacity_at_all_voice_counts() {
    for voices in [1, 16, 64] {
        let config = AudioMixerSettings {
            physical_voices: voices,
            buffer_size: 512,
            ..Default::default()
        };
        let mut mixer = MixerEngine::new_from_config(&config);
        let data: Arc<[f32]> = (0..48_000).map(|i| (i as f32 * 0.03).sin()).collect();
        for id in 1..=voices {
            let mut start = VoiceStart {
                playback_rate: 1.1,
                looping: true,
                ..Default::default()
            };
            start.modulators[0] = Some(AudioModulator::Lfo {
                waveform: AudioLfoWaveform::Sine,
                frequency_hz: 5.0,
                phase: 0.0,
                min: 0.8,
                max: 1.2,
                target: AudioModulationTarget::PlaybackRate,
                combination: AudioModulationCombination::Multiply,
            });
            mixer
                .apply_command(AudioCommand::PlayVoice {
                    voice_id: AudioVoiceId::from_raw(id),
                    source: VoiceSource::Buffer,
                    clip_data: data.clone(),
                    clip_sample_rate: 48_000,
                    clip_channels: 1,
                    start,
                })
                .unwrap();
        }
        let mut output = [0.0; 512];
        for _ in 0..8 {
            mixer.render(&mut output, 512, 1, 48_000);
        }
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            for _ in 0..128 {
                mixer.render(&mut output, 512, 1, 48_000);
                mixer.advance_clock(512);
                std::hint::black_box(&output);
            }
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        assert!(output.iter().all(|sample| sample.is_finite()));
    }
}

#[test]
fn maximum_rate_and_channel_playback_rate_blocks_keep_fixed_render_capacity() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    mixer
        .prepare_render(acacia_audio_core::RenderLimits::new(512, 8), 48_000)
        .unwrap();
    let mut start = VoiceStart {
        looping: true,
        ..Default::default()
    };
    start.modulators[0] = Some(AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Square,
        frequency_hz: 1000.0,
        phase: 0.0,
        min: 1.0 / 16.0,
        max: 4.0,
        target: AudioModulationTarget::PlaybackRate,
        combination: AudioModulationCombination::Multiply,
    });
    mixer
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: vec![0.25; 17 * 8].into(),
            clip_sample_rate: 192_000,
            clip_channels: 8,
            start,
        })
        .unwrap();
    let mut output = [0.0; 1024 * 8];
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for _ in 0..4 {
            mixer.render(&mut output, 1024, 8, 48_000);
            mixer.advance_clock(1024);
        }
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert!(output.iter().all(|sample| (*sample - 0.25).abs() < 1e-5));
}

#[test]
fn playback_rate_combinations_apply_in_order_to_every_source_type() {
    for source in [Source::Buffer, Source::Stream, Source::Oscillator, Source::Granular] {
        for replace in [false, true] {
            let (mut mixer, _, _producer) = engine(
                source,
                1.5,
                Some(fixed(-0.5).with_combination(AudioModulationCombination::Add)),
            );
            mixer
                .apply_command(AudioCommand::SetVoiceModulator {
                    initial_control: None,
                    prepared: None,
                    voice_id: AudioVoiceId::from_raw(1),
                    slot: 1,
                    modulator: Some(fixed(2.0)),
                })
                .unwrap();
            if replace {
                mixer
                    .apply_command(AudioCommand::SetVoiceModulator {
                        initial_control: None,
                        prepared: None,
                        voice_id: AudioVoiceId::from_raw(1),
                        slot: 2,
                        modulator: Some(fixed(3.0).with_combination(AudioModulationCombination::Replace)),
                    })
                    .unwrap();
            }
            let mut output = [0.0; 1200];
            for block in output.chunks_mut(13) {
                mixer.render(block, block.len(), 1, 48_000);
                mixer.advance_clock(block.len() as u64);
            }
            let expected = rendered(source, if replace { 3.0 } else { 2.0 }, None, 13);
            assert!(output.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-6));
        }
    }
}
