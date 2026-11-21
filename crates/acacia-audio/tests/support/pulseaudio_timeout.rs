use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::json;

use super::{SERVER_TEST, assert_released, control};

pub(super) struct FrozenServer;

impl FrozenServer {
    pub(super) fn new() -> Self {
        control(json!({"action": "freeze"}));
        Self
    }
}

impl Drop for FrozenServer {
    fn drop(&mut self) {
        control(json!({"action": "thaw"}));
    }
}

fn resources() -> (usize, usize) {
    let count = |path| std::fs::read_dir(path).unwrap().count();
    (count("/proc/self/task"), count("/proc/self/fd"))
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn stalled_creation_releases_callbacks_without_disrupting_existing_streams() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let host = cpal::host_from_id(cpal::HostId::PulseAudio).unwrap();
    let output_device = host.default_output_device().unwrap();
    let input_device = host.default_input_device().unwrap();
    let config = cpal::StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: cpal::BufferSize::Fixed(256),
    };
    let (errors, received) = mpsc::channel();
    let output_errors = errors.clone();
    let output = output_device
        .build_output_stream(
            config,
            |pcm: &mut [f32], _| {
                for frame in pcm.as_chunks_mut::<2>().0 {
                    *frame = [0.125, -0.25];
                }
            },
            move |error| {
                let _ = output_errors.send(error);
            },
            Some(Duration::from_secs(2)),
        )
        .unwrap();
    let captured = Arc::new(AtomicUsize::new(0));
    let input_captured = captured.clone();
    let input = input_device
        .build_input_stream(
            config,
            move |pcm: &[f32], _| {
                let matching = pcm
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .filter(|frame| {
                        (frame[0] - 0.125).abs() < 0.001 && (frame[1] + 0.25).abs() < 0.001
                    })
                    .count();
                input_captured.fetch_add(matching, Ordering::Relaxed);
            },
            move |error| {
                let _ = errors.send(error);
            },
            Some(Duration::from_secs(2)),
        )
        .unwrap();
    output.play().unwrap();
    input.play().unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while captured.load(Ordering::Relaxed) < 512 {
        assert!(
            Instant::now() < deadline,
            "initial duplex signal did not arrive"
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    // Declare results before the guard so unexpected successful handles are
    // dropped only after the private server has resumed, including on panic.
    let mut results = Vec::new();
    let mut lifetimes = Vec::new();
    let stale_callbacks = Arc::new(AtomicUsize::new(0));
    let frozen = FrozenServer::new();
    let before = resources();
    for attempt in 1..=3 {
        let lifetime = Arc::new(());
        lifetimes.push(Arc::downgrade(&lifetime));
        let calls = stale_callbacks.clone();
        let timer = acacia_benchmark_support::MeasurementTimer::start();
        results.push(output_device.build_output_stream(
            config,
            move |pcm: &mut [f32], _| {
                let _ = &lifetime;
                calls.fetch_add(1, Ordering::Relaxed);
                pcm.fill(0.0);
            },
            |_| {},
            Some(Duration::from_millis(50)),
        ));
        timer.finish(&format!(
            "audio.pulseaudio.stalled-output-creation-{attempt}"
        ));
        let lifetime = Arc::new(());
        lifetimes.push(Arc::downgrade(&lifetime));
        let calls = stale_callbacks.clone();
        let timer = acacia_benchmark_support::MeasurementTimer::start();
        results.push(input_device.build_input_stream(
            config,
            move |_: &[f32], _| {
                let _ = &lifetime;
                calls.fetch_add(1, Ordering::Relaxed);
            },
            |_| {},
            Some(Duration::from_millis(50)),
        ));
        timer.finish(&format!(
            "audio.pulseaudio.stalled-input-creation-{attempt}"
        ));
    }
    let after_timeouts = resources();
    let retained = lifetimes
        .iter()
        .filter(|lifetime| lifetime.upgrade().is_some())
        .count();
    drop(frozen);
    for result in results {
        assert_eq!(
            result.err().map(|error| error.kind()),
            Some(cpal::ErrorKind::DeviceNotAvailable)
        );
    }

    let previous_frames = captured.load(Ordering::Relaxed);
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let state = control(json!({"action": "inspect"}));
        if state["outputs"].as_array().unwrap().len() == 1
            && state["inputs"].as_array().unwrap().len() == 1
            && captured.load(Ordering::Relaxed) >= previous_frames + 512
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "cancelled requests retained streams or interrupted existing audio: {state}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        received.try_recv().is_err(),
        "existing streams reported an error"
    );
    assert_eq!(
        retained, 0,
        "callbacks retained while the server was stalled; resources before={before:?}, after={after_timeouts:?}"
    );
    assert_eq!(
        after_timeouts, before,
        "timed-out requests retained threads or descriptors"
    );
    assert_eq!(
        stale_callbacks.load(Ordering::Relaxed),
        0,
        "cancelled requests called their data callbacks"
    );
    drop(input);
    drop(output);
    drop(input_device);
    drop(output_device);
    drop(host);
    assert_released();
}

