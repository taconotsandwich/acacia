use super::super::{AudioNotice, audio_device_watch, audio_input_watch};
use acacia_app::App;
use acacia_audio_clock::DspClock;
use acacia_audio_io::input::session::SessionState;
use acacia_audio_io::{
    AudioDeviceInfo, AudioDeviceKind, AudioDevices, AudioInput, AudioInputMonitorOptions,
    AudioInputSession,
};
use acacia_audio_mixer::input::ring::{CaptureReader, CaptureWriter, capture_ring};
use acacia_audio_mixer::input::types::AudioInputFormat;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use acacia_ecs::Phase;
use std::sync::Arc;

fn clock(sample_rate: u32) -> Arc<DspClock> {
    Arc::new(DspClock::new(sample_rate))
}
fn ring(
    capacity_frames: usize,
    channels: usize,
    clock: &Arc<DspClock>,
) -> (CaptureWriter, CaptureReader) {
    capture_ring(
        capacity_frames,
        channels,
        clock.sample_rate(),
        Arc::clone(clock),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
}
fn format(
    device_sample_rate: u32,
    device_channels: u16,
    sample_rate: u32,
    channels: u16,
) -> AudioInputFormat {
    AudioInputFormat {
        buffering: Default::default(),
        device_id: "test:mic".into(),
        device_name: "Test Microphone".into(),
        device_sample_rate,
        device_channels,
        capture_sample_rate: device_sample_rate,
        capture_channels: device_channels,
        sample_rate,
        channels,
    }
}
fn watched(input: AudioInput) -> App {
    let mut app = App::new();
    app.add_event::<AudioNotice>();
    app.add_resource(input);
    app.add_system(Phase::EarlyUpdate, audio_input_watch);
    app
}
fn attach(input: &mut AudioInput) -> (CaptureWriter, AudioInputSession) {
    let (writer, reader) = ring(16, 1, &clock(48_000));
    let session = AudioInputSession::new(
        SessionState::from_capture(None, reader, format(48_000, 1, 48_000, 1)).unwrap(),
        Arc::clone(&input.retired),
    );
    input.track(&session);
    (writer, session)
}
fn entry(id: &str, kind: AudioDeviceKind, is_default: bool) -> AudioDeviceInfo {
    AudioDeviceInfo {
        backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
        id: id.to_owned(),
        name: id.to_uppercase(),
        kind,
        is_default,
        channels: Some(2),
        sample_rate: Some(48_000),
    }
}

#[test]
fn independent_sessions_keep_reads_positions_and_lost_notices_separate() {
    let mut input = AudioInput::new();
    let (mut left_writer, mut left) = attach(&mut input);
    let (mut right_writer, mut right) = attach(&mut input);
    assert_ne!(left.id(), right.id());
    left_writer.write(&[0.25, 0.5]);
    right_writer.write(&[-0.25]);
    let mut frame = [0.0];
    assert_eq!(left.read(&mut frame).unwrap().frames, 1);
    assert_eq!(frame, [0.25]);
    assert_eq!(left.position().consumed, 1);
    assert_eq!(right.position().consumed, 0);
    assert_eq!(right.read(&mut frame).unwrap().frames, 1);
    assert_eq!(frame, [-0.25]);

    left_writer.shared().report_lost("left removed".into());
    let mut app = watched(input);
    app.update();
    app.world.swap_events();
    let notices: Vec<_> = app
        .world
        .read_events::<AudioNotice>()
        .unwrap()
        .iter()
        .cloned()
        .collect();
    assert_eq!(
        notices,
        [AudioNotice::InputDeviceLost { session: left.id() }]
    );
    assert!(!left.is_capturing());
    assert!(right.is_capturing());
    assert_eq!(right.error(), None);
    app.update();
    app.world.swap_events();
    assert_eq!(
        app.world
            .read_events::<AudioNotice>()
            .unwrap()
            .iter()
            .count(),
        0
    );
}

#[test]
fn a_dropped_monitor_session_keeps_retired_pcm_off_the_audio_thread() {
    use crate::{AudioState, MixerEngine};
    use acacia_audio_mixer::config::AudioConfig;
    let mut input = AudioInput::new();
    let (mut writer, mut session) = attach(&mut input);
    let (sender, receiver) = crossbeam_channel::bounded(4);
    let config = AudioConfig {
        mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
        ..Default::default()
    };
    let mut audio = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    session
        .monitor(&mut audio, &AudioInputMonitorOptions::default())
        .unwrap();
    engine.apply_command(receiver.recv().unwrap()).unwrap();
    writer.write(&[0.5; 8]);
    drop(session);
    assert_eq!(input.retired.lock().unwrap().len(), 1);
    let mut output = [0.0; 1024];
    let operations = measure_memory_operations(|| engine.render(&mut output, 1024, 1, 48_000));
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    engine.drain_reclaims();
    let mut app = watched(input);
    app.update();
    assert!(
        app.world
            .resource::<AudioInput>()
            .retired
            .lock()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_watch_system_sends_one_notice_per_change() {
    let mut app = App::new();
    app.add_event::<AudioNotice>();
    let devices = AudioDevices::new();
    let cache = Arc::clone(devices.cache());
    app.add_resource(devices);
    app.add_system(Phase::EarlyUpdate, audio_device_watch);

    // A frame's events sit in the back buffer until the next frame swaps
    // them in; swap here to read what the frame just sent.
    let notices = |app: &mut App| {
        app.world.swap_events();
        app.world.read_events::<AudioNotice>().map_or(0, |events| {
            events
                .iter()
                .filter(|notice| matches!(notice, AudioNotice::DeviceListChanged(_)))
                .count()
        })
    };

    app.update();
    assert_eq!(notices(&mut app), 0);

    cache.store(vec![entry("mic", AudioDeviceKind::Input, true)]);
    app.update();
    assert_eq!(notices(&mut app), 1);

    // Nothing changed: no second notice.
    app.update();
    assert_eq!(notices(&mut app), 0);

    // Two changes inside one frame are one notice.
    cache.store(Vec::new());
    cache.store(vec![entry("mic", AudioDeviceKind::Input, false)]);
    app.update();
    assert_eq!(notices(&mut app), 1);

    // No resource: the system stays quiet.
    let mut bare = App::new();
    bare.add_event::<AudioNotice>();
    bare.add_system(Phase::EarlyUpdate, audio_device_watch);
    bare.update();
    assert_eq!(notices(&mut bare), 0);
}
