#[cfg(feature = "ffi")]
use crate::ffi::notices::acacia_audio_poll_notices;
use acacia_audio_device::AudioClock;
#[cfg(feature = "ffi")]
use acacia_audio_device::ffi::output::acacia_audio_get_session_error;
#[cfg(feature = "ffi")]
use acacia_audio_device::ffi::output::acacia_audio_get_session_state;
#[cfg(feature = "ffi")]
use acacia_audio_device::ffi::output::acacia_audio_resume_session;
use acacia_audio_device::session::Session;
use acacia_audio_mixer::session::AudioSessionState;

#[cfg(feature = "ffi")]
#[path = "session/routes.rs"]
mod routes;
use crate::AudioPlugin;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::config::AudioConfig;

fn resume(session: &Session) {
    let revision = session.begin_resume().unwrap().unwrap();
    session.complete_resume(revision, Ok(()));
}

#[test]
fn background_notices_are_bounded_and_overflow_is_reported() {
    let mut app = app();
    let clock = app.world.resource::<AudioClock>().0.clone();
    for _ in 0..3000 {
        acacia_audio_device::session::Session::for_clock(&clock)
            .interrupted(acacia_audio_device::AudioSessionReason::Interruption);
        let revision = acacia_audio_device::session::Session::for_clock(&clock)
            .interruption_ended(true)
            .unwrap();
        acacia_audio_device::session::Session::for_clock(&clock).complete_resume(revision, Ok(()));
    }
    let retained = acacia_audio_mixer::clock::scheduling::MAX_PENDING_NOTICES;
    assert_eq!(
        acacia_audio_device::session::Session::for_clock(&clock)
            .inner
            .lock()
            .unwrap()
            .notices
            .len(),
        retained
    );
    assert_eq!(
        acacia_audio_device::session::Session::for_clock(&clock)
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

fn app() -> acacia_app::App {
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

#[test]
fn manual_render_continues_through_a_physical_output_interruption() {
    let mut control = app();
    let mut interrupted = app();
    for app in [&mut control, &mut interrupted] {
        app.world
            .resource::<AudioState>()
            .try_send(acacia_audio_mixer::command::AudioCommand::PlayVoice {
                voice_id: acacia_audio_core::VoiceId(1),
                source: acacia_audio_mixer::voice::source::VoiceSource::Buffer,
                clip_data: (0..4800).map(|frame| (frame % 83) as f32 / 100.0).collect(),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: acacia_audio_mixer::command::VoiceStart::default(),
            })
            .unwrap();
    }
    assert_eq!(
        control.world.resource::<AudioState>().render(100).unwrap(),
        interrupted
            .world
            .resource::<AudioState>()
            .render(100)
            .unwrap(),
    );
    let clock = interrupted.world.resource::<AudioClock>().0.clone();
    acacia_audio_device::session::Session::for_clock(&clock)
        .interrupted(acacia_audio_device::AudioSessionReason::Interruption);
    let rendered = interrupted
        .world
        .resource::<AudioState>()
        .render(200)
        .unwrap();
    assert_eq!(
        rendered,
        control.world.resource::<AudioState>().render(200).unwrap()
    );
    assert_eq!(clock.current_samples(), 300);
    assert!(
        acacia_audio_device::session::Session::for_clock(&clock)
            .interruption_ended(false)
            .is_none()
    );
    resume(&acacia_audio_device::session::Session::for_clock(&clock));
    assert_eq!(
        control.world.resource::<AudioState>().render(100).unwrap(),
        interrupted
            .world
            .resource::<AudioState>()
            .render(100)
            .unwrap(),
    );
    assert_eq!(clock.current_samples(), 400);
}

#[cfg(feature = "ffi")]
#[test]
fn session_queries_and_ordered_notices_cross_the_c_abi() {
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiAudioNotice, StatusCode};
    let mut app = app();
    let clock = app.world.resource::<AudioClock>().0.clone();
    let mut message = [0; 64];
    enter_world(&mut app.world, |scope| {
        assert_eq!(acacia_audio_get_session_state(), 0);
        assert_eq!(acacia_audio_resume_session(), StatusCode::Ok);
        acacia_audio_device::session::Session::for_clock(&clock)
            .interrupted(acacia_audio_device::AudioSessionReason::Interruption);
        assert_eq!(acacia_audio_get_session_state(), 1);
        assert_ne!(acacia_audio_resume_session(), StatusCode::Ok);
        scope.with_mut(|world| assert!(!world.resource::<AudioState>().paused()));
        assert!(
            acacia_audio_device::session::Session::for_clock(&clock)
                .interruption_ended(false)
                .is_none()
        );
        let revision = acacia_audio_device::session::Session::for_clock(&clock)
            .begin_resume()
            .unwrap()
            .unwrap();
        acacia_audio_device::session::Session::for_clock(&clock)
            .complete_resume(revision, Err("session denied".into()));
        // SAFETY: `message` is writable for the 64 bytes passed with it.
        let count = unsafe { acacia_audio_get_session_error(message.as_mut_ptr(), 64) };
        assert_eq!(&message[..count as usize], b"session denied");
        assert_eq!(acacia_audio_get_session_state(), 2);
        acacia_audio_device::session::Session::for_clock(&clock).media_services_lost();
        assert_eq!(acacia_audio_get_session_state(), 4);
        acacia_audio_device::session::Session::for_clock(&clock).media_services_reset();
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
