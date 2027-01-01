use crate::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;

use acacia_audio_core::{AudioBusId, clip::AudioClip};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};

fn limiter(frames: f32) -> AudioEffectConfig {
    AudioEffectConfig::Limiter {
        ceiling_db: 0.0,
        lookahead_ms: frames,
        release_ms: 0.0,
    }
}

#[test]
fn bus_and_voice_latency_follow_rendered_parameters_and_bypass() {
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        sample_rate: 1_000,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut engine = MixerEngine::new_from_config(&config);
    engine
        .apply_command(AudioCommand::SetBusGraph {
            graph: <AudioMixer as AudioMixerInternal>::reset_graph(
                &config,
                mixer.render_resources(),
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        })
        .unwrap();
    engine.drain_reclaims();
    let clip = AudioClip::buffered(std::sync::Arc::from([0.5; 4]), 1_000, 1, 4, 0.004);
    let voice = audio
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    let voice_effect = audio.add_effect(voice, &limiter(3.0)).unwrap();
    let bus_effect = mixer.add_effect(AudioBusId::MASTER, &limiter(5.0)).unwrap();
    let intentional_echo = audio
        .add_effect(
            voice,
            &AudioEffectConfig::Delay {
                time_ms: 50.0,
                feedback: 0.0,
                mix: 0.0,
            },
        )
        .unwrap();
    assert_eq!(audio.effect_latency_frames(voice_effect), Some(3));
    assert_eq!(audio.effect_latency_frames(intentional_echo), Some(0));
    assert_eq!(audio.voice_effect_latency_frames(voice), Some(3));
    assert_eq!(mixer.bus_effect_latency_frames(AudioBusId::MASTER), Some(5));
    let mut output = [0.0; 16];
    while let Ok(command) = rx.try_recv() {
        engine.apply_command(command).unwrap();
    }
    engine.render(&mut output, 16, 1, 1_000);
    assert_eq!(output[..8], [0.0; 8]);
    assert_eq!(output[8..], [0.5; 8]);
    audio.set_effect_param(voice_effect, 1, 1.0).unwrap();
    mixer.set_effect_bypass(bus_effect, true).unwrap();
    while let Ok(command) = rx.try_recv() {
        engine.apply_command(command).unwrap();
    }
    engine.render(&mut output, 16, 1, 1_000);
    assert_eq!(audio.voice_effect_latency_frames(voice), Some(1));
    assert_eq!(mixer.effect_latency_frames(bus_effect), Some(0));
    assert_eq!(mixer.bus_effect_latency_frames(AudioBusId::MASTER), Some(0));
    audio.remove_effect(voice_effect).unwrap();
    assert_eq!(audio.effect_latency_frames(voice_effect), None);
    assert_eq!(audio.voice_effect_latency_frames(voice), Some(0));
}

#[test]
fn pitch_shift_reports_its_priming_delay_through_the_effect_trait() {
    let effect = AudioEffectConfig::PitchShift {
        semitones: 0.0,
        mix: 1.0,
    }
    .build(64, 1, 48_000, &acacia_audio_core::AudioMemory::default())
    .unwrap();
    let latency = effect.latency_frames();
    assert!(latency > 0);
    let mut effect = effect;
    let mut samples = vec![0.0; latency + 2];
    samples[0] = 1.0;
    let frames = samples.len();
    effect.process(&mut samples, frames, 1, 48_000, None);
    assert!(samples[..latency].iter().all(|sample| *sample == 0.0));
    assert_eq!(samples[latency], 1.0);
}
