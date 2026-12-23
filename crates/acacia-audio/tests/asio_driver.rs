#![cfg(all(target_os = "windows", feature = "asio"))]

//! The ASIO host on real drivers. The tests in this file run on whichever
//! drivers are installed; the ones in its modules need the fixture drivers.

#[path = "support/wait.rs"]
mod workloads;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use acacia_audio::AudioBackend;
use acacia_audio_mixer::backend::{device_id as engine_id, host_for};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Data, DeviceId, StreamConfig, SupportedBufferSize, SupportedStreamConfig};

#[path = "support/asio_fixture.rs"]
mod asio_fixture;
use asio_fixture::{EVENT, FixtureControl};

static DRIVER_TEST: Mutex<()> = Mutex::new(());

const FAILURE: &str = "acacia-asio-test-failure";

#[path = "asio_driver/rollback.rs"]
mod rollback;

#[path = "asio_driver/reset.rs"]
mod reset;

#[path = "asio_driver/mixing.rs"]
mod mixing;

fn asio_host() -> cpal::Host {
    host_for(Some(AudioBackend::Asio), None).unwrap()
}

fn wait_for_frames(frames: &AtomicUsize, failed: &AtomicBool) {
    crate::workloads::wait_until("ASIO callbacks timed out", None, || {
        if frames.load(Ordering::Relaxed) >= 2048 {
            return Some(());
        }

        assert!(!failed.load(Ordering::Relaxed), "ASIO stream error");

        None
    });
    assert!(!failed.load(Ordering::Relaxed), "ASIO stream error");
}

fn device_id(variable: &str) -> DeviceId {
    let id =
        std::env::var(variable).unwrap_or_else(|_| panic!("set {variable} to the backend-qualified ASIO device ID"));
    engine_id::parse(&id).unwrap()
}

fn listed(host: &cpal::Host) -> Vec<DeviceId> {
    host.devices().unwrap().map(|device| device.id().unwrap()).collect()
}

/// The installed drivers that both record and play.
fn duplex_drivers(host: &cpal::Host) -> Vec<DeviceId> {
    let devices = host.devices().unwrap();
    let drivers: Vec<_> = devices
        .filter(|device| device.supports_input() && device.supports_output())
        .map(|device| device.id().unwrap())
        .collect();
    println!("ASIO drivers under test: {drivers:?}");
    assert!(!drivers.is_empty(), "no installed ASIO driver records and plays");
    drivers
}

fn default_config(device: &cpal::Device, input: bool) -> SupportedStreamConfig {
    let config = match input {
        true => device.default_input_config(),
        false => device.default_output_config(),
    };
    config.unwrap()
}

/// What both directions of a device can run at.
fn duplex_config(device: &cpal::Device) -> StreamConfig {
    let (input, output) = (default_config(device, true), default_config(device, false));
    StreamConfig {
        channels: input.channels().min(output.channels()),
        sample_rate: output.sample_rate(),
        buffer_size: BufferSize::Default,
    }
}

fn is_finite(data: &Data) -> bool {
    data.as_slice::<f32>()
        .is_none_or(|samples| samples.iter().all(|sample| sample.is_finite()))
        && data
            .as_slice::<f64>()
            .is_none_or(|samples| samples.iter().all(|sample| sample.is_finite()))
}

