use acacia_audio_core::engine::AudioClipInternal;
use std::hint::black_box;

use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::mixer::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_voice::{voice::time_stretch::AudioTimeStretchOptions, voice::time_stretch::AudioTimeStretchQuality};
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases, instruction_group};
use criterion::{Criterion, criterion_main};

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;

#[derive(Clone, Copy)]
struct Case {
    quality: AudioTimeStretchQuality,
    tempo: f32,
    transpose: f32,
    voices: usize,
    frames: usize,
    seconds: usize,
}

impl Case {
    const fn new(
        quality: AudioTimeStretchQuality,
        tempo: f32,
        transpose: f32,
        voices: usize,
        frames: usize,
        seconds: usize,
    ) -> Self {
        Self {
            quality,
            tempo,
            transpose,
            voices,
            frames,
            seconds,
        }
    }
}

struct Fixture {
    _clip: AudioClip,
    _state: AudioState,
    engine: MixerEngine,
    commands: std::vec::IntoIter<AudioCommand>,
    output: Vec<f32>,
}

fn fixture(case: &Case) -> Fixture {
    let samples: Vec<_> = (0..RATE as usize)
        .flat_map(|frame| {
            let phase = std::f32::consts::TAU * 220.0 * frame as f32 / RATE as f32;
            let transient = if frame % 12_000 < 64 { 0.1 } else { 0.0 };
            [phase.sin() * 0.2 + transient, (phase * 1.5).sin() * 0.2]
        })
        .collect();
    let clip = AudioClip::buffered(samples.into(), RATE, CHANNELS as u16, RATE as u64, 1.0);
    let config = AudioMixerSettings {
        buffer_size: case.frames as u32,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(case.voices);
    let mut state = AudioState::new(sender, &config);
    let engine = MixerEngine::new_from_config(&config);
    for _ in 0..case.voices {
        let voice = state
            .play(
                &clip,
                &AudioPlayOptions {
                    looping: true,
                    volume: 1.0 / case.voices as f32,
                    time_stretch: AudioTimeStretchOptions {
                        tempo: case.tempo,
                        transpose_semitones: case.transpose,
                        quality: case.quality,
                    },
                    ..Default::default()
                },
            )
            .expect("benchmark time-stretched voice");
        assert!(state.time_stretch_lookahead_frames(voice).is_ok());
    }
    let commands = receiver.try_iter().collect::<Vec<_>>().into_iter();
    Fixture {
        _clip: clip,
        _state: state,
        engine,
        commands,
        output: vec![0.0; case.frames * CHANNELS],
    }
}

fn time_stretch(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("audio.time-stretch");
    criterion_parameterized_cases!(
        group,
        [
            (
                "audio.time-stretch.low-latency.tempo-1.transpose-0.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 1.0, 0.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-025.transpose-plus24.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 0.25, 24.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-075.transpose-plus7.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 0.75, 7.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-13.transpose-minus7.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 1.3, -7.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-4.transpose-minus24.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 4.0, -24.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-075.transpose-plus7.voices-4.frames-128.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 0.75, 7.0, 4, 128, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-075.transpose-plus7.voices-4.frames-256.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 0.75, 7.0, 4, 256, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-075.transpose-plus7.voices-4.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 0.75, 7.0, 4, 512, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-075.transpose-plus7.voices-4.frames-1024.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 0.75, 7.0, 4, 1024, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-075.transpose-plus7.voices-16.frames-128.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 0.75, 7.0, 16, 128, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-075.transpose-plus7.voices-16.frames-256.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 0.75, 7.0, 16, 256, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-075.transpose-plus7.voices-16.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 0.75, 7.0, 16, 512, 4)
            ),
            (
                "audio.time-stretch.low-latency.tempo-075.transpose-plus7.voices-16.frames-1024.seconds-4",
                Case::new(AudioTimeStretchQuality::LowLatency, 0.75, 7.0, 16, 1024, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-1.transpose-0.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 1.0, 0.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-025.transpose-plus24.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 0.25, 24.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-075.transpose-plus7.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 0.75, 7.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-13.transpose-minus7.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 1.3, -7.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-4.transpose-minus24.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 4.0, -24.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-075.transpose-plus7.voices-4.frames-128.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 0.75, 7.0, 4, 128, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-075.transpose-plus7.voices-4.frames-256.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 0.75, 7.0, 4, 256, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-075.transpose-plus7.voices-4.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 0.75, 7.0, 4, 512, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-075.transpose-plus7.voices-4.frames-1024.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 0.75, 7.0, 4, 1024, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-075.transpose-plus7.voices-16.frames-128.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 0.75, 7.0, 16, 128, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-075.transpose-plus7.voices-16.frames-256.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 0.75, 7.0, 16, 256, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-075.transpose-plus7.voices-16.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 0.75, 7.0, 16, 512, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-075.transpose-plus7.voices-16.frames-1024.seconds-4",
                Case::new(AudioTimeStretchQuality::Balanced, 0.75, 7.0, 16, 1024, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-1.transpose-0.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 1.0, 0.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-025.transpose-plus24.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 0.25, 24.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-075.transpose-plus7.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 0.75, 7.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-13.transpose-minus7.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 1.3, -7.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-4.transpose-minus24.voices-1.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 4.0, -24.0, 1, 512, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-075.transpose-plus7.voices-4.frames-128.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 0.75, 7.0, 4, 128, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-075.transpose-plus7.voices-4.frames-256.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 0.75, 7.0, 4, 256, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-075.transpose-plus7.voices-4.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 0.75, 7.0, 4, 512, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-075.transpose-plus7.voices-4.frames-1024.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 0.75, 7.0, 4, 1024, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-075.transpose-plus7.voices-16.frames-128.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 0.75, 7.0, 16, 128, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-075.transpose-plus7.voices-16.frames-256.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 0.75, 7.0, 16, 256, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-075.transpose-plus7.voices-16.frames-512.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 0.75, 7.0, 16, 512, 4)
            ),
            (
                "audio.time-stretch.high-quality.tempo-075.transpose-plus7.voices-16.frames-1024.seconds-4",
                Case::new(AudioTimeStretchQuality::HighQuality, 0.75, 7.0, 16, 1024, 4)
            ),
            (
                "audio.time-stretch.balanced.tempo-075.transpose-plus7.voices-4.frames-512.seconds-60",
                Case::new(AudioTimeStretchQuality::Balanced, 0.75, 7.0, 4, 512, 60)
            ),
        ],
        |b, case| {
            let mut fixture = fixture(case);
            let blocks = case.seconds * RATE as usize / case.frames;
            b.iter(|| {
                for block in 0..blocks {
                    if block == 0 {
                        for command in fixture.commands.by_ref() {
                            fixture
                                .engine
                                .apply_command(command)
                                .expect("prepared benchmark command");
                        }
                    }
                    fixture
                        .engine
                        .render(black_box(&mut fixture.output), case.frames, CHANNELS, RATE);
                    fixture.engine.advance_clock(case.frames as u64);
                    black_box(&fixture.output);
                }
            });
            assert!(fixture.output.iter().all(|sample| sample.is_finite()));
        }
    );
    group.finish();
}

instruction_group!(benches, time_stretch);
criterion_main!(benches);
