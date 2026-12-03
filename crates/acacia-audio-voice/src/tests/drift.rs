use super::*;

#[test]
fn a_meter_reads_back_the_last_published_correction_and_queue() {
    let meter = DriftMeter::new(AudioInputDriftOptions::default(), 480);
    assert_eq!(
        meter.read(),
        AudioInputDriftStatus {
            correction_ppm: 0.0,
            buffered_frames: 0,
            target_frames: 480,
            limited: false,
        }
    );
    meter.publish(-250.5, 96);
    assert_eq!(
        meter.read(),
        AudioInputDriftStatus {
            correction_ppm: -250.5,
            buffered_frames: 96,
            target_frames: 480,
            limited: false,
        }
    );
    meter.publish(12.0, usize::MAX);
    assert_eq!(meter.read().buffered_frames, u32::MAX);
    assert_eq!(meter.read().correction_ppm, 12.0);
}

#[test]
fn a_correction_at_its_bound_is_reported_as_limited() {
    let options = AudioInputDriftOptions {
        max_correction_ppm: 100.0,
        response_seconds: 1.0,
    };
    let meter = DriftMeter::new(options, 64);
    meter.publish(99.95, 1);
    assert!(meter.read().limited);
    meter.publish(-100.0, 1);
    assert!(meter.read().limited);
    meter.publish(99.85, 1);
    assert!(!meter.read().limited);
    meter.publish(-99.85, 1);
    assert!(!meter.read().limited);
}

#[test]
fn drift_options_validate_their_ranges() {
    AudioInputDriftOptions::default().validate().unwrap();
    for (max_correction_ppm, response_seconds) in [(1.0, 0.1), (10_000.0, 60.0)] {
        AudioInputDriftOptions {
            max_correction_ppm,
            response_seconds,
        }
        .validate()
        .unwrap();
    }
    for (max_correction_ppm, response_seconds) in [
        (0.5, 2.0),
        (10_001.0, 2.0),
        (f32::NAN, 2.0),
        (1000.0, 0.05),
        (1000.0, 61.0),
        (1000.0, f32::INFINITY),
    ] {
        let options = AudioInputDriftOptions {
            max_correction_ppm,
            response_seconds,
        };
        assert!(options.validate().is_err(), "{options:?}");
    }
}
