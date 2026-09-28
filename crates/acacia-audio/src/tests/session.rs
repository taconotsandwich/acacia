use super::*;

#[path = "session/media_services.rs"]
mod media_services;

#[path = "session/notices.rs"]
mod notices;
#[path = "session/routes.rs"]
mod routes;
use crate::{AudioConfig, AudioNoOutputSink, AudioPlugin, DspClock};

fn resume(session: &Session) {
    let revision = session.begin_resume().unwrap().unwrap();
    session.complete_resume(revision, Ok(()));
}

#[test]
fn browser_activation_requires_clock_progress_and_preserves_manual_pause() {
    let clock = DspClock::new(48_000);
    let session = &clock.session;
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
    clock.session.android_focus_changed(1);
    assert!(clock.is_paused());
    clock.advance(64);
    assert_eq!(clock.current_samples(), 64);
    assert!(clock.session.begin_resume().is_err());
    clock.set_paused(true);
    clock.session.android_focus_changed(0);
    assert_eq!(clock.session.state(), AudioSessionState::Active);
    assert!(clock.is_paused());
    clock.set_paused(false);
    clock.advance(64);
    assert_eq!(clock.current_samples(), 128);
    clock.session.android_focus_changed(2);
    assert!(clock.is_paused());
    let revision = clock.session.begin_resume().unwrap().unwrap();
    clock.session.android_focus_changed(0);
    clock
        .session
        .complete_resume(revision, Err("stale JNI failure".into()));
    assert_eq!(clock.session.state(), AudioSessionState::Active);
    assert!(clock.session.inner.lock().unwrap().error.is_none());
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
fn background_notices_are_bounded_and_overflow_is_reported() {
    let mut app = app();
    let clock = app.world.resource::<AudioClock>().0.clone();
    for _ in 0..3000 {
        clock
            .session
            .interrupted(crate::AudioSessionReason::Interruption);
        let revision = clock.session.interruption_ended(true).unwrap();
        clock.session.complete_resume(revision, Ok(()));
    }
    let retained = crate::event::notices::MAX_PENDING_NOTICES;
    assert_eq!(clock.session.inner.lock().unwrap().notices.len(), retained);
    assert_eq!(
        clock
            .session
            .inner
            .lock()
            .unwrap()
            .notices
            .back()
            .map(|change| change.state),
        Some(AudioSessionState::Active)
    );
    app.update();
    assert_eq!(
        app.world.resource::<crate::AudioEvents>().dropped_notices(),
        (9000 - retained) as u64
    );
}

#[test]
fn interruption_suspends_both_clocks_without_overwriting_manual_pause() {
    for paused_before in [false, true] {
        for paused_after in [false, true] {
            let clock = DspClock::new(48_000);
            let render = clock.render_clock();
            clock.set_paused(paused_before);
            clock
                .session
                .interrupted(crate::AudioSessionReason::Interruption);
            clock.set_paused(paused_after);
            assert!(clock.is_paused());
            assert!(render.is_paused());
            clock.advance(128);
            render.advance(128);
            assert_eq!(clock.current_samples(), 0);
            assert_eq!(render.current_samples(), 0);
            assert!(clock.session.begin_resume().is_err());
            assert!(clock.session.interruption_ended(false).is_none());
            assert!(
                clock.is_paused(),
                "OS consent does not itself activate the session"
            );
            resume(&clock.session);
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

fn app() -> acacia_app::App {
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

#[test]
fn interrupted_render_keeps_pcm_and_voice_position_for_the_next_active_block() {
    let mut control = app();
    let mut interrupted = app();
    for app in [&mut control, &mut interrupted] {
        app.world
            .resource::<AudioState>()
            .try_send(crate::AudioCommand::PlayVoice {
                voice_id: crate::VoiceId(1),
                source: crate::VoiceSource::Buffer,
                clip_data: (0..4800).map(|frame| (frame % 83) as f32 / 100.0).collect(),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: crate::VoiceStart::default(),
            })
            .unwrap();
    }
    assert_eq!(
        control
            .world
            .resource_mut::<AudioNoOutputSink>()
            .render(100),
        interrupted
            .world
            .resource_mut::<AudioNoOutputSink>()
            .render(100),
    );
    let clock = interrupted.world.resource::<AudioClock>().0.clone();
    clock
        .session
        .interrupted(crate::AudioSessionReason::Interruption);
    let silence = interrupted
        .world
        .resource_mut::<AudioNoOutputSink>()
        .render(200);
    assert!(silence.iter().all(|sample| *sample == 0.0));
    assert_eq!(clock.current_samples(), 100);
    assert!(clock.session.interruption_ended(false).is_none());
    resume(&clock.session);
    assert_eq!(
        control
            .world
            .resource_mut::<AudioNoOutputSink>()
            .render(100),
        interrupted
            .world
            .resource_mut::<AudioNoOutputSink>()
            .render(100),
    );
    assert_eq!(clock.current_samples(), 200);
}

#[cfg(feature = "ffi")]
#[test]
fn session_queries_and_ordered_notices_cross_the_c_abi() {
    use crate::ffi::*;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiAudioNotice, StatusCode};
    let mut app = app();
    let clock = app.world.resource::<AudioClock>().0.clone();
    let mut message = [0; 64];
    enter_world(&mut app.world, |scope| {
        assert_eq!(acacia_audio_get_session_state(), 0);
        assert_eq!(acacia_audio_resume_session(), StatusCode::Ok);
        clock
            .session
            .interrupted(crate::AudioSessionReason::Interruption);
        assert_eq!(acacia_audio_get_session_state(), 1);
        assert_ne!(acacia_audio_resume_session(), StatusCode::Ok);
        scope.with_mut(|world| assert!(!world.resource::<AudioState>().paused()));
        assert!(clock.session.interruption_ended(false).is_none());
        let revision = clock.session.begin_resume().unwrap().unwrap();
        clock
            .session
            .complete_resume(revision, Err("session denied".into()));
        // SAFETY: `message` is writable for the 64 bytes passed with it.
        let count = unsafe { acacia_audio_get_session_error(message.as_mut_ptr(), 64) };
        assert_eq!(&message[..count as usize], b"session denied");
        assert_eq!(acacia_audio_get_session_state(), 2);
        clock.session.media_services_lost();
        assert_eq!(acacia_audio_get_session_state(), 4);
        clock.session.media_services_reset();
        assert_eq!(acacia_audio_get_session_state(), 2);
    })
    .expect("no world is bound");
    app.update();
    app.update();
    let mut notices = [FfiAudioNotice {
        kind: 0,
        input_session: 0,
        instance: 0,
        index: 0,
        bar: 0,
        beat: 0.0,
        dsp_sample: 0,
        sample_rate: 0,
        position: 0.0,
    }; 8];
    let count = enter_world(&mut app.world, |_| {
        // SAFETY: `notices` holds 8 writable notices.
        unsafe { acacia_audio_poll_notices(notices.as_mut_ptr(), 8) }
    })
    .expect("no world is bound");
    assert_eq!(count, 6);
    assert_eq!(
        notices[..count as usize]
            .iter()
            .map(|n| (n.kind, n.index, n.bar, n.instance))
            .collect::<Vec<_>>(),
        [
            (11, 1, 1, 0),
            (11, 2, 1, 0),
            (11, 3, 1, 1),
            (11, 2, 1, 3),
            (11, 4, 5, 0),
            (11, 2, 6, 0)
        ]
    );
    assert_eq!(acacia_audio_get_session_state(), -1);
    assert_eq!(
        // SAFETY: `message` is writable for the 64 bytes passed with it.
        unsafe { acacia_audio_get_session_error(message.as_mut_ptr(), 64) },
        -1
    );
    assert_eq!(acacia_audio_resume_session(), StatusCode::InternalError);
}
