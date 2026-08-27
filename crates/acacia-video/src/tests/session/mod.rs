use super::*;
use acacia_core::AssetId;
use acacia_loader::Handle;

fn session() -> PlaybackSession {
    PlaybackSession::new(Handle::new(AssetId::new()), "clip.webm".into())
}

#[test]
fn stopped_playback_does_not_advance() {
    let mut session = session();
    assert!(session.advance(0.05, 0.3).is_empty());
    assert_eq!(session.position(), 0.0);
}

#[test]
fn speed_scales_playback_clock() {
    let mut session = session();
    session.play();
    session.set_speed(2.0);
    session.advance(0.1, 0.4);
    assert!((session.position() - 0.2).abs() < 1e-9);
}

#[test]
fn non_looping_playback_ends_and_clamps() {
    let mut session = session();
    session.play();
    assert_eq!(session.advance(0.5, 0.2), vec![VideoEventKind::Ended]);
    assert_eq!(session.state(), PlaybackState::Stopped);
    assert!((session.position() - 0.2).abs() < 1e-9);
}

#[test]
fn looping_playback_wraps_and_reports() {
    let mut session = session();
    session.play();
    session.set_looping(true);
    assert_eq!(session.advance(0.25, 0.2), vec![VideoEventKind::Looped]);
    assert!((session.position() - 0.05).abs() < 1e-9);
}

#[test]
fn seek_clamps_without_changing_transport() {
    let mut session = session();
    session.apply_seek(-5.0, 0.3);
    assert_eq!(session.position(), 0.0);
    session.apply_seek(0.15, 0.3);
    assert!((session.position() - 0.15).abs() < 1e-9);
    session.apply_seek(99.0, 0.3);
    assert!((session.position() - 0.3).abs() < 1e-9);
    assert_eq!(session.state(), PlaybackState::Stopped);
}

#[test]
fn non_finite_transport_inputs_do_not_poison_the_clock() {
    let mut session = session();
    session.play();
    session.set_speed(f32::NAN);
    session.advance(f64::INFINITY, 0.3);
    assert_eq!(session.position(), 0.0);
    session.apply_seek(f64::NAN, 0.3);
    assert_eq!(session.position(), 0.0);
    session.advance_synced(Some(f64::NAN), 0.1, 0.3);
    assert_eq!(session.position(), 0.0);
}

#[test]
fn synced_playback_follows_audio_master() {
    let mut session = session();
    session.play();
    session.advance_synced(Some(0.25), 10.0, 0.4);
    assert!((session.position() - 0.25).abs() < 1e-9);
}

#[test]
fn synced_loop_reports_crossed_boundary() {
    let mut session = session();
    session.play();
    session.set_looping(true);
    assert_eq!(
        session.advance_synced(Some(0.45), 0.0, 0.2),
        vec![VideoEventKind::Looped]
    );
    assert!((session.position() - 0.05).abs() < 1e-9);
    assert!(session.advance_synced(Some(0.46), 0.0, 0.2).is_empty());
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
    session.apply_seek(0.1, 0.3);
    assert!((session.position() - 0.1).abs() < 1e-9);
    // The rejected request must not overwrite the position on the next tick.
    assert!(session.seek_request.is_none());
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
    session.advance(0.1, 1.0);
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
    session.advance(0.1, 0.0);
    assert_eq!(session.progress(), 0.0);
}
