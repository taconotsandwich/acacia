use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

use acacia_audio_core::Waveform;

// Shared by every mixer and oscillator, including source-graph instances. All
// tables are prepared before callbacks begin; retuning only selects and blends
// immutable samples. Storage is fixed at about 2.1 MiB per process.
const TABLE_FRAMES: usize = 16384;
const LEVELS: usize = 11;

pub(super) struct BandlimitedTables {
    frames: Box<[[[f32; 3]; LEVELS]]>,
}

impl std::fmt::Debug for BandlimitedTables {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BandlimitedTables")
            .field("frames", &TABLE_FRAMES)
            .field("levels", &LEVELS)
            .finish_non_exhaustive()
    }
}

impl BandlimitedTables {
    test_access! {
        pub(super) fn shared() -> &'static Self {
            static TABLES: OnceLock<BandlimitedTables> = OnceLock::new();
            TABLES.get_or_init(Self::build)
        }
    }

    fn build() -> Self {
        let mut frames = vec![[[0.0; 3]; LEVELS]; TABLE_FRAMES].into_boxed_slice();
        for (frame, levels) in frames.iter_mut().enumerate() {
            let angle = TAU * frame as f64 / TABLE_FRAMES as f64;
            let (sin, cos) = angle.sin_cos();
            let (mut harmonic_sin, mut harmonic_cos) = (0.0, 1.0);
            let mut sums = [0.0; 3];
            // Fourier partial sums of the existing phase conventions. Retain
            // identical fundamental gain at every level, including pure tones.
            for harmonic in 1usize..=(1 << (LEVELS - 1)) {
                (harmonic_sin, harmonic_cos) = (
                    harmonic_sin * cos + harmonic_cos * sin,
                    harmonic_cos * cos - harmonic_sin * sin,
                );
                let order = harmonic as f64;
                sums[0] -= 2.0 / PI * harmonic_sin / order;
                if harmonic % 2 == 1 {
                    sums[1] += 4.0 / PI * harmonic_sin / order;
                    sums[2] -= 8.0 / (PI * PI) * harmonic_cos / (order * order);
                }
                if harmonic.is_power_of_two() {
                    levels[harmonic.trailing_zeros() as usize] = sums.map(|x| x as f32);
                }
            }
        }
        Self { frames }
    }

    pub(super) fn sample(&self, waveform: Waveform, phase: f64, step: f64) -> f64 {
        let shape = match waveform {
            Waveform::Sawtooth => 0,
            Waveform::Square => 1,
            Waveform::Triangle => 2,
            _ => unreachable!(),
        };
        // Neither selected table contains a partial above Nyquist. Fade the
        // extra upper harmonics out before dropping to the next table, keeping
        // the waveform continuous as pitch crosses a level boundary.
        let limit = (0.5 / step.max(f64::MIN_POSITIVE)).min((1 << (LEVELS - 1)) as f64);
        let level = (limit as usize).max(1).ilog2() as usize;
        let position = phase * TABLE_FRAMES as f64;
        let frame = position as usize;
        let fraction = position - frame as f64;
        let read = |index: usize| {
            // Cubic interpolation suppresses the lookup's spectral images;
            // linear interpolation leaves measurable aliases at bass pitches.
            let sample =
                |offset: usize| f64::from(self.frames[offset & (TABLE_FRAMES - 1)][index][shape]);
            let a = sample(frame + TABLE_FRAMES - 1);
            let b = sample(frame);
            let c = sample(frame + 1);
            let d = sample(frame + 2);
            b + 0.5
                * fraction
                * (c - a
                    + fraction
                        * (2.0 * a - 5.0 * b + 4.0 * c - d + fraction * (3.0 * (b - c) + d - a)))
        };
        let high = read(level);
        if level == 0 {
            return high;
        }
        let weight = (2.0 - 4.0 * step * (1 << level) as f64).clamp(0.0, 1.0);
        let low = read(level - 1);
        low + (high - low) * weight
    }
}
