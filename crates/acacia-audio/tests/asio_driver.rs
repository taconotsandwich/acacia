#![cfg(all(target_os = "windows", feature = "asio"))]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, DeviceId, SampleFormat, StreamConfig};

static DRIVER_TEST: Mutex<()> = Mutex::new(());

const FAILURE: &str = "acacia-asio-test-failure";
const EVENT: &str = "acacia-asio-test-event";

/// A value the SDK fixture drivers read from a file in the temporary
/// directory. Setting the process environment instead would race the libtest
/// and driver threads.
struct FixtureControl(PathBuf);

impl FixtureControl {
    fn new(name: &str) -> Self {
        let control = Self(std::env::temp_dir().join(name));
        control.clear();
        control
    }

    fn set(&self, value: &str) {
        std::fs::write(&self.0, value).unwrap();
    }

    fn clear(&self) {
        // A missing file already means no value.
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Drop for FixtureControl {
    fn drop(&mut self) {
        self.clear();
    }
}

#[path = "asio_driver/rollback.rs"]
mod rollback;

#[path = "asio_driver/reset.rs"]
mod reset;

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
    let _test = DRIVER_TEST.lock().unwrap();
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

fn build_direction(
    device: &cpal::Device,
    input: bool,
    config: StreamConfig,
    frames: Arc<AtomicUsize>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error> {
    let error = move |error| {
        eprintln!("ASIO stream error: {error}");
        failed.store(true, Ordering::Relaxed);
    };
    if input {
        device.build_input_stream(
            config,
            move |data: &[f64], _| {
                frames.fetch_add(data.len() / 2, Ordering::Relaxed);
            },
            error,
            None,
        )
    } else {
        device.build_output_stream(
            config,
            move |data: &mut [f64], _| {
                data.fill(0.0);
                frames.fetch_add(data.len() / 2, Ordering::Relaxed);
            },
            error,
            None,
        )
    }
}

fn exercise_duplex(input_first: bool) {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = cpal::host_from_id(cpal::HostId::Asio).unwrap();
    let id = device_id("ACACIA_ASIO_TEST_FLOAT64_DEVICE");
    let config = StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: BufferSize::Fixed(256),
    };
    for _ in 0..5 {
        let device = host.device_by_id(&id).unwrap();
        let failed = Arc::new(AtomicBool::new(false));
        let first_frames = Arc::new(AtomicUsize::new(0));
        let first = build_direction(
            &device,
            input_first,
            config,
            first_frames.clone(),
            failed.clone(),
        )
        .unwrap();
        first.play().unwrap();
        wait_for_frames(&first_frames, &failed);
        let second_frames = Arc::new(AtomicUsize::new(0));
        let second = build_direction(
            &device,
            !input_first,
            config,
            second_frames.clone(),
            failed.clone(),
        )
        .unwrap();
        second.play().unwrap();
        first_frames.store(0, Ordering::Relaxed);
        wait_for_frames(&first_frames, &failed);
        wait_for_frames(&second_frames, &failed);
        drop(second);
        first_frames.store(0, Ordering::Relaxed);
        wait_for_frames(&first_frames, &failed);
        drop(first);
    }
}

#[test]
#[ignore = "requires an ASIO driver with Float64 input/output at 48 kHz/256 frames"]
fn add_input_to_running_output() {
    exercise_duplex(false);
}

#[test]
#[ignore = "requires an ASIO driver with Float64 input/output at 48 kHz/256 frames"]
fn add_output_to_running_input() {
    exercise_duplex(true);
}

#[test]
#[ignore = "requires an ASIO driver with Float64 input/output at 44.1/48 kHz and 256 frames"]
fn reject_conflicting_channels_and_rates_without_disturbing_active_stream() {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = cpal::host_from_id(cpal::HostId::Asio).unwrap();
    let id = device_id("ACACIA_ASIO_TEST_FLOAT64_DEVICE");
    let config = StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: BufferSize::Fixed(256),
    };
    for input in [true, false] {
        let device = host.device_by_id(&id).unwrap();
        let frames = Arc::new(AtomicUsize::new(0));
        let failed = Arc::new(AtomicBool::new(false));
        let active =
            build_direction(&device, input, config, frames.clone(), failed.clone()).unwrap();
        active.play().unwrap();
        wait_for_frames(&frames, &failed);
        for (direction, requested) in [
            (
                input,
                StreamConfig {
                    channels: 3,
                    ..config
                },
            ),
            (
                input,
                StreamConfig {
                    sample_rate: 44100,
                    ..config
                },
            ),
            (
                !input,
                StreamConfig {
                    sample_rate: 44100,
                    ..config
                },
            ),
        ] {
            let result = build_direction(
                &device,
                direction,
                requested,
                frames.clone(),
                failed.clone(),
            );
            assert!(
                matches!(result, Err(error) if error.kind() == cpal::ErrorKind::UnsupportedConfig)
            );
        }
        assert_eq!(
            host.device_by_id(&id)
                .unwrap()
                .default_output_config()
                .unwrap()
                .sample_rate(),
            48000
        );
        // Driver-invalidated errors are debounced for 500 ms.
        std::thread::sleep(Duration::from_millis(550));
        frames.store(0, Ordering::Relaxed);
        wait_for_frames(&frames, &failed);
        drop(active);
    }
}

#[test]
#[ignore = "requires an ASIO driver with Float64 input/output at 48 kHz and 256/512-frame buffers"]
fn duplex_default_buffer_preserves_existing_buffer_size() {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = cpal::host_from_id(cpal::HostId::Asio).unwrap();
    let id = device_id("ACACIA_ASIO_TEST_FLOAT64_DEVICE");
    let config = StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: BufferSize::Fixed(512),
    };
    for input in [true, false] {
        let device = host.device_by_id(&id).unwrap();
        let frames = Arc::new(AtomicUsize::new(0));
        let failed = Arc::new(AtomicBool::new(false));
        let first =
            build_direction(&device, input, config, frames.clone(), failed.clone()).unwrap();
        first.play().unwrap();
        wait_for_frames(&frames, &failed);
        let conflict = build_direction(
            &device,
            !input,
            StreamConfig {
                buffer_size: BufferSize::Fixed(256),
                ..config
            },
            frames.clone(),
            failed.clone(),
        );
        assert!(
            matches!(conflict, Err(error) if error.kind() == cpal::ErrorKind::UnsupportedConfig)
        );
        let second_frames = Arc::new(AtomicUsize::new(0));
        let second = build_direction(
            &device,
            !input,
            StreamConfig {
                buffer_size: BufferSize::Default,
                ..config
            },
            second_frames.clone(),
            failed.clone(),
        )
        .unwrap();
        second.play().unwrap();
        frames.store(0, Ordering::Relaxed);
        wait_for_frames(&frames, &failed);
        wait_for_frames(&second_frames, &failed);
        assert_eq!(first.buffer_size().unwrap(), 512);
        assert_eq!(second.buffer_size().unwrap(), 512);
        drop(second);
        drop(first);
    }
}
