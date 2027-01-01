#![cfg(all(feature = "pulseaudio", target_os = "linux"))]

#[path = "support/wait.rs"]
mod workloads;

use acacia_audio::engine::AudioClockInternal as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use acacia_audio::{
    Audio, AudioBackend, AudioClock, AudioInputDeviceLost, AudioOutputDeviceChanged, AudioOutputDeviceFailed,
    AudioRenderState, engine::AudioState,
};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::json;

#[path = "support/backend_control.rs"]
mod backend_control;
use backend_control::control;
#[path = "support/backend_signal.rs"]
mod backend_signal;
#[path = "support/pulseaudio_buffering.rs"]
mod buffering;
#[path = "support/pulseaudio_queries.rs"]
mod queries;
#[path = "support/pulseaudio_timeout.rs"]
mod timeout;

static SERVER_TEST: Mutex<()> = Mutex::new(());

fn assert_released() {
    crate::workloads::wait_until("PulseAudio resources retained", None, || {
        let state = control(json!({"action": "inspect"}));
        if ["clients", "outputs", "inputs"]
            .iter()
            .all(|key| state[key].as_array().unwrap().is_empty())
        {
            return Some(());
        }

        None
    })
}

/// Updates `app` until `arrived` reports that every notice it watches for has come.
fn wait_for_notices(app: &mut acacia_app::App, expected: &str, mut arrived: impl FnMut(&acacia_app::App) -> bool) {
    crate::workloads::wait_until(&format!("PulseAudio did not deliver {expected}"), None, || {
        app.update();
        arrived(app).then_some(())
    })
}

fn wait_for_output_change(app: &mut acacia_app::App) {
    wait_for_notices(app, "an output device change", |app| {
        app.world
            .read_events::<AudioOutputDeviceChanged>()
            .is_some_and(|changes| !changes.is_empty())
    });
}

fn wait_for_output_failure(app: &mut acacia_app::App) {
    wait_for_notices(app, "an output device failure", |app| {
        app.world
            .read_events::<AudioOutputDeviceFailed>()
            .is_some_and(|failures| !failures.is_empty())
    });
}

