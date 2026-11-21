use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::json;

use super::timeout::FrozenServer;
use super::{SERVER_TEST, assert_released, control};

#[derive(Clone, Copy, Debug)]
enum Operation {
    Play,
    Pause,
}

#[derive(Clone, Copy, Debug)]
enum Query {
    Devices,
    DefaultInput,
    DefaultOutput,
    Stream { input: bool, operation: Operation },
}

fn stream(host: &cpal::Host, input: bool, captured: Arc<AtomicUsize>) -> cpal::Stream {
    let config = cpal::StreamConfig {
        channels: 2,
        sample_rate: 48000,
        buffer_size: cpal::BufferSize::Fixed(256),
    };
    if input {
        host.default_input_device()
            .unwrap()
            .build_input_stream(
                config,
                move |pcm: &[f32], _| {
                    captured.fetch_add(pcm.len() / 2, Ordering::Relaxed);
                },
                |_| {},
                Some(Duration::from_secs(2)),
            )
            .unwrap()
    } else {
        host.default_output_device()
            .unwrap()
            .build_output_stream(
                config,
                |pcm: &mut [f32], _| pcm.fill(0.125),
                |_| {},
                Some(Duration::from_secs(2)),
            )
            .unwrap()
    }
}

impl Query {
    fn case(self) -> &'static str {
        match self {
            Self::Devices => "audio.pulseaudio.stalled-devices",
            Self::DefaultInput => "audio.pulseaudio.stalled-default-input",
            Self::DefaultOutput => "audio.pulseaudio.stalled-default-output",
            Self::Stream {
                input: true,
                operation: Operation::Play,
            } => "audio.pulseaudio.stalled-input-play",
            Self::Stream {
                input: true,
                operation: Operation::Pause,
            } => "audio.pulseaudio.stalled-input-pause",
            Self::Stream {
                input: false,
                operation: Operation::Play,
            } => "audio.pulseaudio.stalled-output-play",
            Self::Stream {
                input: false,
                operation: Operation::Pause,
            } => "audio.pulseaudio.stalled-output-pause",
        }
    }

    fn run(self, host: &cpal::Host, stream: Option<&cpal::Stream>) -> Result<(), String> {
        match self {
            Self::Devices => host
                .devices()
                .map(|_| ())
                .map_err(|error| error.to_string()),
            Self::DefaultInput => host
                .default_input_device()
                .map(|_| ())
                .ok_or_else(|| "default input unavailable".into()),
            Self::DefaultOutput => host
                .default_output_device()
                .map(|_| ())
                .ok_or_else(|| "default output unavailable".into()),
            Self::Stream { operation, .. } => {
                let stream = stream.unwrap();
                match operation {
                    Operation::Play => stream.play(),
                    Operation::Pause => stream.pause(),
                }
                .map_err(|error| error.to_string())
            }
        }
    }
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn stalled_queries_and_stream_controls_have_deadlines() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut queries = vec![Query::Devices, Query::DefaultInput, Query::DefaultOutput];
    for input in [false, true] {
        for operation in [Operation::Play, Operation::Pause] {
            queries.push(Query::Stream { input, operation });
        }
    }
    let (ready, started) = mpsc::channel();
    let (send, received) = mpsc::channel();
    let mut workers = Vec::new();
    let mut commands = Vec::new();
    for query in queries.iter().copied() {
        let (command, run) = mpsc::channel();
        commands.push(command);
        let ready = ready.clone();
        let send = send.clone();
        workers.push(std::thread::spawn(move || {
            let host = cpal::host_from_id(cpal::HostId::PulseAudio).unwrap();
            let stream = match query {
                Query::Stream { input, operation } => {
                    let stream = stream(&host, input, Arc::new(AtomicUsize::new(0)));
                    if matches!(operation, Operation::Pause) {
                        stream.play().unwrap();
                    }
                    Some(stream)
                }
                _ => None,
            };
            ready.send(()).unwrap();
            run.recv().unwrap();
            let timer = acacia_benchmark_support::MeasurementTimer::start();
            let result = query.run(&host, stream.as_ref());
            drop(stream);
            drop(host);
            timer.finish(query.case());
            send.send((query, result)).unwrap();
        }));
    }
    drop(ready);
    drop(send);
    for _ in &queries {
        started.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    let frozen = FrozenServer::new();
    for command in commands {
        command.send(()).unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut results = Vec::new();
    while results.len() < queries.len() {
        match received.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(result) => results.push(result),
            Err(_) => break,
        }
    }
    let completed_while_stalled = results.len();
    drop(frozen);
    while results.len() < queries.len() {
        results.push(received.recv_timeout(Duration::from_secs(5)).unwrap());
    }
    for worker in workers {
        worker.join().unwrap();
    }
    assert_released();
    assert_eq!(
        completed_while_stalled,
        queries.len(),
        "requests waited for the server to resume: {results:?}"
    );
    for (query, result) in results {
        assert!(result.is_err(), "stalled {query:?} succeeded");
    }
}

struct SuspendedSink;

impl SuspendedSink {
    fn new() -> Self {
        control(json!({"action": "suspend_sink", "suspended": true}));
        Self
    }
}

impl Drop for SuspendedSink {
    fn drop(&mut self) {
        control(json!({"action": "suspend_sink", "suspended": false}));
    }
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn input_start_completes_before_the_first_capture_packet() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let (ready, started) = mpsc::channel();
    let (command, commands) = mpsc::channel();
    let (send, received) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let host = cpal::host_from_id(cpal::HostId::PulseAudio).unwrap();
        let captured = Arc::new(AtomicUsize::new(0));
        let stream = stream(&host, true, captured.clone());
        ready.send(()).unwrap();
        commands.recv().unwrap();
        let timer = acacia_benchmark_support::MeasurementTimer::start();
        let result = stream.play();
        timer.finish("audio.pulseaudio.input-start");
        send.send((result, captured.load(Ordering::Relaxed)))
            .unwrap();
        commands.recv().unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while captured.load(Ordering::Relaxed) < 256 {
            assert!(
                Instant::now() < deadline,
                "resumed source did not deliver PCM"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(stream);
        drop(host);
    });
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    let suspended = SuspendedSink::new();
    command.send(()).unwrap();
    let result = received.recv_timeout(Duration::from_secs(10));
    let completed_before_pcm = result.is_ok();
    drop(suspended);
    let (result, frames) =
        result.unwrap_or_else(|_| received.recv_timeout(Duration::from_secs(5)).unwrap());
    command.send(()).unwrap();
    worker.join().unwrap();
    assert_released();
    assert!(completed_before_pcm, "input start waited for captured PCM");
    result.unwrap();
    assert_eq!(frames, 0, "the suspended source unexpectedly delivered PCM");
}
