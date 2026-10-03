#![cfg(all(target_os = "windows", feature = "asio"))]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, DeviceId, SampleFormat, StreamConfig};

fn wait_for_frames(frames: &AtomicUsize, failed: &AtomicBool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while frames.load(Ordering::Relaxed) < 2048 {
        assert!(!failed.load(Ordering::Relaxed), "ASIO stream error");
        assert!(Instant::now() < deadline, "ASIO callbacks timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!failed.load(Ordering::Relaxed), "ASIO stream error");
}

fn device_id(variable: &str) -> DeviceId {
    std::env::var(variable)
        .unwrap_or_else(|_| panic!("set {variable} to the backend-qualified ASIO device ID"))
        .parse()
        .unwrap()
}

#[test]
#[ignore = "requires two ASIO drivers; the later driver must support Float64 input/output at 48 kHz/256 frames"]
fn active_float64_driver_remains_discoverable_and_releases() {
    let host = cpal::host_from_id(cpal::HostId::Asio).unwrap();
    let first_id = device_id("ACACIA_ASIO_TEST_FIRST_DEVICE");
    let float_id = device_id("ACACIA_ASIO_TEST_FLOAT64_DEVICE");
    let ids: Vec<_> = host.devices().unwrap().map(|d| d.id().unwrap()).collect();
    println!("Initial ASIO devices: {ids:?}");
    let first = ids.iter().position(|id| id == &first_id).unwrap();
    let second = ids.iter().position(|id| id == &float_id).unwrap();
    assert!(first < second, "the busy driver must be encountered first");
    let device = host.device_by_id(&float_id).unwrap();
    assert_eq!(
        device.default_output_config().unwrap().sample_format(),
        SampleFormat::F64
    );
    assert_eq!(
        device.default_input_config().unwrap().sample_format(),
        SampleFormat::F64
    );
    let config = StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: BufferSize::Fixed(256),
    };
    let frames = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicBool::new(false));
    let count = frames.clone();
    let errors = failed.clone();
    let output = device
        .build_output_stream(
            config,
            move |data: &mut [f64], _| {
                data.fill(0.0);
                count.fetch_add(data.len() / 2, Ordering::Relaxed);
            },
            move |error| {
                eprintln!("Output error: {error}");
                errors.store(true, Ordering::Relaxed);
            },
            None,
        )
        .unwrap();
    output.play().unwrap();
    wait_for_frames(&frames, &failed);
    let active: Vec<_> = host.devices().unwrap().map(|d| d.id().unwrap()).collect();
    println!("ASIO devices during playback: {active:?}");
    assert!(
        active.contains(&float_id),
        "active driver hidden behind busy driver"
    );
    assert!(host.device_by_id(&float_id).is_some());
    assert_eq!(
        host.default_output_device().unwrap().id().unwrap(),
        float_id
    );
    drop(output);
    assert!(
        host.device_by_id(&first_id).is_some(),
        "output driver not released"
    );

    let frames = Arc::new(AtomicUsize::new(0));
    let count = frames.clone();
    let errors = failed.clone();
    let invalid = failed.clone();
    let input = device
        .build_input_stream(
            config,
            move |data: &[f64], _| {
                if data.iter().any(|sample| !sample.is_finite()) {
                    invalid.store(true, Ordering::Relaxed);
                }
                count.fetch_add(data.len() / 2, Ordering::Relaxed);
            },
            move |error| {
                eprintln!("Input error: {error}");
                errors.store(true, Ordering::Relaxed);
            },
            None,
        )
        .unwrap();
    input.play().unwrap();
    wait_for_frames(&frames, &failed);
    drop(input);
    assert!(
        host.device_by_id(&first_id).is_some(),
        "input driver not released"
    );
}
