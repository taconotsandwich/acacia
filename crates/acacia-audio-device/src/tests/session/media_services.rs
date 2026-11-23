use super::*;
use crate::session::Session;
use acacia_audio_mixer::clock::DspClock;

#[test]
fn media_loss_invalidates_devices_and_reset_requires_explicit_resume() {
    let clock = DspClock::new(48_000);
    clock.advance(64);
    let session = &crate::session::Session::for_clock(&clock);
    session.interrupted(crate::AudioSessionReason::Interruption);
    let stale = session.interruption_ended(true).unwrap();
    session.media_services_lost();
    session.media_services_lost();
    session.interrupted(crate::AudioSessionReason::Interruption);
    session.complete_resume(stale, Ok(()));
    assert_eq!(session.state(), AudioSessionState::Unavailable);
    assert_eq!(session.device_epoch(), 1);
    assert!(session.begin_resume().is_err());
    assert!(session.interruption_ended(true).is_none());
    clock.advance(64);
    assert_eq!(clock.current_samples(), 64);
    session.media_services_reset();
    session.media_services_reset();
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    assert_eq!(session.device_epoch(), 1);
    assert!(session.interruption_ended(true).is_none());
    let revision = session.begin_resume().unwrap().unwrap();
    session.complete_resume(revision, Err("activation rejected".into()));
    session.media_services_reset();
    assert_eq!(
        clock.session_error().as_deref(),
        Some("activation rejected")
    );
    clock.set_paused(true);
    resume(session);
    assert_eq!(session.state(), AudioSessionState::Active);
    assert!(clock.is_paused());
    assert_eq!(clock.current_samples(), 64);
    clock.set_paused(false);
    clock.advance(64);
    assert_eq!(clock.current_samples(), 128);
    assert_eq!(
        session
            .inner
            .lock()
            .unwrap()
            .notices
            .iter()
            .map(|change| change.state)
            .collect::<Vec<_>>(),
        [
            AudioSessionState::Interrupted,
            AudioSessionState::Resuming,
            AudioSessionState::Unavailable,
            AudioSessionState::ResumeRequired,
            AudioSessionState::Resuming,
            AudioSessionState::ResumeRequired,
            AudioSessionState::Resuming,
            AudioSessionState::Active
        ]
    );
}

#[test]
fn reset_without_loss_retires_devices_and_late_activation_cannot_override_another_loss() {
    let session = Session::default();
    session.media_services_reset();
    assert_eq!(session.device_epoch(), 1);
    let stale = session.begin_resume().unwrap().unwrap();
    session.media_services_lost();
    session.complete_resume(stale, Ok(()));
    assert_eq!(session.state(), AudioSessionState::Unavailable);
    assert_eq!(session.device_epoch(), 2);
    session.media_services_reset();
    resume(&session);
    session.media_services_reset();
    assert_eq!(session.device_epoch(), 3);
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
}

#[test]
fn interruption_during_reset_activation_cannot_resume_without_new_consent() {
    let session = Session::default();
    session.media_services_reset();
    let stale = session.begin_resume().unwrap().unwrap();
    session.interrupted(crate::AudioSessionReason::Interruption);
    session.complete_resume(stale, Ok(()));
    assert!(session.interruption_ended(true).is_none());
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    resume(&session);
    session.interrupted(crate::AudioSessionReason::Interruption);
    let revision = session.interruption_ended(true).unwrap();
    session.complete_resume(revision, Ok(()));
    assert_eq!(session.state(), AudioSessionState::Active);
}

#[test]
fn interruption_while_reset_awaits_consent_still_refuses_activation_until_it_ends() {
    let session = Session::default();
    session.media_services_reset();
    session.interrupted(crate::AudioSessionReason::Interruption);
    assert_eq!(session.state(), AudioSessionState::Interrupted);
    assert!(session.begin_resume().is_err());
    assert!(session.interruption_ended(true).is_none());
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
}

#[test]
fn another_reset_during_activation_cancels_the_pending_resume() {
    let session = Session::default();
    session.media_services_reset();
    let stale = session.begin_resume().unwrap().unwrap();
    session.media_services_reset();
    session.complete_resume(stale, Ok(()));
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    assert_eq!(session.device_epoch(), 2);
    resume(&session);
    assert_eq!(session.state(), AudioSessionState::Active);
}

#[test]
fn apple_device_error_before_media_notification_keeps_a_resumable_session() {
    for media_first in [false, true] {
        let session = Session::default();
        if media_first {
            session.media_services_lost();
        }
        session.device_unavailable("input device stopped".into());
        if !media_first {
            assert_eq!(session.state(), AudioSessionState::ResumeRequired);
            session.media_services_lost();
        }
        assert_eq!(session.state(), AudioSessionState::Unavailable);
        assert!(session.begin_resume().is_err());
        session.media_services_reset();
        resume(&session);
        assert_eq!(session.state(), AudioSessionState::Active);
    }
}
