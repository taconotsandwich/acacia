use super::*;
use acacia_core::AssetId;

fn playback() -> VideoPlayback {
    VideoPlayback::new(Handle::new(AssetId::new()), "clip.webm".into())
}

#[test]
fn stopped_playback_does_not_advance() {
    let mut playback = playback();
    assert!(playback.advance(0.05, 0.3).is_empty());
    assert_eq!(playback.clock, 0.0);
}

#[test]
fn speed_scales_playback_clock() {
    let mut playback = playback();
    playback.state = PlaybackState::Playing;
    playback.speed = 2.0;
    playback.advance(0.1, 0.4);
    assert!((playback.clock - 0.2).abs() < 1e-9);
}

#[test]
fn non_looping_playback_ends_and_clamps() {
    let mut playback = playback();
    playback.state = PlaybackState::Playing;
    assert_eq!(playback.advance(0.5, 0.2), vec![VideoEventKind::Ended]);
    assert_eq!(playback.state, PlaybackState::Stopped);
    assert!((playback.clock - 0.2).abs() < 1e-9);
}

#[test]
fn looping_playback_wraps_and_reports() {
    let mut playback = playback();
    playback.state = PlaybackState::Playing;
    playback.looping = true;
    assert_eq!(playback.advance(0.25, 0.2), vec![VideoEventKind::Looped]);
    assert!((playback.clock - 0.05).abs() < 1e-9);
}

#[test]
fn seek_clamps_without_changing_transport() {
    let mut playback = playback();
    playback.seek(-5.0, 0.3);
    assert_eq!(playback.clock, 0.0);
    playback.seek(0.15, 0.3);
    assert!((playback.clock - 0.15).abs() < 1e-9);
    playback.seek(99.0, 0.3);
    assert!((playback.clock - 0.3).abs() < 1e-9);
    assert_eq!(playback.state, PlaybackState::Stopped);
}

#[test]
fn non_finite_transport_inputs_do_not_poison_the_clock() {
    let mut playback = playback();
    playback.state = PlaybackState::Playing;
    playback.speed = f32::NAN;
    playback.advance(f64::INFINITY, 0.3);
    assert_eq!(playback.clock, 0.0);
    playback.seek(f64::NAN, 0.3);
    assert_eq!(playback.clock, 0.0);
    playback.advance_synced(Some(f64::NAN), 0.1, 0.3);
    assert_eq!(playback.clock, 0.0);
}

#[test]
fn synced_playback_follows_audio_master() {
    let mut playback = playback();
    playback.state = PlaybackState::Playing;
    playback.advance_synced(Some(0.25), 10.0, 0.4);
    assert!((playback.clock - 0.25).abs() < 1e-9);
}

#[test]
fn synced_loop_reports_crossed_boundary() {
    let mut playback = playback();
    playback.state = PlaybackState::Playing;
    playback.looping = true;
    assert_eq!(
        playback.advance_synced(Some(0.45), 0.0, 0.2),
        vec![VideoEventKind::Looped]
    );
    assert!((playback.clock - 0.05).abs() < 1e-9);
    assert!(playback.advance_synced(Some(0.46), 0.0, 0.2).is_empty());
}

#[test]
fn an_authored_identity_ignores_where_the_element_sits() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::authored(entity, "intro"),
        VideoSurfaceId::authored(entity, "intro"),
    );
    assert_ne!(
        VideoSurfaceId::authored(entity, "intro"),
        VideoSurfaceId::authored(entity, "outro"),
    );
    assert!(VideoSurfaceId::authored(entity, "intro").is_stable());
}

#[test]
fn a_positional_identity_moves_with_the_index() {
    let entity = Entity::new(1, 0);
    assert_eq!(
        VideoSurfaceId::positional(entity, 3),
        VideoSurfaceId::positional(entity, 3),
    );
    assert_ne!(
        VideoSurfaceId::positional(entity, 3),
        VideoSurfaceId::positional(entity, 4),
    );
    assert!(!VideoSurfaceId::positional(entity, 3).is_stable());
}

#[test]
fn the_two_identity_kinds_never_collide() {
    let entity = Entity::new(1, 0);
    assert_ne!(
        VideoSurfaceId::authored(entity, "7"),
        VideoSurfaceId::positional(entity, 7),
    );
}

#[test]
fn surfaces_on_different_canvases_stay_distinct() {
    assert_ne!(
        VideoSurfaceId::authored(Entity::new(1, 0), "intro"),
        VideoSurfaceId::authored(Entity::new(2, 0), "intro"),
    );
    assert_eq!(
        VideoSurfaceId::authored(Entity::new(2, 0), "intro").entity(),
        Entity::new(2, 0),
    );
}