/// Updates `app` until both the output failure and the loss of input `session` have come.
fn wait_for_output_and_input_loss(app: &mut acacia_app::App, session: acacia_audio::AudioInputSessionId) {
    let (mut failed, mut lost) = (false, false);
    wait_for_notices(app, "the output failure and the input loss", |app| {
        failed |= app
            .world
            .read_events::<AudioOutputDeviceFailed>()
            .is_some_and(|failures| !failures.is_empty());
        lost |= app
            .world
            .read_events::<AudioInputDeviceLost>()
            .is_some_and(|losses| losses.contains(&AudioInputDeviceLost { session }));
        failed && lost
    });
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn acacia_server_moves_report_effective_routes_without_restarting_duplex() {
    let _test = SERVER_TEST.lock().unwrap_or_else(|error| error.into_inner());
    control(json!({"action": "create_sink", "name": "acacia_second", "rate": 44100}));
    let (mut app, mut capture, monitor) = backend_signal::duplex(
        AudioBackend::PulseAudio,
        "pulseaudio:acacia_sink",
        "pulseaudio:acacia_sink.monitor",
    );
    backend_signal::read_signal(&mut app, &mut capture);
    buffering::assert_duplex(&app, &capture);
    for name in ["acacia_second", "acacia_sink", "acacia_second", "acacia_sink"] {
        let before = app.world.resource::<AudioClock>().dsp().current_samples();
        let position = monitor.played_seconds();
        control(json!({"action": "move", "name": name}));
        wait_for_output_change(&mut app);
        backend_signal::read_signal(&mut app, &mut capture);
        buffering::assert_duplex(&app, &capture);
        let state_audio = app.world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
        let output = state.output_format().unwrap();
        assert_eq!(output.device_id, format!("pulseaudio:{name}"));
        assert_eq!(output.sample_rate, 48000);
        let input = capture.format().unwrap();
        assert_eq!(input.device_id, format!("pulseaudio:{name}.monitor"));
        assert_eq!(input.device_sample_rate, 48000);
        assert!(capture.error().is_none());
        assert!(app.world.resource::<AudioClock>().dsp().current_samples() > before);
        assert!(monitor.played_seconds() >= position);
        assert_eq!(monitor.read().state, AudioRenderState::Playing);
    }
    drop(capture);
    drop(app);
    assert_released();
    control(json!({"action": "remove_sink", "name": "acacia_second"}));
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn acacia_duplex_preserves_stereo_and_releases_streams() {
    let _test = SERVER_TEST.lock().unwrap_or_else(|error| error.into_inner());
    for _ in 0..3 {
        let (mut app, mut capture, monitor) = backend_signal::duplex(
            AudioBackend::PulseAudio,
            "pulseaudio:acacia_sink",
            "pulseaudio:acacia_sink.monitor",
        );
        backend_signal::read_signal(&mut app, &mut capture);
        buffering::assert_duplex(&app, &capture);
        assert_eq!(monitor.read().state, AudioRenderState::Playing);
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
    let _test = SERVER_TEST.lock().unwrap_or_else(|error| error.into_inner());
    let (mut app, mut capture, monitor) = backend_signal::duplex(
        AudioBackend::PulseAudio,
        "pulseaudio:acacia_sink",
        "pulseaudio:acacia_sink.monitor",
    );
    backend_signal::read_signal(&mut app, &mut capture);
    buffering::assert_duplex(&app, &capture);
    for rate in [44100, 48000] {
        let before = app.world.resource::<AudioClock>().dsp().current_samples();
        let position = monitor.played_seconds();
        control(json!({"action": "stop", "crash": true}));
        wait_for_output_failure(&mut app);
        control(json!({"action": "start", "rate": rate}));
        wait_for_output_change(&mut app);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            backend_signal::read_signal(&mut app, &mut capture);
            buffering::assert_duplex(&app, &capture);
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
        assert!(app.world.resource::<AudioClock>().dsp().current_samples() > before);
        assert!(monitor.played_seconds() >= position);
        assert_eq!(monitor.read().state, AudioRenderState::Playing);
        let state_audio = app.world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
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
    let _test = SERVER_TEST.lock().unwrap_or_else(|error| error.into_inner());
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
    assert!(input.buffer_size().is_err(), "dead input still reports its old buffer");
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
    let _test = SERVER_TEST.lock().unwrap_or_else(|error| error.into_inner());
    control(json!({"action": "create_sink", "name": "acacia_routed", "rate": 44100}));
    let host = cpal::host_from_id(cpal::HostId::PulseAudio).unwrap();
    let config = cpal::StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: cpal::BufferSize::Fixed(256),
    };
    let (errors, received) = mpsc::channel();
    let captured = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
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
        let input_captured = captured.clone();
        let input = host
            .default_input_device()
            .unwrap()
            .build_input_stream(
                config,
                move |pcm: &[f32], _| {
                    input_captured[index].fetch_add(pcm.len() / 2, Ordering::Relaxed);
                },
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
        let deadline = Instant::now() + crate::workloads::PATIENCE;
        let mut moved = [false; 2];
        while !moved.iter().all(|value| *value) {
            let (index, direction, error) = received
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            assert_eq!(index, 1, "untouched stream reported {error}");
            assert_eq!(error.kind(), cpal::ErrorKind::DeviceChanged);
            moved[direction] = true;
        }
        for (output, input) in &streams {
            for stream in [output, input] {
                assert!(stream.buffer_size().unwrap() > 0);
                stream.pause().unwrap();
                stream.play().unwrap();
            }
        }
    }
    let remaining = control(json!({"action": "kill", "stream": 1}));
    assert_eq!(remaining["outputs"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["inputs"].as_array().unwrap().len(), 1);
    let deadline = Instant::now() + crate::workloads::PATIENCE;
    let mut lost = [false; 2];
    while !lost.iter().all(|value| *value) {
        let (index, direction, error) = received
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        assert_eq!(index, 1, "healthy stream reported {error}");
        assert_eq!(error.kind(), cpal::ErrorKind::DeviceNotAvailable);
        lost[direction] = true;
    }
    assert!(streams[1].0.buffer_size().is_err());
    assert!(streams[1].1.buffer_size().is_err());
    let before = captured[0].load(Ordering::Relaxed);
    crate::workloads::wait_until("healthy capture stopped with another stream", None, || {
        (captured[0].load(Ordering::Relaxed) >= before + 512).then_some(())
    });
    assert!(streams[0].0.buffer_size().unwrap() > 0);
    assert!(streams[0].1.buffer_size().unwrap() > 0);
    drop(streams);
    drop(host);
    assert_released();
    control(json!({"action": "remove_sink", "name": "acacia_routed"}));
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn removed_devices_release_stream_callbacks_and_workers() {
    let _test = SERVER_TEST.lock().unwrap_or_else(|error| error.into_inner());
    control(json!({"action": "create_sink", "name": "acacia_removed"}));
    control(json!({"action": "remove_sink", "name": "acacia_sink"}));
    let host = cpal::host_from_id(cpal::HostId::PulseAudio).unwrap();
    let devices: Vec<_> = host.devices().unwrap().collect();
    let find = |id: &str| {
        devices
            .iter()
            .find(|device| device.id().unwrap().to_string() == id)
            .unwrap()
    };
    let config = cpal::StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: cpal::BufferSize::Fixed(256),
    };
    let (errors, received) = mpsc::channel();
    let output_errors = errors.clone();
    let output_lifetime = Arc::new(());
    let output_released = Arc::downgrade(&output_lifetime);
    let output = find("pulseaudio:acacia_removed")
        .build_output_stream(
            config,
            move |pcm: &mut [f32], _| {
                let _ = &output_lifetime;
                pcm.fill(0.0);
            },
            move |error| {
                let _ = output_errors.send((0, error));
            },
            Some(Duration::from_secs(2)),
        )
        .unwrap();
    let input_lifetime = Arc::new(());
    let input_released = Arc::downgrade(&input_lifetime);
    let input = find("pulseaudio:acacia_removed.monitor")
        .build_input_stream(
            config,
            move |_: &[f32], _| {
                let _ = &input_lifetime;
            },
            move |error| {
                let _ = errors.send((1, error));
            },
            Some(Duration::from_secs(2)),
        )
        .unwrap();
    output.play().unwrap();
    input.play().unwrap();
    control(json!({"action": "remove_sink", "name": "acacia_removed"}));
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut lost = [false; 2];
    while !lost.iter().all(|lost| *lost) {
        let (index, error) = received
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        assert_eq!(error.kind(), cpal::ErrorKind::DeviceNotAvailable);
        lost[index] = true;
    }
    assert!(output.buffer_size().is_err());
    assert!(input.buffer_size().is_err());
    let (finished, completion) = mpsc::channel();
    let cleanup = std::thread::spawn(move || {
        drop(input);
        drop(output);
        finished.send(()).unwrap();
    });
    completion
        .recv_timeout(Duration::from_secs(3))
        .expect("removed streams did not release their workers");
    cleanup.join().unwrap();
    assert!(
        output_released.upgrade().is_none(),
        "playback callback retained after source removal"
    );
    assert!(
        input_released.upgrade().is_none(),
        "capture callback retained after source removal"
    );
    drop(devices);
    drop(host);
    assert_released();
    control(json!({"action": "create_sink", "name": "acacia_sink"}));
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn acacia_removed_sink_moves_duplex_to_the_remaining_default() {
    let _test = SERVER_TEST.lock().unwrap_or_else(|error| error.into_inner());
    control(json!({"action": "create_sink", "name": "acacia_auto_move"}));
    let (mut app, mut capture, monitor) = backend_signal::duplex(
        AudioBackend::PulseAudio,
        "pulseaudio:acacia_auto_move",
        "pulseaudio:acacia_auto_move.monitor",
    );
    backend_signal::read_signal(&mut app, &mut capture);
    buffering::assert_duplex(&app, &capture);
    let before = app.world.resource::<AudioClock>().dsp().current_samples();
    control(json!({"action": "remove_sink", "name": "acacia_auto_move"}));
    wait_for_output_change(&mut app);
    backend_signal::read_signal(&mut app, &mut capture);
    buffering::assert_duplex(&app, &capture);
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>())
            .output_format()
            .unwrap()
            .device_id,
        "pulseaudio:acacia_sink"
    );
    assert_eq!(capture.format().unwrap().device_id, "pulseaudio:acacia_sink.monitor");
    assert!(capture.error().is_none());
    assert!(app.world.resource::<AudioClock>().dsp().current_samples() > before);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    drop(capture);
    drop(app);
    assert_released();
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn acacia_last_sink_loss_reports_input_loss_and_reopens_replacement() {
    use acacia_audio::{AudioInput, AudioInputOptions};
    let _test = SERVER_TEST.lock().unwrap_or_else(|error| error.into_inner());
    control(json!({"action": "create_sink", "name": "acacia_last"}));
    control(json!({"action": "remove_sink", "name": "acacia_sink"}));
    let (mut app, mut capture, monitor) = backend_signal::duplex(
        AudioBackend::PulseAudio,
        "pulseaudio:acacia_last",
        "pulseaudio:acacia_last.monitor",
    );
    backend_signal::read_signal(&mut app, &mut capture);
    buffering::assert_duplex(&app, &capture);
    let clock = AudioClock::from_dsp(app.world.resource::<AudioClock>().dsp().clone());
    let memory = acacia_audio::engine::AudioState::of(&app.world.resource::<acacia_audio::Audio>()).memory();
    let before = clock.dsp().current_samples();
    let position = monitor.played_seconds();
    control(json!({"action": "remove_sink", "name": "acacia_last"}));
    wait_for_output_and_input_loss(&mut app, capture.id());
    assert!(capture.error().is_some());
    assert!(capture.format().is_none());
    drop(capture);
    control(json!({"action": "create_sink", "name": "acacia_last"}));
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .switch_output_device(Some("pulseaudio:acacia_last"), Some(AudioBackend::PulseAudio))
        .unwrap();
    wait_for_output_change(&mut app);
    let mut capture = app
        .world
        .resource_mut::<AudioInput>()
        .open(
            &AudioInputOptions {
                device: Some("pulseaudio:acacia_last.monitor".into()),
                channels: 2,
                sample_rate: Some(48000),
                buffer_size: 256,
                ..Default::default()
            },
            &clock,
            &memory,
        )
        .unwrap();
    backend_signal::read_signal(&mut app, &mut capture);
    buffering::assert_duplex(&app, &capture);
    assert!(clock.dsp().current_samples() > before);
    assert!(monitor.played_seconds() >= position);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    assert!(capture.error().is_none());
    drop(capture);
    drop(app);
    assert_released();
    control(json!({"action": "create_sink", "name": "acacia_sink"}));
    control(json!({"action": "remove_sink", "name": "acacia_last"}));
}
