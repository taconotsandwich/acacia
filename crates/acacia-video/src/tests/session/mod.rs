use super::*;
use acacia_core::AssetId;
use acacia_loader::Handle;

fn session() -> PlaybackSession {
    PlaybackSession::new(Handle::new(AssetId::new()), "clip.webm".into())
}

#[test]
fn a_new_session_is_stopped_at_the_start() {
    let session = session();
    assert_eq!(session.state(), PlaybackState::Stopped);
    assert_eq!(session.position(), 0.0);
    assert_eq!(session.src(), "clip.webm");
    assert_eq!(session.clock_source(), ClockSource::AudioMaster);
}

#[test]
fn a_stopped_session_does_not_advance() {
    let mut session = session();
    assert!(session.step_clock(None, 0.05, 0.3).is_empty());
    assert_eq!(session.position(), 0.0);
}

#[test]
fn reaching_the_end_stops_the_transport() {
    let mut session = session();
    session.play();
    assert_eq!(
        session.step_clock(None, 0.5, 0.2),
        vec![VideoEventKind::Ended]
    );
    assert_eq!(session.state(), PlaybackState::Stopped);
    assert!((session.position() - 0.2).abs() < 1e-9);
}

#[test]
fn wrapping_a_looping_clip_leaves_the_transport_running() {
    let mut session = session();
    session.play();
    session.set_looping(true);
    assert_eq!(
        session.step_clock(None, 0.25, 0.2),
        vec![VideoEventKind::Looped]
    );
    assert_eq!(session.state(), PlaybackState::Playing);
    assert!((session.position() - 0.05).abs() < 1e-9);
}

#[test]
fn the_session_speed_reaches_the_clock() {
    let mut session = session();
    session.play();
    session.set_speed(2.0);
    session.step_clock(None, 0.1, 0.4);
    assert!((session.position() - 0.2).abs() < 1e-9);
}

#[test]
fn a_negative_speed_is_refused_rather_than_run_backwards() {
    let mut session = session();
    session.set_speed(-2.0);
    assert_eq!(session.speed(), 0.0);
    session.set_speed(f32::NAN);
    assert_eq!(session.speed(), 0.0);
}

#[test]
fn an_audio_master_drives_the_session_clock() {
    let mut session = session();
    session.play();
    session.step_clock(Some(0.25), 10.0, 0.4);
    assert!((session.position() - 0.25).abs() < 1e-9);
}

#[test]
fn a_manual_clock_holds_the_position_against_engine_time() {
    let mut session = session();
    session.set_clock_source(ClockSource::Manual);
    session.play();
    assert!(session.step_clock(None, 0.5, 0.2).is_empty());
    assert_eq!(session.position(), 0.0);
    assert_eq!(session.state(), PlaybackState::Playing);
}

#[test]
fn a_seek_is_held_until_a_tick_can_clamp_it() {
    let mut session = session();
    session.seek(0.2);
    assert_eq!(
        session.position(),
        0.0,
        "a handle that has not loaded knows no duration to clamp against"
    );
    assert_eq!(session.readiness(), Readiness::Loading);
}

#[test]
fn a_non_finite_seek_is_not_a_request() {
    let mut session = session();
    session.seek(f64::NAN);
    assert!(session.seek_request.is_none());
    session.apply_seek(0.1, 0.3);
    assert!((session.position() - 0.1).abs() < 1e-9);
}

#[test]
fn applying_a_seek_asks_the_decoder_to_seek_rather_than_poll() {
    let mut session = session();
    assert!(!session.stream_seek);
    session.apply_seek(0.1, 0.3);
    assert!(session.stream_seek);
}

#[test]
fn pausing_a_stopped_session_leaves_it_stopped() {
    let mut session = session();
    session.pause();
    assert_eq!(session.state(), PlaybackState::Stopped);
    session.play();
    session.pause();
    assert_eq!(session.state(), PlaybackState::Paused);
}

#[test]
fn stopping_rewinds_to_the_start() {
    let mut session = session();
    session.play();
    session.step_clock(None, 0.1, 1.0);
    assert!(session.position() > 0.0);
    session.stop();
    assert_eq!(session.state(), PlaybackState::Stopped);
    assert_eq!(session.position(), 0.0);
}

#[test]
fn a_session_without_a_decoder_presents_nothing() {
    let session = session();
    assert!(session.presented().is_none());
    assert!(session.selection().is_none());
}

#[test]
fn progress_is_zero_while_the_clip_has_no_duration() {
    let mut session = session();
    session.play();
    session.step_clock(None, 0.1, 0.0);
    assert_eq!(session.progress(), 0.0);
    assert_eq!(session.duration(), 0.0);
}

#[test]
fn a_failure_outlives_the_event_that_reported_it() {
    let mut session = session();
    assert_eq!(session.last_error(), None);

    // No mixer in a test: the tick is a routing slot under the `audio` feature
    // and nothing at all without it.
    #[cfg(feature = "audio")]
    let update = session.fail(PlaybackError::source("boom"), None);
    #[cfg(not(feature = "audio"))]
    let update = session.fail(PlaybackError::source("boom"), ());
    assert_eq!(update.readiness, Readiness::Failed);
    // An event is drained once, so a game polling the surface each frame would
    // never see this one. Asking the session still answers.
    drop(update);

    assert_eq!(session.last_error(), Some(&PlaybackError::source("boom")));
    assert_eq!(session.state(), PlaybackState::Stopped);
}
