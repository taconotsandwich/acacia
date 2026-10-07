use std::sync::OnceLock;

pub(crate) const HALF: usize = 192;
pub(super) const TAPS: usize = 2 * HALF;
pub(super) const PHASES: usize = 128;
const RATE_STEPS: usize = 32;
const RATES: usize = 4 * RATE_STEPS + 1;
const STRIDE: usize = (PHASES + 1) * TAPS;
static BANK: OnceLock<Bank> = OnceLock::new();

struct Bank {
    weights: Box<[f32]>,
    simd: bool,
}

fn half_length(ratio: f64) -> usize {
    if ratio <= 4.0 {
        64
    } else if ratio <= 8.0 {
        128
    } else {
        HALF
    }
}

fn fill_kernel(kernel: &mut [f32], ratio: f64, phase: usize) {
    let half = half_length(ratio);
    let cutoff = 0.95 / ratio;
    for (tap, weight) in kernel.iter_mut().enumerate() {
        let distance = tap as f64 - HALF as f64 + 1.0 - phase as f64 / PHASES as f64;
        *weight = if distance.abs() >= half as f64 {
            0.0
        } else {
            let x = std::f64::consts::PI * distance;
            // The common cutoff factor cancels during normalization. Remove
            // it before converting to f32 so large sample-bank pitch ratios
            // cannot underflow every weight and divide by a zero sum.
            let argument = x * cutoff;
            let sinc = if argument == 0.0 {
                1.0
            } else {
                argument.sin() / argument
            };
            let angle = x / half as f64;
            (sinc * (0.42 + 0.5 * angle.cos() + 0.08 * (2.0 * angle).cos())) as f32
        };
    }
    let sum = kernel.iter().sum::<f32>();
    for weight in kernel {
        *weight /= sum;
    }
}

pub(crate) fn prepare() {
    BANK.get_or_init(|| {
        let mut bank = vec![0.0; RATES * STRIDE];
        for rate in 0..RATES {
            let ratio = 2.0_f64.powf(rate as f64 / RATE_STEPS as f64);
            for phase in 0..=PHASES {
                let start = rate * STRIDE + phase * TAPS;
                fill_kernel(&mut bank[start..start + TAPS], ratio, phase);
            }
        }
        Bank {
            weights: bank.into_boxed_slice(),
            #[cfg(target_arch = "x86_64")]
            simd: std::is_x86_feature_detected!("avx") && std::is_x86_feature_detected!("fma"),
            #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
            simd: true,
            #[cfg(not(any(
                target_arch = "x86_64",
                all(target_arch = "aarch64", target_feature = "neon")
            )))]
            simd: false,
        }
    });
}

#[derive(Debug)]
pub(crate) struct Scratch {
    pub(super) kernels: Box<[f32]>,
    pub(super) half: usize,
    pub(super) simd: bool,
    pub(super) cached_phase: f32,
    pub(super) cached_weights: [f32; TAPS],
    ratio: f64,
    ready: [bool; PHASES + 1],
    rates: [usize; 2],
    rate_blend: f32,
}

impl Default for Scratch {
    fn default() -> Self {
        prepare();
        Self {
            kernels: vec![0.0; STRIDE].into_boxed_slice(),
            half: HALF,
            simd: BANK.get().expect("prepared bank").simd,
            cached_phase: f32::NAN,
            cached_weights: [0.0; TAPS],
            ratio: f64::NAN,
            ready: [false; PHASES + 1],
            rates: [0; 2],
            rate_blend: 0.0,
        }
    }
}

impl Scratch {
    pub(crate) const fn storage_bytes() -> usize {
        STRIDE * size_of::<f32>()
    }

    pub(crate) fn prepare_rate(&mut self, ratio: f64) {
        let ratio = ratio.max(1.0);
        if self.ratio == ratio {
            return;
        }
        self.ratio = ratio;
        self.cached_phase = f32::NAN;
        self.ready.fill(false);
        if ratio > 16.0 {
            // Import conversions and MIDI sample tuning can exceed the
            // precomputed bank. Generate the same kernel at their cutoff.
            self.half = HALF;
            return;
        }
        let rate = ratio.log2() * RATE_STEPS as f64;
        let lo = rate.floor() as usize;
        let hi = rate.ceil() as usize;
        self.rates = [lo, hi];
        self.rate_blend = (rate - lo as f64) as f32;
        self.half = half_length(2.0_f64.powf(hi as f64 / RATE_STEPS as f64));
    }

    pub(super) fn prepare_phase(&mut self, phase: usize) {
        if self.ready[phase] {
            return;
        }
        self.ready[phase] = true;
        if self.ratio > 16.0 {
            fill_kernel(
                &mut self.kernels[phase * TAPS..(phase + 1) * TAPS],
                self.ratio,
                phase,
            );
            return;
        }
        let bank = BANK.get().expect("prepared bank");
        let [lo, hi] = self.rates;
        let start = phase * TAPS + HALF - self.half;
        let count = self.half * 2;
        let lower = &bank.weights[lo * STRIDE + start..lo * STRIDE + start + count];
        let upper = &bank.weights[hi * STRIDE + start..hi * STRIDE + start + count];
        let output = &mut self.kernels[start..start + count];
        if lo == hi {
            output.copy_from_slice(lower);
        } else {
            super::interpolate_weights(output, [lower, upper], self.rate_blend, self.simd);
        }
    }
}
