#![cfg(all(feature = "pipewire", target_os = "linux"))]

use std::sync::mpsc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::json;

#[path = "support/backend_control.rs"]
mod backend_control;
use backend_control::control;

#[test]
#[ignore = "requires the isolated PipeWire fixture"]
fn disconnected_stream_handles_stay_invalid_after_the_server_restarts() {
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
