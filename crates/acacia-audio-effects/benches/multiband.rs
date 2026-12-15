use std::hint::black_box;

use acacia_audio_core::AudioMemory;
use acacia_audio_effects::{AudioEffectProcessor, effects::MAX_CHANNELS, effects::MultibandDynamics};
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases, instruction_group};
use criterion::{Criterion, criterion_main};

const RATE: u32 = 48_000;
const FRAMES: usize = 512;
const CHANNELS: usize = 2;
const BLOCKS: usize = 10 * RATE as usize / FRAMES;

fn fixture(lookahead: f32) -> (MultibandDynamics, Vec<f32>) {
    let mut effect = MultibandDynamics::new(FRAMES, MAX_CHANNELS, RATE, &AudioMemory::default())
        .expect("benchmark multiband effect");
    for index in [
        MultibandDynamics::LOW_UPPER_RATIO,
        MultibandDynamics::MID_UPPER_RATIO,
        MultibandDynamics::HIGH_UPPER_RATIO,
    ] {
        effect.set_param(index, (4.0).into());
    }
    effect.set_param(MultibandDynamics::LOOKAHEAD_MS, lookahead.into());
    let input = (0..FRAMES)
        .flat_map(|frame| {
            let sample = (std::f64::consts::TAU * 1000.0 * frame as f64 / f64::from(RATE)).sin() as f32;
            [sample; CHANNELS]
        })
        .collect();
    (effect, input)
}

fn multiband(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("audio.multiband");
    criterion_parameterized_cases!(
        group,
        [
            ("audio.multiband.0", 0.0_f32),
            ("audio.multiband.5", 5.0_f32),
            ("audio.multiband.10", 10.0_f32),
        ],
        |b, &lookahead| {
            let (mut effect, input) = fixture(lookahead);
            let mut buffer = [0.0; FRAMES * CHANNELS];
            b.iter(|| {
                for _ in 0..BLOCKS {
                    buffer.copy_from_slice(&input);
                    effect.process(black_box(&mut buffer), FRAMES, CHANNELS, RATE, None);
                    black_box(&buffer);
                }
            });
        }
    );
    group.finish();
}

instruction_group!(benches, multiband);
criterion_main!(benches);
