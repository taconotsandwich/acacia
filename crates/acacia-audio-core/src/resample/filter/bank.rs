use crate::memory::AudioMemoryInternal;
use std::sync::{Arc, Mutex, Weak};

use crate::{
    AudioError, AudioMemory, AudioMemoryCategory,
    memory::{MemoryBudget, MemoryReservation, arc_storage_bytes},
};

pub(crate) const HALF: usize = 192;
pub(super) const TAPS: usize = 2 * HALF;
pub(super) const PHASES: usize = 128;
const RATE_STEPS: usize = 32;
const RATES: usize = 4 * RATE_STEPS + 1;
const STRIDE: usize = (PHASES + 1) * TAPS;
static BANK: Mutex<Weak<Bank>> = Mutex::new(Weak::new());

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

impl Bank {
    fn shared() -> Arc<Self> {
        let mut shared = BANK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(bank) = shared.upgrade() {
            return bank;
        }
        let mut bank = vec![0.0; RATES * STRIDE];
        for rate in 0..RATES {
            let ratio = 2.0_f64.powf(rate as f64 / RATE_STEPS as f64);
            for phase in 0..=PHASES {
                let start = rate * STRIDE + phase * TAPS;
                fill_kernel(&mut bank[start..start + TAPS], ratio, phase);
            }
        }
        let bank = Arc::new(Self {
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
        });
        *shared = Arc::downgrade(&bank);
        bank
    }
}

impl Drop for Bank {
    fn drop(&mut self) {
        let mut shared = BANK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Release the cache's weak allocation header too. Another control
        // thread may already have installed a replacement after upgrade failed.
        if std::ptr::eq(shared.as_ptr(), self) {
            *shared = Weak::new();
        }
    }
}

pub struct PreparedBank {
    bank: Arc<Bank>,
    _storage: MemoryReservation,
}

impl std::fmt::Debug for PreparedBank {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedBank")
            .field("storage", &self._storage)
            .finish_non_exhaustive()
    }
}

impl PreparedBank {
    pub(crate) fn storage_bytes() -> u64 {
        (RATES * STRIDE * size_of::<f32>()
            + arc_storage_bytes::<Bank>()
            + arc_storage_bytes::<Self>()) as u64
    }
}

#[derive(Default)]
pub(crate) struct BankCache {
    bank: Option<Arc<PreparedBank>>,
}

impl BankCache {
    pub(crate) fn collect(&mut self) {
        if self
            .bank
            .as_ref()
            .is_some_and(|bank| Arc::strong_count(bank) == 1)
        {
            self.bank = None;
        }
    }

    pub(crate) fn get(&mut self, budget: &MemoryBudget) -> Result<Arc<PreparedBank>, AudioError> {
        if let Some(bank) = &self.bank {
            return Ok(Arc::clone(bank));
        }
        // Each memory owner admits the full shared residency once. A cached
        // process-wide table cannot bypass a different owner's budget limit.
        let storage = budget.reserve(AudioMemoryCategory::Dsp, PreparedBank::storage_bytes())?;
        let bank = Arc::new(PreparedBank {
            bank: Bank::shared(),
            _storage: storage,
        });
        self.bank = Some(Arc::clone(&bank));
        Ok(bank)
    }
}

#[derive(Debug)]
pub struct Scratch {
    bank: Arc<PreparedBank>,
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

#[cfg(test)]
impl Default for Scratch {
    fn default() -> Self {
        Self::new(&AudioMemory::default()).expect("unlimited test memory")
    }
}

impl Scratch {
    pub fn new(memory: &AudioMemory) -> Result<Self, AudioError> {
        let bank = memory.resample_bank()?;
        Ok(Self {
            kernels: vec![0.0; STRIDE].into_boxed_slice(),
            half: HALF,
            simd: bank.bank.simd,
            bank,
            cached_phase: f32::NAN,
            cached_weights: [0.0; TAPS],
            ratio: f64::NAN,
            ready: [false; PHASES + 1],
            rates: [0; 2],
            rate_blend: 0.0,
        })
    }
}

impl Scratch {
    pub const fn storage_bytes() -> usize {
        STRIDE * size_of::<f32>()
    }

    pub fn prepare_rate(&mut self, ratio: f64) {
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
        let bank = &self.bank.bank;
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

#[cfg(test)]
#[path = "../../tests/resample_bank_memory.rs"]
mod tests;
