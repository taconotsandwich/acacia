use std::hint::black_box;

use acacia_audio_core::resample::{
    ResampleScratch, ResampleSpec, convert_source_format_into, streaming_input_frames,
};
use acacia_benchmark_support::{Instructions, criterion_case};
use criterion::{Bencher, Criterion, criterion_main};

fn measure(bencher: &mut Bencher<'_, Instructions>, source_rate: u32) {
    let input = vec![0.25; streaming_input_frames(512, 0.37, f64::from(source_rate), 48_000) * 2];
    let mut output = Vec::with_capacity(1024);
    let mut scratch = ResampleScratch::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    bencher.iter(|| {
        for _ in 0..8 {
            for _ in 0..64 {
                convert_source_format_into(
                    black_box(&input),
                    ResampleSpec {
                        mix_matrix: None,
                        render_samples: true,
                        history: &[],
                        input_channels: 2,
                        source_rate: f64::from(source_rate).into(),
                        output_rate: 48_000,
                        source_phase: 0.37,
                        output_channels: 2,
                        max_output_frames: 512,
                    },
                    &mut output,
                    &mut scratch,
                );
                black_box(&output);
            }
        }
    });
}

fn benchmark_suite(criterion: &mut Criterion<Instructions>) {
    let mut group = criterion.benchmark_group("audio-resampling");
    criterion_case!(group, "audio.resample.44100", |bencher| measure(
        bencher, 44_100
    ));
    criterion_case!(group, "audio.resample.96000", |bencher| measure(
        bencher, 96_000
    ));
    criterion_case!(group, "audio.resample.192000", |bencher| measure(
        bencher, 192_000
    ));
    criterion_case!(group, "audio.resample.763200", |bencher| measure(
        bencher, 763_200
    ));
    criterion_case!(group, "audio.resample.765017", |bencher| measure(
        bencher, 765_017
    ));
    criterion_case!(group, "audio.resample.768000", |bencher| measure(
        bencher, 768_000
    ));
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
