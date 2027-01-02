use super::*;
use acacia_animation_core::PlaybackDirection;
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
        frames: (0..frames).map(|_| Handle::<Sprite>::new(AssetId::new())).collect(),
        frame_offsets,
        repeat_count,
        direction,
    }
}

fn forward_animation(frames: usize, frame_duration: f32, repeat_count: u32) -> SpriteAnimationClip {
    make_animation(frames, frame_duration, repeat_count, PlaybackDirection::Forward)
}

fn loaded_handle(anim: SpriteAnimationClip) -> Handle<SpriteAnimationClip> {
    let h = Handle::<SpriteAnimationClip>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&h));
    assert!(acacia_loader::engine::handle_set_loaded(&h, anim));
    h
}

#[test]
fn component_name_matches_2d_public_api() {
    assert_eq!(SpriteAnimator::name(), "SpriteAnimator");
}

#[test]
fn new_player_is_paused_and_at_time_zero() {
    let h = loaded_handle(forward_animation(2, 0.1, 0));
    let p = SpriteAnimator::new(h);
    assert!(!p.is_playing());
    assert_eq!(p.time(), 0.0);
    assert_eq!(p.speed(), 1.0);
    assert_eq!(p.resolved_frame(), Some(0));
}

#[test]
fn seek_moves_the_playhead_and_ignores_non_finite_times() {
    let h = loaded_handle(forward_animation(4, 0.25, 0));
    let mut p = SpriteAnimator::new(h);
    p.seek(0.5).unwrap();
    assert_eq!(p.time(), 0.5);
    assert_eq!(p.resolved_progress(), Some(0.5));
    assert_eq!(p.seek(f32::NAN), Err(SpritePlayError::InvalidTime));
    assert_eq!(p.seek(f32::INFINITY), Err(SpritePlayError::InvalidTime));
    assert_eq!(p.time(), 0.5);
    assert_eq!(crate::engine::check_seek(0.75), Ok(0.75));
    assert!(crate::engine::check_seek(f32::NEG_INFINITY).is_err());
}

#[test]
fn play_resets_time_and_starts() {
    let h = loaded_handle(forward_animation(2, 0.1, 0));
    let mut p = SpriteAnimator::new(h.clone());
    p.seek(0.5).unwrap();
    p.pause();
    assert!(!p.is_playing());
    p.play_handle(h);
    assert_eq!(p.time(), 0.0);
    assert!(p.is_playing());
}

#[test]
fn current_frame_advances_with_time() {
    let h = loaded_handle(forward_animation(4, 0.25, 0));
    let mut p = SpriteAnimator::new(h);
    p.seek(0.0).unwrap();
    assert_eq!(p.resolved_frame(), Some(0));
    p.seek(0.30).unwrap();
    assert_eq!(p.resolved_frame(), Some(1));
    p.seek(0.55).unwrap();
    assert_eq!(p.resolved_frame(), Some(2));
    p.seek(0.80).unwrap();
    assert_eq!(p.resolved_frame(), Some(3));
}

#[test]
fn indefinite_forward_wraps_after_one_traversal() {
    let h = loaded_handle(forward_animation(4, 0.25, 0));
    let mut p = SpriteAnimator::new(h);
    p.seek(1.05).unwrap();
    assert_eq!(p.resolved_frame(), Some(0));
}

#[test]
fn reverse_direction_starts_at_the_last_frame() {
    let h = loaded_handle(make_animation(4, 0.25, 0, PlaybackDirection::Reverse));
    let mut p = SpriteAnimator::new(h);
    assert_eq!(p.resolved_frame(), Some(3));
    p.seek(0.30).unwrap();
    assert_eq!(p.resolved_frame(), Some(2));
}

#[test]
fn ping_pong_skips_the_turning_endpoint() {
    let h = loaded_handle(make_animation(4, 0.25, 0, PlaybackDirection::PingPong));
    let mut p = SpriteAnimator::new(h);
    p.seek(1.0).unwrap();
    assert_eq!(p.resolved_frame(), Some(2));
    p.seek(1.30).unwrap();
    assert_eq!(p.resolved_frame(), Some(1));
    p.seek(1.50).unwrap();
    assert_eq!(p.resolved_frame(), Some(0));
    p.seek(1.80).unwrap();
    assert_eq!(p.resolved_frame(), Some(1));
    p.seek(2.0).unwrap();
    assert_eq!(p.resolved_frame(), Some(2));
}

#[test]
fn ping_pong_reverse_starts_reverse_then_alternates_forward() {
    let h = loaded_handle(make_animation(4, 0.25, 0, PlaybackDirection::PingPongReverse));
    let mut p = SpriteAnimator::new(h);
    assert_eq!(p.resolved_frame(), Some(3));
    p.seek(0.80).unwrap();
    assert_eq!(p.resolved_frame(), Some(0));
    p.seek(1.0).unwrap();
    assert_eq!(p.resolved_frame(), Some(1));
    p.seek(1.50).unwrap();
    assert_eq!(p.resolved_frame(), Some(3));
    p.seek(1.80).unwrap();
    assert_eq!(p.resolved_frame(), Some(2));
}