/// Opens a stream of the driver's own sample type that counts its frames.
fn build_direction(
    device: &cpal::Device,
    input: bool,
    config: StreamConfig,
    frames: Arc<AtomicUsize>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error> {
    let format = default_config(device, input).sample_format();
    let channels = usize::from(config.channels);
    let invalid = failed.clone();
    let error = move |error| {
        eprintln!("ASIO stream error: {error}");
        failed.store(true, Ordering::Relaxed);
    };
    if input {
        device.build_input_stream_raw(
            config,
            format,
            move |data: &Data, _| {
                if !is_finite(data) {
                    invalid.store(true, Ordering::Relaxed);
                }
                frames.fetch_add(data.len() / channels, Ordering::Relaxed);
            },
            error,
            None,
        )
    } else {
        device.build_output_stream_raw(
            config,
            format,
            move |data: &mut Data, _| {
                data.bytes_mut().fill(0);
                frames.fetch_add(data.len() / channels, Ordering::Relaxed);
            },
            error,
            None,
        )
    }
}

#[test]
#[ignore = "requires an installed ASIO driver"]
fn running_drivers_stay_listed_and_release() {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = asio_host();
    let ids = listed(&host);
    println!("ASIO drivers: {ids:?}");
    assert!(!ids.is_empty(), "no installed ASIO driver can be used");
    for id in &ids {
        assert_eq!(engine_id::parse(&engine_id::format(id)).as_ref(), Ok(id));
        for input in [false, true] {
            let device = host.device_by_id(id).unwrap();
            let usable = if input {
                device.supports_input()
            } else {
                device.supports_output()
            };
            if !usable {
                continue;
            }
            let frames = Arc::new(AtomicUsize::new(0));
            let failed = Arc::new(AtomicBool::new(false));
            let config = default_config(&device, input).config();
            let stream = build_direction(&device, input, config, frames.clone(), failed.clone()).unwrap();
            stream.play().unwrap();
            wait_for_frames(&frames, &failed);
            assert_eq!(listed(&host), ids, "a driver is hidden while {id:?} runs");
            let default = match input {
                true => host.default_input_device(),
                false => host.default_output_device(),
            };
            assert_eq!(default.unwrap().id().as_ref(), Ok(id));
            drop(stream);
            for other in &ids {
                assert!(
                    host.device_by_id(other).is_some(),
                    "{id:?} was not released for {other:?}"
                );
            }
        }
    }
}

/// Plays at one rate until the driver has asked for enough frames.
fn play_at(device: &cpal::Device, config: StreamConfig, sample_rate: u32) -> Result<(), cpal::Error> {
    let frames = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicBool::new(false));
    let config = StreamConfig { sample_rate, ..config };
    let stream = build_direction(device, false, config, frames.clone(), failed.clone())?;
    stream.play()?;
    wait_for_frames(&frames, &failed);
    assert_eq!(default_config(device, true).sample_rate(), sample_rate);
    Ok(())
}

/// Drivers offer rates that they then refuse to start at, so a refusal has to
/// leave the driver fit to run at its own rate.
#[test]
#[ignore = "requires an installed ASIO driver that records and plays"]
fn offered_rates_run_or_leave_the_driver_usable() {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = asio_host();
    for id in duplex_drivers(&host) {
        let device = host.device_by_id(&id).unwrap();
        let config = duplex_config(&device);
        let mut rates: Vec<_> = device
            .supported_output_configs()
            .unwrap()
            .map(|offered| offered.max_sample_rate())
            .collect();
        rates.dedup();
        assert!(
            rates.contains(&config.sample_rate),
            "{id:?} does not offer its own rate"
        );
        for sample_rate in rates {
            let played = play_at(&device, config, sample_rate);
            println!("{id:?} at {sample_rate} Hz: {played:?}");
            if played.is_err() {
                play_at(&device, config, config.sample_rate).unwrap();
            }
        }
    }
}

