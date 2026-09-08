use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BusMeterSnapshot {
    pub channels: u32,
    pub peak: [f32; 8],
    pub rms: [f32; 8],
}

impl BusMeterSnapshot {
    pub fn peak_level(&self) -> f32 {
        self.peak[..self.channels.min(8) as usize]
            .iter()
            .copied()
            .fold(0.0, f32::max)
    }

    pub fn rms_level(&self) -> f32 {
        (self.rms[..self.channels.min(8) as usize]
            .iter()
            .map(|value| value.powi(2))
            .sum::<f32>()
            / self.channels.clamp(1, 8) as f32)
            .sqrt()
    }
}

#[derive(Debug, Default)]
pub struct BusMeter {
    channels: AtomicU32,
    peak: [AtomicU32; 8],
    rms: [AtomicU32; 8],
}

impl BusMeter {
    pub fn read(&self) -> BusMeterSnapshot {
        BusMeterSnapshot {
            channels: self.channels.load(Ordering::Relaxed),
            peak: std::array::from_fn(|i| f32::from_bits(self.peak[i].load(Ordering::Relaxed))),
            rms: std::array::from_fn(|i| f32::from_bits(self.rms[i].load(Ordering::Relaxed))),
        }
    }

    pub(crate) fn update(&self, samples: &[f32], channels: usize, sample_rate: u32) {
        let frames = samples.len() / channels;
        let decay = 10.0_f32.powf(-12.0 * frames as f32 / sample_rate as f32 / 20.0);
        for channel in 0..channels.min(8) {
            let mut peak = f32::from_bits(self.peak[channel].load(Ordering::Relaxed)) * decay;
            let mut squares = 0.0_f64;
            for frame in samples.chunks_exact(channels) {
                let value = frame[channel].abs();
                peak = peak.max(value);
                squares += f64::from(value).powi(2);
            }
            let rms = (squares / frames.max(1) as f64).sqrt() as f32;
            self.peak[channel].store(peak.to_bits(), Ordering::Relaxed);
            self.rms[channel].store(rms.to_bits(), Ordering::Relaxed);
        }
        for channel in channels.min(8)..8 {
            self.peak[channel].store(0, Ordering::Relaxed);
            self.rms[channel].store(0, Ordering::Relaxed);
        }
        self.channels
            .store(channels.min(8) as u32, Ordering::Relaxed);
    }

    pub(crate) fn reset(&self) {
        for value in self.peak.iter().chain(&self.rms) {
            value.store(0, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_each_output_channel_and_aggregates_all_channels_without_allocations() {
        let meter = BusMeter::default();
        let samples = [0.0, 0.25, -0.5, 0.75, -1.0, 0.125, -0.375, 0.625];
        let operations = crate::test_allocation::measure_memory_operations(|| {
            meter.update(&samples, 8, 48_000);
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        let reading = meter.read();
        assert_eq!(reading.channels, 8);
        assert_eq!(reading.peak, samples.map(f32::abs));
        assert_eq!(reading.rms, samples.map(f32::abs));
        assert_eq!(reading.peak_level(), 1.0);
        assert!(
            (reading.rms_level() - (samples.iter().map(|v| v * v).sum::<f32>() / 8.0).sqrt()).abs()
                < 1e-6
        );
        meter.reset();
        assert_eq!(meter.read().peak_level(), 0.0);
        assert_eq!(meter.read().rms_level(), 0.0);
        meter.update(&[0.5, -0.5], 1, 48_000);
        assert_eq!(meter.read().channels, 1);
        assert_eq!(meter.read().rms, [0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }
}
