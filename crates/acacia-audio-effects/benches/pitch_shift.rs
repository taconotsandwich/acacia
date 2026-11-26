use std::hint::black_box;

use acacia_audio_core::AudioMemory;
use acacia_audio_effects::{DspEffect, dsp::PitchShift};
use acacia_benchmark_support::{Instructions, criterion_case};
use criterion::{Bencher, Criterion, criterion_main};

fn measure(bencher: &mut Bencher<'_, Instructions>, semitones: f32) {
    let mut effect = PitchShift::new(2, 48_000, &AudioMemory::default()).unwrap();
    effect.set_param(PitchShift::SEMITONES, semitones.into());
    let source: [f32; 1024] = std::array::from_fn(|i| (i as f32 * 0.0576).sin() * 0.5);
    let mut buffer = [0.0; 1024];
    let blocks = 4 * 48_000 / 512;
    bencher.iter(|| {
        for _ in 0..blocks {
            buffer.copy_from_slice(&source);
            effect.process(black_box(&mut buffer), 512, 2, 48_000, None);
            black_box(&buffer);
        }
    });
}

fn benchmark_suite(criterion: &mut Criterion<Instructions>) {
    let mut group = criterion.benchmark_group("audio-pitch-shift");
    criterion_case!(group, "audio.pitch-shift.-24", |bencher| measure(
        bencher, -24.0
    ));
    criterion_case!(group, "audio.pitch-shift.-7", |bencher| measure(
        bencher, -7.0
    ));
    criterion_case!(group, "audio.pitch-shift.7", |bencher| measure(
        bencher, 7.0
    ));
    criterion_case!(group, "audio.pitch-shift.24", |bencher| measure(
        bencher, 24.0
    ));
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