fn exercise_duplex(input_first: bool) {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = asio_host();
    for id in duplex_drivers(&host) {
        for _ in 0..5 {
            let device = host.device_by_id(&id).unwrap();
            let config = duplex_config(&device);
            let failed = Arc::new(AtomicBool::new(false));
            let first_frames = Arc::new(AtomicUsize::new(0));
            let first = build_direction(&device, input_first, config, first_frames.clone(), failed.clone()).unwrap();
            first.play().unwrap();
            wait_for_frames(&first_frames, &failed);
            let second_frames = Arc::new(AtomicUsize::new(0));
            let second = build_direction(&device, !input_first, config, second_frames.clone(), failed.clone()).unwrap();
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
}

#[test]
#[ignore = "requires an installed ASIO driver that records and plays"]
fn add_input_to_running_output() {
    exercise_duplex(false);
}

#[test]
#[ignore = "requires an installed ASIO driver that records and plays"]
fn add_output_to_running_input() {
    exercise_duplex(true);
}

#[test]
#[ignore = "requires an installed ASIO driver that records and plays"]
fn reject_conflicting_channels_and_rates_without_disturbing_active_stream() {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = asio_host();
    for id in duplex_drivers(&host) {
        for input in [true, false] {
            let device = host.device_by_id(&id).unwrap();
            let config = duplex_config(&device);
            // A rate the driver runs at shows that only the running stream is
            // in the way; a driver with a single rate has none.
            let sample_rate = device
                .supported_output_configs()
                .unwrap()
                .map(|offered| offered.max_sample_rate())
                .find(|rate| *rate != config.sample_rate)
                .unwrap_or(config.sample_rate + 1);
            let other_rate = StreamConfig { sample_rate, ..config };
            let too_wide = StreamConfig {
                channels: default_config(&device, input).channels() + 1,
                ..config
            };
            let frames = Arc::new(AtomicUsize::new(0));
            let failed = Arc::new(AtomicBool::new(false));
            let active = build_direction(&device, input, config, frames.clone(), failed.clone()).unwrap();
            active.play().unwrap();
            wait_for_frames(&frames, &failed);
            for (direction, requested) in [(input, too_wide), (input, other_rate), (!input, other_rate)] {
                let result = build_direction(&device, direction, requested, frames.clone(), failed.clone());
                assert!(matches!(result, Err(error) if error.kind() == cpal::ErrorKind::UnsupportedConfig));
            }
            assert_eq!(
                default_config(&host.device_by_id(&id).unwrap(), false).sample_rate(),
                config.sample_rate
            );
            // Driver-invalidated errors are debounced for 500 ms.
            std::thread::sleep(Duration::from_millis(550));
            frames.store(0, Ordering::Relaxed);
            wait_for_frames(&frames, &failed);
            drop(active);
        }
    }
}

/// The size the driver prefers, and another it offers if it has one.
fn buffer_sizes(device: &cpal::Device, config: StreamConfig) -> (u32, u32) {
    let unused = || (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
    let (frames, failed) = unused();
    let preferred = build_direction(device, false, config, frames, failed)
        .unwrap()
        .buffer_size()
        .unwrap();
    let SupportedBufferSize::Range { min, max } = *default_config(device, false).buffer_size() else {
        panic!("an ASIO driver has a range of buffer sizes");
    };
    (preferred, if min == preferred { max } else { min })
}

#[test]
#[ignore = "requires an installed ASIO driver that records and plays"]
fn duplex_default_buffer_preserves_existing_buffer_size() {
    let _test = DRIVER_TEST.lock().unwrap();
    let host = asio_host();
    for id in duplex_drivers(&host) {
        for input in [true, false] {
            let device = host.device_by_id(&id).unwrap();
            let config = duplex_config(&device);
            let (preferred, size) = buffer_sizes(&device, config);
            println!("Checking {id:?} with {size} frames, where {preferred} is preferred");
            let sized = |size| StreamConfig {
                buffer_size: BufferSize::Fixed(size),
                ..config
            };
            let frames = Arc::new(AtomicUsize::new(0));
            let failed = Arc::new(AtomicBool::new(false));
            let first = build_direction(&device, input, sized(size), frames.clone(), failed.clone()).unwrap();
            first.play().unwrap();
            wait_for_frames(&frames, &failed);
            let other = if size == preferred { size + 1 } else { preferred };
            let conflict = build_direction(&device, !input, sized(other), frames.clone(), failed.clone());
            assert!(matches!(conflict, Err(error) if error.kind() == cpal::ErrorKind::UnsupportedConfig));
            let second_frames = Arc::new(AtomicUsize::new(0));
            let second = build_direction(&device, !input, config, second_frames.clone(), failed.clone()).unwrap();
            second.play().unwrap();
            frames.store(0, Ordering::Relaxed);
            wait_for_frames(&frames, &failed);
            wait_for_frames(&second_frames, &failed);
            assert_eq!(first.buffer_size().unwrap(), size);
            assert_eq!(second.buffer_size().unwrap(), size);
            drop(second);
            drop(first);
        }
    }
}