#[test]
fn finite_repeat_count_clamps_to_authored_terminal_endpoint() {
    let mut one = SpriteAnimator::new(loaded_handle(make_animation(4, 0.25, 1, PlaybackDirection::PingPong)));
    one.seek(8.0).unwrap();
    assert_eq!(one.resolved_frame(), Some(3));

    let mut two = SpriteAnimator::new(loaded_handle(make_animation(4, 0.25, 2, PlaybackDirection::PingPong)));
    two.seek(8.0).unwrap();
    assert_eq!(two.resolved_frame(), Some(0));
}

#[test]
fn finite_player_stops_after_exact_repeat_count() {
    let clip = make_animation(4, 0.25, 2, PlaybackDirection::PingPong);
    let mut p = SpriteAnimator::new(loaded_handle(clip.clone()));
    p.resume();

    p.advance(&clip, 1.5);
    assert!(p.is_playing());
    assert!(!p.just_finished());
    assert_eq!(p.resolved_frame(), Some(0));

    p.advance(&clip, 0.25);
    assert!(!p.is_playing());
    assert!(p.just_finished());
    assert_eq!(p.time(), 1.75);
    assert_eq!(p.resolved_frame(), Some(0));

    p.advance(&clip, 0.1);
    assert!(!p.just_finished());
}

#[test]
fn finite_player_with_negative_speed_finishes_at_start() {
    let clip = forward_animation(4, 0.25, 2);
    let mut p = SpriteAnimator::new(loaded_handle(clip.clone()));
    p.seek(1.0).unwrap();
    p.set_speed(-1.0).unwrap();
    p.resume();

    p.advance(&clip, 1.0);

    assert!(!p.is_playing());
    assert!(p.just_finished());
    assert_eq!(p.time(), 0.0);
}

#[test]
fn current_sprite_none_when_clip_empty() {
    let h = loaded_handle(forward_animation(0, 0.1, 0));
    let p = SpriteAnimator::new(h);
    assert!(p.current_sprite().is_none());
}

#[test]
fn finite_progress_covers_all_traversals() {
    let h = loaded_handle(forward_animation(4, 0.25, 2));
    let mut p = SpriteAnimator::new(h);
    p.seek(1.0).unwrap();
    assert_eq!(p.resolved_progress(), Some(0.5));
}

#[test]
fn sprite_animator_tick_system_isolates_game_real_and_custom_clocks() {
    use acacia_app::{App, MinimalPlugins};
    use acacia_ecs::Phase;

    let cutscene = ClockId::new("cutscene").unwrap();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.world.register_component::<SpriteAnimator>("SpriteAnimator");
    app.world.register_event::<SpriteAnimatorFinishedEvent>();
    app.schedule.add_system(Phase::Update, sprite_animator_tick_system);

    let clip = loaded_handle(forward_animation(4, 0.25, 0));
    let game_e = app.world.spawn();
    let mut game_anim = SpriteAnimator::new(clip.clone());
    game_anim.play_handle(clip.clone());
    app.world.add_component(game_e, game_anim);

    let real_e = app.world.spawn();
    let mut real_anim = SpriteAnimator::new(clip.clone());
    real_anim.set_clock_id(ClockId::REAL);
    real_anim.play_handle(clip.clone());
    app.world.add_component(real_e, real_anim);

    let cutscene_e = app.world.spawn();
    let mut cutscene_anim = SpriteAnimator::new(clip.clone());
    cutscene_anim.set_clock_id(cutscene);
    cutscene_anim.play_handle(clip);
    app.world.add_component(cutscene_e, cutscene_anim);

    {
        let mut time = app.world.resource_mut::<Time>();
        time.add_clock(cutscene).unwrap();
        time.set_clock_scale(cutscene, 2.0).unwrap();
        time.set_time_scale(0.0).unwrap();
        acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(0.25);
    }

    app.update();

    assert_eq!(app.world.get_component::<SpriteAnimator>(game_e).unwrap().time(), 0.0);
    assert_eq!(app.world.get_component::<SpriteAnimator>(real_e).unwrap().time(), 0.25);
    assert_eq!(
        app.world.get_component::<SpriteAnimator>(cutscene_e).unwrap().time(),
        0.5
    );

    {
        let mut time = app.world.resource_mut::<Time>();
        time.set_clock_paused(cutscene, true).unwrap();
        acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(0.25);
    }

    app.update();

    assert_eq!(app.world.get_component::<SpriteAnimator>(game_e).unwrap().time(), 0.0);
    assert_eq!(app.world.get_component::<SpriteAnimator>(real_e).unwrap().time(), 0.5);
    assert_eq!(
        app.world.get_component::<SpriteAnimator>(cutscene_e).unwrap().time(),
        0.5
    );
}

mod lookup;
mod playback;
