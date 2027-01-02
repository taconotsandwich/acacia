use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::modulation::{AudioModulationCombination, AudioModulationTarget, AudioModulator};
use acacia_audio_voice::voice::preset::AudioPreset;
use acacia_audio_voice::{voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulation};

struct Fixture {
    audio: AudioState,
    engine: acacia_audio_mixer::mixer::state::MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    voice: acacia_audio_core::AudioVoiceId,
    handle: AudioModulation,
}

impl Fixture {
    fn new(source: AudioModulator) -> Self {
        let config = AudioMixerSettings {
            mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
            sample_rate: 1000,
            buffer_size: 64,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(8);
        let mut audio = AudioState::new(sender, &config);
        let mut engine = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        let clip = AudioClip::buffered(Arc::from([1.0; 8192]), 1000, 1, 8192, 8.192);
        let voice = audio
            .play(
                &clip,
                &PresetPlayOptions {
                    options: AudioPlayOptions {
                        looping: true,
                        ..Default::default()
                    },
                    preset: Some(AudioPreset {
                        modulators: vec![Some(source)],
                        ..Default::default()
                    }),
                },
            )
            .unwrap();
        let handle = audio.modulator_handle(voice, 0).unwrap().unwrap();
        for command in receiver.try_iter() {
            engine.apply_command(command).unwrap();
        }
        Self {
            audio,
            engine,
            receiver,
            voice,
            handle,
        }
    }

    fn render(&mut self, frames: usize, chunk: usize) -> Vec<f32> {
        let mut output = vec![0.0; frames];
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            for command in self.receiver.try_iter() {
                self.engine.apply_command(command).unwrap();
            }
            for block in output.chunks_mut(chunk) {
                self.engine.render(block, block.len(), 1, 1000);
                self.engine.advance_clock(block.len() as u64);
            }
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        output
    }
}

fn envelope() -> AudioModulator {
    AudioModulator::Ahdsr {
        attack_seconds: 0.01,
        hold_seconds: 0.0,
        decay_seconds: 0.0,
        sustain: 1.0,
        release_seconds: 0.01,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

#[test]
fn modulator_restart_replays_phase_and_seed_without_changing_handle_or_transport() {
    for source in [
        AudioModulator::Lfo {
            waveform: AudioLfoWaveform::Saw,
            frequency_hz: 7.0,
            phase: 0.25,
            min: 0.0,
            max: 1.0,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
        AudioModulator::Random {
            min: 0.0,
            max: 1.0,
            rate_hz: 123.0,
            seed: 456,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
        envelope(),
    ] {
        let mut f = Fixture::new(source);
        let expected = f.render(64, 1);
        for chunk in [3, 16, 64] {
            let before = f.audio.voice_monitor(f.voice).unwrap().position_seconds();
            f.audio.restart_modulator(f.handle).unwrap();
            assert_eq!(f.render(64, chunk), expected);
            assert_eq!(f.audio.modulator_handle(f.voice, 0).unwrap(), Some(f.handle));
            let after = f.audio.voice_monitor(f.voice).unwrap().position_seconds();
            assert!((after - before - 0.064).abs() < 1e-6);
        }
    }
}

#[test]
fn modulator_release_uses_current_level_and_restart_reopens_only_its_envelope() {
    let mut f = Fixture::new(envelope());
    f.render(5, 5);
    f.audio.release_modulator(f.handle).unwrap();
    let released = f.render(5, 1);
    for (index, value) in released.iter().enumerate() {
        assert!((value - (0.5 - index as f32 * 0.05)).abs() < 1e-5);
    }
    f.audio.release_modulator(f.handle).unwrap();
    assert!((f.render(1, 1)[0] - 0.25).abs() < 1e-5);
    f.audio.key_off(f.voice).unwrap();
    f.audio.restart_modulator(f.handle).unwrap();
    assert_eq!(f.render(5, 1)[0], 0.0);
    let continued = f.render(6, 3);
    assert!((continued[0] - 0.5).abs() < 1e-5);
    assert!((continued[5] - 1.0).abs() < 1e-5);
    f.render(8192, 64);
    assert_eq!(
        f.audio.voice_monitor(f.voice).unwrap().read().state,
        acacia_audio_core::AudioRenderState::Finished
    );
}

#[test]
fn modulator_restart_clears_sidechain_history() {
    let definition = AudioModulator::Sidechain {
        key_bus: acacia_audio_core::AudioBusId::MASTER,
        attack_seconds: 0.0,
        release_seconds: 1.0,
        floor_db: -60.0,
        ceiling_db: 0.0,
        min: 0.0,
        max: 1.0,
        inverted: false,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    let mut state = acacia_audio_voice::voice::modulation::ModulatorState::new(definition);
    assert!(state.next(1000, 1.0) > 0.9);
    assert!(state.next(1000, 0.0) > 0.9);
    state.control(acacia_audio_voice::voice::modulation::ModulatorAction::Restart { release: false });
    assert_eq!(state.next(1000, 0.0), 0.0);
}

#[test]
fn modulator_controls_preserve_pause_and_fail_without_changing_queue_or_identity() {
    let mut f = Fixture::new(envelope());
    f.render(5, 1);
    f.audio.pause(f.voice).unwrap();
    f.audio.restart_modulator(f.handle).unwrap();
    let before = f.audio.voice_monitor(f.voice).unwrap().position_seconds();
    assert_eq!(f.render(64, 64), vec![0.0; 64]);
    assert_eq!(f.audio.voice_monitor(f.voice).unwrap().position_seconds(), before);
    f.audio.resume(f.voice).unwrap();
    assert_eq!(f.render(1, 1), vec![0.0]);
    for _ in 0..8 {
        f.audio.set_volume(f.voice, 1.0, AudioFade::IMMEDIATE).unwrap();
    }
    assert!(matches!(
        f.audio.restart_modulator(f.handle),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(matches!(
        f.audio.release_modulator(f.handle),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(f.audio.modulator_handle(f.voice, 0).unwrap(), Some(f.handle));
    assert!((f.render(1, 1)[0] - 0.1).abs() < 1e-5);
    let stale = f.handle;
    f.audio
        .apply_preset(
            f.voice,
            &AudioPreset {
                modulators: vec![Some(definition())],
                ..Default::default()
            },
        )
        .unwrap();
    let random = f.audio.modulator_handle(f.voice, 0).unwrap().unwrap();
    assert!(f.audio.restart_modulator(stale).is_err());
    assert!(f.audio.release_modulator(stale).is_err());
    assert!(f.audio.release_modulator(random).is_err());
    assert_eq!(f.receiver.len(), 1);
}