// Names the direction `creation_probe` opens through the gated server.
const CREATION_PROBE: &str = "ACACIA_PULSEAUDIO_CREATION_PROBE";

/// Holds stream creation commands sent through `server` until released.
struct CreationGate {
    server: String,
}

impl CreationGate {
    fn new() -> Self {
        let state = control(json!({"action": "gate_creation"}));
        Self {
            server: state["server"].as_str().unwrap().to_owned(),
        }
    }
}

impl Drop for CreationGate {
    fn drop(&mut self) {
        control(json!({"action": "close_creation_gate"}));
    }
}

fn acacia_open_error(input: bool) -> Option<String> {
    use acacia_audio::{
        AudioBackend, AudioClock, AudioConfig, AudioInput, AudioInputOptions, AudioPlugin,
        AudioState, DspClock,
    };
    if input {
        let clock = AudioClock(Arc::new(DspClock::new(48000)));
        AudioInput::new()
            .open(
                &AudioInputOptions {
                    device: Some("pulseaudio:acacia_sink.monitor".into()),
                    channels: 2,
                    sample_rate: Some(48000),
                    buffer_size: 256,
                    ..Default::default()
                },
                &clock,
                &acacia_audio::AudioMemory::default(),
            )
            .err()
            .map(|error| error.to_string())
    } else {
        let mut app = acacia_app::App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_resource(AudioConfig {
            output_backend: Some(AudioBackend::PulseAudio),
            output_device: Some("pulseaudio:acacia_sink".into()),
            buffer_size: 256,
            physical_voices: 2,
            ..Default::default()
        });
        app.add_plugin(AudioPlugin);
        app.world
            .resource::<AudioState>()
            .output_error()
            .map(str::to_owned)
    }
}

