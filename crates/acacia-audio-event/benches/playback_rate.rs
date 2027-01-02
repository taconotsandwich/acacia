use acacia_audio_core::engine::RawId as _;
use std::{hint::black_box, sync::Arc};

use acacia_audio_core::AudioVoiceId;
use acacia_audio_mixer::mixer::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, command::VoiceStart, config::AudioMixerSettings};
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulationCombination,
    voice::modulation::AudioModulationTarget, voice::modulation::AudioModulator, voice::source::VoiceSource,
};
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases, instruction_group};
use criterion::{Criterion, criterion_main};

const RATE: u32 = 48_000;
const FRAMES: usize = 512;
const CALLBACKS: usize = 128;

fn fixture(voices: u32) -> (MixerEngine, [f32; FRAMES]) {
    let config = AudioMixerSettings {
        physical_voices: voices,
        buffer_size: FRAMES as u32,
        ..Default::default()
    };
    let mut mixer = MixerEngine::new_from_config(&config);
    let data: Arc<[f32]> = (0..RATE).map(|frame| (frame as f32 * 0.03).sin()).collect();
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
                clip_sample_rate: RATE,
                clip_channels: 1,
                start,
            })
            .expect("benchmark playback-rate voice");
    }
    let mut output = [0.0; FRAMES];
    for _ in 0..8 {
        mixer.render(&mut output, FRAMES, 1, RATE);
    }
    (mixer, output)
}

fn playback_rate(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("audio.playback-rate");
    criterion_parameterized_cases!(
        group,
        [
            ("audio.playback-rate.1", 1_u32),
            ("audio.playback-rate.16", 16_u32),
            ("audio.playback-rate.64", 64_u32),
        ],
        |b, &voices| {
            let (mut mixer, mut output) = fixture(voices);
            b.iter(|| {
                for _ in 0..CALLBACKS {
                    mixer.render(&mut output, FRAMES, 1, RATE);
                    mixer.advance_clock(FRAMES as u64);
                    black_box(&output);
                }
            });
        }
    );
    group.finish();
}

instruction_group!(benches, playback_rate);
criterion_main!(benches);
