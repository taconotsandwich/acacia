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
    locked_phase: Vec<f64>,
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
            locked_phase: vec![0.0; bins],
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

    pub(super) fn analyze(&mut self, input: &[f32]) {
        let length = self.window.len();
        assert_eq!(input.len(), length);
        for (i, input) in input.iter().enumerate() {
            self.time[i] = input * self.window_value(i);
        }
        self.forward
            .process_with_scratch(&mut self.time, &mut self.spectrum, &mut self.scratch)
            .expect("prepared forward FFT buffers");
        self.propagate_phase();
        self.lock_peaks();
    }

    pub(super) fn link_channels(first: &mut Self, second: &mut Self) {
        // Share each bin's synthesis rotation, retaining its measured input
        // phase difference. The stronger lane supplies the reference, so a
        // quiet mid or side lane cannot steer the audible lane's phase.
        for i in 0..first.magnitudes.len() {
            let (leader, follower) = if first.magnitudes[i] >= second.magnitudes[i] {
                (&mut *first, &mut *second)
            } else {
                (&mut *second, &mut *first)
            };
            let phase =
                wrap(leader.locked_phase[i] + follower.prev_phase[i] - leader.prev_phase[i]);
            follower.locked_phase[i] = phase;
            follower.phase_accum[i] = phase;
        }
    }

    pub(super) fn render(&mut self, ratio: f64, output: &mut Vec<f32>) {
        let length = self.window.len();
        for (i, bin) in self.spectrum.iter_mut().enumerate() {
            // Keep accumulated phase in f64; only the final PCM rotation needs
            // f32 precision. Double-precision sin/cos dominated the profile.
            let (sin, cos) = (self.locked_phase[i] as f32).sin_cos();
            *bin = Complex::new(self.magnitudes[i] * cos, self.magnitudes[i] * sin);
        }
        // RealFFT requires real DC and Nyquist bins.
        self.spectrum[0].im = 0.0;
        self.spectrum[length / 2].im = 0.0;
        self.inverse
            .process_with_scratch(&mut self.spectrum, &mut self.time, &mut self.scratch)
            .expect("prepared inverse FFT buffers");
        for i in 0..length {
            let window = self.window_value(i);
            self.overlap[i] += self.time[i] * window / length as f32;
            self.weight[i] += window * window;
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

    fn window_value(&self, index: usize) -> f32 {
        // No earlier window covers the beginning of a new source. Keep its
        // leading half open so a first-frame attack survives, and normalize
        // with the same window during overlap-add. Subsequent windows use Hann.
        if !self.initialized && index < self.window.len() / 2 {
            1.0
        } else {
            self.window[index]
        }
    }

    fn propagate_phase(&mut self) {
        let bin_frequency = TAU / self.window.len() as f64;
        for (i, bin) in self.spectrum.iter().enumerate() {
            // f64 products cover the full f32 range without overflow or
            // underflow and avoid the general-purpose hypot call per bin.
            let real = f64::from(bin.re);
            let imaginary = f64::from(bin.im);
            let magnitude = (real * real + imaginary * imaginary).sqrt() as f32;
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
        if self.magnitudes[0] > 1e-12 && self.magnitudes[0] > self.magnitudes[1] {
            self.peaks.push(0);
        }
        for i in 1..last {
            if self.magnitudes[i] > 1e-12
                && self.magnitudes[i] > self.magnitudes[i - 1]
                && self.magnitudes[i] >= self.magnitudes[i + 1]
            {
                self.peaks.push(i);
            }
        }
        if self.magnitudes[last] > 1e-12 && self.magnitudes[last] > self.magnitudes[last - 1] {
            self.peaks.push(last);
        }
        let mut nearest = 0;
        for i in 0..=last {
            while nearest + 1 < self.peaks.len()
                && i * 2 > self.peaks[nearest] + self.peaks[nearest + 1]
            {
                nearest += 1;
            }
            self.locked_phase[i] = if i > 0 && i < last && !self.peaks.is_empty() {
                let peak = self.peaks[nearest];
                wrap(self.phase_accum[peak] + self.prev_phase[i] - self.prev_phase[peak])
            } else {
                self.phase_accum[i]
            };
        }
        self.phase_accum.copy_from_slice(&self.locked_phase);
    }
}

fn wrap(phase: f64) -> f64 {
    // Prepared hops and supported rates bound the argument to a few thousand
    // radians. Rounded reduction avoids the measured fmod hot path; clamping
    // only corrects boundary roundoff so snapshots always satisfy [-PI, PI].
    let phase = phase - TAU * (phase / TAU).round();
    phase.clamp(-std::f64::consts::PI, std::f64::consts::PI)
}

#[cfg(test)]
#[path = "../tests/time_pitch_vocoder.rs"]
mod tests;
