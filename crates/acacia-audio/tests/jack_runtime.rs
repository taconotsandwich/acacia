#![cfg(all(feature = "jack", any(target_os = "linux", target_os = "macos")))]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    AudioBackend, AudioClock, AudioInputSession, AudioState, PlaybackState, VoiceMonitor,
};
use serde_json::json;

#[path = "support/backend_control.rs"]
mod backend_control;
use backend_control::control;
#[path = "support/backend_signal.rs"]
mod backend_signal;
use backend_signal::read_signal;

static SERVER_TEST: Mutex<()> = Mutex::new(());

struct DiscoveryProbe {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl DiscoveryProbe {
    fn start() -> Self {
        use cpal::traits::HostTrait;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::spawn(move || {
            while !stopping.load(Ordering::Acquire) {
                let _ = cpal::platform::JackHost::is_available();
                let _ = cpal::platform::JackHost::new();
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for DiscoveryProbe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.thread.take().unwrap().join().unwrap();
    }
}

fn duplex() -> (App, AudioInputSession, VoiceMonitor) {
    control(json!({"action": "restart"}));
    backend_signal::duplex(AudioBackend::Jack, "jack:output", "jack:input")
}

fn assert_cleanup(app: App, capture: AudioInputSession) {
    drop(capture);
    drop(app);
    let state = control(json!({"action": "inspect"}));
    assert_eq!(
        state["ports"],
        json!([]),
        "Acacia JACK ports survived cleanup"
    );
}

#[test]
#[ignore = "requires the isolated JACK fixture"]
fn duplex_routes_stereo_through_buffer_changes_and_releases_only_owned_ports() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for _ in 0..3 {
        let (mut app, mut capture, _) = duplex();
        read_signal(&mut app, &mut capture);
        for frames in [512, 128, 256] {
            let before = capture.position().captured;
            control(json!({"action": "buffer", "frames": frames}));
            read_signal(&mut app, &mut capture);
            assert!(capture.position().captured > before);
        }
        assert_cleanup(app, capture);
    }
}

#[test]
#[ignore = "requires the isolated JACK fixture; segfaults on libjack 1.9.22, which frees a client \
            still held when another client opens after a server restart, as \
            fixtures/jack/native_lifecycle.c reproduces"]
fn duplex_recovers_after_server_restart_and_sample_rate_change() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (mut app, mut capture, monitor) = duplex();
    read_signal(&mut app, &mut capture);
    let discovery = DiscoveryProbe::start();
    for (index, rate) in [44100, 48000].repeat(3).into_iter().enumerate() {
        let before = app.world.resource::<AudioClock>().0.current_samples();
        let position = monitor.played_seconds();
        // The first outage exceeds the old 1.75-second retry window. Input
        // recovery runs on its owner while the app waits for this response.
        let restart = control(json!({
            "action": "restart", "rate": rate,
            "downtime_ms": if index == 0 { 2000 } else { 100 },
        }));
        eprintln!("JACK restart at {rate} Hz: {restart}");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.update();
            let ready = app
                .world
                .resource::<AudioState>()
                .output_format()
                .is_some_and(|format| format.sample_rate == rate)
                && capture
                    .format()
                    .is_some_and(|format| format.device_sample_rate == rate)
                && capture.is_capturing()
                && app.world.resource::<AudioClock>().0.current_samples() > before;
            if ready {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "JACK duplex did not recover after {restart}: {:?}",
                capture.error(),
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        control(json!({"action": "connect"}));
        read_signal(&mut app, &mut capture);
        let format = capture.format().unwrap();
        assert_eq!(format.capture_sample_rate, 48000);
        assert_eq!(format.sample_rate, 48000);
        assert!(monitor.played_seconds() >= position);
        assert_eq!(monitor.read().state, PlaybackState::Playing);
    }
    drop(discovery);
    assert_cleanup(app, capture);
}

#[test]
#[ignore = "requires the isolated JACK fixture; fails on cpal 0.18.2, whose JACK input stream \
            returns Ok from play() after a server restart invalidated it"]
fn invalidated_stream_handles_cannot_be_resumed_after_server_restart() {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    control(json!({"action": "restart"}));
    let host = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    let input = host.default_input_device().unwrap();
    let output = host.default_output_device().unwrap();
    let (errors, notices) = std::sync::mpsc::channel();
    let input_errors = errors.clone();
    let input = input
        .build_input_stream(
            input.default_input_config().unwrap().config(),
            |_: &[f32], _| {},
            move |error| {
                let _ = input_errors.send(error.kind());
            },
            None,
        )
        .unwrap();
    let output = output
        .build_output_stream(
            output.default_output_config().unwrap().config(),
            |data: &mut [f32], _| data.fill(0.0),
            move |error| {
                let _ = errors.send(error.kind());
            },
            None,
        )
        .unwrap();
    input.play().unwrap();
    output.play().unwrap();
    control(json!({"action": "restart"}));
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut invalidated = 0;
    while invalidated < 2 {
        match notices
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap()
        {
            cpal::ErrorKind::StreamInvalidated | cpal::ErrorKind::DeviceNotAvailable => {
                invalidated += 1
            }
            cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied => {}
            error => panic!("server restart reported {error:?} instead of stream loss"),
        }
    }
    for (direction, stream) in [("input", &input), ("output", &output)] {
        for (operation, result) in [
            ("play", stream.play()),
            ("pause", stream.pause()),
            ("buffer query", stream.buffer_size().map(|_| ())),
        ] {
            assert!(
                matches!(result, Err(ref error) if matches!(error.kind(),
                    cpal::ErrorKind::StreamInvalidated | cpal::ErrorKind::DeviceNotAvailable)),
                "{direction} {operation} accepted a lost stream or returned the wrong error: {result:?}"
            );
        }
    }
    drop(input);
    let closing = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    assert!(closing.default_input_device().is_none());
    assert!(closing.default_output_device().is_none());
    assert!(!cpal::available_hosts().contains(&cpal::HostId::Jack));
    drop(output);
    let recovered = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    assert!(recovered.default_input_device().is_some());
    assert!(recovered.default_output_device().is_some());
    assert_eq!(control(json!({"action": "inspect"}))["ports"], json!([]));
}

#[test]
#[ignore = "requires the isolated JACK fixture; segfaults on libjack 1.9.22, which frees a client \
            still held when another client opens after a server restart, as \
            fixtures/jack/native_lifecycle.c reproduces"]
fn server_restart_during_discovery_keeps_native_stream_drop_safe() {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let host = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    let input = host.default_input_device().unwrap();
    let stream = input
        .build_input_stream(
            input.default_input_config().unwrap().config(),
            |_: &[f32], _| {},
            |_| {},
            None,
        )
        .unwrap();
    stream.play().unwrap();
    let discovery = DiscoveryProbe::start();
    control(json!({"action": "restart", "downtime_ms": 500}));
    drop(discovery);
    // Discovery may reopen the server while this old safe Rust handle exists.
    // Releasing it must remain safe across the server generation change.
    drop(stream);
    assert_eq!(control(json!({"action": "inspect"}))["ports"], json!([]));
}

#[test]
#[ignore = "requires the isolated JACK fixture"]
fn terminal_capture_releases_its_client_before_the_game_observes_loss() {
    use acacia_audio::{AudioError, AudioInput, AudioInputOptions, AudioMemory, AudioPcmOptions};
    use cpal::traits::HostTrait;
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let clock = AudioClock(Arc::new(acacia_audio::DspClock::new(48_000)));
    let memory = AudioMemory::default();
    let mut input = AudioInput::default();
    let mut capture = input
        .open(
            &AudioInputOptions {
                device: Some("jack:input".into()),
                channels: 2,
                ..Default::default()
            },
            &clock,
            &memory,
        )
        .unwrap();
    let options = AudioPcmOptions {
        capacity_frames: 16,
    };
    assert!(capture.subscribe_pcm(options).is_ok());
    control(json!({"action": "restart", "downtime_ms": 500}));
    let deadline = Instant::now() + Duration::from_secs(3);
    // Subscription admission observes loss without closing the session. Do not
    // pump the game or read capture: those would hide owner-thread retention.
    loop {
        match capture.subscribe_pcm(options) {
            Err(AudioError::InvalidParameter {
                name: "input",
                reason: "capture is not running",
            }) => break,
            Ok(_) | Err(AudioError::CommandQueueFull) => {}
            Err(error) => panic!("unexpected subscription error before loss: {error}"),
        }
        assert!(
            Instant::now() < deadline,
            "capture did not report terminal loss"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(capture.is_capturing());
    // libjack may retire old clients during a fresh open. The lost stream must
    // already be closed before publishing loss to callers that may enumerate.
    let host = cpal::host_from_id(cpal::HostId::Jack).unwrap();
    assert!(host.default_input_device().is_some());
    assert!(matches!(
        capture.read(&mut [0.0; 2]),
        Err(AudioError::DeviceLost(_))
    ));
    assert!(!capture.is_capturing());
    assert!(capture.error().is_some());
    assert_eq!(capture.read(&mut [0.0; 2]).unwrap().frames, 0);
    drop(capture);
    assert_eq!(control(json!({"action": "inspect"}))["ports"], json!([]));
}
