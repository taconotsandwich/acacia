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
