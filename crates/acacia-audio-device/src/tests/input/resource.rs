use super::*;
use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_core::AudioError;

use crate::notices::audio_input_watch;
use crate::notices::{AudioInputDeviceLost, AudioInputPermissionChanged};
use acacia_audio_clock::AudioClock;
use acacia_audio_io::{AudioInput, AudioInputSession};
use acacia_audio_mixer::input::AudioInputOptionsInternal as _;
use acacia_audio_mixer::{
    input::types::AudioInputDiagnostics, input::types::AudioInputOptions, input::types::AudioInputPosition,
};

fn lost_notices(app: &mut App) -> usize {
    // A frame's events sit in the back buffer until the next frame swaps
    // them in; swap here to read what the frame just sent.
    app.world.swap_events();
    app.world
        .read_events::<AudioInputDeviceLost>()
        .map_or(0, |events| events.len())
}

#[test]
fn an_idle_input_reads_nothing() {
    let mut input = idle_session();
    let mut out = [1.0; 4];

    assert!(!input.is_capturing());
    assert_eq!(input.format(), None);
    assert_eq!(input.available_frames(), 0);
    assert_eq!(input.read(&mut out).unwrap().frames, 0);
    assert_eq!(out, [1.0; 4]);
    assert_eq!(input.position(), AudioInputPosition::default());
    assert_eq!(input.diagnostics(), AudioInputDiagnostics::default());
    assert_eq!(input.error(), None);
    input.stop();
    assert!(!acacia_audio_io::engine::lock_input_session(&input).take_lost());
}

