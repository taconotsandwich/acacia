use super::*;

#[test]
fn stored_sprite_animation_clip_toml_round_trip() {
    let frame_a = AssetId::new();
    let frame_b = AssetId::new();
    let stored = StoredSpriteAnimationClip {
        frames: vec![frame_a, frame_b],
        frame_durations: vec![0.125, 0.125],
        repeat_count: 2,
        direction: PlaybackDirection::PingPongReverse,
    };
    let toml = toml::to_string(&stored).expect("serialize");
    let parsed: StoredSpriteAnimationClip = toml::from_str(&toml).expect("deserialize");
    assert_eq!(parsed.frames, vec![frame_a, frame_b]);
    assert_eq!(parsed.frame_durations, vec![0.125, 0.125]);
    assert_eq!(parsed.repeat_count, 2);
    assert_eq!(parsed.direction, PlaybackDirection::PingPongReverse);
}

#[test]
fn stored_animation_requires_repeat_count_and_direction() {
    let frame = AssetId::new();
    let missing_repeat =
        format!("frames = [\"{frame}\"]\nframe_durations = [0.1]\ndirection = \"forward\"\n");
    let missing_direction =
        format!("frames = [\"{frame}\"]\nframe_durations = [0.1]\nrepeat_count = 0\n");
    assert!(toml::from_str::<StoredSpriteAnimationClip>(&missing_repeat).is_err());
    assert!(toml::from_str::<StoredSpriteAnimationClip>(&missing_direction).is_err());
}

#[test]
fn stored_animation_rejects_fields_outside_canonical_shape() {
    let frame = AssetId::new();
    let payload = format!(
        "frames = [\"{frame}\"]\n\
         frame_durations = [0.1]\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\
         loop_mode = \"Loop\"\n"
    );
    assert!(toml::from_str::<StoredSpriteAnimationClip>(&payload).is_err());
}

#[test]
fn cumulative_animation_offsets_wrap_indefinitely() {
    let anim = SpriteAnimationClip {
        frames: sprite_handles(3),
        frame_offsets: vec![0.0, 0.25, 0.5, 0.75],
        repeat_count: 0,
        direction: PlaybackDirection::Forward,
    };
    assert!((anim.traversal_duration() - 0.75).abs() < 1e-6);
    assert_eq!(anim.frame_at(0.0), 0);
    assert_eq!(anim.frame_at(0.30), 1);
    assert_eq!(anim.frame_at(0.50), 2);
    assert_eq!(anim.frame_at(0.80), 0);
}

#[test]
fn variable_animation_samples_and_clamps_finite_playback() {
    let anim = SpriteAnimationClip {
        frames: sprite_handles(3),
        frame_offsets: vec![0.0, 0.1, 0.6, 0.7],
        repeat_count: 1,
        direction: PlaybackDirection::Forward,
    };
    assert!((anim.traversal_duration() - 0.7).abs() < 1e-6);
    assert_eq!(anim.frame_at(0.05), 0);
    assert_eq!(anim.frame_at(0.1), 1);
    assert_eq!(anim.frame_at(0.55), 1);
    assert_eq!(anim.frame_at(0.6), 2);
    assert_eq!(anim.frame_at(1.0), 2);
}

#[test]
fn reverse_sampling_uses_each_frames_authored_duration() {
    let anim = SpriteAnimationClip {
        frames: sprite_handles(3),
        frame_offsets: vec![0.0, 0.1, 0.3, 0.6],
        repeat_count: 1,
        direction: PlaybackDirection::Reverse,
    };
    assert_eq!(anim.frame_at(0.0), 2);
    assert_eq!(anim.frame_at(0.29), 2);
    assert_eq!(anim.frame_at(0.31), 1);
    assert_eq!(anim.frame_at(0.51), 0);
}

#[test]
fn ping_pong_repeat_counts_match_aseprite_directional_traversals() {
    let offsets = [0.0, 1.0, 2.0, 3.0, 4.0];
    assert_eq!(
        playback_repeat_duration(&offsets, 1, PlaybackDirection::PingPong),
        Some(4.0)
    );
    assert_eq!(
        playback_repeat_duration(&offsets, 2, PlaybackDirection::PingPong),
        Some(7.0)
    );
    assert_eq!(
        playback_repeat_duration(&offsets, 3, PlaybackDirection::PingPong),
        Some(10.0)
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 1, PlaybackDirection::PingPong, 4),
        [0, 1, 2, 3]
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 2, PlaybackDirection::PingPong, 7),
        [0, 1, 2, 3, 2, 1, 0]
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 3, PlaybackDirection::PingPong, 10),
        [0, 1, 2, 3, 2, 1, 0, 1, 2, 3]
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 1, PlaybackDirection::PingPong),
        Some(3)
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 2, PlaybackDirection::PingPong),
        Some(0)
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 3, PlaybackDirection::PingPong),
        Some(3)
    );
}

