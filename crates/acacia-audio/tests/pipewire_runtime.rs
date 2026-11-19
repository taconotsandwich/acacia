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
    wait_for_notices(app, &[expected]);
}

fn wait_for_notices(app: &mut acacia_app::App, expected: &[acacia_audio::AudioNotice]) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen = vec![false; expected.len()];
    loop {
        app.update();
        if let Some(notices) = app.world.read_events::<acacia_audio::AudioNotice>() {
            for (index, notice) in expected.iter().enumerate() {
                seen[index] |= notices.contains(notice);
            }
        }
        if seen.iter().all(|found| *found) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "missing notices {expected:?}, seen={seen:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "requires the isolated PipeWire fixture"]
fn acacia_pinned_node_removal_reports_loss_and_reopens_replacement() {
    use acacia_audio::{
        AudioBackend, AudioClock, AudioInput, AudioInputOptions, AudioNotice, AudioState,
        PlaybackState,
    };
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let device = "pipewire:acacia_removable";
    control(json!({"action": "create_sink", "name": "acacia_removable"}));
    let (mut app, mut capture, monitor) =
        backend_signal::duplex(AudioBackend::PipeWire, device, device);
    backend_signal::read_signal(&mut app, &mut capture);
    control(json!({"action": "create_sink", "name": "acacia_unrelated"}));
    control(json!({"action": "remove_sink", "name": "acacia_unrelated"}));
    backend_signal::read_signal(&mut app, &mut capture);
    assert!(capture.error().is_none());
    let clock = AudioClock(app.world.resource::<AudioClock>().0.clone());
    let memory = app.world.resource::<acacia_audio::AudioState>().memory();
    let before = clock.0.current_samples();
    let position = monitor.played_seconds();
    control(json!({"action": "remove_sink", "name": "acacia_removable"}));
    wait_for_notices(
        &mut app,
        &[
            AudioNotice::OutputDeviceFailed,
            AudioNotice::InputDeviceLost {
                session: capture.id(),
            },
        ],
    );
    assert!(capture.error().is_some());
    assert!(capture.format().is_none());
    drop(capture);

    control(json!({"action": "create_sink", "name": "acacia_removable"}));
    app.world
        .resource_mut::<AudioState>()
        .switch_output_device(Some(device), Some(AudioBackend::PipeWire))
        .unwrap();
    wait_for_notice(&mut app, AudioNotice::OutputDeviceChanged);
    assert_eq!(
        app.world
            .resource::<AudioState>()
            .output_format()
            .unwrap()
            .device_id,
        device
    );
    let mut capture = app
        .world
        .resource_mut::<AudioInput>()
        .open(
            &AudioInputOptions {
                device: Some(device.into()),
                channels: 2,
                sample_rate: Some(48000),
                buffer_size: 256,
                ..Default::default()
            },
            &clock,
            &memory,
        )
        .unwrap();
    control(json!({"action": "connect"}));
    backend_signal::read_signal(&mut app, &mut capture);
    assert!(clock.0.current_samples() > before);
    assert!(monitor.played_seconds() >= position);
    assert_eq!(monitor.read().state, PlaybackState::Playing);
    assert!(capture.error().is_none());
    drop(capture);
    drop(app);
    assert_eq!(control(json!({"action": "inspect"}))["nodes"], json!([]));
    control(json!({"action": "remove_sink", "name": "acacia_removable"}));
}

#[test]
#[ignore = "requires the isolated PipeWire fixture"]
fn acacia_live_graph_rate_changes_preserve_client_pcm_and_stream_identity() {
    use acacia_audio::{AudioBackend, AudioClock, AudioState, PlaybackState};
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (mut app, mut capture, monitor) = backend_signal::duplex(
        AudioBackend::PipeWire,
        "pipewire:acacia_sink",
        "pipewire:acacia_sink",
    );
    backend_signal::read_signal(&mut app, &mut capture);
    let nodes = control(json!({"action": "inspect"}))["nodes"].clone();
    for rate in [44100, 48000, 44100, 48000] {
        let clock = app.world.resource::<AudioClock>().0.current_samples();
        let position = monitor.played_seconds();
        let negotiated = control(json!({"action": "rate", "rate": rate}));
        assert_eq!(negotiated["format"]["rate"], rate);
        assert_eq!(negotiated["format"]["channels"], 2);
        backend_signal::read_signal(&mut app, &mut capture);
        let state = app.world.resource::<AudioState>();
        assert_eq!(state.output_format().unwrap().sample_rate, 48000);
        assert_eq!(state.mix_format().unwrap().sample_rate, 48000);
        assert!(state.output_error().is_none());
        assert_eq!(capture.format().unwrap().sample_rate, 48000);
        assert_eq!(capture.format().unwrap().device_sample_rate, 48000);
        assert!(capture.error().is_none());
        assert!(app.world.resource::<AudioClock>().0.current_samples() > clock);
        assert!(monitor.played_seconds() >= position);
        assert_eq!(monitor.read().state, PlaybackState::Playing);
        assert_eq!(control(json!({"action": "inspect"}))["nodes"], nodes);
    }
    drop(capture);
    drop(app);
    assert_eq!(control(json!({"action": "inspect"}))["nodes"], json!([]));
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

#[test]
#[ignore = "requires the isolated PipeWire fixture"]
fn pinned_handles_cannot_attach_to_a_recreated_node_with_the_same_name() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for removed_before_open in [false, true] {
        control(json!({"action": "create_sink", "name": "acacia_identity"}));
        let host = cpal::host_from_id(cpal::HostId::PipeWire).unwrap();
        let device = host
            .devices()
            .unwrap()
            .find(|device| device.id().unwrap().to_string() == "pipewire:acacia_identity")
            .unwrap();
        if removed_before_open {
            control(json!({"action": "remove_sink", "name": "acacia_identity"}));
            control(json!({"action": "create_sink", "name": "acacia_identity"}));
        }
        let (input, output, notices) = open_streams(&device);
        if !removed_before_open {
            input.play().unwrap();
            output.play().unwrap();
            control(json!({"action": "connect"}));
            control(json!({"action": "remove_sink", "name": "acacia_identity"}));
            control(json!({"action": "create_sink", "name": "acacia_identity"}));
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut lost = [false; 2];
        while lost.contains(&false) {
            let (direction, error) = notices
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("both streams must reject the removed node identity");
            match error {
                cpal::ErrorKind::DeviceNotAvailable => {
                    lost[usize::from(direction == "output")] = true
                }
                cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied => {}
                error => panic!("{direction} reported {error:?} instead of node loss"),
            }
        }
        assert_invalid(&input, &output);
        drop(input);
        drop(output);
        assert_eq!(control(json!({"action": "inspect"}))["nodes"], json!([]));
        control(json!({"action": "remove_sink", "name": "acacia_identity"}));
    }
}

type StreamErrors = mpsc::Receiver<(&'static str, cpal::ErrorKind)>;

fn open_streams(device: &cpal::Device) -> (cpal::Stream, cpal::Stream, StreamErrors) {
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
    (input, output, notices)
}

fn restart_with_live_streams() {
    let host = cpal::host_from_id(cpal::HostId::PipeWire).unwrap();
    let device = host
        .devices()
        .unwrap()
        .find(|device| device.id().unwrap().to_string() == "pipewire:acacia_sink")
        .unwrap();
    let (input, output, notices) = open_streams(&device);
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
    assert_invalid(&input, &output);
    drop(input);
    drop(output);
    assert!(cpal::host_from_id(cpal::HostId::PipeWire).is_ok());
}

fn assert_invalid(input: &cpal::Stream, output: &cpal::Stream) {
    for (direction, stream) in [("input", input), ("output", output)] {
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
}
