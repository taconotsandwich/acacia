use super::*;
use acacia_audio_mixer::clock::DspClock;
use acacia_audio_mixer::clock::dsp_clock::DspClockInternal;
use acacia_audio_mixer::session::AudioSessionState;

#[path = "session/media_services.rs"]
mod media_services;
#[path = "session/notices.rs"]
mod notices;
#[path = "session/routes.rs"]
mod routes;

fn resume(session: &Session) {
    let revision = session.begin_resume().unwrap().unwrap();
    session.complete_resume(revision, Ok(()));
}

#[test]
fn browser_activation_requires_clock_progress_and_preserves_manual_pause() {
    let clock = DspClock::new(48_000);
    let session = &crate::session::Session::for_clock(&clock);
    session.attach_web_output(1);
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    session.begin_resume().unwrap();
    session.observe_web_output(1, false, None);
    assert_eq!(session.state(), AudioSessionState::Resuming);
    clock.set_paused(true);
    session.observe_web_output(1, true, None);
    assert_eq!(session.state(), AudioSessionState::Active);
    assert!(clock.is_paused());
    clock.set_paused(false);
    clock.advance(128);
    session.observe_web_output(1, false, None);
    clock.advance(128);
    assert_eq!(clock.current_samples(), 128);
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
}

#[test]
fn replaced_browser_output_cannot_change_or_release_the_current_session() {
    let session = Session::default();
    session.attach_web_output(1);
    session.attach_web_output(2);
    session.observe_web_output(1, true, None);
    session.detach_web_output(1);
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    session.observe_web_output(2, false, Some("output failed".into()));
    assert_eq!(
        session.inner.lock().unwrap().error.as_deref(),
        Some("output failed")
    );
    session.begin_resume().unwrap();
    session.observe_web_output(1, false, Some("old output".into()));
    assert_eq!(session.state(), AudioSessionState::Resuming);
    assert!(session.inner.lock().unwrap().error.is_none());
    session.observe_web_output(2, true, None);
    session.detach_web_output(2);
    session.observe_web_output(2, false, Some("late callback".into()));
    assert_eq!(session.state(), AudioSessionState::Active);
    assert!(session.inner.lock().unwrap().web_output.is_none());
}

#[test]
fn android_focus_suspends_the_clock_and_preserves_manual_pause_on_gain() {
    let clock = DspClock::new(48_000);
    clock.advance(64);
    crate::session::Session::for_clock(&clock).android_focus_changed(1);
    assert!(clock.is_paused());
    clock.advance(64);
    assert_eq!(clock.current_samples(), 64);
    assert!(
        crate::session::Session::for_clock(&clock)
            .begin_resume()
            .is_err()
    );
    clock.set_paused(true);
    crate::session::Session::for_clock(&clock).android_focus_changed(0);
    assert_eq!(
        crate::session::Session::for_clock(&clock).state(),
        AudioSessionState::Active
    );
    assert!(clock.is_paused());
    clock.set_paused(false);
    clock.advance(64);
    assert_eq!(clock.current_samples(), 128);
    crate::session::Session::for_clock(&clock).android_focus_changed(2);
    assert!(clock.is_paused());
    let revision = crate::session::Session::for_clock(&clock)
        .begin_resume()
        .unwrap()
        .unwrap();
    crate::session::Session::for_clock(&clock).android_focus_changed(0);
    crate::session::Session::for_clock(&clock)
        .complete_resume(revision, Err("stale JNI failure".into()));
    assert_eq!(
        crate::session::Session::for_clock(&clock).state(),
        AudioSessionState::Active
    );
    assert!(
        crate::session::Session::for_clock(&clock)
            .inner
            .lock()
            .unwrap()
            .error
            .is_none()
    );
}

#[test]
fn android_denied_focus_keeps_a_retryable_error_and_notices_are_ordered() {
    let session = Session::default();
    for code in [3, 4, 4, 3, 1, 0, 0, 100] {
        session.android_focus_changed(code);
        if code == 4 {
            assert_eq!(
                session.inner.lock().unwrap().error.as_deref(),
                Some("Android denied audio focus")
            );
        }
    }
    let inner = session.inner.lock().unwrap();
    assert!(inner.error.is_none());
    assert_eq!(
        inner
            .notices
            .iter()
            .map(|change| change.state)
            .collect::<Vec<_>>(),
        [
            AudioSessionState::Resuming,
            AudioSessionState::ResumeRequired,
            AudioSessionState::Resuming,
            AudioSessionState::Interrupted,
            AudioSessionState::Active,
        ]
    );
}

#[test]
fn automatic_resume_does_not_request_application_consent() {
    let session = Session::default();
    session.interrupted(crate::AudioSessionReason::Interruption);
    let revision = session.interruption_ended(true).unwrap();
    assert_eq!(session.state(), AudioSessionState::Resuming);
    assert!(session.interruption_ended(false).is_none());
    assert_eq!(session.state(), AudioSessionState::Resuming);
    session.complete_resume(revision, Ok(()));
    let states: Vec<_> = session
        .inner
        .lock()
        .unwrap()
        .notices
        .drain(..)
        .map(|change| change.state)
        .collect();
    assert_eq!(
        states,
        [
            AudioSessionState::Interrupted,
            AudioSessionState::Resuming,
            AudioSessionState::Active
        ]
    );
}