#[test]
#[ignore = "runs as a child of the PulseAudio creation deadline scenario"]
fn creation_probe() {
    let Ok(direction) = std::env::var(CREATION_PROBE) else {
        return;
    };
    let timer = acacia_benchmark_support::MeasurementTimer::start();
    let error = acacia_open_error(direction == "input");
    timer.finish(&format!("audio.pulseaudio.facade-{direction}-creation"));
    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("Stream creation timed out")),
        "Acacia {direction} reported {error:?}"
    );
    assert_released();
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn acacia_stream_creation_has_a_deadline_after_successful_discovery() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for input in [false, true] {
        let direction = if input { "input" } else { "output" };
        let gate = CreationGate::new();
        // The child selects the gated server through its own environment, so
        // this process never changes PULSE_SERVER. Its libtest output is
        // captured, not written into this suite's stream.
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "timeout::creation_probe",
                "--ignored",
                "--nocapture",
            ])
            .env("PULSE_SERVER", &gate.server)
            .env(CREATION_PROBE, direction);
        let (send, receive) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            send.send(child.output().unwrap()).unwrap();
        });
        // Keep the server gated until the child reports its timeout. This
        // watchdog only prevents a broken child from hanging the fixture.
        let result = receive.recv_timeout(Duration::from_secs(10));
        let returned_before_release = result.is_ok();
        let state = control(json!({"action": "release_creation"}));
        // Release the delayed command before asserting so the baseline can
        // finish and clean up even when the engine has no creation deadline.
        let output =
            result.unwrap_or_else(|_| receive.recv_timeout(Duration::from_secs(6)).unwrap());
        worker.join().unwrap();
        drop(gate);
        assert!(
            state["held"].as_u64().unwrap() > 0,
            "creation was not reached"
        );
        assert!(
            returned_before_release,
            "Acacia {direction} blocked until the fixture released stream creation"
        );
        assert!(
            output.status.success(),
            "Acacia {direction} did not report a creation timeout and release its client:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            acacia_open_error(input),
            None,
            "opening after timeout failed"
        );
        assert_released();
    }
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn closing_streams_releases_workers_and_callbacks_while_server_is_stalled() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (ready, started) = mpsc::channel();
    let (command, commands) = mpsc::channel();
    let (result, results) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let host = cpal::host_from_id(cpal::HostId::PulseAudio).unwrap();
        let output_device = host.default_output_device().unwrap();
        let input_device = host.default_input_device().unwrap();
        let before = resources();
        let config = cpal::StreamConfig {
            channels: 2,
            sample_rate: 48000,
            buffer_size: cpal::BufferSize::Fixed(256),
        };
        let lifetime = Arc::new(());
        let output_lifetime = Arc::downgrade(&lifetime);
        let errors = Arc::new(AtomicUsize::new(0));
        let output_errors = errors.clone();
        let output = output_device
            .build_output_stream(
                config,
                move |pcm: &mut [f32], _| {
                    let _ = &lifetime;
                    pcm.fill(0.125);
                },
                move |_| {
                    output_errors.fetch_add(1, Ordering::Relaxed);
                },
                Some(Duration::from_secs(2)),
            )
            .unwrap();
        let lifetime = Arc::new(());
        let input_lifetime = Arc::downgrade(&lifetime);
        let input_errors = errors.clone();
        let input = input_device
            .build_input_stream(
                config,
                move |_: &[f32], _| {
                    let _ = &lifetime;
                },
                move |_| {
                    input_errors.fetch_add(1, Ordering::Relaxed);
                },
                Some(Duration::from_secs(2)),
            )
            .unwrap();
        output.play().unwrap();
        input.play().unwrap();
        ready.send(()).unwrap();
        commands.recv().unwrap();
        let timer = acacia_benchmark_support::MeasurementTimer::start();
        drop(input);
        drop(output);
        timer.finish("audio.pulseaudio.stalled-close");
        result
            .send((
                before,
                resources(),
                input_lifetime.upgrade().is_some() || output_lifetime.upgrade().is_some(),
                errors.load(Ordering::Relaxed),
            ))
            .unwrap();
        commands.recv().unwrap();
        drop(input_device);
        drop(output_device);
        drop(host);
    });
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    let frozen = FrozenServer::new();
    // Let the periodic timing requests reach the stopped server before close.
    std::thread::sleep(Duration::from_millis(200));
    command.send(()).unwrap();
    let result = results.recv_timeout(Duration::from_secs(10));
    let closed_while_stalled = result.is_ok();
    drop(frozen);
    let (before, after, retained, errors) =
        result.unwrap_or_else(|_| results.recv_timeout(Duration::from_secs(5)).unwrap());
    command.send(()).unwrap();
    worker.join().unwrap();
    assert_released();
    assert!(
        closed_while_stalled,
        "closing waited for the server to resume"
    );
    assert!(!retained, "closed streams retained their callbacks");
    assert_eq!(
        after, before,
        "closed streams retained workers or descriptors"
    );
    assert_eq!(errors, 0, "intentional closure reported a backend error");
}
