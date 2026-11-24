use super::*;

#[test]
fn measures_each_output_channel_and_aggregates_all_channels_without_allocations() {
    let meter = BusMeter::default();
    let samples: [f32; MAX_AUDIO_CHANNELS] = std::array::from_fn(|index| {
        (index as f32 + 1.0) / MAX_AUDIO_CHANNELS as f32 * if index % 2 == 0 { 1.0 } else { -1.0 }
    });
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        meter.update(&samples, MAX_AUDIO_CHANNELS, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    let reading = meter.read();
    assert_eq!(reading.channels as usize, MAX_AUDIO_CHANNELS);
    assert_eq!(reading.peak, samples.map(f32::abs));
    assert_eq!(reading.rms, samples.map(f32::abs));
    assert_eq!(reading.peak_level(), 1.0);
    assert!(
        (reading.rms_level()
            - (samples.iter().map(|v| v * v).sum::<f32>() / MAX_AUDIO_CHANNELS as f32).sqrt())
        .abs()
            < 1e-6
    );
    meter.reset();
    assert_eq!(meter.read().peak_level(), 0.0);
    assert_eq!(meter.read().rms_level(), 0.0);
    meter.update(&[0.5, -0.5], 1, 48_000);
    assert_eq!(meter.read().channels, 1);
    assert_eq!(meter.read().rms[0], 0.5);
    assert!(meter.read().rms[1..].iter().all(|value| *value == 0.0));
}
