use std::time::Duration;

use acacia_audio::{AudioInputSession, AudioState, AudioStreamBuffering};
use cpal::traits::{DeviceTrait, HostTrait};

use super::{SERVER_TEST, assert_released};

pub(super) fn assert_duplex(app: &acacia_app::App, capture: &AudioInputSession) {
    let output = app
        .world
        .resource::<AudioState>()
        .output_format()
        .unwrap()
        .buffering;
    let input = capture.format().unwrap();
    for (value, playback) in [(output, true), (input.buffering, false)] {
        eprintln!("Acacia playback {playback}: {value:?}");
        assert_eq!(value.requested_frames, Some(256));
        assert_eq!(
            value.requested_latency_nanos,
            Some(if playback { 10_666_666 } else { 5_333_333 })
        );
        assert!(value.callback_frames.is_none());
        assert!(value.maximum_frames.unwrap() > 0);
        assert!(value.device_latency_nanos.is_some());
        assert_direction(value, playback);
    }
}

fn assert_direction(value: AudioStreamBuffering, playback: bool) {
    if playback {
        assert!(value.target_frames.unwrap() >= value.minimum_request_frames.unwrap());
        assert!(value.maximum_frames.unwrap() >= value.target_frames.unwrap());
        assert!(value.prebuffer_frames.unwrap() <= value.target_frames.unwrap());
        assert!(value.fragment_frames.is_none());
    } else {
        assert!(value.fragment_frames.unwrap() > 0);
        assert!(value.maximum_frames.unwrap() >= value.fragment_frames.unwrap());
        assert!(value.target_frames.is_none());
        assert!(value.prebuffer_frames.is_none());
        assert!(value.minimum_request_frames.is_none());
    }
}

fn negotiated<T: cpal::SizedSample>() {
    for channels in [1, 2] {
        for frames in [None, Some(64), Some(256)] {
            let host = cpal::host_from_id(cpal::HostId::PulseAudio).unwrap();
            let config = cpal::StreamConfig {
                channels,
                sample_rate: 48_000,
                buffer_size: frames.map_or(cpal::BufferSize::Default, cpal::BufferSize::Fixed),
            };
            let output = host
                .default_output_device()
                .unwrap()
                .build_output_stream::<T, _, _>(
                    config,
                    |pcm, _| pcm.fill(T::EQUILIBRIUM),
                    |_| {},
                    Some(Duration::from_secs(2)),
                )
                .unwrap();
            let input = host
                .default_input_device()
                .unwrap()
                .build_input_stream::<T, _, _>(
                    config,
                    |_, _| {},
                    |_| {},
                    Some(Duration::from_secs(2)),
                )
                .unwrap();
            for (stream, playback) in [(&output, true), (&input, false)] {
                let cpal::platform::StreamInner::PulseAudio(native) = stream.as_inner() else {
                    panic!("PulseAudio stream required")
                };
                let actual = native.buffering().unwrap();
                eprintln!(
                    "{channels} channels, {:?}, playback {playback}: {actual:?}",
                    T::FORMAT
                );
                assert_eq!(actual.sample_rate, 48_000);
                assert_eq!(actual.requested_frames, frames);
                assert_eq!(
                    actual.requested_latency,
                    frames.map(|frames| {
                        let periods = if playback { 2 } else { 1 };
                        Duration::from_nanos(u64::from(frames) * periods * 1_000_000_000 / 48_000)
                    })
                );
                assert!(actual.maximum_frames.unwrap() > 0);
                assert!(actual.device_latency.is_some());
                if playback {
                    assert!(
                        actual.target_frames.unwrap() >= actual.minimum_request_frames.unwrap()
                    );
                    assert!(actual.maximum_frames.unwrap() >= actual.target_frames.unwrap());
                    assert!(actual.prebuffer_frames.unwrap() <= actual.target_frames.unwrap());
                    assert!(actual.fragment_frames.is_none());
                } else {
                    assert!(actual.fragment_frames.unwrap() > 0);
                    assert!(actual.maximum_frames.unwrap() >= actual.fragment_frames.unwrap());
                    assert!(actual.target_frames.is_none());
                    assert!(actual.prebuffer_frames.is_none());
                    assert!(actual.minimum_request_frames.is_none());
                }
            }
            drop(output);
            drop(input);
            drop(host);
            assert_released();
        }
    }
}

#[test]
#[ignore = "requires the isolated PulseAudio fixture"]
fn negotiated_buffering_distinguishes_requests_and_server_values_in_frames() {
    let _test = SERVER_TEST
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    negotiated::<f32>();
    negotiated::<i16>();
}
