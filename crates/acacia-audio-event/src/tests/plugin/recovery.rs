use super::*;
use std::sync::mpsc::sync_channel;

fn output() -> RecoveredOutput {
    RecoveredOutput {
        format: acacia_audio_io::AudioOutputFormat {
            buffering: Default::default(),
            backend: acacia_audio_mixer::backend::AudioBackend::CoreAudio,
            device_id: "test:restored".into(),
            device_name: "Restored".into(),
            sample_rate: 44_100,
            channels: 6,
        },
        device: None,
    }
}

#[test]
fn recovery_is_nonblocking_deduplicated_and_backs_off_until_a_device_returns() {
    let mut recovery = Recovery::default();
    let now = Instant::now();
    let (reply, response) = sync_channel(1);
    assert!(matches!(
        recovery.poll(now, true, || Ok(response)),
        Some(RecoveryEvent::Lost)
    ));
    for _ in 0..100 {
        assert!(recovery.poll(now, true, || panic!("duplicate request")).is_none());
    }
    reply.send(Err(OutputError::Platform("disconnected".into()))).unwrap();
    assert!(
        matches!(recovery.poll(now, true, || panic!()), Some(RecoveryEvent::Failed(error)) if error == "disconnected")
    );
    for delay in [0, 1, 100, 249] {
        assert!(
            recovery
                .poll(now + Duration::from_millis(delay), true, || panic!("retry too early"))
                .is_none()
        );
    }
    let (reply, response) = sync_channel(1);
    assert!(
        recovery
            .poll(now + Duration::from_millis(250), true, || Ok(response))
            .is_none()
    );
    reply.send(Ok(output())).unwrap();
    assert!(matches!(
        recovery.poll(now + Duration::from_millis(251), false, || panic!()),
        Some(RecoveryEvent::Restored(_))
    ));
    assert_eq!(recovery.failures, 0);
    assert!(
        recovery
            .poll(now, false, || panic!("healthy output reopened"))
            .is_none()
    );
}

#[test]
fn backoff_is_bounded_and_a_manual_switch_discards_stale_automatic_results() {
    let mut recovery = Recovery::default();
    let mut now = Instant::now();
    for _ in 0..20 {
        assert!(matches!(
            recovery.poll(now, true, || Err(OutputError::OwnerStopped {
                operation: "owner unavailable",
            })),
            Some(RecoveryEvent::Failed(_))
        ));
        let next = recovery.next_attempt.unwrap();
        assert!((Duration::from_millis(250)..=Duration::from_secs(5)).contains(&(next - now)));
        assert!(
            recovery
                .poll(next - Duration::from_nanos(1), true, || panic!())
                .is_none()
        );
        now = next;
    }
    let (reply, response) = sync_channel(1);
    recovery.poll(now, true, || Ok(response));
    recovery.reset();
    assert!(reply.send(Ok(output())).is_err());
    assert!(recovery.poll(now, false, || panic!()).is_none());
    let (reply, response) = sync_channel(1);
    recovery.poll(now, true, || Ok(response));
    drop(reply);
    assert!(matches!(
        recovery.poll(now, true, || panic!()),
        Some(RecoveryEvent::Failed(_))
    ));
}

#[test]
fn recovery_events_update_hardware_format_without_replacing_the_mixer_or_spamming_failures() {
    let mut app = crate::plugin::output::tests::offline_app();
    let mix = acacia_audio_device::AudioState::of(&app.world.resource::<acacia_audio_device::Audio>()).mix_format();
    let clock = acacia_audio_device::AudioState::of(&app.world.resource::<acacia_audio_device::Audio>()).clock_handle();
    apply_event(&mut app.world, RecoveryEvent::Lost);
    apply_event(&mut app.world, RecoveryEvent::Failed("no device".into()));
    apply_event(&mut app.world, RecoveryEvent::Failed("no device".into()));
    apply_event(&mut app.world, RecoveryEvent::Restored(output()));
    app.world.swap_events();
    let notices = app.world.read_events::<acacia_audio_device::AudioNotice>().unwrap();
    assert_eq!(
        notices
            .iter()
            .filter(|notice| **notice == acacia_audio_device::AudioNotice::OutputDeviceFailed)
            .count(),
        2
    );
    assert_eq!(
        notices
            .iter()
            .filter(|notice| **notice == acacia_audio_device::AudioNotice::OutputDeviceChanged)
            .count(),
        1
    );
    let state_audio = app.world.resource::<acacia_audio_device::Audio>();
    let state = acacia_audio_device::AudioState::of(&state_audio);
    assert_eq!(state.output_format().unwrap().sample_rate, 44_100);
    assert_eq!(state.mix_format(), mix);
    assert!(std::sync::Arc::ptr_eq(&state.clock_handle(), &clock));
    assert_eq!(state.output_error(), None);
}