#[test]
fn interruption_suspends_both_clocks_without_overwriting_manual_pause() {
    for paused_before in [false, true] {
        for paused_after in [false, true] {
            let clock = DspClock::new(48_000);
            let render = clock.render_clock();
            clock.set_paused(paused_before);
            crate::session::Session::for_clock(&clock)
                .interrupted(crate::AudioSessionReason::Interruption);
            clock.set_paused(paused_after);
            assert!(clock.is_paused());
            assert!(render.is_paused());
            clock.advance(128);
            render.advance(128);
            assert_eq!(clock.current_samples(), 0);
            assert_eq!(render.current_samples(), 0);
            assert!(
                crate::session::Session::for_clock(&clock)
                    .begin_resume()
                    .is_err()
            );
            assert!(
                crate::session::Session::for_clock(&clock)
                    .interruption_ended(false)
                    .is_none()
            );
            assert!(
                clock.is_paused(),
                "OS consent does not itself activate the session"
            );
            resume(&crate::session::Session::for_clock(&clock));
            assert_eq!(clock.is_paused(), paused_after);
            assert_eq!(render.is_paused(), paused_after);
            clock.advance(128);
            assert_eq!(clock.current_samples(), if paused_after { 0 } else { 128 });
        }
    }
}

#[test]
fn an_old_resume_cannot_override_a_new_interruption_or_its_resume() {
    let session = Session::default();
    session.interrupted(crate::AudioSessionReason::Interruption);
    assert!(session.interruption_ended(false).is_none());
    let first = session.begin_resume().unwrap().unwrap();
    session.interrupted(crate::AudioSessionReason::Interruption);
    session.complete_resume(first, Ok(()));
    assert_eq!(session.state(), AudioSessionState::Interrupted);
    assert!(session.interruption_ended(false).is_none());
    let second = session.begin_resume().unwrap().unwrap();
    session.complete_resume(first, Err("stale failure".into()));
    assert_eq!(session.state(), AudioSessionState::Resuming);
    assert!(session.inner.lock().unwrap().error.is_none());
    session.complete_resume(second, Ok(()));
    assert_eq!(session.state(), AudioSessionState::Active);
    assert!(session.begin_resume().unwrap().is_none());
}

#[test]
fn failed_activation_preserves_suspension_and_allows_an_explicit_retry() {
    let session = Session::default();
    session.interrupted(crate::AudioSessionReason::Interruption);
    session.interrupted(crate::AudioSessionReason::Interruption);
    assert!(session.interruption_ended(false).is_none());
    let revision = session.begin_resume().unwrap().unwrap();
    assert!(
        session.begin_resume().unwrap().is_none(),
        "duplicate resume is coalesced"
    );
    session.complete_resume(revision, Err("microphone still owned by call".into()));
    assert_eq!(session.state(), AudioSessionState::ResumeRequired);
    assert!(session.suspended());
    assert_eq!(
        session.inner.lock().unwrap().error.as_deref(),
        Some("microphone still owned by call")
    );
    assert!(session.interruption_ended(false).is_none());
    assert!(
        session.inner.lock().unwrap().error.is_some(),
        "duplicate end must not erase activation failure"
    );
    resume(&session);
    assert!(session.inner.lock().unwrap().error.is_none());
    let states: Vec<_> = session
        .inner
        .lock()
        .unwrap()
        .notices
        .drain(..)
        .map(|change| change.state)
        .collect();
    assert_eq!(
        states,
        [
            AudioSessionState::Interrupted,
            AudioSessionState::ResumeRequired,
            AudioSessionState::Resuming,
            AudioSessionState::ResumeRequired,
            AudioSessionState::Resuming,
            AudioSessionState::Active,
        ]
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn stream_wakes_coalesce_but_fast_interruptions_keep_capture_discontinuous() {
    let session = Session::default();
    let watch = session.watch();
    let other = session.watch();
    session.interrupted(crate::AudioSessionReason::Interruption);
    session.interrupted(crate::AudioSessionReason::Interruption);
    assert!(session.interruption_ended(false).is_none());
    resume(&session);
    assert_eq!(session.capture_epoch(), 1);
    assert_eq!(watch.events.len(), 1);
    assert_eq!(other.events.len(), 1);
    watch.events.try_recv().unwrap();
    drop(other);
    session.interrupted(crate::AudioSessionReason::Interruption);
    assert_eq!(session.capture_epoch(), 1);
    assert!(session.interruption_ended(false).is_none());
    resume(&session);
    assert_eq!(session.capture_epoch(), 2);
    assert_eq!(watch.events.len(), 1);
    assert_eq!(session.inner.lock().unwrap().listeners.len(), 1);
}
