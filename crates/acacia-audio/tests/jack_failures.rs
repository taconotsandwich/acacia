#![cfg(all(feature = "jack", target_os = "linux", target_pointer_width = "64"))]

use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_audio::{AudioBackend, PlaybackState};
use cpal::traits::{DeviceTrait, HostTrait};
use serde_json::json;

#[path = "support/backend_control.rs"]
mod backend_control;
use backend_control::control;
#[path = "support/backend_signal.rs"]
mod backend_signal;

fn assert_released() {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let state = control(json!({"action": "inspect"}));
        if state["ports"].as_array().unwrap().is_empty() {
            return;
        }
        assert!(Instant::now() < deadline, "JACK ports retained: {state}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "requires the isolated JACK fixture with --activation-failure"]
fn rejected_activations_release_callbacks_ports_and_allow_duplex_after_restart() {
    assert_eq!(
        std::env::var("ACACIA_JACK_ACTIVATION_FAULTS").as_deref(),
        Ok("2")
    );
    for playback in [true, false] {
        let host = cpal::host_from_id(cpal::HostId::Jack).unwrap();
        let data_lifetime = Arc::new(());
        let data_released = Arc::downgrade(&data_lifetime);
        let error_lifetime = Arc::new(());
        let error_released = Arc::downgrade(&error_lifetime);
        let config = cpal::StreamConfig {
            channels: 2,
            sample_rate: 48_000,
            buffer_size: cpal::BufferSize::Fixed(256),
        };
        let result = if playback {
            host.default_output_device().unwrap().build_output_stream(
                config,
                move |pcm: &mut [f32], _| {
                    let _ = &data_lifetime;
                    pcm.fill(0.0);
                },
                move |_| {
                    let _ = &error_lifetime;
                },
                None,
            )
        } else {
            host.default_input_device().unwrap().build_input_stream(
                config,
                move |_: &[f32], _| {
                    let _ = &data_lifetime;
                },
                move |_| {
                    let _ = &error_lifetime;
                },
                None,
            )
        };
        let error = result.err().expect("activation fault was not observed");
        assert!(
            error.to_string().contains("Failed to activate client"),
            "{error}"
        );
        assert!(data_released.upgrade().is_none(), "data callback retained");
        assert!(
            error_released.upgrade().is_none(),
            "error callback retained"
        );
        drop(host);
        assert_released();
    }
    control(json!({"action": "restart"}));
    let (mut app, mut capture, monitor) =
        backend_signal::duplex(AudioBackend::Jack, "jack:output", "jack:input");
    backend_signal::read_signal(&mut app, &mut capture);
    assert_eq!(monitor.read().state, PlaybackState::Playing);
    assert!(capture.error().is_none());
    drop(capture);
    drop(app);
    assert_released();
}

#[test]
#[ignore = "requires the isolated JACK fixture with --connection-failure"]
fn failed_connection_retires_existing_clients_before_reopening() {
    assert_eq!(
        std::env::var("ACACIA_JACK_CONNECTION_FAULTS").as_deref(),
        Ok("1")
    );
    let host = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    let output = host.default_output_device().unwrap();
    let config = output.default_output_config().unwrap().config();
    let (errors, notices) = std::sync::mpsc::channel();
    let stream = output
        .build_output_stream(
            config,
            |pcm: &mut [f32], _| pcm.fill(0.0),
            move |error| {
                let _ = errors.send(error.kind());
            },
            None,
        )
        .unwrap();
    let error = output
        .build_output_stream(config, |_: &mut [f32], _| {}, |_| {}, None)
        .err()
        .expect("second stream connection must fail");
    assert_eq!(error.kind(), cpal::ErrorKind::DeviceNotAvailable);
    assert_eq!(
        notices.recv_timeout(Duration::from_secs(3)).unwrap(),
        cpal::ErrorKind::StreamInvalidated
    );
    assert!(!cpal::platform::JackHost::is_available());
    let closing = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    assert!(closing.default_output_device().is_none());
    assert!(closing.default_input_device().is_none());
    drop(stream);
    assert_released();
    let recovered = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    let stream = recovered
        .default_output_device()
        .unwrap()
        .build_output_stream(config, |_: &mut [f32], _| {}, |_| {}, None)
        .unwrap();
    drop(stream);
    assert_released();
}
