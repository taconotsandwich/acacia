use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex};
use std::{f64::consts::TAU, sync::Arc};

pub(super) mod state;

/// Streaming STFT synthesis with instantaneous-frequency phase propagation
/// and identity phase locking around spectral peaks. Only history is saved;
/// FFT plans, windows and scratch are reconstructed during preparation.
pub(super) struct Vocoder {
    hop: usize,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    time: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    magnitudes: Vec<f32>,
    peaks: Vec<usize>,
    phase_accum: Vec<f64>,
    prev_phase: Vec<f64>,
    overlap: Vec<f32>,
    weight: Vec<f32>,
    fraction: f64,
    advance: usize,
    initialized: bool,
}

impl Vocoder {
    pub(super) fn new(length: usize, hop: usize) -> Self {
        let mut planner = RealFftPlanner::new();
        let forward = planner.plan_fft_forward(length);
        let inverse = planner.plan_fft_inverse(length);
        let scratch = forward.get_scratch_len().max(inverse.get_scratch_len());
        // The power-of-two plans' scratch bound is included in memory admission.
        assert!(scratch <= length * 2);
        let bins = length / 2 + 1;
        Self {
            hop,
            forward,
            inverse,
            window: (0..length)
                .map(|i| (0.5 - 0.5 * (TAU * i as f64 / length as f64).cos()) as f32)
                .collect(),
            time: vec![0.0; length],
            spectrum: vec![Complex::default(); bins],
            scratch: vec![Complex::default(); scratch],
            magnitudes: vec![0.0; bins],
            peaks: Vec::with_capacity(bins),
            phase_accum: vec![0.0; bins],
            prev_phase: vec![0.0; bins],
            overlap: vec![0.0; length],
            weight: vec![0.0; length],
            fraction: 0.0,
            advance: 0,
            initialized: false,
        }
    }

    pub(super) fn reset(&mut self) {
        self.phase_accum.fill(0.0);
        self.prev_phase.fill(0.0);
        self.overlap.fill(0.0);
        self.weight.fill(0.0);
        self.fraction = 0.0;
        self.advance = 0;
        self.initialized = false;
    }

    pub(super) fn process(&mut self, input: &[f32], ratio: f64, output: &mut Vec<f32>) {
        let length = self.window.len();
        assert_eq!(input.len(), length);
        for ((sample, input), window) in self.time.iter_mut().zip(input).zip(&self.window) {
            *sample = input * window;
        }
        self.forward
            .process_with_scratch(&mut self.time, &mut self.spectrum, &mut self.scratch)
            .expect("prepared forward FFT buffers");
        self.propagate_phase();
        self.lock_peaks();
        self.inverse
            .process_with_scratch(&mut self.spectrum, &mut self.time, &mut self.scratch)
            .expect("prepared inverse FFT buffers");
        for i in 0..length {
            self.overlap[i] += self.time[i] * self.window[i] / length as f32;
            self.weight[i] += self.window[i] * self.window[i];
        }

        // Emit integer samples on one fractional clock. Using the actual
        // previous integer hop for phase propagation avoids hop-rounding drift.
        let next = super::snap_source_frame(self.fraction + self.hop as f64 * ratio);
        let frames = next.floor() as usize;
        assert!(frames <= length && frames <= output.capacity());
        output.clear();
        output.extend((0..frames).map(|i| {
            if self.weight[i] > 1e-8 {
                let sample = self.overlap[i] / self.weight[i];
                if sample.is_finite() { sample } else { 0.0 }
            } else {
                0.0
            }
        }));
        self.overlap.copy_within(frames.., 0);
        self.overlap[length - frames..].fill(0.0);
        self.weight.copy_within(frames.., 0);
        self.weight[length - frames..].fill(0.0);
        self.fraction = next.fract();
        self.advance = frames;
        self.initialized = true;
    }

    fn propagate_phase(&mut self) {
        let bin_frequency = TAU / self.window.len() as f64;
        for (i, bin) in self.spectrum.iter().enumerate() {
            let magnitude = bin.norm();
            let phase = if magnitude.is_finite() && magnitude > 1e-20 {
                f64::from(bin.im.atan2(bin.re))
            } else {
                0.0
            };
            self.magnitudes[i] = if magnitude.is_finite() {
                magnitude
            } else {
                0.0
            };
            let frequency = bin_frequency * i as f64;
            let deviation = wrap(phase - self.prev_phase[i] - frequency * self.hop as f64);
            self.phase_accum[i] = if self.initialized {
                wrap(
                    self.phase_accum[i]
                        + (frequency + deviation / self.hop as f64) * self.advance as f64,
                )
            } else {
                wrap(phase)
            };
            self.prev_phase[i] = phase;
        }
    }

    fn lock_peaks(&mut self) {
        self.peaks.clear();
        let last = self.magnitudes.len() - 1;
        for i in 1..last {
            if self.magnitudes[i] > 1e-12
                && self.magnitudes[i] > self.magnitudes[i - 1]
                && self.magnitudes[i] >= self.magnitudes[i + 1]
            {
                self.peaks.push(i);
            }
        }
        let mut nearest = 0;
        for i in 0..=last {
            while nearest + 1 < self.peaks.len()
                && i * 2 > self.peaks[nearest] + self.peaks[nearest + 1]
            {
                nearest += 1;
            }
            let phase = if i > 0 && i < last && !self.peaks.is_empty() {
                let peak = self.peaks[nearest];
                wrap(self.phase_accum[peak] + self.prev_phase[i] - self.prev_phase[peak])
            } else {
                self.phase_accum[i]
            };
            let (sin, cos) = phase.sin_cos();
            self.spectrum[i] = Complex::new(
                self.magnitudes[i] * cos as f32,
                self.magnitudes[i] * sin as f32,
            );
        }
        // RealFFT requires real DC and Nyquist bins.
        self.spectrum[0].im = 0.0;
        self.spectrum[last].im = 0.0;
    }
}

fn wrap(phase: f64) -> f64 {
    // Subtracting a rounded multiple can land just outside [-PI, PI] at
    // Nyquist after a large synthesis hop, making our own snapshots invalid.
    let phase = phase % TAU;
    if phase > std::f64::consts::PI {
        phase - TAU
    } else if phase < -std::f64::consts::PI {
        phase + TAU
    } else {
        phase
    }
}
