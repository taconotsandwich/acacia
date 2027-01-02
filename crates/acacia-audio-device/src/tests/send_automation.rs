use crate::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_effects::CurveShape;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_clock::{AudioAutomation, AudioAutomationPoint, AudioAutomationTarget};
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId, clip::AudioClip};
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioBusConfig, config::AudioMixerSettings, state::options::AudioPlayOptions,
};
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulationCombination,
    voice::modulation::AudioModulationTarget, voice::modulation::AudioModulator, voice::preset::AudioPreset,
    voice::routing::VoiceSend,
};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::Arc;

struct Harness {
    state: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    rx: crossbeam_channel::Receiver<AudioCommand>,
    voice: AudioVoiceId,
}

impl Harness {
    fn new() -> Self {
        let config = AudioMixerSettings {
            mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
            sample_rate: 1_000,
            buffer_size: 4,
            buses: vec![
                AudioBusConfig {
                    name: "Silent".into(),
                    id: Some(10),
                    ..Default::default()
                },
                AudioBusConfig {
                    name: "Dry".into(),
                    id: Some(11),
                    parent: Some("Silent".into()),
                    ..Default::default()
                },
                AudioBusConfig {
                    name: "Return".into(),
                    id: Some(29),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(32);
        let mut state = AudioState::new(tx, &config);
        let mut mixer = AudioMixer::new(state.mixer_parts(), &config).unwrap();
        mixer
            .set_bus_volume(AudioBusId::from_raw(10), 0.0, AudioFade::IMMEDIATE)
            .unwrap();
        mixer
            .set_bus_volume(AudioBusId::from_raw(11), 0.25, AudioFade::IMMEDIATE)
            .unwrap();
        let clip = AudioClip::buffered(Arc::from([0.25; 4]), 1_000, 1, 4, 0.004);
        let voice = state
            .play(
                &clip,
                &AudioPlayOptions {
                    bus: AudioBusId::from_raw(11),
                    volume: 0.5,
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = state.clock_handle();
        let mut h = Self {
            state,
            mixer,
            engine,
            rx,
            voice,
        };
        h.drain();
        h
    }
    fn target(&self, voice: bool, tap: AudioSendTap) -> AudioAutomationTarget {
        if voice {
            AudioAutomationTarget::VoiceSend {
                voice: self.voice,
                bus: AudioBusId::from_raw(29),
                tap,
            }
        } else {
            AudioAutomationTarget::BusSend {
                source: AudioBusId::from_raw(11),
                destination: AudioBusId::from_raw(29),
                tap,
            }
        }
    }
    fn set_send(&mut self, voice: bool, tap: AudioSendTap, level: f32) {
        if voice {
            let mut sends = Vec::new();
            for other in [AudioSendTap::PreFader, AudioSendTap::PostFader] {
                if other != tap {
                    let existing = self
                        .state
                        .send_level(self.voice, AudioBusId::from_raw(29), other)
                        .unwrap();
                    if existing > 0.0 {
                        sends.push(VoiceSend {
                            bus: AudioBusId::from_raw(29),
                            level: existing,
                            tap: other,
                        });
                    }
                }
            }
            if level > 0.0 {
                sends.push(VoiceSend {
                    bus: AudioBusId::from_raw(29),
                    level,
                    tap,
                });
            }
            self.state
                .apply_preset(
                    self.voice,
                    &AudioPreset {
                        sends,
                        ..Default::default()
                    },
                )
                .unwrap();
        } else {
            self.mixer
                .set_send(AudioBusId::from_raw(11), AudioBusId::from_raw(29), level, tap)
                .unwrap();
        }
    }
    fn schedule(
        &mut self,
        target: AudioAutomationTarget,
        points: &[AudioAutomationPoint],
    ) -> Result<AudioAutomation, AudioError> {
        if matches!(target, AudioAutomationTarget::VoiceSend { .. }) {
            self.state.schedule_automation(target, points)
        } else {
            self.mixer.schedule_automation(target, points)
        }
    }
    fn points(&self, handle: AudioAutomation) -> Result<&[AudioAutomationPoint], AudioError> {
        if matches!(handle.target(), AudioAutomationTarget::VoiceSend { .. }) {
            self.state.automation_points(handle)
        } else {
            self.mixer.automation_points(handle)
        }
    }
    fn cancel(&mut self, handle: AudioAutomation) -> Result<(), AudioError> {
        if matches!(handle.target(), AudioAutomationTarget::VoiceSend { .. }) {
            self.state.cancel_automation(handle)
        } else {
            self.mixer.cancel_automation(handle)
        }
    }
    fn drain(&mut self) {
        while let Ok(command) = self.rx.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }
    fn render<const N: usize>(&mut self) -> [f32; N] {
        let mut output = [0.0; N];
        let memory = measure_memory_operations(|| {
            self.drain();
            self.engine.render(&mut output, N, 1, 1_000);
            self.engine.advance_clock(N as u64);
        });
        assert_eq!(memory.allocations, 0);
        assert_eq!(memory.deallocations, 0);
        output
    }
}

fn point(dsp_sample: u64, value: f32) -> AudioAutomationPoint {
    AudioAutomationPoint {
        dsp_sample,
        value,
        shape: CurveShape::Linear,
    }
}

#[test]
fn send_automation_crosses_blocks_and_cancel_restores_the_latest_level() {
    for voice in [false, true] {
        for tap in [AudioSendTap::PreFader, AudioSendTap::PostFader] {
            let mut h = Harness::new();
            let target = h.target(voice, tap);
            assert!(h.schedule(target, &[point(0, 1.0)]).is_err());
            h.set_send(voice, tap, 0.5);
            let handle = h.schedule(target, &[point(5, 0.0), point(17, 1.0)]).unwrap();
            let base = if voice {
                if tap == AudioSendTap::PreFader { 0.25 } else { 0.125 }
            } else if tap == AudioSendTap::PreFader {
                0.125
            } else {
                0.03125
            };
            for (sample, value) in h.render::<24>().iter().enumerate() {
                let weight = ((sample as f32 - 5.0) / 12.0).clamp(0.0, 1.0);
                assert!(
                    (value - base * 0.5 * weight).abs() < 1e-6,
                    "{voice} {tap:?} {sample}: {value}"
                );
            }
            h.set_send(voice, tap, 0.8);
            assert!(h.points(handle).is_ok());
            assert!((h.render::<1>()[0] - base * 0.8).abs() < 1e-6);
            let next = h.schedule(target, &[point(0, 0.25)]).unwrap();
            assert!(h.cancel(handle).is_err());
            assert!((h.render::<1>()[0] - base * 0.8 * 0.25).abs() < 1e-6);
            h.cancel(next).unwrap();
            assert!((h.render::<1>()[0] - base * 0.8).abs() < 1e-6);
            let removed = h.schedule(target, &[point(0, 0.0)]).unwrap();
            h.set_send(voice, tap, 0.0);
            assert!(h.points(removed).is_err());
            h.set_send(voice, tap, 0.5);
            assert!(h.cancel(removed).is_err());
            assert!((h.render::<1>()[0] - base * 0.5).abs() < 1e-6);
        }
    }
}

#[test]
fn voice_send_automation_multiplies_modulation_and_taps_are_independent() {
    let mut h = Harness::new();
    h.state
        .apply_preset(
            h.voice,
            &AudioPreset {
                sends: vec![
                    VoiceSend {
                        bus: AudioBusId::from_raw(29),
                        level: 0.5,
                        tap: AudioSendTap::PreFader,
                    },
                    VoiceSend {
                        bus: AudioBusId::from_raw(29),
                        level: 1.0,
                        tap: AudioSendTap::PostFader,
                    },
                ],
                modulators: vec![Some(AudioModulator::Lfo {
                    waveform: AudioLfoWaveform::Saw,
                    frequency_hz: 250.0,
                    phase: 0.0,
                    min: 0.0,
                    max: 1.0,
                    target: AudioModulationTarget::SendLevel {
                        bus: AudioBusId::from_raw(29),
                        tap: AudioSendTap::PreFader,
                    },
                    combination: AudioModulationCombination::Multiply,
                })],
                ..Default::default()
            },
        )
        .unwrap();
    let pre = h
        .schedule(h.target(true, AudioSendTap::PreFader), &[point(0, 0.0), point(8, 1.0)])
        .unwrap();
    h.schedule(h.target(true, AudioSendTap::PostFader), &[point(0, 0.25)])
        .unwrap();
    for (frame, sample) in h.render::<12>().iter().enumerate() {
        let expected = 0.125 * (frame as f32 / 8.0).min(1.0) * (frame % 4) as f32 / 4.0 + 0.125 * 0.25;
        assert!((sample - expected).abs() < 1e-6, "{frame}: {sample} != {expected}");
    }
    h.cancel(pre).unwrap();
    for (frame, sample) in h.render::<4>().iter().enumerate() {
        assert!((sample - (0.125 * frame as f32 / 4.0 + 0.03125)).abs() < 1e-6);
    }
}

#[test]
fn failed_send_removal_keeps_accepted_automation() {
    for voice in [false, true] {
        let mut h = Harness::new();
        h.set_send(voice, AudioSendTap::PostFader, 0.5);
        let target = h.target(voice, AudioSendTap::PostFader);
        let handle = h.schedule(target, &[point(0, 0.25)]).unwrap();
        h.drain();
        for _ in 0..32 {
            h.state.set_pan(h.voice, 0.0).unwrap();
        }
        let result = if voice {
            h.state.apply_preset(h.voice, &AudioPreset::default())
        } else {
            h.mixer.remove_send(
                AudioBusId::from_raw(11),
                AudioBusId::from_raw(29),
                AudioSendTap::PostFader,
            )
        };
        assert!(matches!(result, Err(AudioError::CommandQueueFull)));
        assert_eq!(h.points(handle).unwrap(), &[point(0, 0.25)]);
        assert!(h.render::<1>()[0] > 0.0);
        h.cancel(handle).unwrap();
    }
}

#[test]
fn preset_send_reordering_preserves_route_identity_and_retires_removed_curves() {
    let mut h = Harness::new();
    h.set_send(true, AudioSendTap::PreFader, 0.5);
    h.set_send(true, AudioSendTap::PostFader, 0.8);
    let pre = h
        .schedule(h.target(true, AudioSendTap::PreFader), &[point(0, 0.2)])
        .unwrap();
    let post = h
        .schedule(h.target(true, AudioSendTap::PostFader), &[point(0, 0.7)])
        .unwrap();
    assert!((h.render::<1>()[0] - 0.095).abs() < 1e-6);
    let send = |tap, level| VoiceSend {
        bus: AudioBusId::from_raw(29),
        tap,
        level,
    };
    let mut preset = AudioPreset {
        sends: vec![send(AudioSendTap::PostFader, 0.8), send(AudioSendTap::PreFader, 0.5)],
        ..Default::default()
    };
    h.state.apply_preset(h.voice, &preset).unwrap();
    assert_eq!(h.points(pre).unwrap(), &[point(0, 0.2)]);
    assert_eq!(h.points(post).unwrap(), &[point(0, 0.7)]);
    assert!((h.render::<1>()[0] - 0.095).abs() < 1e-6);

    preset.sends = vec![send(AudioSendTap::PostFader, 0.4)];
    h.state.apply_preset(h.voice, &preset).unwrap();
    assert!(h.points(pre).is_err());
    assert!(h.points(post).is_ok());
    assert!((h.render::<1>()[0] - 0.035).abs() < 1e-6);
    h.set_send(true, AudioSendTap::PreFader, 0.5);
    assert!(h.cancel(pre).is_err());
    assert!((h.render::<1>()[0] - 0.16).abs() < 1e-6);
    h.cancel(post).unwrap();
    assert!((h.render::<1>()[0] - 0.175).abs() < 1e-6);
}

#[test]
fn rejected_preset_preserves_send_automation() {
    let mut h = Harness::new();
    h.set_send(true, AudioSendTap::PostFader, 0.5);
    let handle = h
        .schedule(h.target(true, AudioSendTap::PostFader), &[point(0, 0.25)])
        .unwrap();
    h.drain();
    for _ in 0..32 {
        h.state.set_pan(h.voice, 0.0).unwrap();
    }
    assert!(matches!(
        h.state.apply_preset(h.voice, &AudioPreset::default()),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.points(handle).unwrap(), &[point(0, 0.25)]);
    assert!((h.render::<1>()[0] - 0.015625).abs() < 1e-6);
    h.cancel(handle).unwrap();
    assert!((h.render::<1>()[0] - 0.0625).abs() < 1e-6);
}
