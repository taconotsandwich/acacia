use super::*;
use acacia_audio_clock::AudioAutomationTarget;
use acacia_audio_clock::AutomationCurve;
use acacia_audio_mixer::mixer::MixerEngine;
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

fn configure(mixer: &mut MixerEngine, spatial: bool, modulated: bool) {
    if spatial {
        mixer
            .apply_command(AudioCommand::SetVoicePosition {
                source_rotation: None,
                voice_id: AudioVoiceId::from_raw(1),
                position: glam::Vec3::NEG_Z,
            })
            .unwrap();
    }
    if !modulated {
        return;
    }
    mixer
        .apply_command(AudioCommand::SetAutomation {
            prepared: None,
            target: AudioAutomationTarget::VoicePan(AudioVoiceId::from_raw(1)),
            curve: AutomationCurve::new(&[point(0, 0.25)], &acacia_audio_core::AudioMemory::default()).unwrap(),
        })
        .unwrap();
    for (slot, modulator) in [
        AudioModulator::Lfo {
            waveform: AudioLfoWaveform::Saw,
            frequency_hz: 750.0,
            phase: 0.0,
            min: -2.0,
            max: 2.0,
            target: AudioModulationTarget::Pan,
            combination: AudioModulationCombination::Add,
        },
        constant(-1.0).with_target(AudioModulationTarget::Pan),
    ]
    .into_iter()
    .enumerate()
    {
        mixer
            .apply_command(AudioCommand::SetVoiceModulator {
                initial_control: None,
                prepared: None,
                voice_id: AudioVoiceId::from_raw(1),
                slot,
                modulator: Some(modulator),
            })
            .unwrap();
    }
}

fn render(mixer: &mut MixerEngine, output: &mut [f32], channels: usize) {
    let frames = output.len() / channels;
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer.render(output, frames, channels, 48_000);
        mixer.advance_clock(frames as u64);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
}

#[test]
fn pan_modulation_combines_after_automation_in_stereo_and_spatial_output() {
    for spatial in [false, true] {
        let run = |chunk: usize| {
            let mut mixer = constant_voice(Some(5));
            let mut reference = constant_voice(Some(5));
            configure(&mut mixer, spatial, true);
            configure(&mut reference, spatial, false);
            let mut output = [0.0; 512];
            let mut base = [0.0; 512];
            for block in output.chunks_mut(chunk * 2) {
                render(&mut mixer, block, 2);
            }
            for block in base.chunks_mut(chunk * 2) {
                render(&mut reference, block, 2);
            }
            for frame in 0..256 {
                if frame < 5 {
                    assert_eq!(&output[frame * 2..frame * 2 + 2], &[0.0, 0.0]);
                    continue;
                }
                let pan = (1.75 - ((frame - 5) % 64) as f32 / 16.0).clamp(-1.0, 1.0);
                let (left, right) = if spatial {
                    (
                        base[frame * 2] * (1.0 - pan.max(0.0)),
                        base[frame * 2 + 1] * (1.0 + pan.min(0.0)),
                    )
                } else {
                    let theta = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
                    (0.25 * theta.cos(), 0.25 * theta.sin())
                };
                assert_close(output[frame * 2], left);
                assert_close(output[frame * 2 + 1], right);
            }
            output
        };
        let expected = run(1);
        for chunk in [3, 64, 257] {
            assert_eq!(run(chunk), expected);
        }
    }
}

#[test]
fn pan_modulation_advances_without_stereo_and_freezes_on_pause() {
    for channels in [1, 4] {
        let mut mixer = constant_voice(None);
        mixer
            .prepare_render(acacia_audio_core::RenderLimits::new(8, channels), 48_000)
            .unwrap();
        configure(&mut mixer, false, true);
        let mut prefix = vec![0.0; 32 * channels];
        render(&mut mixer, &mut prefix, channels);
        mixer
            .apply_command(AudioCommand::PauseVoice {
                voice_id: AudioVoiceId::from_raw(1),
            })
            .unwrap();
        render(&mut mixer, &mut prefix, channels);
        assert!(prefix.iter().all(|value| *value == 0.0));
        mixer
            .apply_command(AudioCommand::ResumeVoice {
                voice_id: AudioVoiceId::from_raw(1),
            })
            .unwrap();
        mixer
            .prepare_render(acacia_audio_core::RenderLimits::new(8, 2), 48_000)
            .unwrap();
        let mut output = [0.0; 2];
        render(&mut mixer, &mut output, 2);
        let theta = 0.75 * std::f32::consts::FRAC_PI_4;
        assert_close(output[0], 0.25 * theta.cos());
        assert_close(output[1], 0.25 * theta.sin());
    }
}

#[test]
fn pan_replacement_and_removal_reveal_automation_then_latest_base() {
    let mut mixer = constant_voice(None);
    configure(&mut mixer, false, true);
    mixer
        .apply_command(AudioCommand::SetVoiceModulator {
            initial_control: None,
            prepared: None,
            voice_id: AudioVoiceId::from_raw(1),
            slot: 2,
            modulator: Some(
                constant(-1.0)
                    .with_target(AudioModulationTarget::Pan)
                    .with_combination(AudioModulationCombination::Replace),
            ),
        })
        .unwrap();
    mixer
        .apply_command(AudioCommand::SetVoicePan {
            voice_id: AudioVoiceId::from_raw(1),
            pan: 1.0,
        })
        .unwrap();
    let mut output = [0.0; 2];
    render(&mut mixer, &mut output, 2);
    assert_close(output[0], 0.25);
    assert_close(output[1], 0.0);
    for slot in 0..3 {
        mixer
            .apply_command(AudioCommand::SetVoiceModulator {
                initial_control: None,
                prepared: None,
                voice_id: AudioVoiceId::from_raw(1),
                slot,
                modulator: None,
            })
            .unwrap();
    }
    render(&mut mixer, &mut output, 2);
    let theta = 1.25 * std::f32::consts::FRAC_PI_4;
    assert_close(output[0], 0.25 * theta.cos());
    assert_close(output[1], 0.25 * theta.sin());
    mixer
        .apply_command(AudioCommand::SetAutomation {
            prepared: None,
            target: AudioAutomationTarget::VoicePan(AudioVoiceId::from_raw(1)),
            curve: AutomationCurve::default(),
        })
        .unwrap();
    render(&mut mixer, &mut output, 2);
    assert_close(output[0], 0.0);
    assert_close(output[1], 0.25);
}
