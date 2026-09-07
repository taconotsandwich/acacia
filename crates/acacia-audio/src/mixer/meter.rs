use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MeterReading {
    pub peak: [f32; 2],
    pub rms: [f32; 2],
}

#[derive(Debug, Default)]
pub struct BusMeter {
    peak: [AtomicU32; 2],
    rms: [AtomicU32; 2],
}

impl BusMeter {
    pub fn read(&self) -> MeterReading {
        MeterReading {
            peak: std::array::from_fn(|i| f32::from_bits(self.peak[i].load(Ordering::Relaxed))),
            rms: std::array::from_fn(|i| f32::from_bits(self.rms[i].load(Ordering::Relaxed))),
        }
    }

    pub(crate) fn update(&self, samples: &[f32], channels: usize, sample_rate: u32) {
        let frames = samples.len() / channels;
        let decay = 10.0_f32.powf(-12.0 * frames as f32 / sample_rate as f32 / 20.0);
        for channel in 0..2 {
            let source = channel.min(channels - 1);
            let mut peak = f32::from_bits(self.peak[channel].load(Ordering::Relaxed)) * decay;
            let mut squares = 0.0_f64;
            for frame in samples.chunks_exact(channels) {
                let value = frame[source].abs();
                peak = peak.max(value);
                squares += f64::from(value).powi(2);
            }
            let rms = (squares / frames.max(1) as f64).sqrt() as f32;
            self.peak[channel].store(peak.to_bits(), Ordering::Relaxed);
            self.rms[channel].store(rms.to_bits(), Ordering::Relaxed);
        }
    }

    pub(crate) fn reset(&self) {
        for value in self.peak.iter().chain(&self.rms) {
            value.store(0, Ordering::Relaxed);
        }
    }
}
