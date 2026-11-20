use super::*;
use acacia_audio_device::session::Session;

#[test]
fn retained_notices_describe_each_activation_attempt_after_current_error_is_cleared() {
    let session = Session::default();
    session.media_services_lost();
    session.media_services_reset();
    let revision = session.begin_resume().unwrap().unwrap();
    session.complete_resume(revision, Err("session activation denied".into()));
    resume(&session);
    let inner = session.inner.lock().unwrap();
    assert!(inner.error.is_none());
    assert_eq!(
        inner.notices.iter().copied().collect::<Vec<_>>(),
        [
            AudioSessionChange {
                state: AudioSessionState::Unavailable,
                reason: AudioSessionReason::MediaServicesLost,
                recovery: AudioSessionRecovery::NotAttempted
            },
            AudioSessionChange {
                state: AudioSessionState::ResumeRequired,
                reason: AudioSessionReason::MediaServicesReset,
                recovery: AudioSessionRecovery::NotAttempted
            },
            AudioSessionChange {
                state: AudioSessionState::Resuming,
                reason: AudioSessionReason::MediaServicesReset,
                recovery: AudioSessionRecovery::Pending
            },
            AudioSessionChange {
                state: AudioSessionState::ResumeRequired,
                reason: AudioSessionReason::MediaServicesReset,
                recovery: AudioSessionRecovery::Failed
            },
            AudioSessionChange {
                state: AudioSessionState::Resuming,
                reason: AudioSessionReason::MediaServicesReset,
                recovery: AudioSessionRecovery::Pending
            },
            AudioSessionChange {
                state: AudioSessionState::Active,
                reason: AudioSessionReason::MediaServicesReset,
                recovery: AudioSessionRecovery::Succeeded
            },
        ]
    );
}

#[test]
fn route_disconnection_requires_consent_even_if_apple_suggests_automatic_resume() {
    let session = Session::default();
    session.interrupted(AudioSessionReason::RouteUnavailable);
    assert!(session.interruption_ended(true).is_none());
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    resume(&session);
    let inner = session.inner.lock().unwrap();
    assert!(
        inner
            .notices
            .iter()
            .all(|change| change.reason == AudioSessionReason::RouteUnavailable)
    );
    assert_eq!(
        inner.notices.back().unwrap().recovery,
        AudioSessionRecovery::Succeeded
    );
}

#[test]
fn microphone_and_application_interruptions_keep_their_reasons_through_recovery() {
    for reason in [
        AudioSessionReason::MicrophoneMuted,
        AudioSessionReason::AppSuspended,
    ] {
        let session = Session::default();
        session.interrupted(reason);
        let revision = session.interruption_ended(true).unwrap();
        session.complete_resume(revision, Ok(()));
        let inner = session.inner.lock().unwrap();
        assert!(inner.notices.iter().all(|change| change.reason == reason));
        assert_eq!(
            inner.notices.back().unwrap().recovery,
            AudioSessionRecovery::Succeeded
        );
    }
}