#[test]
fn ping_pong_reverse_repeat_counts_match_aseprite_directional_traversals() {
    let offsets = [0.0, 1.0, 2.0, 3.0, 4.0];
    assert_eq!(
        playback_repeat_duration(&offsets, 1, PlaybackDirection::PingPongReverse),
        Some(4.0)
    );
    assert_eq!(
        playback_repeat_duration(&offsets, 2, PlaybackDirection::PingPongReverse),
        Some(7.0)
    );
    assert_eq!(
        playback_repeat_duration(&offsets, 3, PlaybackDirection::PingPongReverse),
        Some(10.0)
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 1, PlaybackDirection::PingPongReverse, 4),
        [3, 2, 1, 0]
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 2, PlaybackDirection::PingPongReverse, 7),
        [3, 2, 1, 0, 1, 2, 3]
    );
    assert_eq!(
        sample_whole_seconds(&offsets, 3, PlaybackDirection::PingPongReverse, 10),
        [3, 2, 1, 0, 1, 2, 3, 2, 1, 0]
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 1, PlaybackDirection::PingPongReverse),
        Some(0)
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 2, PlaybackDirection::PingPongReverse),
        Some(3)
    );
    assert_eq!(
        playback_frame_at(100.0, &offsets, 3, PlaybackDirection::PingPongReverse),
        Some(0)
    );
}

#[test]
fn non_uniform_ping_pong_keeps_each_endpoint_duration() {
    let offsets = [0.0, 0.1, 0.3, 0.6];
    let cycle = playback_cycle_duration(&offsets, PlaybackDirection::PingPong).unwrap();
    assert!((cycle - 0.8).abs() < 1e-6);
    assert_eq!(
        playback_frame_at(cycle, &offsets, 0, PlaybackDirection::PingPong),
        Some(0)
    );
    assert_eq!(
        playback_frame_at(cycle, &offsets, 0, PlaybackDirection::PingPongReverse),
        Some(2)
    );

    let ping_pong_duration =
        playback_repeat_duration(&offsets, 2, PlaybackDirection::PingPong).unwrap();
    let reverse_duration =
        playback_repeat_duration(&offsets, 2, PlaybackDirection::PingPongReverse).unwrap();
    assert!((ping_pong_duration - 0.9).abs() < 1e-6);
    assert!((reverse_duration - 1.1).abs() < 1e-6);
    assert_eq!(
        playback_frame_at(0.6, &offsets, 2, PlaybackDirection::PingPong),
        Some(1)
    );
    assert_eq!(
        playback_frame_at(0.85, &offsets, 2, PlaybackDirection::PingPong),
        Some(0)
    );
    assert_eq!(
        playback_frame_at(0.6, &offsets, 2, PlaybackDirection::PingPongReverse),
        Some(1)
    );
    assert_eq!(
        playback_frame_at(0.95, &offsets, 2, PlaybackDirection::PingPongReverse),
        Some(2)
    );
    assert_eq!(
        playback_frame_at(ping_pong_duration, &offsets, 2, PlaybackDirection::PingPong),
        Some(0)
    );
    assert_eq!(
        playback_frame_at(
            reverse_duration,
            &offsets,
            2,
            PlaybackDirection::PingPongReverse
        ),
        Some(2)
    );
}

#[test]
fn playback_helpers_reject_invalid_time_and_offsets() {
    let offsets = [0.0, 0.1, 0.3, 0.6];
    assert_eq!(
        playback_frame_at(f32::NAN, &offsets, 0, PlaybackDirection::Forward),
        None
    );
    assert_eq!(
        playback_cycle_duration(&[0.0, 0.2, 0.1], PlaybackDirection::Forward),
        None
    );
    assert_eq!(
        playback_repeat_duration(&offsets, 0, PlaybackDirection::Forward),
        None
    );
}

#[test]
fn empty_animation_frame_at_returns_zero() {
    let anim = SpriteAnimationClip::default();
    assert_eq!(anim.frame_at(0.0), 0);
    assert_eq!(anim.frame_at(1.0), 0);
}

fn sprite_handles(count: usize) -> Vec<Handle<Sprite>> {
    (0..count)
        .map(|_| Handle::<Sprite>::new(AssetId::new()))
        .collect()
}

fn sample_whole_seconds(
    offsets: &[f32],
    repeat_count: u32,
    direction: PlaybackDirection,
    count: usize,
) -> Vec<usize> {
    (0..count)
        .map(|time| {
            playback_frame_at(time as f32, offsets, repeat_count, direction)
                .expect("valid playback sample")
        })
        .collect()
}
