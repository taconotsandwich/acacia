use super::*;
use crate::test_allocation::measure_memory_operations;
use acacia_audio_device::ffi::input::acacia_audio_input_close_all;
use acacia_audio_device::ffi::input::acacia_audio_input_is_capturing;
use acacia_audio_device::ffi::input::acacia_audio_input_release;

fn attach(input: &mut AudioInput) -> (CaptureWriter, AudioInputSession) {
    let (writer, reader) = ring(16, 1, &clock(48_000));
    let session = AudioInputSession::new(
        SessionState::from_capture(None, reader, format(48_000, 1, 48_000, 1)).unwrap(),
        Arc::clone(&input.retired),
    );
    input.track(&session);
    (writer, session)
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
fn failed_open_preserves_live_sessions_and_dropping_an_owner_closes_only_its_capture() {
    let mut input = AudioInput::new();
    let (mut writer, session) = attach(&mut input);
    let (_, other) = attach(&mut input);
    let weak = Arc::downgrade(&session.state);
    assert!(
        input
            .open(
                &AudioInputOptions {
                    channels: 65,
                    ..Default::default()
                },
                &AudioClock(clock(48_000)),
                &acacia_audio_core::AudioMemory::default()
            )
            .is_err()
    );
    assert!(session.is_capturing());
    drop(session);
    assert!(weak.upgrade().is_none());
    let operations = measure_memory_operations(|| writer.write(&[0.5; 4]));
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(other.is_capturing());
    drop(input);
    assert!(!other.is_capturing());
}

#[cfg(feature = "ffi")]
#[test]
fn releasing_a_managed_session_rejects_stale_ids_without_touching_another_capture() {
    use crate::ffi::*;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut input = AudioInput::new();
    let (_, first) = attach(&mut input);
    let (_, second) = attach(&mut input);
    let first = input.retain_managed(first);
    let second = input.retain_managed(second);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(input);
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_input_release(first.0), StatusCode::Ok);
        assert_eq!(
            acacia_audio_input_release(first.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_input_is_capturing(first.0), FFI_ERROR_BOOL);
        assert_eq!(acacia_audio_input_is_capturing(second.0), 1);
        assert_eq!(acacia_audio_input_close_all(), StatusCode::Ok);
        assert_eq!(acacia_audio_input_is_capturing(second.0), 0);
        assert_eq!(acacia_audio_input_release(second.0), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn a_dropped_monitor_session_keeps_retired_pcm_off_the_audio_thread() {
    use crate::{AudioConfig, AudioState, MixerEngine};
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

use crate::*;
use acacia_audio_device::input::session::SessionState;
