use std::hint::black_box;

use acacia_audio_mixer::{
    analysis::{ConstantQAnalyzer, ConstantQOptions},
    mixer::analysis::AudioAnalyzer,
};
use acacia_benchmark_support::{Instructions, criterion_case};
use criterion::{Criterion, criterion_main};

const RATE: u32 = 48_000;

fn benchmark_suite(criterion: &mut Criterion<Instructions>) {
    let mut analyzer = ConstantQAnalyzer::new(&ConstantQOptions::default(), RATE, None).unwrap();
    let samples: Vec<f32> = (0..RATE)
        .map(|frame| {
            (0.5 * (std::f64::consts::TAU * 440.0 * f64::from(frame) / f64::from(RATE) + 0.3).cos())
                as f32
        })
        .collect();
    let mut group = criterion.benchmark_group("audio-constant-q");
    criterion_case!(group, "audio.constant-q.default", |bencher| {
        bencher.iter(|| {
            for second in 0..10 {
                analyzer.analyze(black_box(&samples), 1, RATE, second * u64::from(RATE));
            }
            black_box(&analyzer);
        });
    });
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
