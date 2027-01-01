use crate::*;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::CurveShape;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_clock::clock::automation::control::AudioAutomationTargetInternal;
use acacia_audio_clock::{AudioAutomation, AudioAutomationPoint, AudioAutomationTarget, AudioEffect};
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId, clip::AudioClip};
use acacia_audio_effects::{effects::AudioEffectConfig, effects::AudioEffectKind};
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_voice::{
    voice::modulation::AudioModulationCombination, voice::modulation::AudioModulationTarget,
    voice::modulation::AudioModulator,
};
use std::sync::Arc;

#[path = "effect_automation/order.rs"]
mod order;

#[path = "effect_automation/modulation_lifetime.rs"]
mod modulation_lifetime;

#[path = "effect_automation/custom_modulation.rs"]
mod custom_modulation;

struct Harness {
    audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    rx: crossbeam_channel::Receiver<AudioCommand>,
    voice: AudioVoiceId,
    effect: AudioEffect,
    kind: AudioEffectKind,
}

fn point(dsp_sample: u64, value: f32) -> AudioAutomationPoint {
    AudioAutomationPoint {
        dsp_sample,
        value,
        shape: CurveShape::Linear,
    }
}

fn db(value: f32) -> f32 {
    10.0_f32.powf(value / 20.0)
}

impl Harness {
    fn new(bus: bool, effect: AudioEffectConfig, samples: &[f32], looping: bool) -> Self {
        let config = AudioMixerSettings {
            sample_rate: 1000,
            buffer_size: 4,
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(32);
        let mut audio = AudioState::new(tx, &config);
        let mut engine = MixerEngine::new_from_config(&config);
        engine
            .prepare_render(acacia_audio_core::RenderLimits::new(4, 1), 1000)
            .unwrap();
        let runtime = acacia_audio_io::runtime_control::AudioRuntimeControl::new(Default::default());
        runtime.set_render_resources(engine.render_resources().unwrap());
        audio.runtime_control = Some(runtime);
        let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        engine.clock = audio.clock_handle();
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
                &AudioPlayOptions {
                    looping,
                    ..Default::default()
                },
            )
            .unwrap();
        let kind = effect.kind();
        let effect = if bus {
            mixer.add_effect(AudioBusId::MASTER, &effect)
        } else {
            audio.add_effect(voice, &effect)
        }
        .unwrap();
        Self {
            audio,
            mixer,
            engine,
            rx,
            voice,
            effect,
            kind,
        }
    }

    fn gain(bus: bool) -> Self {
        Self::new(bus, AudioEffectConfig::Gain { gain_db: 3.0 }, &[0.1; 4], true)
    }
    fn target(&self, index: usize) -> AudioAutomationTarget {
        AudioAutomationTarget::EffectParameter {
            effect: self.effect,
            parameter: acacia_audio_effects::engine::effect_parameter(self.kind, index),
        }
    }
    fn schedule(&mut self, index: usize, points: &[AudioAutomationPoint]) -> Result<AudioAutomation, AudioError> {
        let target = self.target(index);
        if target.is_bus() {
            self.mixer.schedule_automation(target, points)
        } else {
            self.audio.schedule_automation(target, points)
        }
    }
    fn cancel(&mut self, handle: AudioAutomation) -> Result<(), AudioError> {
        if handle.target().is_bus() {
            self.mixer.cancel_automation(handle)
        } else {
            self.audio.cancel_automation(handle)
        }
    }
    fn points(&self, handle: AudioAutomation) -> Result<&[AudioAutomationPoint], AudioError> {
        if handle.target().is_bus() {
            self.mixer.automation_points(handle)
        } else {
            self.audio.automation_points(handle)
        }
    }
    fn set(&mut self, index: usize, value: f32) {
        if self.target(index).is_bus() {
            self.mixer.set_effect_param(self.effect, index, value)
        } else {
            self.audio.set_effect_param(self.effect, index, value)
        }
        .unwrap();
    }
    fn bypass(&mut self, value: bool) {
        if self.target(0).is_bus() {
            self.mixer.set_effect_bypass(self.effect, value)
        } else {
            self.audio.set_effect_bypass(self.effect, value)
        }
        .unwrap();
    }
    fn replace_gain(&mut self) {
        let config = AudioEffectConfig::Gain { gain_db: 2.0 };
        self.effect = if self.target(0).is_bus() {
            self.mixer.remove_effect(self.effect).unwrap();
            self.mixer.add_effect(AudioBusId::MASTER, &config)
        } else {
            self.audio.remove_effect(self.effect).unwrap();
            self.audio.add_effect(self.voice, &config)
        }
        .unwrap();
    }
    fn render(&mut self, output: &mut [f32]) {
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            while let Ok(command) = self.rx.try_recv() {
                self.engine.apply_command(command).unwrap();
            }
            self.engine.render(output, output.len(), 1, 1000);
            self.engine.advance_clock(output.len() as u64);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    }
    fn sample(&mut self) -> f32 {
        let mut out = [0.0];
        self.render(&mut out);
        out[0]
    }
}

