#![cfg(all(feature = "pulseaudio", target_os = "linux"))]

use std::os::unix::net::UnixListener;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use acacia_audio::{AudioBackend, AudioDevices};
use cpal::traits::{DeviceTrait, HostTrait};
use serde_json::json;

#[path = "support/backend_control.rs"]
mod backend_control;
use backend_control::control;

// Names what `server_probe` expects from the server its parent selected.
const SERVER_PROBE: &str = "ACACIA_PULSEAUDIO_SERVER_PROBE";

static SERVER_TEST: Mutex<()> = Mutex::new(());

fn assert_available() {
    assert!(cpal::available_hosts().contains(&cpal::HostId::PulseAudio));
    let host = cpal::host_from_id(cpal::HostId::PulseAudio).unwrap();
    let output = host.default_output_device().unwrap();
    assert_eq!(output.id().unwrap().to_string(), "pulseaudio:acacia_sink");
    let input = host.default_input_device().unwrap();
    assert_eq!(
        input.id().unwrap().to_string(),
        "pulseaudio:acacia_sink.monitor"
    );
    for format in [
        output.default_output_config().unwrap(),
        input.default_input_config().unwrap(),
    ] {
        assert_eq!(format.channels(), 2);
        assert_eq!(format.sample_rate(), 48000);
    }
    let devices = AudioDevices::enumerate().unwrap();
    for id in ["pulseaudio:acacia_sink", "pulseaudio:acacia_sink.monitor"] {
        assert!(
            devices
                .iter()
                .any(|device| device.backend == AudioBackend::PulseAudio && device.id == id)
        );
    }
    let backend = AudioBackend::enumerate()
        .into_iter()
        .find(|info| info.backend == AudioBackend::PulseAudio)
        .unwrap();
    assert!(backend.compiled && backend.available && backend.input && backend.output);
    assert!(!backend.external_port_routing);
    assert!(!backend.server_controls_rate_and_buffer);
    assert!(!backend.shared_duplex_rate_and_buffer);
}

fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").unwrap().count()
}

/// Run `server_probe` in a child whose `PULSE_SERVER` is `server`, so the
/// scenario never mutates this process's environment. The child's libtest
/// output is captured, not written into this suite's stream.
fn probe(server: &str, expected: &str) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "server_probe", "--ignored", "--nocapture"])
        .env("PULSE_SERVER", server)
        .env(SERVER_PROBE, expected)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "PULSE_SERVER={server} did not behave as {expected}:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "runs as a child of the PulseAudio discovery scenarios"]
fn server_probe() {
    let Ok(expected) = std::env::var(SERVER_PROBE) else {
        return;
    };
    match expected.as_str() {
        "available" => assert_available(),
        "missing" => {
            assert!(!cpal::available_hosts().contains(&cpal::HostId::PulseAudio));
            assert!(cpal::host_from_id(cpal::HostId::PulseAudio).is_err());
        }
        "silent" => {
            let before = threads();
            for attempt in 1..=3 {
                let timer = acacia_benchmark_support::MeasurementTimer::start();
                let result = cpal::host_from_id(cpal::HostId::PulseAudio);
                timer.finish(&format!("audio.pulseaudio.authentication-{attempt}"));
                assert!(result.is_err());
            }
            let after = threads();
            assert!(
                after <= before,
                "failed discovery retained workers: {before} -> {after}"
            );
        }
        other => panic!("unknown PulseAudio server probe {other}"),
    }
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn discovery_follows_server_lifecycle_and_explicit_socket() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let original = std::env::var("PULSE_SERVER").unwrap();
    control(json!({"action": "stop"}));
    assert!(!cpal::available_hosts().contains(&cpal::HostId::PulseAudio));
    control(json!({"action": "start"}));
    assert_available();
    probe(&format!("{original}-missing"), "missing");
    probe(&original, "available");
    control(json!({"action": "stop", "crash": true}));
    assert!(!cpal::available_hosts().contains(&cpal::HostId::PulseAudio));
    control(json!({"action": "start"}));
    assert_available();
    control(json!({"action": "stop"}));
    let started = control(json!({"action": "start", "name": "acacia-named"}));
    probe(started["server"].as_str().unwrap(), "available");
    control(json!({"action": "stop"}));
    control(json!({"action": "start"}));
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn stalled_authentication_times_out_without_retaining_workers() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let endpoint = format!(
        "{}/acacia-silent",
        std::env::var("PULSE_RUNTIME_PATH").unwrap()
    );
    let listener = UnixListener::bind(&endpoint).unwrap();
    probe(&format!("unix:{endpoint}"), "silent");
    drop(listener);
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn successful_connections_release_workers_and_descriptors() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let resources = || {
        (
            threads(),
            std::fs::read_dir("/proc/self/fd").unwrap().count(),
        )
    };
    let before = resources();
    for _ in 0..8 {
        drop(cpal::host_from_id(cpal::HostId::PulseAudio).unwrap());
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let after = resources();
        if after.0 <= before.0 && after.1 <= before.1 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "successful discovery retained workers/descriptors: {before:?} -> {after:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
