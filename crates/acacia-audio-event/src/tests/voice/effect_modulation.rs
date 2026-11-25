use acacia_audio_clock::SendTap;
use acacia_audio_core::{BusId, VoiceId, clip::AudioClip};
use acacia_audio_device::AudioState;
use acacia_audio_effects::{dsp::DspEffectConfig, dsp::DspEffectKind};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_audio_voice::{
    voice::modulation::LfoWaveform, voice::modulation::ModulationCombination,
    voice::modulation::ModulationTarget, voice::modulation::Modulator,
    voice::modulation::ModulatorSource, voice::monitor::PlaybackState, voice::preset::AudioPreset,
};
use std::sync::Arc;

#[path = "combination.rs"]
mod combination;

struct Harness {
    audio: AudioState,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    voice: VoiceId,
}

fn constant(value: f32) -> ModulatorSource {
    ModulatorSource::Random {
        min: value,
        max: value,
        rate_hz: 0.0,
        seed: 0,
    }
}

fn gain(amount: f32, source: ModulatorSource) -> Modulator {
    Modulator::effect_parameter(0, DspEffectKind::Gain, 0, amount, source)
}

fn saw() -> ModulatorSource {
    ModulatorSource::Lfo {
        waveform: LfoWaveform::Saw,
        frequency_hz: 250.0,
        phase: 0.0,
        min: 0.0,
        max: 1.0,
    }
}

