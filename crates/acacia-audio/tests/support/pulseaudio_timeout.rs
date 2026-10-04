use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::json;

use super::{SERVER_TEST, assert_released, control};

struct FrozenServer;

impl FrozenServer {
    fn new() -> Self {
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
    let mut elapsed = Vec::new();
    let stale_callbacks = Arc::new(AtomicUsize::new(0));
    let frozen = FrozenServer::new();
    let before = resources();
    for _ in 0..3 {
        let lifetime = Arc::new(());
        lifetimes.push(Arc::downgrade(&lifetime));
        let calls = stale_callbacks.clone();
        let started = Instant::now();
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
        elapsed.push(started.elapsed());
        let lifetime = Arc::new(());
        lifetimes.push(Arc::downgrade(&lifetime));
        let calls = stale_callbacks.clone();
        let started = Instant::now();
        results.push(input_device.build_input_stream(
            config,
            move |_: &[f32], _| {
                let _ = &lifetime;
                calls.fetch_add(1, Ordering::Relaxed);
            },
            |_| {},
            Some(Duration::from_millis(50)),
        ));
        elapsed.push(started.elapsed());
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
    assert!(
        elapsed
            .iter()
            .all(|elapsed| *elapsed < Duration::from_millis(500)),
        "creation deadlines exceeded: {elapsed:?}"
    );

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
