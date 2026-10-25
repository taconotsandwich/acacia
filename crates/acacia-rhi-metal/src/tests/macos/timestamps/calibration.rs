use super::{estimate, ClockSample, TimestampRejection, SAMPLE_COUNT};

fn samples(cpu_step: u64, gpu_step: u64) -> [ClockSample; SAMPLE_COUNT] {
    std::array::from_fn(|index| ClockSample {
        cpu: 10_000 + index as u64 * cpu_step,
        gpu: 10_000 + index as u64 * gpu_step,
    })
}

#[test]
fn paired_clock_deltas_measure_a_non_nanosecond_counter() {
    let measured = estimate(&samples(100_000, 1_200)).unwrap();
    assert_eq!(measured.period_picoseconds.get(), 83_333);
    assert_eq!(measured.spread_ppm, 0);
    assert_eq!(measured.minimum_cpu_span_ns, 8_400_000);
    assert_eq!(measured.minimum_gpu_span, 100_800);
}

#[test]
fn insufficient_or_backward_clock_observations_are_unavailable() {
    assert_eq!(
        estimate(&samples(10, 10)).unwrap_err(),
        TimestampRejection::InsufficientCalibrationSpan {
            window: 0,
            cpu_span_ns: 840,
            gpu_span: 840,
        }
    );
    assert!(estimate(&samples(100_000, 1)).is_err());
    let mut backwards = samples(100_000, 1_200);
    backwards[5].gpu = backwards[0].gpu - 1;
    assert!(estimate(&backwards).is_err());
    let mut reset = samples(100_000, 1_200);
    reset[2].gpu = reset[0].gpu - 1;
    assert!(estimate(&reset).is_err());
    let mut stopped = samples(100_000, 1_200);
    stopped[5].cpu = stopped[0].cpu;
    assert!(estimate(&stopped).is_err());
}

#[test]
fn inconsistent_periods_are_not_reported_as_a_device_period() {
    let mut observed = samples(100_000, 1_200);
    for (offset, sample) in observed[170..].iter_mut().enumerate() {
        sample.gpu += offset as u64 * 100;
    }
    assert!(matches!(
        estimate(&observed),
        Err(TimestampRejection::UnstableCalibration {
            spread_ppm: 76_920,
            minimum_cpu_span_ns: 8_400_000,
            minimum_gpu_span: 100_800,
            ..
        })
    ));
}

#[test]
fn unrepresentable_periods_are_unavailable() {
    let overflow = std::array::from_fn(|index| ClockSample {
        cpu: index as u64 * (u64::MAX / (SAMPLE_COUNT - 1) as u64),
        gpu: index as u64 * 256 / 84,
    });
    assert!(matches!(
        estimate(&overflow),
        Err(TimestampRejection::UnrepresentableCalibrationPeriod { window: 0, .. })
    ));
    assert!(matches!(
        estimate(&samples(2_000, 1_000_000_000)),
        Err(TimestampRejection::UnrepresentableCalibrationPeriod { window: 0, .. })
    ));
}