#[test]
fn effect_clock_curves_cross_blocks_and_cancel_to_latest_base() {
    for bus in [false, true] {
        for chunk in [1, 3, 4, 32] {
            let mut h = Harness::gain(bus);
            let handle = h.schedule(0, &[point(5, -12.0), point(17, 0.0)]).unwrap();
            h.set(0, 6.0);
            let mut out = [0.0; 24];
            for block in out.chunks_mut(chunk) {
                h.render(block);
            }
            for (frame, value) in out.iter().enumerate() {
                let expected = 0.1 * db(-12.0 + (frame as f32 - 5.0).clamp(0.0, 12.0));
                assert!(
                    (value - expected).abs() < 1e-6,
                    "{bus} {chunk} {frame}: {value} != {expected}"
                );
            }
            h.cancel(handle).unwrap();
            assert!((h.sample() - 0.1 * db(6.0)).abs() < 1e-6);
            assert!(h.points(handle).is_err());
        }
    }
}

#[test]
fn effect_curves_override_base_before_modulation_and_keep_time_through_bypass() {
    let modulator = AudioModulator::Random {
        min: 1.0,
        max: 1.0,
        rate_hz: 0.0,
        seed: 0,
        target: AudioModulationTarget::EffectParameter {
            slot: 0,
            parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
            amount: 2.0,
        },
        combination: AudioModulationCombination::Add,
    };
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        if bus {
            h.mixer.set_modulator(AudioBusId::MASTER, 0, Some(modulator)).unwrap();
        } else {
            h.audio
                .apply_preset(
                    h.voice,
                    &acacia_audio_voice::voice::preset::AudioPreset {
                        effects: vec![AudioEffectConfig::Gain { gain_db: 3.0 }.into()],
                        modulators: vec![Some(modulator)],
                        ..Default::default()
                    },
                )
                .unwrap();
            h.effect = h.audio.effect_handle(h.voice, 0).unwrap();
        }
        let curve = h.schedule(0, &[point(0, -12.0), point(20, 8.0)]).unwrap();
        assert!((h.sample() - 0.1 * db(-10.0)).abs() < 1e-6);
        h.set(0, 5.0);
        assert!((h.sample() - 0.1 * db(-9.0)).abs() < 1e-6);
        if bus {
            h.mixer.set_modulator(AudioBusId::MASTER, 0, None).unwrap();
            assert!((h.sample() - 0.1 * db(-10.0)).abs() < 1e-6);
        } else {
            assert!((h.sample() - 0.1 * db(-8.0)).abs() < 1e-6);
        }
        h.bypass(true);
        let mut dry = [0.0; 10];
        h.render(&mut dry);
        assert_eq!(dry, [0.1; 10]);
        h.bypass(false);
        let offset = if bus { 0.0 } else { 2.0 };
        assert!((h.sample() - 0.1 * db(1.0 + offset)).abs() < 1e-6);
        h.cancel(curve).unwrap();
        assert!((h.sample() - 0.1 * db(5.0 + offset)).abs() < 1e-6);
    }
}

