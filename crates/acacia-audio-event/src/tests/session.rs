use acacia_audio_clock::AudioClock;
use acacia_audio_clock::AudioSessionState;
use acacia_audio_io::session::Session;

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
        acacia_audio_io::session::Session::for_clock(&clock)
            .interrupted(acacia_audio_io::AudioSessionReason::Interruption);
        let revision = acacia_audio_io::session::Session::for_clock(&clock)
            .interruption_ended(true)
            .unwrap();
        acacia_audio_io::session::Session::for_clock(&clock).complete_resume(revision, Ok(()));
    }
    let retained = acacia_audio_clock::clock::scheduling::MAX_PENDING_NOTICES;
    assert_eq!(
        acacia_audio_io::session::Session::for_clock(&clock)
            .inner
            .lock()
            .unwrap()
            .notices
            .len(),
        retained
    );
    assert_eq!(
        acacia_audio_io::session::Session::for_clock(&clock)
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
                source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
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
    acacia_audio_io::session::Session::for_clock(&clock)
        .interrupted(acacia_audio_io::AudioSessionReason::Interruption);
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
        acacia_audio_io::session::Session::for_clock(&clock)
            .interruption_ended(false)
            .is_none()
    );
    resume(&acacia_audio_io::session::Session::for_clock(&clock));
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
