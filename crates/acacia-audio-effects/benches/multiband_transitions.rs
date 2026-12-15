use std::hint::black_box;

use acacia_audio_core::AudioMemory;
use acacia_audio_effects::{AudioEffectProcessor, effects::MultibandDynamics};
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases, instruction_group};
use criterion::{Criterion, criterion_main};

const RATE: u32 = 48_000;
const FRAMES: usize = 512;
const CHANNELS: usize = 2;
const BLOCKS: usize = 938;

fn fixture() -> (MultibandDynamics, Vec<f32>) {
    let effect =
        MultibandDynamics::new(FRAMES, CHANNELS, RATE, &AudioMemory::default()).expect("benchmark multiband effect");
    let input = (0..FRAMES)
        .flat_map(|frame| {
            let sample = (frame as f32 * std::f32::consts::TAU * 1000.0 / RATE as f32).sin() * 0.1;
            [sample; CHANNELS]
        })
        .collect();
    (effect, input)
}

fn multiband_transitions(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("audio.multiband-transition");
    criterion_parameterized_cases!(
        group,
        [
            ("audio.multiband-transition.none", None::<usize>),
            (
                "audio.multiband-transition.low-gain-db",
                Some(MultibandDynamics::LOW_GAIN_DB)
            ),
            (
                "audio.multiband-transition.low-crossover-hz",
                Some(MultibandDynamics::LOW_CROSSOVER_HZ)
            ),
        ],
        |b, &parameter| {
            let (mut effect, input) = fixture();
            let mut buffer = [0.0; FRAMES * CHANNELS];
            b.iter(|| {
                for block in 0..BLOCKS {
                    if let Some(index) = parameter {
                        let value = if index == MultibandDynamics::LOW_GAIN_DB {
                            if block % 2 == 0 { -12.0 } else { 0.0 }
                        } else if block % 2 == 0 {
                            200.0
                        } else {
                            1500.0
                        };
                        effect.set_param(index, value.into());
                    }
                    buffer.copy_from_slice(&input);
                    effect.process(black_box(&mut buffer), FRAMES, CHANNELS, RATE, None);
                    black_box(&buffer);
                }
            });
        }
    );
    group.finish();
}

instruction_group!(benches, multiband_transitions);
criterion_main!(benches);