#[test]
fn clock_effect_handles_reject_replacements_bad_ranges_and_queue_failure() {
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        assert!(h.schedule(1, &[point(0, 0.0)]).is_err());
        assert!(h.schedule(0, &[point(0, 1000.0)]).is_err());
        let handle = h.schedule(0, &[point(0, -6.0)]).unwrap();
        h.sample();
        for _ in 0..32 {
            h.audio.set_pan(h.voice, 0.0).unwrap();
        }
        assert!(matches!(h.cancel(handle), Err(AudioError::CommandQueueFull)));
        assert_eq!(h.points(handle).unwrap(), &[point(0, -6.0)]);
        assert!((h.sample() - 0.1 * db(-6.0)).abs() < 1e-6);
        h.replace_gain();
        assert!(h.cancel(handle).is_err());
        assert!((h.sample() - 0.1 * db(2.0)).abs() < 1e-6);
    }
    for bus in [false, true] {
        for (kind, index) in [
            (
                AudioEffectKind::Limiter,
                acacia_audio_effects::effects::Limiter::LOOKAHEAD_MS,
            ),
            (
                AudioEffectKind::MultibandDynamics,
                acacia_audio_effects::effects::MultibandDynamics::LOOKAHEAD_MS,
            ),
        ] {
            let mut h = Harness::new(bus, AudioEffectConfig::for_kind(kind).unwrap(), &[0.1; 4], true);
            assert!(h.schedule(index, &[point(0, 1.0)]).is_err());
        }
    }
}

#[test]
fn effect_clock_tail_bounds_keep_a_later_delay_echo_alive() {
    for chunk in [1, 3, 32] {
        let mut h = Harness::new(
            false,
            AudioEffectConfig::Delay {
                time_ms: 1.0,
                feedback: 0.0,
                mix: 1.0,
            },
            &[1.0],
            false,
        );
        h.schedule(
            acacia_audio_effects::effects::Delay::TIME_MS,
            &[point(0, 21.0), point(10, 41.0)],
        )
        .unwrap();
        let monitor = h.audio.voice_monitor(h.voice).unwrap();
        let mut out = [0.0; 64];
        for block in out.chunks_mut(chunk) {
            h.render(block);
        }
        for (frame, sample) in out.iter().enumerate() {
            assert_eq!(*sample, f32::from(frame == 41), "{chunk} {frame}");
        }
        assert_eq!(monitor.read().state, AudioRenderState::Finished);
        assert_eq!(monitor.read().dsp_sample, 42);
    }
}

#[test]
fn effect_clock_does_not_reset_gate_hold_at_each_callback() {
    for chunk in [1, 3, 32] {
        let mut samples = [0.1; 64];
        samples[..8].fill(1.0);
        let mut h = Harness::new(
            false,
            AudioEffectConfig::Gate {
                threshold_db: -6.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                hold_ms: 0.0,
            },
            &samples,
            false,
        );
        h.schedule(acacia_audio_effects::effects::Gate::HOLD_MS, &[point(0, 20.0)])
            .unwrap();
        let mut out = [0.0; 64];
        for block in out.chunks_mut(chunk) {
            h.render(block);
        }
        assert_eq!(&out[..8], &[1.0; 8]);
        assert_eq!(&out[8..28], &[0.1; 20]);
        assert_eq!(&out[28..], &[0.0; 36]);
    }
}

#[test]
fn a_voice_effect_curve_takes_an_added_point_in_time_order() {
    let mut h = Harness::gain(false);
    let handle = h.schedule(0, &[point(0, -6.0), point(20, 0.0)]).unwrap();
    while h.rx.try_recv().is_ok() {}

    h.audio.add_automation_point(handle, point(10, -12.0)).unwrap();

    assert_eq!(
        h.points(handle).unwrap(),
        &[point(0, -6.0), point(10, -12.0), point(20, 0.0)]
    );
    assert!(matches!(
        h.rx.try_recv(),
        Ok(AudioCommand::SetAutomation { target, .. }) if target == h.target(0)
    ));
}

#[path = "effect_automation_lifecycle.rs"]
mod lifecycle;
