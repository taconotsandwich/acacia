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
    let missing_repeat = format!("frames = [\"{frame}\"]\nframe_durations = [0.1]\ndirection = \"forward\"\n");
    let missing_direction = format!("frames = [\"{frame}\"]\nframe_durations = [0.1]\nrepeat_count = 0\n");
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
fn empty_animation_frame_at_returns_zero() {
    let anim = SpriteAnimationClip::default();
    assert_eq!(anim.frame_at(0.0), 0);
    assert_eq!(anim.frame_at(1.0), 0);
}

fn sprite_handles(count: usize) -> Vec<Handle<Sprite>> {
    (0..count).map(|_| Handle::<Sprite>::new(AssetId::new())).collect()
}
