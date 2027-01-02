use crate::AudioState;
use acacia_audio_core::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_voice::{voice::time_stretch::AudioTimeStretchOptions, voice::time_stretch::AudioTimeStretchQuality};

#[derive(Clone, Copy)]
struct Case {
    quality: AudioTimeStretchQuality,
    tempo: f32,
    transpose: f32,
    voices: usize,
    frames: usize,
    seconds: usize,
}

#[test]
fn processed_voice_callbacks_do_not_allocate_and_stay_finite() {
    const RATE: u32 = 48_000;
    let samples: Vec<_> = (0..RATE as usize)
        .flat_map(|frame| {
            let phase = std::f32::consts::TAU * 220.0 * frame as f32 / RATE as f32;
            let transient = if frame % 12_000 < 64 { 0.1 } else { 0.0 };
            [phase.sin() * 0.2 + transient, (phase * 1.5).sin() * 0.2]
        })
        .collect();
    let clip = AudioClip::buffered(samples.into(), RATE, 2, RATE as u64, 1.0);
    for quality in [
        AudioTimeStretchQuality::LowLatency,
        AudioTimeStretchQuality::Balanced,
        AudioTimeStretchQuality::HighQuality,
    ] {
        for (tempo, transpose) in [(1.0, 0.0), (0.25, 24.0), (0.75, 7.0), (1.3, -7.0), (4.0, -24.0)] {
            validate(
                &clip,
                Case {
                    quality,
                    tempo,
                    transpose,
                    voices: 1,
                    frames: 512,
                    seconds: 4,
                },
            );
        }
        for voices in [4, 16] {
            for frames in [128, 256, 512, 1024] {
                validate(
                    &clip,
                    Case {
                        quality,
                        tempo: 0.75,
                        transpose: 7.0,
                        voices,
                        frames,
                        seconds: 4,
                    },
                );
            }
        }
    }
    validate(
        &clip,
        Case {
            quality: AudioTimeStretchQuality::Balanced,
            tempo: 0.75,
            transpose: 7.0,
            voices: 4,
            frames: 512,
            seconds: 60,
        },
    );
}

fn validate(clip: &AudioClip, case: Case) {
    const RATE: u32 = 48_000;
    let Case {
        quality,
        tempo,
        transpose,
        voices,
        frames,
        seconds,
    } = case;
    let blocks = seconds * RATE as usize / frames;
    let config = AudioMixerSettings::default().with_buffer_size(frames as u32);
    let (sender, receiver) = crossbeam_channel::bounded(voices);
    let mut state = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    for _ in 0..voices {
        let voice = state
            .play(
                clip,
                &AudioPlayOptions::default()
                    .with_looping(true)
                    .with_volume(1.0 / voices as f32)
                    .with_time_stretch(
                        AudioTimeStretchOptions::default()
                            .with_tempo(tempo)
                            .with_transpose_semitones(transpose)
                            .with_quality(quality),
                    ),
            )
            .unwrap();
        assert!(state.time_stretch_lookahead_frames(voice).is_ok());
    }
    let commands: Vec<_> = receiver.try_iter().collect();
    let mut commands = commands.into_iter();
    let mut output = vec![0.0; frames * 2];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for block in 0..blocks {
            if block == 0 {
                for command in commands.by_ref() {
                    engine.apply_command(command).unwrap();
                }
            }
            engine.render(std::hint::black_box(&mut output), frames, 2, RATE);
            engine.advance_clock(frames as u64);
            std::hint::black_box(&output);
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(output.iter().all(|sample| sample.is_finite()));
}
