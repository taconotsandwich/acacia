#![cfg(all(feature = "pulseaudio", target_os = "linux"))]

use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use acacia_audio::{AudioBackend, AudioClock, AudioNotice, AudioState, PlaybackState};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::json;

#[path = "support/backend_control.rs"]
mod backend_control;
use backend_control::control;
#[path = "support/backend_signal.rs"]
mod backend_signal;

static SERVER_TEST: Mutex<()> = Mutex::new(());

fn assert_released() {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let state = control(json!({"action": "inspect"}));
        if ["clients", "outputs", "inputs"]
            .iter()
            .all(|key| state[key].as_array().unwrap().is_empty())
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "PulseAudio resources retained: {state}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_notice(app: &mut acacia_app::App, expected: AudioNotice) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.update();
        if app
            .world
            .read_events::<AudioNotice>()
            .is_some_and(|notices| notices.contains(&expected))
        {
            return;
        }
        assert!(Instant::now() < deadline, "missing notice {expected:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn acacia_server_moves_report_effective_routes_without_restarting_duplex() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    control(json!({"action": "create_sink", "name": "acacia_second", "rate": 44100}));
    let (mut app, mut capture, monitor) = backend_signal::duplex(
        AudioBackend::PulseAudio,
        "pulseaudio:acacia_sink",
        "pulseaudio:acacia_sink.monitor",
    );
    backend_signal::read_signal(&mut app, &mut capture);
    for name in [
        "acacia_second",
        "acacia_sink",
        "acacia_second",
        "acacia_sink",
    ] {
        let before = app.world.resource::<AudioClock>().0.current_samples();
        let position = monitor.played_seconds();
        control(json!({"action": "move", "name": name}));
        wait_for_notice(&mut app, AudioNotice::OutputDeviceChanged);
        backend_signal::read_signal(&mut app, &mut capture);
        let state = app.world.resource::<AudioState>();
        let output = state.output_format().unwrap();
        assert_eq!(output.device_id, format!("pulseaudio:{name}"));
        assert_eq!(output.sample_rate, 48000);
        let input = capture.format().unwrap();
        assert_eq!(input.device_id, format!("pulseaudio:{name}.monitor"));
        assert_eq!(input.device_sample_rate, 48000);
        assert!(capture.error().is_none());
        assert!(app.world.resource::<AudioClock>().0.current_samples() > before);
        assert!(monitor.played_seconds() >= position);
        assert_eq!(monitor.read().state, PlaybackState::Playing);
    }
    drop(capture);
    drop(app);
    assert_released();
    control(json!({"action": "remove_sink", "name": "acacia_second"}));
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn acacia_duplex_preserves_stereo_and_releases_streams() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for _ in 0..3 {
        let (mut app, mut capture, monitor) = backend_signal::duplex(
            AudioBackend::PulseAudio,
            "pulseaudio:acacia_sink",
            "pulseaudio:acacia_sink.monitor",
        );
        backend_signal::read_signal(&mut app, &mut capture);
        assert_eq!(monitor.read().state, PlaybackState::Playing);
        assert!(capture.error().is_none());
        let state = control(json!({"action": "inspect"}));
        for kind in ["outputs", "inputs"] {
            assert_eq!(state[kind].as_array().unwrap().len(), 1, "{state}");
            assert!(
                state[kind][0]["sample_specification"]
                    .as_str()
                    .unwrap()
                    .ends_with("2ch 48000Hz"),
                "{state}"
            );
        }
        drop(capture);
        drop(app);
        assert_released();
    }
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn acacia_duplex_recovers_after_server_restart_without_restarting_the_voice() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (mut app, mut capture, monitor) = backend_signal::duplex(
        AudioBackend::PulseAudio,
        "pulseaudio:acacia_sink",
        "pulseaudio:acacia_sink.monitor",
    );
    backend_signal::read_signal(&mut app, &mut capture);
    for rate in [44100, 48000] {
        let before = app.world.resource::<AudioClock>().0.current_samples();
        let position = monitor.played_seconds();
        control(json!({"action": "stop", "crash": true}));
        wait_for_notice(&mut app, AudioNotice::OutputDeviceFailed);
        control(json!({"action": "start", "rate": rate}));
        wait_for_notice(&mut app, AudioNotice::OutputDeviceChanged);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            backend_signal::read_signal(&mut app, &mut capture);
        }));
        if let Err(error) = result {
            eprintln!(
                "restart rate={rate}, capture={:?}, format={:?}, voice={:?}, server={}",
                capture.position(),
                capture.format(),
                monitor.read(),
                control(json!({"action": "inspect"}))
            );
            std::panic::resume_unwind(error);
        }
        assert!(app.world.resource::<AudioClock>().0.current_samples() > before);
        assert!(monitor.played_seconds() >= position);
        assert_eq!(monitor.read().state, PlaybackState::Playing);
        let state = app.world.resource::<AudioState>();
        let output = state.output_format().unwrap();
        assert_eq!(output.backend, AudioBackend::PulseAudio);
        assert_eq!(output.sample_rate, 48000);
        assert_eq!(capture.format().unwrap().sample_rate, 48000);
        assert!(capture.error().is_none());
    }
    drop(capture);
    drop(app);
    assert_released();
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn stopped_server_invalidates_retained_stream_queries() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let host = cpal::host_from_id(cpal::HostId::PulseAudio).unwrap();
    let config = cpal::StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: cpal::BufferSize::Fixed(256),
    };
    let (errors, received) = mpsc::channel();
    let output_error = errors.clone();
    let output = host
        .default_output_device()
        .unwrap()
        .build_output_stream(
            config,
            |pcm: &mut [f32], _| pcm.fill(0.0),
            move |error| {
                let _ = output_error.send((0, error));
            },
            Some(Duration::from_secs(2)),
        )
        .unwrap();
    let input = host
        .default_input_device()
        .unwrap()
        .build_input_stream(
            config,
            |_: &[f32], _| {},
            move |error| {
                let _ = errors.send((1, error));
            },
            Some(Duration::from_secs(2)),
        )
        .unwrap();
    output.play().unwrap();
    input.play().unwrap();
    assert!(output.buffer_size().unwrap() > 0);
    assert!(input.buffer_size().unwrap() > 0);
    control(json!({"action": "stop", "crash": true}));
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut failed = [false; 2];
    while !failed.iter().all(|failed| *failed) {
        let (index, _) = received
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        failed[index] = true;
    }
    control(json!({"action": "start"}));
    assert!(
        output.buffer_size().is_err(),
        "dead output still reports its old buffer"
    );
    assert!(
        input.buffer_size().is_err(),
        "dead input still reports its old buffer"
    );
    assert!(output.play().is_err());
    assert!(input.play().is_err());
    drop(input);
    drop(output);
    drop(host);
    assert_released();
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn multiple_streams_on_one_client_keep_independent_routes() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    control(json!({"action": "create_sink", "name": "acacia_routed", "rate": 44100}));
    let host = cpal::host_from_id(cpal::HostId::PulseAudio).unwrap();
    let config = cpal::StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: cpal::BufferSize::Fixed(256),
    };
    let (errors, received) = mpsc::channel();
    let mut streams = Vec::new();
    for index in 0..2 {
        let output_errors = errors.clone();
        let output = host
            .default_output_device()
            .unwrap()
            .build_output_stream(
                config,
                |pcm: &mut [f32], _| pcm.fill(0.0),
                move |error| {
                    let _ = output_errors.send((index, 0, error));
                },
                Some(Duration::from_secs(2)),
            )
            .unwrap_or_else(|error| panic!("output {index} failed to open: {error}"));
        let input_errors = errors.clone();
        let input = host
            .default_input_device()
            .unwrap()
            .build_input_stream(
                config,
                |_: &[f32], _| {},
                move |error| {
                    let _ = input_errors.send((index, 1, error));
                },
                Some(Duration::from_secs(2)),
            )
            .unwrap();
        output.play().unwrap();
        input.play().unwrap();
        streams.push((output, input));
    }
    let state = control(json!({"action": "inspect"}));
    assert_eq!(state["clients"].as_array().unwrap().len(), 1, "{state}");
    for name in ["acacia_routed", "acacia_sink"] {
        control(json!({"action": "move", "name": name, "stream": 1}));
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut moved = [false; 2];
        while !moved.iter().all(|value| *value) {
            let (index, direction, error) = received
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            assert_eq!(index, 1, "untouched stream reported {error}");
            assert_eq!(error.kind(), cpal::ErrorKind::DeviceChanged);
            moved[direction] = true;
        }
        for (index, (output, input)) in streams.iter().enumerate() {
            let expected = if index == 0 { "acacia_sink" } else { name };
            for (stream, suffix) in [(output, ""), (input, ".monitor")] {
                let cpal::platform::StreamInner::PulseAudio(native) = stream.as_inner() else {
                    panic!("PulseAudio stream required");
                };
                assert_eq!(
                    native.current_device().unwrap().id().unwrap().to_string(),
                    format!("pulseaudio:{expected}{suffix}")
                );
                assert!(stream.buffer_size().unwrap() > 0);
                stream.pause().unwrap();
                stream.play().unwrap();
            }
        }
    }
    drop(streams);
    drop(host);
    assert_released();
    control(json!({"action": "remove_sink", "name": "acacia_routed"}));
}
