use std::{
    num::NonZeroU64,
    ptr::NonNull,
    time::{Duration, Instant},
};

use objc2::runtime::ProtocolObject;
use objc2_metal::MTLDevice;

use super::TimestampRejection;

pub(super) const SAMPLE_COUNT: usize = 256;
// An acceptance bound between observations, not a claim of measurement accuracy.
const MAX_SPREAD_PPM: u128 = 5_000;
const MIN_CPU_SPAN_NS: u64 = 5_000;
const MIN_GPU_SPAN: u64 = 256;
// Back-to-back samples in an optimized build span under a microsecond, too
// short for either minimum, so samples are paced by the host clock instead.
const SAMPLE_SPACING: Duration = Duration::from_nanos(250);

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ClockSample {
    pub cpu: u64,
    pub gpu: u64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Calibration {
    pub period_picoseconds: NonZeroU64,
    pub spread_ppm: u64,
    pub minimum_cpu_span_ns: u64,
    pub minimum_gpu_span: u64,
}

pub(super) fn measure(
    device: &ProtocolObject<dyn MTLDevice>,
) -> Result<Calibration, TimestampRejection> {
    let mut samples = [ClockSample::default(); SAMPLE_COUNT];
    let started = Instant::now();
    for (index, sample) in samples.iter_mut().enumerate() {
        let due = SAMPLE_SPACING * index as u32;
        while started.elapsed() < due {
            std::hint::spin_loop();
        }
        // SAFETY: both initialized outputs remain uniquely borrowed, non-null and valid
        // for this synchronous call. No GPU commands or waits are issued here.
        unsafe {
            device.sampleTimestamps_gpuTimestamp(
                NonNull::from(&mut sample.cpu),
                NonNull::from(&mut sample.gpu),
            );
        }
    }
    estimate(&samples)
}

pub(super) fn estimate(
    samples: &[ClockSample; SAMPLE_COUNT],
) -> Result<Calibration, TimestampRejection> {
    for (index, pair) in samples.windows(2).enumerate() {
        let cpu_went_backward = pair[1].cpu < pair[0].cpu;
        let gpu_went_backward = pair[1].gpu < pair[0].gpu;
        if cpu_went_backward || gpu_went_backward {
            return Err(TimestampRejection::NonMonotonicClocks {
                sample: index + 1,
                cpu_went_backward,
                gpu_went_backward,
            });
        }
    }
    // Metal documents the paired CPU reference values in nanoseconds. GPU values
    // remain native ticks. Disjoint observations avoid treating one noisy delta
    // as several independent measurements.
    let mut periods = [0_u64; 3];
    let mut minimum_cpu_span_ns = u64::MAX;
    let mut minimum_gpu_span = u64::MAX;
    for (index, (first, last)) in [(0, 84), (85, 169), (170, 255)].into_iter().enumerate() {
        // The adjacent-pair check above proves these endpoint differences nonnegative.
        let cpu = samples[last]
            .cpu
            .checked_sub(samples[first].cpu)
            .expect("monotonic CPU");
        let gpu = samples[last]
            .gpu
            .checked_sub(samples[first].gpu)
            .expect("monotonic GPU");
        if cpu < MIN_CPU_SPAN_NS || gpu < MIN_GPU_SPAN {
            return Err(TimestampRejection::InsufficientCalibrationSpan {
                window: index,
                cpu_span_ns: cpu,
                gpu_span: gpu,
            });
        }
        minimum_cpu_span_ns = minimum_cpu_span_ns.min(cpu);
        minimum_gpu_span = minimum_gpu_span.min(gpu);
        let invalid_period = || TimestampRejection::UnrepresentableCalibrationPeriod {
            window: index,
            cpu_span_ns: cpu,
            gpu_span: gpu,
        };
        let picoseconds = (u128::from(cpu) * 1_000 + u128::from(gpu) / 2)
            .checked_div(u128::from(gpu))
            .ok_or_else(invalid_period)?;
        periods[index] = u64::try_from(picoseconds)
            .ok()
            .and_then(NonZeroU64::new)
            .ok_or_else(invalid_period)?
            .get();
    }
    periods.sort_unstable();
    let period = NonZeroU64::new(periods[1]).expect("three positive period observations");
    let spread = u128::from(periods[2] - periods[0]) * 1_000_000 / u128::from(period.get());
    if spread > MAX_SPREAD_PPM {
        return Err(TimestampRejection::UnstableCalibration {
            periods_picoseconds: periods,
            spread_ppm: spread,
            minimum_cpu_span_ns,
            minimum_gpu_span,
        });
    }
    Ok(Calibration {
        period_picoseconds: period,
        spread_ppm: spread as u64,
        minimum_cpu_span_ns,
        minimum_gpu_span,
    })
}

#[cfg(test)]
#[path = "../../tests/macos/timestamps/calibration.rs"]
mod tests;
