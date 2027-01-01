use crate::AudioState;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioVoiceId, clip::AudioClip};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioBusConfig, config::AudioMixerSettings, state::options::AudioPlayOptions,
};
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulationCombination,
    voice::modulation::AudioModulationTarget, voice::modulation::AudioModulator, voice::preset::AudioPreset,
    voice::routing::VoiceSend,
};
use std::sync::Arc;

struct Harness {
    audio: AudioState,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    voice: AudioVoiceId,
}

fn saw(bus: u32, tap: AudioSendTap) -> AudioModulator {
    AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Saw,
        frequency_hz: 250.0,
        phase: 0.0,
        min: 0.0,
        max: 1.0,
        target: AudioModulationTarget::SendLevel {
            bus: AudioBusId::from_raw(bus),
            tap,
        },
        combination: AudioModulationCombination::Multiply,
    }
}

impl Harness {
    fn new(modulators: Vec<Option<AudioModulator>>, sends: Vec<VoiceSend>) -> Self {
        let config = AudioMixerSettings {
            mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
            sample_rate: 1000,
            buses: vec![
                AudioBusConfig {
                    name: "Dry".into(),
                    id: Some(41),
                    volume_db: -80.0,
                    ..Default::default()
                },
                AudioBusConfig {
                    name: "Return".into(),
                    id: Some(9),
                    ..Default::default()
                },
                AudioBusConfig {
                    name: "Other".into(),
                    id: Some(31),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(16);
        let mut audio = AudioState::new(sender, &config);
        let engine = MixerEngine::new_from_config(&config);
        let clip = AudioClip::buffered(Arc::from([1.0; 4]), 1000, 1, 4, 0.004);
        let voice = audio
            .play(
                &clip,
                &acacia_audio_mixer_control::preset::PresetPlayOptions {
                    options: AudioPlayOptions {
                        bus: AudioBusId::from_raw(41),
                        looping: true,
                        volume: 0.25,
                        ..Default::default()
                    },
                    preset: Some(AudioPreset {
                        modulators,
                        sends,
                        ..Default::default()
                    }),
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
}

#[test]
fn send_modulation_multiplies_each_tap_without_changing_base_levels() {
    let render = |chunk: usize| {
        let mut h = Harness::new(
            vec![
                Some(saw(9, AudioSendTap::PreFader)),
                Some(saw(9, AudioSendTap::PreFader)),
                Some(saw(9, AudioSendTap::PostFader)),
            ],
            vec![
                VoiceSend {
                    bus: AudioBusId::from_raw(9),
                    level: 0.5,
                    tap: AudioSendTap::PreFader,
                },
                VoiceSend {
                    bus: AudioBusId::from_raw(9),
                    level: 0.25,
                    tap: AudioSendTap::PostFader,
                },
            ],
        );
        let mut output = [0.0; 1200];
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        assert_eq!(
            h.audio
                .send_level(h.voice, AudioBusId::from_raw(9), AudioSendTap::PreFader)
                .unwrap(),
            0.5
        );
        assert_eq!(
            h.audio
                .send_level(h.voice, AudioBusId::from_raw(9), AudioSendTap::PostFader)
                .unwrap(),
            0.25
        );
        for (frame, sample) in output.iter().enumerate() {
            let gain = (frame % 4) as f32 / 4.0;
            let expected = 0.5 * gain * gain + 0.25 * 0.25 * gain;
            assert!(
                (sample - expected).abs() < 1e-6,
                "frame {frame}: {sample} != {expected}"
            );
        }
        output
    };
    let expected = render(1);
    for chunk in [3, 64, 512, 1200] {
        assert_eq!(render(chunk), expected);
    }
}

#[test]
fn dormant_send_phase_continues_and_target_does_not_follow_reused_route_slot() {
    let mut h = Harness::new(vec![Some(saw(9, AudioSendTap::PreFader))], vec![]);
    let mut output = [0.0];
    h.render(&mut output);
    assert_eq!(output, [0.0]);
    let set_send = |h: &Harness, bus: u32, level: f32| {
        h.audio
            .try_send(AudioCommand::SetVoiceSend {
                voice_id: h.voice,
                send: VoiceSend {
                    bus: AudioBusId::from_raw(bus),
                    level,
                    tap: AudioSendTap::PreFader,
                },
            })
            .unwrap();
    };
    set_send(&h, 9, 1.0);
    h.render(&mut output);
    assert_eq!(output, [0.25]);
    h.audio.pause(h.voice).unwrap();
    h.render(&mut [0.0; 31]);
    h.audio.resume(h.voice).unwrap();
    h.render(&mut output);
    assert_eq!(output, [0.5]);
    set_send(&h, 9, 0.0);
    set_send(&h, 31, 0.75);
    h.render(&mut output);
    assert_eq!(output, [0.75]);
    set_send(&h, 31, 0.0);
    set_send(&h, 9, 1.0);
    h.render(&mut output);
    assert_eq!(output, [0.0]);
    h.audio
        .try_send(AudioCommand::SetVoiceModulator {
            voice_id: h.voice,
            slot: 0,
            modulator: None,
            initial_control: None,
            prepared: None,
        })
        .unwrap();
    h.render(&mut output);
    assert_eq!(output, [1.0]);
}
