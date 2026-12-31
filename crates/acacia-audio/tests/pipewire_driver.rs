#![cfg(all(feature = "pipewire", target_os = "linux"))]

use std::os::unix::net::UnixListener;
use std::process::Command;
use std::time::{Duration, Instant};

use acacia_audio::AudioBackend;
use cpal::traits::{DeviceTrait, HostTrait};
use serde_json::json;

#[path = "support/backend_control.rs"]
mod backend_control;
use backend_control::control;

// Names what `remote_probe` expects from the endpoint its parent selected.
const REMOTE_PROBE: &str = "ACACIA_PIPEWIRE_REMOTE_PROBE";

fn assert_available() {
    assert!(cpal::available_hosts().contains(&cpal::HostId::PipeWire));
    let host = cpal::host_from_id(cpal::HostId::PipeWire).unwrap();
    let sink = host
        .devices()
        .unwrap()
        .find(|device| device.id().unwrap().to_string() == "pipewire:acacia_sink")
        .expect("the private virtual sink must be discoverable by node name");
    assert!(sink.supports_output());
    let format = sink.default_output_config().unwrap();
    assert_eq!(format.channels(), 2);
    assert_eq!(format.sample_rate(), 48000);
    assert!(
        acacia_audio::engine::enumerate_devices()
            .unwrap()
            .iter()
            .any(|device| { device.backend == AudioBackend::PipeWire && device.id == "pipewire:acacia_sink" })
    );
    let backend = acacia_audio::engine::audio_backends()
        .into_iter()
        .find(|info| info.backend == AudioBackend::PipeWire)
        .unwrap();
    assert!(backend.compiled && backend.available && backend.external_port_routing);
    assert!(!backend.server_controls_rate_and_buffer);
    assert!(!backend.shared_duplex_rate_and_buffer);
}

/// Run `remote_probe` in a child whose `PIPEWIRE_REMOTE` is `remote`, so the
/// scenario never mutates this process's environment. The child's libtest
/// output is captured, not written into this suite's stream.
fn probe(remote: &str, expected: &str) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "remote_probe", "--ignored", "--nocapture"])
        .env("PIPEWIRE_REMOTE", remote)
        .env(REMOTE_PROBE, expected)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "PIPEWIRE_REMOTE={remote} did not behave as {expected}:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "runs as a child of the PipeWire discovery scenario"]
fn remote_probe() {
    let Ok(expected) = std::env::var(REMOTE_PROBE) else {
        return;
    };
    match expected.as_str() {
        "available" => assert_available(),
        "missing" => {
            assert!(!cpal::available_hosts().contains(&cpal::HostId::PipeWire));
            assert!(cpal::host_from_id(cpal::HostId::PipeWire).is_err());
        }
        "silent" => {
            let started = Instant::now();
            assert!(cpal::host_from_id(cpal::HostId::PipeWire).is_err());
            assert!(started.elapsed() < Duration::from_secs(5));
        }
        other => panic!("unknown PipeWire remote probe {other}"),
    }
}

#[test]
#[ignore = "requires the isolated PipeWire fixture"]
fn discovery_follows_server_start_crash_restart_and_named_socket() {
    control(json!({"action": "stop"}));
    assert!(!cpal::available_hosts().contains(&cpal::HostId::PipeWire));
    control(json!({"action": "start"}));
    assert_available();
    probe("acacia-missing", "missing");
    probe("pipewire-0", "available");
    let directory = std::env::var("PIPEWIRE_RUNTIME_DIR").unwrap();
    let silent_endpoint = format!("{directory}/acacia-silent");
    let silent_server = UnixListener::bind(&silent_endpoint).unwrap();
    probe(&silent_endpoint, "silent");
    drop(silent_server);
    control(json!({"action": "stop", "crash": true}));
    assert!(!cpal::available_hosts().contains(&cpal::HostId::PipeWire));
    control(json!({"action": "start"}));
    assert_available();
    control(json!({"action": "stop"}));
    assert!(!cpal::available_hosts().contains(&cpal::HostId::PipeWire));
    control(json!({"action": "start", "name": "acacia-named"}));
    probe("acacia-named", "available");
    probe(&format!("{directory}/acacia-named"), "available");
}
