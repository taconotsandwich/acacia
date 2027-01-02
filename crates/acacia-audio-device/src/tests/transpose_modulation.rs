use acacia_audio_clock::AudioFade;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_pcm::engine::pcm_stream_voice;

use super::*;
use acacia_audio_voice::voice::time_stretch::processor::PreparedTimeStretchInternal;
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulationCombination,
    voice::modulation::AudioModulationTarget, voice::modulation::AudioModulator,
};

fn constant(value: f32) -> AudioModulator {
    AudioModulator::Random {
        min: value,
        max: value,
        rate_hz: 0.0,
        seed: 0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

fn preset(modulator: AudioModulator) -> AudioPreset {
    AudioPreset {
        modulators: vec![Some(modulator)],
        ..Default::default()
    }
}

fn assert_frequency(f: &mut Fixture, expected: f64) {
    let mut output = vec![0.0; 8_000];
    f.render(&mut output, 131);
    let hz = frequency(&output[4_000..]);
    assert!((hz / expected - 1.0).abs() < 0.03, "{hz} != {expected}");
}

#[test]
fn transpose_modulation_combines_in_slot_order_after_automation_and_restores_base() {
    let mut f = Fixture::new(16, 0, 64_000);
    f.audio.set_transpose_semitones(f.voice, -12.0).unwrap();
    let curve = f.schedule(&[point(0, 6.0)]).unwrap();
    let mut modulators = vec![
        Some(
            constant(0.5)
                .with_target(AudioModulationTarget::Transposition { amount: 12.0 })
                .with_combination(AudioModulationCombination::Add),
        ),
        Some(constant(-1.0).with_target(AudioModulationTarget::Transposition { amount: 1.0 })),
    ];
    f.audio
        .apply_preset(
            f.voice,
            &AudioPreset {
                modulators: modulators.clone(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_frequency(&mut f, 187.5);
    modulators.push(Some(
        constant(1.0)
            .with_target(AudioModulationTarget::Transposition { amount: 12.0 })
            .with_combination(AudioModulationCombination::Replace),
    ));
    f.audio
        .apply_preset(
            f.voice,
            &AudioPreset {
                modulators: modulators.clone(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_frequency(&mut f, 750.0);
    modulators.push(Some(
        constant(16.0)
            .with_target(AudioModulationTarget::Transposition { amount: f32::MAX })
            .with_combination(AudioModulationCombination::Add),
    ));
    f.audio
        .apply_preset(
            f.voice,
            &AudioPreset {
                modulators,
                ..Default::default()
            },
        )
        .unwrap();
    assert_frequency(&mut f, 1500.0);
    f.audio.apply_preset(f.voice, &AudioPreset::default()).unwrap();
    assert_frequency(&mut f, 375.0 * 2.0f64.sqrt());
    f.audio.cancel_automation(curve).unwrap();
    assert_frequency(&mut f, 187.5);
    assert_eq!(f.audio.time_stretch(f.voice).unwrap().tempo, 1.0);
    let monitor = f.audio.voice_monitor(f.voice).unwrap();
    assert!((monitor.position_seconds() * f64::from(RATE) - 40_000.0).abs() < 1e-6);
}

#[test]
fn transpose_modulation_is_callback_independent_with_playback_rate_and_pcm_streams() {
    for streaming in [false, true] {
        let run = |chunk| {
            let mut f = Fixture::new(8, if streaming { 48_000 } else { 31 }, 32_000);
            let mut stream = streaming.then(|| {
                let mut stream = f
                    .audio
                    .play_pcm_stream(
                        AudioPcmStreamOptions::default()
                            .with_sample_rate(RATE)
                            .with_channels(1)
                            .with_latency_ms(1_000),
                    )
                    .unwrap();
                let pcm: Vec<_> = (0..32_000)
                    .map(|i| (std::f32::consts::TAU * 375.0 * i as f32 / RATE as f32).sin() * 0.4)
                    .collect();
                assert_eq!(stream.write_interleaved(&pcm), pcm.len());
                stream.finish();
                f.voice = pcm_stream_voice(&stream);
                stream
            });
            f.audio
                .apply_preset(
                    f.voice,
                    &AudioPreset {
                        modulators: vec![
                            Some(AudioModulator::Lfo {
                                waveform: AudioLfoWaveform::Sine,
                                frequency_hz: 5.0,
                                phase: 0.25,
                                min: -1.0,
                                max: 1.0,
                                target: AudioModulationTarget::Transposition { amount: 12.0 },
                                combination: AudioModulationCombination::Add,
                            }),
                            Some(AudioModulator::Lfo {
                                waveform: AudioLfoWaveform::Triangle,
                                frequency_hz: 7.0,
                                phase: 0.0,
                                min: 0.8,
                                max: 1.2,
                                target: AudioModulationTarget::PlaybackRate,
                                combination: AudioModulationCombination::Multiply,
                            }),
                        ],
                        ..Default::default()
                    },
                )
                .unwrap();
            let mut output = vec![0.0; 34_000];
            f.render(&mut output, chunk);
            assert!(output.iter().any(|x| x.abs() > 0.01));
            if !streaming {
                assert!(output[..31].iter().all(|x| *x == 0.0));
            }
            if let Some(stream) = stream.as_mut() {
                assert!(stream.status().voice_finished);
            }
            let monitor = f.audio.voice_monitor(f.voice).unwrap();
            assert_eq!(monitor.read().state, AudioRenderState::Finished);
            assert!((monitor.position_seconds() * f64::from(RATE) - 32_000.0).abs() < 1e-6);
            output
        };
        let expected = run(1);
        for chunk in [13, 257] {
            assert_eq!(run(chunk), expected, "streaming={streaming}, chunk={chunk}");
        }
    }
}

#[test]
fn transpose_modulation_and_presets_prepare_atomically_and_reject_generators() {
    let modulator = constant(1.0)
        .with_target(AudioModulationTarget::Transposition { amount: 12.0 })
        .with_combination(AudioModulationCombination::Add);
    let preset = preset(modulator);
    {
        let mut f = Fixture::new(1, 0, 32_000);
        assert!(matches!(
            f.audio.apply_preset(f.voice, &preset),
            Err(AudioError::CommandQueueFull)
        ));
        assert_eq!(
            f.audio
                .modulator_handle(f.voice, 0)
                .unwrap()
                .map(|handle| f.audio.modulator(handle).unwrap()),
            None
        );
        assert_eq!(f.audio.time_stretch_lookahead_frames(f.voice).unwrap(), 0);
        f.drain();
        f.audio.apply_preset(f.voice, &preset).unwrap();
        assert_eq!(f.commands.len(), 1);
        assert_eq!(
            f.audio
                .modulator_handle(f.voice, 0)
                .unwrap()
                .map(|handle| f.audio.modulator(handle).unwrap()),
            Some(modulator)
        );
        assert!(f.audio.time_stretch_lookahead_frames(f.voice).unwrap() > 0);
        assert_frequency(&mut f, 750.0);
        f.audio.apply_preset(f.voice, &AudioPreset::default()).unwrap();
        assert_frequency(&mut f, 375.0);
    }
    let mut f = Fixture::with_preset(8, 0, 24_000, Some(preset.clone()));
    assert!(f.audio.time_stretch_lookahead_frames(f.voice).unwrap() > 0);
    assert_frequency(&mut f, 750.0);
    let oscillator = f
        .audio
        .play_oscillator(AudioOscillatorOptions::default(), &AudioPlayOptions::default())
        .unwrap();
    let queued = f.commands.len();
    for voice in [oscillator, AudioVoiceId::from_raw(u32::MAX)] {
        assert!(f.audio.apply_preset(voice, &preset).is_err());
        assert_eq!(f.commands.len(), queued);
    }
    assert!(
        f.audio
            .play_oscillator(
                AudioOscillatorOptions::default(),
                &acacia_audio_mixer_control::preset::PresetPlayOptions {
                    options: AudioPlayOptions::default(),
                    preset: Some(preset),
                }
            )
            .is_err()
    );
    for amount in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(
            f.audio
                .apply_preset(
                    f.voice,
                    &AudioPreset {
                        modulators: vec![Some(
                            constant(1.0)
                                .with_target(AudioModulationTarget::Transposition { amount })
                                .with_combination(AudioModulationCombination::Add)
                        )],
                        ..Default::default()
                    },
                )
                .is_err()
        );
        assert_eq!(f.commands.len(), queued);
    }
    f.drain();
}

#[test]
fn transpose_modulation_phase_and_processor_freeze_during_pause() {
    let run = |paused| {
        let mut f = Fixture::with_preset(
            8,
            0,
            24_000,
            Some(preset(AudioModulator::Lfo {
                waveform: AudioLfoWaveform::Saw,
                frequency_hz: 3.0,
                phase: 0.0,
                min: -1.0,
                max: 1.0,
                target: AudioModulationTarget::Transposition { amount: 12.0 },
                combination: AudioModulationCombination::Add,
            })),
        );
        let mut prefix = vec![0.0; 3_579];
        f.render(&mut prefix, 53);
        if paused {
            f.audio.pause(f.voice).unwrap();
            f.render(&mut prefix, 71);
            assert!(prefix.iter().all(|x| *x == 0.0));
            f.audio.resume(f.voice).unwrap();
        }
        let mut output = vec![0.0; 8_000];
        f.render(&mut output, 257);
        output
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn transpose_modulation_advances_through_stream_starvation_and_tape_stop() {
    for (streaming, primed) in [(false, false), (true, false), (true, true)] {
        let run = |wait| {
            let mut f = Fixture::new(8, if streaming { 48_000 } else { 0 }, 24_000);
            let mut stream = streaming.then(|| {
                let mut stream = f
                    .audio
                    .play_pcm_stream(
                        AudioPcmStreamOptions::default()
                            .with_sample_rate(RATE)
                            .with_channels(1)
                            .with_latency_ms(1_000),
                    )
                    .unwrap();
                f.voice = pcm_stream_voice(&stream);
                if primed {
                    // Reach the prebuffer threshold, then empty this generation.
                    assert_eq!(stream.write_interleaved(&[0.0; 12_000]), 12_000);
                    stream.flush().unwrap();
                }
                stream
            });
            f.audio
                .apply_preset(
                    f.voice,
                    &preset(AudioModulator::Lfo {
                        waveform: AudioLfoWaveform::Saw,
                        frequency_hz: RATE as f32 / 16_384.0,
                        phase: if wait || (streaming && !primed) { 0.0 } else { 0.25 },
                        min: -1.0,
                        max: 1.0,
                        target: AudioModulationTarget::Transposition { amount: 12.0 },
                        combination: AudioModulationCombination::Add,
                    }),
                )
                .unwrap();
            if wait {
                if !streaming {
                    f.audio.set_tape_speed(f.voice, 0.0, AudioFade::IMMEDIATE).unwrap();
                }
                let mut silence = vec![0.0; 4_096];
                f.render(&mut silence, 127);
                assert!(silence.iter().all(|x| *x == 0.0));
                assert_eq!(f.audio.voice_monitor(f.voice).unwrap().position_seconds(), 0.0);
                if !streaming {
                    f.audio.set_tape_speed(f.voice, 1.0, AudioFade::IMMEDIATE).unwrap();
                }
            }
            if let Some(stream) = stream.as_mut() {
                let pcm: Vec<_> = (0..24_000)
                    .map(|i| (std::f32::consts::TAU * 375.0 * i as f32 / RATE as f32).sin() * 0.4)
                    .collect();
                assert_eq!(stream.write_interleaved(&pcm), pcm.len());
            }
            let mut output = vec![0.0; 8_000];
            f.render(&mut output, 257);
            output
        };
        let expected = run(false);
        let actual = run(true);
        let mismatch = expected.iter().zip(&actual).position(|(a, b)| a != b);
        assert!(
            mismatch.is_none(),
            "streaming={streaming}, primed={primed}, first mismatch={:?}",
            mismatch.map(|i| (i, expected[i], actual[i]))
        );
    }
}

#[test]
fn unprepared_and_mismatched_transposition_commands_are_rejected_without_callback_drops() {
    let mut f = Fixture::new(8, 0, 24_000);
    f.drain();
    for prepared in [
        None,
        Some(
            acacia_audio_voice::voice::time_stretch::PreparedTimeStretch::new(
                AudioTimeStretchOptions::default(),
                2,
                RATE,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        ),
        Some(
            acacia_audio_voice::voice::time_stretch::PreparedTimeStretch::new(
                AudioTimeStretchOptions::default(),
                1,
                RATE / 2,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        ),
    ] {
        let command = AudioCommand::SetVoiceModulator {
            initial_control: None,
            voice_id: f.voice,
            slot: 0,
            modulator: Some(
                constant(1.0)
                    .with_target(AudioModulationTarget::Transposition { amount: 12.0 })
                    .with_combination(AudioModulationCombination::Add),
            ),
            prepared,
        };
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            f.engine.apply_command(command).unwrap();
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    }
    assert_eq!(f.engine.diagnostics().voices_rejected, 3);
    assert_frequency(&mut f, 375.0);
}
