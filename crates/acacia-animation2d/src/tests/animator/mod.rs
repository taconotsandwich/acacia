use super::*;
use crate::clip::PlaybackDirection;
use acacia_core::AssetId;

fn make_animation(
    frames: usize,
    frame_duration: f32,
    repeat_count: u32,
    direction: PlaybackDirection,
) -> SpriteAnimationClip {
    let mut frame_offsets = Vec::with_capacity(frames + 1);
    frame_offsets.push(0.0);
    for frame in 1..=frames {
        frame_offsets.push(frame_duration * frame as f32);
    }
    SpriteAnimationClip {
        frames: (0..frames)
            .map(|_| Handle::<Sprite>::new(AssetId::new()))
            .collect(),
        frame_offsets,
        repeat_count,
        direction,
    }
}

fn forward_animation(frames: usize, frame_duration: f32, repeat_count: u32) -> SpriteAnimationClip {
    make_animation(
        frames,
        frame_duration,
        repeat_count,
        PlaybackDirection::Forward,
    )
}

fn loaded_handle(anim: SpriteAnimationClip) -> Handle<SpriteAnimationClip> {
    let h = Handle::<SpriteAnimationClip>::new(AssetId::new());
    assert!(h.set_loading());
    assert!(h.set_loaded(anim));
    h
}

#[test]
fn component_name_matches_2d_public_api() {
    assert_eq!(Animator2D::name(), "Animator2D");
}

#[test]
fn new_player_is_paused_and_at_time_zero() {
    let h = loaded_handle(forward_animation(2, 0.1, 0));
    let p = Animator2D::new(h);
    assert!(!p.is_playing());
    assert_eq!(p.time(), 0.0);
    assert_eq!(p.speed(), 1.0);
    assert_eq!(p.current_frame(), Some(0));
}

#[test]
fn play_resets_time_and_starts() {
    let h = loaded_handle(forward_animation(2, 0.1, 0));
    let mut p = Animator2D::new(h.clone());
    p.seek(0.5);
    p.pause();
    assert!(!p.is_playing());
    p.play(h);
    assert_eq!(p.time(), 0.0);
    assert!(p.is_playing());
}

#[test]
fn current_frame_advances_with_time() {
    let h = loaded_handle(forward_animation(4, 0.25, 0));
    let mut p = Animator2D::new(h);
    p.seek(0.0);
    assert_eq!(p.current_frame(), Some(0));
    p.seek(0.30);
    assert_eq!(p.current_frame(), Some(1));
    p.seek(0.55);
    assert_eq!(p.current_frame(), Some(2));
    p.seek(0.80);
    assert_eq!(p.current_frame(), Some(3));
}

#[test]
fn indefinite_forward_wraps_after_one_traversal() {
    let h = loaded_handle(forward_animation(4, 0.25, 0));
    let mut p = Animator2D::new(h);
    p.seek(1.05);
    assert_eq!(p.current_frame(), Some(0));
}

#[test]
fn reverse_direction_starts_at_the_last_frame() {
    let h = loaded_handle(make_animation(4, 0.25, 0, PlaybackDirection::Reverse));
    let mut p = Animator2D::new(h);
    assert_eq!(p.current_frame(), Some(3));
    p.seek(0.30);
    assert_eq!(p.current_frame(), Some(2));
}

#[test]
fn ping_pong_skips_the_turning_endpoint() {
    let h = loaded_handle(make_animation(4, 0.25, 0, PlaybackDirection::PingPong));
    let mut p = Animator2D::new(h);
    p.seek(1.0);
    assert_eq!(p.current_frame(), Some(2));
    p.seek(1.30);
    assert_eq!(p.current_frame(), Some(1));
    p.seek(1.50);
    assert_eq!(p.current_frame(), Some(0));
    p.seek(1.80);
    assert_eq!(p.current_frame(), Some(1));
    p.seek(2.0);
    assert_eq!(p.current_frame(), Some(2));
}

#[test]
fn ping_pong_reverse_starts_reverse_then_alternates_forward() {
    let h = loaded_handle(make_animation(
        4,
        0.25,
        0,
        PlaybackDirection::PingPongReverse,
    ));
    let mut p = Animator2D::new(h);
    assert_eq!(p.current_frame(), Some(3));
    p.seek(0.80);
    assert_eq!(p.current_frame(), Some(0));
    p.seek(1.0);
    assert_eq!(p.current_frame(), Some(1));
    p.seek(1.50);
    assert_eq!(p.current_frame(), Some(3));
    p.seek(1.80);
    assert_eq!(p.current_frame(), Some(2));
}

#[test]
fn finite_repeat_count_clamps_to_authored_terminal_endpoint() {
    let mut one = Animator2D::new(loaded_handle(make_animation(
        4,
        0.25,
        1,
        PlaybackDirection::PingPong,
    )));
    one.seek(8.0);
    assert_eq!(one.current_frame(), Some(3));

    let mut two = Animator2D::new(loaded_handle(make_animation(
        4,
        0.25,
        2,
        PlaybackDirection::PingPong,
    )));
    two.seek(8.0);
    assert_eq!(two.current_frame(), Some(0));
}

#[test]
fn finite_player_stops_after_exact_repeat_count() {
    let clip = make_animation(4, 0.25, 2, PlaybackDirection::PingPong);
    let mut p = Animator2D::new(loaded_handle(clip.clone()));
    p.resume();

    p.advance(&clip, 1.5);
    assert!(p.is_playing());
    assert!(!p.just_finished());
    assert_eq!(p.current_frame(), Some(0));

    p.advance(&clip, 0.25);
    assert!(!p.is_playing());
    assert!(p.just_finished());
    assert_eq!(p.time(), 1.75);
    assert_eq!(p.current_frame(), Some(0));

    p.advance(&clip, 0.1);
    assert!(!p.just_finished());
}

#[test]
fn finite_player_with_negative_speed_finishes_at_start() {
    let clip = forward_animation(4, 0.25, 2);
    let mut p = Animator2D::new(loaded_handle(clip.clone()));
    p.seek(1.0);
    p.set_speed(-1.0);
    p.resume();

    p.advance(&clip, 1.0);

    assert!(!p.is_playing());
    assert!(p.just_finished());
    assert_eq!(p.time(), 0.0);
}

#[test]
fn current_sprite_none_when_clip_empty() {
    let h = loaded_handle(forward_animation(0, 0.1, 0));
    let p = Animator2D::new(h);
    assert!(p.current_sprite().is_none());
}

#[test]
fn finite_progress_covers_all_traversals() {
    let h = loaded_handle(forward_animation(4, 0.25, 2));
    let mut p = Animator2D::new(h);
    p.seek(1.0);
    assert_eq!(p.progress(), Some(0.5));
}

mod playback;
