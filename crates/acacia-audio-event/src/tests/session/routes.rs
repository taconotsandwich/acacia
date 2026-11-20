use super::*;
use acacia_audio_device::session::Session;

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn configuration_changes_preserve_devices_and_consent_but_mark_capture_gaps() {
    let clock = DspClock::new(48_000);
    let session = &acacia_audio_device::session::Session::for_clock(&clock);
    let watch = session.watch();
    for epoch in 1..=5 {
        session.route_reconfigured();
        assert_eq!(session.device_epoch(), 0);
        assert_eq!(session.capture_epoch(), epoch);
        assert_eq!(session.state(), AudioSessionState::Active);
        watch.events.try_recv().unwrap();
        clock.advance(128);
    }
    assert_eq!(clock.current_samples(), 640);
    assert_eq!(session.inner.lock().unwrap().notices.len(), 1);
    session.route_changed(true);
    session.route_reconfigured();
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    assert_eq!(session.device_epoch(), 1);
    assert!(session.inner.lock().unwrap().route_requires_consent);
    let revision = session.begin_resume().unwrap().unwrap();
    session.route_reconfigured();
    session.complete_resume(revision, Ok(()));
    assert_eq!(session.state(), AudioSessionState::Active);
    session.interrupted(AudioSessionReason::Interruption);
    session.route_reconfigured();
    assert_eq!(session.state(), AudioSessionState::Interrupted);
    assert!(session.begin_resume().is_err());
    session.media_services_lost();
    session.route_reconfigured();
    assert_eq!(session.state(), AudioSessionState::Unavailable);
    assert_eq!(session.device_epoch(), 2);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn active_routes_invalidate_devices_and_wake_owners_even_when_notices_coalesce() {
    let clock = DspClock::new(48_000);
    let session = &acacia_audio_device::session::Session::for_clock(&clock);
    let watch = session.watch();
    clock.advance(128);
    for epoch in 1..=5 {
        session.route_changed(false);
        assert_eq!(session.state(), AudioSessionState::Active);
        assert_eq!(session.device_epoch(), epoch);
        assert_eq!(session.capture_epoch(), 0);
        assert_eq!(watch.events.len(), 1);
        watch.events.try_recv().unwrap();
        clock.advance(128);
    }
    assert_eq!(clock.current_samples(), 768);
    let inner = session.inner.lock().unwrap();
    assert_eq!(inner.notices.len(), 1);
    assert_eq!(inner.last_change.reason, AudioSessionReason::RouteChanged);
    assert_eq!(
        inner.last_change.recovery,
        AudioSessionRecovery::NotAttempted
    );
}

#[test]
fn losing_a_route_keeps_manual_pause_and_requires_consent_after_reconnection() {
    for manually_paused in [false, true] {
        let clock = DspClock::new(48_000);
        let session = &acacia_audio_device::session::Session::for_clock(&clock);
        clock.set_paused(manually_paused);
        session.route_changed(true);
        assert_eq!(session.state(), AudioSessionState::ResumeRequired);
        clock.advance(128);
        assert_eq!(clock.current_samples(), 0);
        session.route_changed(false);
        assert_eq!(session.state(), AudioSessionState::ResumeRequired);
        let revision = session.begin_resume().unwrap().unwrap();
        session.complete_resume(revision, Err("route activation denied".into()));
        assert!(session.inner.lock().unwrap().route_requires_consent);
        resume(session);
        assert_eq!(clock.is_paused(), manually_paused);
        assert!(!session.inner.lock().unwrap().route_requires_consent);
        assert_eq!(session.capture_epoch(), 1);
    }
}

#[test]
fn interruption_cannot_erase_consent_required_by_a_route_loss_in_either_order() {
    for route_first in [false, true] {
        let session = Session::default();
        if route_first {
            session.route_changed(true);
        }
        session.interrupted(AudioSessionReason::AppSuspended);
        if !route_first {
            session.route_changed(true);
        }
        session.route_changed(false);
        assert_eq!(session.state(), AudioSessionState::Interrupted);
        assert!(session.begin_resume().is_err());
        assert!(session.interruption_ended(true).is_none());
        assert_eq!(session.state(), AudioSessionState::ResumeRequired);
        assert_eq!(
            session.inner.lock().unwrap().last_change.reason,
            AudioSessionReason::AppSuspended
        );
        resume(&session);
        session.interrupted(AudioSessionReason::Interruption);
        let revision = session.interruption_ended(true).unwrap();
        session.complete_resume(revision, Ok(()));
        assert_eq!(session.state(), AudioSessionState::Active);
    }
    let session = Session::default();
    session.interrupted(AudioSessionReason::RouteUnavailable);
    session.interrupted(AudioSessionReason::Interruption);
    assert!(session.interruption_ended(true).is_none());
}

#[test]
fn route_loss_invalidates_activation_but_its_configuration_notifications_do_not() {
    let session = Session::default();
    session.interrupted(AudioSessionReason::Interruption);
    let stale = session.interruption_ended(true).unwrap();
    session.route_changed(true);
    session.complete_resume(stale, Ok(()));
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    let retry = session.begin_resume().unwrap().unwrap();
    session.route_changed(false);
    session.complete_resume(retry, Ok(()));
    assert_eq!(session.state(), AudioSessionState::Active);
    assert_eq!(
        session.inner.lock().unwrap().last_change.reason,
        AudioSessionReason::RouteUnavailable
    );
}

#[test]
fn route_notifications_do_not_override_media_service_ownership_or_reset_consent() {
    let session = Session::default();
    session.media_services_lost();
    for unavailable in [false, true] {
        session.route_changed(unavailable);
        assert_eq!(session.state(), AudioSessionState::Unavailable);
        assert_eq!(
            session.inner.lock().unwrap().last_change.reason,
            AudioSessionReason::MediaServicesLost
        );
        assert!(session.begin_resume().is_err());
    }
    session.media_services_reset();
    session.route_changed(false);
    session.route_changed(true);
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    assert_eq!(
        session.inner.lock().unwrap().last_change.reason,
        AudioSessionReason::MediaServicesReset
    );
    let revision = session.begin_resume().unwrap().unwrap();
    session.route_changed(false);
    session.complete_resume(revision, Ok(()));
    assert_eq!(session.state(), AudioSessionState::Active);
}

#[cfg(feature = "ffi")]
#[test]
fn route_changes_keep_their_cause_when_delivered_through_the_c_abi() {
    use crate::ffi::notices::acacia_audio_poll_notices;
    use acacia_scripting_core::FfiAudioNotice;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut app = app();
    let clock = app.world.resource::<AudioClock>().0.clone();
    acacia_audio_device::session::Session::for_clock(&clock).route_changed(false);
    acacia_audio_device::session::Session::for_clock(&clock).route_changed(true);
    app.update();
    app.update();
    let mut notices = [FfiAudioNotice {
        kind: 0,
        instance: 0,
        index: 0,
        bar: 0,
        beat: 0.0,
        dsp_sample: 0,
        sample_rate: 0,
        position: 0.0,
        input_session: 0,
    }; 2];
    let count = enter_world(&mut app.world, |_| {
        // SAFETY: `notices` holds 2 writable notices.
        unsafe { acacia_audio_poll_notices(notices.as_mut_ptr(), 2) }
    })
    .expect("no world is bound");
    assert_eq!(count, 2);
    assert_eq!(
        notices.map(|notice| (notice.kind, notice.index, notice.bar, notice.instance)),
        [(11, 0, 11, 0), (11, 2, 4, 0)]
    );
}