impl Harness {
    fn new(
        samples: &[f32],
        looping: bool,
        effects: Vec<DspEffectConfig>,
        mods: Vec<Modulator>,
    ) -> Self {
        let config = AudioConfig {
            mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
            sample_rate: 1000,
            buffer_size: 64,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(32);
        let mut audio = AudioState::new(sender, &config);
        let engine = MixerEngine::new_from_config(&config);
        let clip = AudioClip::buffered(
            Arc::from(samples),
            1000,
            1,
            samples.len() as u64,
            samples.len() as f64 / 1000.0,
        );
        let voice = audio
            .play(
                &clip,
                &PlayOptions {
                    looping,
                    preset: Some(AudioPreset {
                        effects: effects.into_iter().map(Into::into).collect(),
                        modulators: mods.into_iter().map(Some).collect(),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .unwrap();
        Self {
            audio,
            engine,
            receiver,
            voice,
        }
    }

    fn render(&mut self, output: &mut [f32]) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            self.engine.render(output, output.len(), 1, 1000);
            self.engine.advance_clock(output.len() as u64);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    }

    fn sample(&mut self) -> f32 {
        let mut output = [0.0];
        self.render(&mut output);
        output[0]
    }
}

fn db(value: f32) -> f32 {
    10.0_f32.powf(value / 20.0)
}

#[test]
fn effect_modulation_sums_offsets_per_sample_and_preserves_base_values() {
    let render = |chunk| {
        let mut h = Harness::new(
            &[0.1; 4],
            true,
            vec![DspEffectConfig::Gain { gain_db: 3.0 }],
            vec![gain(3.0, constant(-1.0)), gain(6.0, saw())],
        );
        let handle = h.audio.effect_handle(h.voice, 0).unwrap();
        let mut output = [0.0; 1200];
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        for (frame, sample) in output.iter().enumerate() {
            let expected = 0.1 * db((frame % 4) as f32 * 1.5);
            assert!(
                (sample - expected).abs() < 1e-6,
                "frame {frame}: {sample} != {expected}"
            );
        }
        assert_eq!(
            h.audio
                .effect_param(handle, 0)
                .and_then(|value| value.float()),
            Some(3.0)
        );
        output
    };
    let expected = render(1);
    for chunk in [3, 64, 512, 1200] {
        assert_eq!(render(chunk), expected);
    }
}

#[test]
fn gate_hold_survives_callback_boundaries_with_modulated_parameters() {
    let render = |chunk| {
        let mut samples = [0.1; 128];
        samples[..8].fill(1.0);
        let mut h = Harness::new(
            &samples,
            false,
            vec![DspEffectConfig::Gate {
                threshold_db: -6.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                hold_ms: 0.0,
            }],
            vec![Modulator::effect_parameter(
                0,
                DspEffectKind::Gate,
                acacia_audio_effects::dsp::Gate::HOLD_MS,
                20.0,
                constant(1.0),
            )],
        );
        let mut output = [0.0; 128];
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        assert_eq!(&output[..8], &[1.0; 8]);
        assert_eq!(&output[8..28], &[0.1; 20]);
        assert_eq!(&output[28..], &[0.0; 100]);
        output
    };
    let expected = render(1);
    for chunk in [3, 32, 64, 128] {
        assert_eq!(render(chunk), expected);
    }
}

#[test]
fn live_base_edits_and_removing_modulators_restore_the_latest_base() {
    let mut h = Harness::new(
        &[0.1; 4],
        true,
        vec![DspEffectConfig::Gain { gain_db: 1.0 }],
        vec![gain(2.0, constant(1.0)), gain(3.0, constant(1.0))],
    );
    let handle = h.audio.effect_handle(h.voice, 0).unwrap();
    assert!((h.sample() - 0.1 * db(6.0)).abs() < 1e-6);
    h.audio.set_effect_param(handle, 0, 4.0).unwrap();
    assert_eq!(
        h.audio
            .effect_param(handle, 0)
            .and_then(|value| value.float()),
        Some(4.0)
    );
    assert!((h.sample() - 0.1 * db(9.0)).abs() < 1e-6);
    h.audio.set_modulator(h.voice, 0, None).unwrap();
    assert!((h.sample() - 0.1 * db(7.0)).abs() < 1e-6);
    h.audio.set_modulator(h.voice, 1, None).unwrap();
    assert!((h.sample() - 0.1 * db(4.0)).abs() < 1e-6);
}

#[test]
fn dormant_and_bypassed_effects_keep_phase_while_voice_and_bus_pause_freeze_it() {
    let mut h = Harness::new(&[0.1; 4], true, vec![], vec![gain(8.0, saw())]);
    assert_eq!(h.sample(), 0.1);
    let handle = h
        .audio
        .add_effect(h.voice, &DspEffectConfig::Gain { gain_db: 1.0 })
        .unwrap();
    assert!((h.sample() - 0.1 * db(3.0)).abs() < 1e-6);
    h.audio.pause(h.voice).unwrap();
    h.render(&mut [0.0; 13]);
    h.audio.resume(h.voice).unwrap();
    assert!((h.sample() - 0.1 * db(5.0)).abs() < 1e-6);
    h.engine
        .apply_command(AudioCommand::SetBusPause {
            bus_id: BusId(0),
            paused: true,
        })
        .unwrap();
    h.render(&mut [0.0; 13]);
    h.engine
        .apply_command(AudioCommand::SetBusPause {
            bus_id: BusId(0),
            paused: false,
        })
        .unwrap();
    assert!((h.sample() - 0.1 * db(7.0)).abs() < 1e-6);
    h.audio.set_effect_bypass(handle, true).unwrap();
    assert_eq!(h.sample(), 0.1);
    h.audio.set_effect_bypass(handle, false).unwrap();
    assert!((h.sample() - 0.1 * db(3.0)).abs() < 1e-6);
    h.audio.remove_effect(handle).unwrap();
    assert_eq!(h.audio.modulator_handle(h.voice, 0).unwrap(), None);
    let other = h
        .audio
        .add_effect(h.voice, &DspEffectConfig::Pan { pan: 0.0 })
        .unwrap();
    assert_eq!(h.sample(), 0.1);
    h.audio.remove_effect(other).unwrap();
    h.audio
        .add_effect(h.voice, &DspEffectConfig::Gain { gain_db: -1.0 })
        .unwrap();
    assert!((h.sample() - 0.1 * db(-1.0)).abs() < 1e-6);
}

#[test]
fn delay_modulation_preserves_the_echo_and_extends_an_active_tail_on_edit() {
    for extend in [false, true] {
        for chunk in [1, 3, 64] {
            let modulation = |amount| {
                Modulator::effect_parameter(
                    0,
                    DspEffectKind::Delay,
                    acacia_audio_effects::dsp::Delay::TIME_MS,
                    amount,
                    constant(1.0),
                )
            };
            let mut h = Harness::new(
                &[1.0],
                false,
                vec![DspEffectConfig::Delay {
                    time_ms: 1.0,
                    feedback: 0.0,
                    mix: 1.0,
                }],
                vec![modulation(20.0)],
            );
            let monitor = h.audio.voice_monitor(h.voice).unwrap();
            let mut output = [0.0; 64];
            for block in output[..8].chunks_mut(chunk) {
                h.render(block);
            }
            if extend {
                h.audio
                    .set_modulator(h.voice, 0, Some(modulation(40.0)))
                    .unwrap();
            }
            for block in output[8..].chunks_mut(chunk) {
                h.render(block);
            }
            let echo = if extend { 41 } else { 21 };
            for (frame, sample) in output.iter().enumerate() {
                assert_eq!(
                    *sample,
                    f32::from(frame == echo),
                    "frame {frame}, chunk {chunk}"
                );
            }
            assert_eq!(monitor.read().state, PlaybackState::Finished);
            assert_eq!(monitor.read().dsp_sample, echo as u64 + 1);
        }
    }
}

#[test]
fn effect_modulation_clamps_large_offsets_and_rejects_invalid_targets() {
    let mut h = Harness::new(
        &[0.1; 4],
        true,
        vec![DspEffectConfig::Gain { gain_db: 0.0 }],
        vec![
            gain(f32::MAX, constant(16.0)),
            gain(f32::MAX, constant(16.0)),
        ],
    );
    assert!(
        (h.sample()
            - 0.1
                * db(acacia_audio_effects::dsp::Gain::PARAMS[0]
                    .float_bounds()
                    .unwrap()
                    .1))
        .abs()
            < 1e-5
    );
    for (slot, kind, index, amount) in [
        (8, DspEffectKind::Gain, 0, 1.0),
        (0, DspEffectKind::Gain, 1, 1.0),
        (0, DspEffectKind::Gain, 0, f32::NAN),
        (0, DspEffectKind::Custom, 64, 1.0),
        (
            0,
            DspEffectKind::Limiter,
            acacia_audio_effects::dsp::Limiter::LOOKAHEAD_MS,
            1.0,
        ),
        (
            0,
            DspEffectKind::MultibandDynamics,
            acacia_audio_effects::dsp::MultibandDynamics::LOOKAHEAD_MS,
            1.0,
        ),
    ] {
        assert!(
            Modulator::effect_parameter(slot, kind, index, amount, constant(1.0))
                .validate()
                .is_err()
        );
    }
    for target in [
        ModulationTarget::Volume,
        ModulationTarget::PlaybackRate,
        ModulationTarget::SendLevel {
            bus: BusId(0),
            tap: SendTap::PostFader,
        },
    ] {
        assert!(
            Modulator {
                target,
                combination: ModulationCombination::Multiply,
                source: constant(-1.0)
            }
            .validate()
            .is_err()
        );
    }
}
