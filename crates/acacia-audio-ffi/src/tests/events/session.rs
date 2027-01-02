use crate::device::output::acacia_audio_get_session_error;
use crate::device::output::acacia_audio_get_session_state;
use crate::device::output::acacia_audio_resume_session;
use crate::events::notices::drain_audio_engine_events;
use acacia_audio_clock::AudioClock;
use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_event::AudioPlugin;
use acacia_audio_mixer::config::AudioMixerSettings;

#[path = "session/routes.rs"]
mod routes;

fn app() -> acacia_app::App {
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

#[test]
fn session_queries_and_ordered_notices_cross_the_c_abi() {
    use acacia_events::EventId;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut app = app();
    let clock = app.world.resource::<AudioClock>().dsp().clone();
    let mut message = [0; 64];
    enter_world(&mut app.world, |scope| {
        assert_eq!(acacia_audio_get_session_state(), 0);
        assert_eq!(acacia_audio_resume_session(), StatusCode::Ok);
        acacia_audio_io::session::Session::for_clock(&clock)
            .interrupted(acacia_audio_io::AudioSessionReason::Interruption);
        assert_eq!(acacia_audio_get_session_state(), 1);
        assert_ne!(acacia_audio_resume_session(), StatusCode::Ok);
        scope.with_mut(|world| assert!(!AudioState::of(&world.resource::<Audio>()).paused()));
        assert!(
            acacia_audio_io::session::Session::for_clock(&clock)
                .interruption_ended(false)
                .is_none()
        );
        let revision = acacia_audio_io::session::Session::for_clock(&clock)
            .begin_resume()
            .unwrap()
            .unwrap();
        acacia_audio_io::session::Session::for_clock(&clock).complete_resume(revision, Err("session denied".into()));
        // SAFETY: `message` is writable for the 64 bytes passed with it.
        let count = unsafe { acacia_audio_get_session_error(message.as_mut_ptr(), 64) };
        assert_eq!(&message[..count as usize], b"session denied");
        assert_eq!(acacia_audio_get_session_state(), 2);
        acacia_audio_io::session::Session::for_clock(&clock).media_services_lost();
        assert_eq!(acacia_audio_get_session_state(), 4);
        acacia_audio_io::session::Session::for_clock(&clock).media_services_reset();
        assert_eq!(acacia_audio_get_session_state(), 2);
    })
    .expect("no world is bound");
    app.update();
    app.update();
    let (notices, _) = enter_world(&mut app.world, |_| drain_audio_engine_events()).expect("no world is bound");
    assert_eq!(notices.len(), 6);
    assert!(
        notices
            .iter()
            .all(|n| n.event_id == EventId::AUDIO_SESSION_STATE_CHANGED.0)
    );
    assert_eq!(
        notices
            .iter()
            .map(|n| (11u32, n.u32_0, n.u32_1, n.u32_2))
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