#[test]
fn options_are_checked_before_the_host_is_touched() {
    let clock = AudioClock::from_dsp(clock(48_000));
    let mut input = AudioInput::default();
    let cases = [
        (
            AudioInputOptions {
                latency_ms: 0,
                ..AudioInputOptions::default()
            },
            "latency_ms",
        ),
        (
            AudioInputOptions {
                channels: 65,
                ..AudioInputOptions::default()
            },
            "channels",
        ),
        (
            AudioInputOptions {
                sample_rate: Some(0),
                ..AudioInputOptions::default()
            },
            "sample_rate",
        ),
        (
            AudioInputOptions {
                device: Some(String::new()),
                ..AudioInputOptions::default()
            },
            "device",
        ),
    ];
    for (options, expected) in cases {
        match input.open(&options, &clock, &acacia_audio_core::AudioMemory::default()) {
            Err(AudioError::InvalidParameter { name, .. }) => assert_eq!(name, expected),
            other => panic!("{expected}: expected an invalid parameter, got {other:?}"),
        }
        assert!(input.sessions.is_empty());
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_unknown_device_is_a_device_error() {
    let clock = AudioClock::from_dsp(clock(48_000));
    let mut input = AudioInput::default();
    let options = AudioInputOptions {
        device: Some("acacia-test:no-such-device".to_string()),
        ..AudioInputOptions::default()
    };

    assert!(matches!(
        input.open(&options, &clock, &acacia_audio_core::AudioMemory::default()),
        Err(AudioError::Device(_))
    ));
    assert!(input.sessions.is_empty());
}

#[test]
fn reads_pass_straight_through_a_matching_capture() {
    let clock = clock(48_000);
    let (mut writer, reader) = ring(16, 1, &clock);
    let mut input = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    assert!(input.is_capturing());
    assert_eq!(input.format().unwrap().channels, 1);

    clock.advance(96);
    writer.write(&[0.1, 0.2, 0.3]);
    assert_eq!(input.available_frames(), 3);
    assert_eq!(
        input.position(),
        AudioInputPosition {
            captured: 3,
            consumed: 0,
            dsp_sample: 96,
        }
    );

    let mut out = [0.0; 2];
    assert_eq!(input.read(&mut out).unwrap().frames, 2);
    assert_eq!(out, [0.1, 0.2]);
    assert_eq!(input.position().consumed, 2);
    assert_eq!(input.diagnostics(), AudioInputDiagnostics::default());

    input.stop();
    assert!(!input.is_capturing());
    assert_eq!(input.format(), None);
    assert_eq!(input.read(&mut out).unwrap().frames, 0);
}

#[test]
fn a_capture_converts_to_the_delivered_format() {
    let clock = clock(48_000);
    let (mut writer, reader) = ring(8_192, 2, &clock);
    let mut input = AudioInputSession::with_capture(reader, format(44_100, 2, 48_000, 1)).unwrap();
    assert_eq!(input.format().unwrap().device_channels, 2);
    assert_eq!(input.format().unwrap().channels, 1);

    writer.write(&sine(4_410, 440.0, 44_100, 2));
    let mut out = vec![0.0; 8_192];
    let frames = input.read(&mut out).unwrap().frames;
    let expected = acacia_audio_core::resample::available_output_frames(
        4_410 - acacia_audio_core::resample::MAX_FILTER_LOOKAHEAD,
        0.0,
        44_100.0,
        48_000,
    );
    assert_eq!(frames, expected);
    let peak = out[..frames].iter().fold(0.0f32, |peak, v| peak.max(v.abs()));
    assert!((0.9..1.01).contains(&peak), "peak {peak}");
}

#[test]
fn the_read_that_finds_the_device_gone_closes_the_capture() {
    let clock = clock(48_000);
    let (writer, reader) = ring(16, 1, &clock);
    let mut input = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    writer.shared().report_lost("unplugged".to_string());

    let mut out = [0.0; 4];
    match input.read(&mut out) {
        Err(AudioError::DeviceLost(message)) => assert_eq!(message, "unplugged"),
        other => panic!("expected a lost device, got {other:?}"),
    }
    assert!(!input.is_capturing());
    assert_eq!(input.error().as_deref(), Some("unplugged"));
    assert_eq!(input.read(&mut out).unwrap().frames, 0);

    // The notice still goes out once, from the frame after the read.
    let mut app = watched_session(&input);
    app.update();
    assert_eq!(lost_notices(&mut app), 1);
    app.update();
    assert_eq!(lost_notices(&mut app), 0);
}

#[test]
fn the_watch_system_reports_a_lost_device_once() {
    let clock = clock(48_000);
    let (writer, reader) = ring(16, 1, &clock);
    let input = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut app = watched_session(&input);

    app.update();
    assert_eq!(lost_notices(&mut app), 0);
    assert!(input.is_capturing());

    writer.shared().report_lost("unplugged".to_string());
    app.update();
    assert_eq!(lost_notices(&mut app), 1);
    assert!(!input.is_capturing());
    assert_eq!(input.error().as_deref(), Some("unplugged"));

    app.update();
    assert_eq!(lost_notices(&mut app), 0);

    // An app without the resource sends nothing.
    let mut bare = App::new();
    bare.add_event::<AudioInputDeviceLost>();
    bare.add_event::<AudioInputPermissionChanged>();
    bare.add_system(Phase::EarlyUpdate, audio_input_watch);
    bare.update();
    assert_eq!(lost_notices(&mut bare), 0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "opens the default microphone"]
fn captures_from_the_default_device() {
    let clock = AudioClock::from_dsp(clock(48_000));
    let mut input = AudioInput::default();
    let mut input = match input.open(
        &AudioInputOptions::default(),
        &clock,
        &acacia_audio_core::AudioMemory::default(),
    ) {
        Ok(session) => session,
        Err(error) => {
            eprintln!("no capture device: {error}");
            return;
        }
    };
    let format = input.format().unwrap().clone();
    assert_eq!(format.sample_rate, 48_000);
    assert_eq!(format.channels, 1);

    acacia_audio_io::workloads::wait::wait_until("capture did not deliver frames", None, || {
        (input.available_frames() != 0).then_some(())
    });
    let mut out = vec![0.0; 48_000];
    let frames = input.read(&mut out).unwrap().frames;
    assert!(
        frames > 0,
        "no frames after capture became readable from {}",
        format.device_name
    );
    assert!(input.position().captured >= frames as u64);
    input.stop();
    assert!(!input.is_capturing());
}

#[test]
fn input_latency_preserves_frame_counts_and_rejects_platform_overflow() {
    let mut options = AudioInputOptions::default();
    assert_eq!(options.capacity_frames(48_000).unwrap(), 24_000);
    assert_eq!(options.capacity_frames(44_100).unwrap(), 22_050);
    options.latency_ms = 1;
    assert_eq!(options.capacity_frames(48_000).unwrap(), 48);
    assert_eq!(options.capacity_frames(1).unwrap(), 1);
    options.latency_ms = u32::MAX;
    #[cfg(target_pointer_width = "64")]
    assert_eq!(options.capacity_frames(48_000).unwrap(), 206_158_430_160);
    #[cfg(target_pointer_width = "32")]
    assert!(matches!(
        options.capacity_frames(48_000),
        Err(AudioError::InvalidParameter { name: "latency_ms", .. })
    ));
}
