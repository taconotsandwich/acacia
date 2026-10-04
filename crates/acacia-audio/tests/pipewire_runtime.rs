#![cfg(all(feature = "pipewire", target_os = "linux"))]

use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::json;

#[path = "support/backend_control.rs"]
mod backend_control;
use backend_control::control;
#[path = "support/backend_signal.rs"]
mod backend_signal;

static SERVER_TEST: Mutex<()> = Mutex::new(());

#[test]
#[ignore = "requires the isolated PipeWire fixture"]
fn acacia_default_route_changes_deliver_notices_and_keep_duplex_playing() {
    use acacia_audio::{AudioBackend, AudioClock, AudioNotice, PlaybackState};
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    control(json!({"action": "create_sink", "name": "acacia_second"}));
    let (mut app, mut capture, monitor) = backend_signal::duplex(
        AudioBackend::PipeWire,
        "pipewire:output_default",
        "pipewire:sink_default",
    );
    backend_signal::read_signal(&mut app, &mut capture);
    for name in ["acacia_second", "acacia_sink"] {
        let clock = app.world.resource::<AudioClock>().0.current_samples();
        let position = monitor.played_seconds();
        control(json!({"action": "default", "name": name}));
        wait_for_notice(&mut app, AudioNotice::OutputDeviceChanged);
        backend_signal::read_signal(&mut app, &mut capture);
        assert!(app.world.resource::<AudioClock>().0.current_samples() > clock);
        assert!(monitor.played_seconds() >= position);
        assert_eq!(monitor.read().state, PlaybackState::Playing);
        assert!(capture.error().is_none());
    }
    drop(capture);
    drop(app);
    assert_eq!(control(json!({"action": "inspect"}))["nodes"], json!([]));
    control(json!({"action": "remove_sink", "name": "acacia_second"}));
}

fn wait_for_notice(app: &mut acacia_app::App, expected: acacia_audio::AudioNotice) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.update();
        if app
            .world
            .read_events::<acacia_audio::AudioNotice>()
            .is_some_and(|notices| notices.contains(&expected))
        {
            return;
        }
        assert!(Instant::now() < deadline, "missing {expected:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "requires the isolated PipeWire fixture"]
fn acacia_duplex_recovers_across_server_rates_without_restarting_the_voice() {
    use acacia_audio::{AudioBackend, AudioClock, AudioNotice, AudioState, PlaybackState};
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (mut app, mut capture, monitor) = backend_signal::duplex(
        AudioBackend::PipeWire,
        "pipewire:acacia_sink",
        "pipewire:acacia_sink",
    );
    backend_signal::read_signal(&mut app, &mut capture);
    for rate in [44100, 48000] {
        let clock = app.world.resource::<AudioClock>().0.current_samples();
        let position = monitor.played_seconds();
        control(json!({"action": "stop", "crash": true}));
        wait_for_notice(&mut app, AudioNotice::OutputDeviceFailed);
        control(json!({"action": "start", "rate": rate}));
        wait_for_notice(&mut app, AudioNotice::OutputDeviceChanged);
        control(json!({"action": "connect"}));
        backend_signal::read_signal(&mut app, &mut capture);
        assert!(app.world.resource::<AudioClock>().0.current_samples() > clock);
        assert!(monitor.played_seconds() >= position);
        assert_eq!(monitor.read().state, PlaybackState::Playing);
        let state = app.world.resource::<AudioState>();
        let output = state.output_format().unwrap();
        assert_eq!(output.backend, AudioBackend::PipeWire);
        assert_eq!(output.sample_rate, 48000);
        let input = capture.format().unwrap();
        assert_eq!(input.sample_rate, 48000);
        assert_eq!(input.device_sample_rate, 48000);
        assert!(capture.error().is_none());
    }
    drop(capture);
    drop(app);
    assert_eq!(control(json!({"action": "inspect"}))["nodes"], json!([]));
}

#[test]
#[ignore = "requires the isolated PipeWire fixture"]
fn acacia_duplex_preserves_stereo_through_quantum_changes_and_releases_nodes() {
    use acacia_audio::{AudioBackend, PlaybackState};
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for _ in 0..3 {
        let (mut app, mut capture, monitor) = backend_signal::duplex(
            AudioBackend::PipeWire,
            "pipewire:acacia_sink",
            "pipewire:acacia_sink",
        );
        backend_signal::read_signal(&mut app, &mut capture);
        for frames in [512, 128, 256] {
            let captured = capture.position().captured;
            control(json!({"action": "buffer", "frames": frames}));
            backend_signal::read_signal(&mut app, &mut capture);
            assert!(capture.position().captured > captured);
            assert_eq!(monitor.read().state, PlaybackState::Playing);
        }
        drop(capture);
        drop(app);
        assert_eq!(control(json!({"action": "inspect"}))["nodes"], json!([]));
    }
}

#[test]
#[ignore = "requires the isolated PipeWire fixture"]
fn disconnected_stream_handles_stay_invalid_after_the_server_restarts() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for _ in 0..3 {
        restart_with_live_streams();
    }
}

fn restart_with_live_streams() {
    let host = cpal::host_from_id(cpal::HostId::PipeWire).unwrap();
    let device = host
        .devices()
        .unwrap()
        .find(|device| device.id().unwrap().to_string() == "pipewire:acacia_sink")
        .unwrap();
    let (errors, notices) = mpsc::channel();
    let input_errors = errors.clone();
    let input = device
        .build_input_stream(
            device.default_input_config().unwrap().config(),
            |_: &[f32], _| {},
            move |error| {
                let _ = input_errors.send(("input", error.kind()));
            },
            Some(Duration::from_secs(3)),
        )
        .unwrap();
    let output = device
        .build_output_stream(
            device.default_output_config().unwrap().config(),
            |pcm: &mut [f32], _| pcm.fill(0.0),
            move |error| {
                let _ = errors.send(("output", error.kind()));
            },
            Some(Duration::from_secs(3)),
        )
        .unwrap();
    input.play().unwrap();
    output.play().unwrap();
    assert!(input.buffer_size().unwrap() > 0);
    assert!(output.buffer_size().unwrap() > 0);
    control(json!({"action": "connect"}));
    for frames in [512, 128, 256] {
        control(json!({"action": "buffer", "frames": frames}));
        let deadline = Instant::now() + Duration::from_secs(3);
        while input.buffer_size().unwrap() != frames || output.buffer_size().unwrap() != frames {
            assert!(
                Instant::now() < deadline,
                "stream quantum did not change to {frames}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    control(json!({"action": "stop", "crash": true}));

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut invalidated = [false; 2];
    while invalidated.contains(&false) {
        let (direction, error) = notices
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("both streams must report server loss");
        match error {
            cpal::ErrorKind::StreamInvalidated => {
                invalidated[usize::from(direction == "output")] = true;
            }
            cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied => {}
            error => panic!("{direction} reported {error:?} instead of server loss"),
        }
    }
    control(json!({"action": "start"}));
    for (direction, stream) in [("input", &input), ("output", &output)] {
        for (operation, result) in [
            ("play", stream.play()),
            ("pause", stream.pause()),
            ("buffer_size", stream.buffer_size().map(|_| ())),
        ] {
            assert_eq!(
                result.err().map(|error| error.kind()),
                Some(cpal::ErrorKind::StreamInvalidated),
                "{direction} {operation} accepted a disconnected stream",
            );
        }
    }
    drop(input);
    drop(output);
    assert!(cpal::host_from_id(cpal::HostId::PipeWire).is_ok());
}
