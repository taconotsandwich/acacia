use super::*;

#[test]
fn default_pixels_per_unit_matches_spec() {
    assert_eq!(DEFAULT_PIXELS_PER_UNIT, 100.0);
}

#[test]
fn texture_atlas_default_is_empty() {
    let atlas = TextureAtlas::default();
    #[cfg(feature = "render")]
    assert!(atlas.texture.is_none());
    #[cfg(feature = "render")]
    assert!(atlas.gpu_texture.is_none());
    assert!(atlas.sprites.is_empty());
    assert!(atlas.sprites_by_name.is_empty());
    assert_eq!(atlas.width, 0);
    assert_eq!(atlas.height, 0);
    assert_eq!(atlas.filter_mode, FilterMode::Linear);
    assert_eq!(atlas.alpha_mode, AlphaMode::Premultiplied);
    assert_eq!(atlas.key, "");
}

#[cfg(feature = "render")]
#[test]
fn texture_atlas_has_handle_typed_texture() {
    let atlas = TextureAtlas {
        texture: Some(Handle::<Image>::new(AssetId::new())),
        ..Default::default()
    };
    assert!(atlas.texture.is_some());
}

#[test]
fn texture_atlas_sprite_lookup_by_name() {
    let mut atlas = TextureAtlas {
        key: "char".to_string(),
        ..Default::default()
    };
    atlas.sprites.push(AtlasSpriteEntry {
        name: "idle0".to_string(),
        sprite_id: AssetId::new(),
        rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
        pivot: Vec2::splat(0.5),
    });
    atlas.sprites_by_name.insert("idle0".to_string(), 0);

    let entry = atlas.sprite("idle0").expect("entry by name");
    assert_eq!(entry.name, "idle0");
    assert!(atlas.sprite("missing").is_none());
}

#[test]
fn stored_sprite_toml_round_trip() {
    let stored = StoredSprite {
        atlas: AssetId::new(),
        rect: Rect2::new(Vec2::ZERO, Vec2::new(16.0, 24.0)),
        trim_rect: None,
        pivot: [0.5, 0.5],
        pixels_per_unit: 100.0,
        border: None,
        mesh: None,
        physics_shape: None,
        normal_map: None,
        color_space: ColorSpace::Srgb,
        premultiplied: true,
        filter: SpriteFilter::Nearest,
        wrap: SpriteWrap::Clamp,
    };
    let toml = toml::to_string(&stored).expect("serialize");
    let parsed: StoredSprite = toml::from_str(&toml).expect("deserialize");
    assert_eq!(parsed.atlas, stored.atlas);
    assert_eq!(parsed.pivot, stored.pivot);
    assert_eq!(parsed.pixels_per_unit, stored.pixels_per_unit);
}

#[test]
fn stored_texture_atlas_toml_round_trip() {
    let sprite_id = AssetId::new();
    let stored = StoredTextureAtlas {
        texture: AssetId::new(),
        width: 256,
        height: 256,
        key: "char".to_string(),
        sprites: vec![StoredAtlasEntry {
            name: "frame_0".to_string(),
            sprite_id,
            rect: Rect2::new(Vec2::ZERO, Vec2::new(32.0, 32.0)),
            pivot: [0.5, 0.5],
        }],
        filter_mode: FilterMode::Nearest,
        alpha_mode: AlphaMode::Straight,
    };
    let toml = toml::to_string(&stored).expect("serialize");
    let parsed: StoredTextureAtlas = toml::from_str(&toml).expect("deserialize");
    assert_eq!(parsed.texture, stored.texture);
    assert_eq!(parsed.key, "char");
    assert_eq!(parsed.sprites.len(), 1);
    assert_eq!(parsed.sprites[0].name, "frame_0");
    assert_eq!(parsed.sprites[0].sprite_id, sprite_id);
    assert_eq!(parsed.filter_mode, FilterMode::Nearest);
    assert_eq!(parsed.alpha_mode, AlphaMode::Straight);
}

#[test]
fn stored_sprite_and_atlas_require_the_canonical_shape() {
    let atlas = AssetId::new();
    let missing_pixels_per_unit = format!(
        "atlas = \"{atlas}\"\n\
         rect = {{ min = [0.0, 0.0], max = [16.0, 16.0] }}\n\
         pivot = [0.5, 0.5]\n\
         color_space = \"srgb\"\n\
         premultiplied = true\n\
         filter = \"nearest\"\n\
         wrap = \"clamp\"\n"
    );
    assert!(toml::from_str::<StoredSprite>(&missing_pixels_per_unit).is_err());

    let texture = AssetId::new();
    let unknown_atlas_field = format!(
        "texture = \"{texture}\"\n\
         width = 16\n\
         height = 16\n\
         key = \"\"\n\
         sprites = []\n\
         filter_mode = \"linear\"\n\
         alpha_mode = \"premultiplied\"\n\
         unexpected = true\n"
    );
    assert!(toml::from_str::<StoredTextureAtlas>(&unknown_atlas_field).is_err());

    let unknown_rect_field = format!(
        "atlas = \"{atlas}\"\n\
         rect = {{ min = [0.0, 0.0], max = [16.0, 16.0], unexpected = true }}\n\
         pivot = [0.5, 0.5]\n\
         pixels_per_unit = 100.0\n\
         color_space = \"srgb\"\n\
         premultiplied = true\n\
         filter = \"nearest\"\n\
         wrap = \"clamp\"\n"
    );
    assert!(toml::from_str::<StoredSprite>(&unknown_rect_field).is_err());
}

#[test]
fn stored_animation_clip2d_toml_round_trip() {
    let frame_a = AssetId::new();
    let frame_b = AssetId::new();
    let stored = StoredAnimationClip2D {
        frames: vec![frame_a, frame_b],
        frame_durations: vec![0.125, 0.125],
        repeat_count: 2,
        direction: PlaybackDirection::PingPongReverse,
    };
    let toml = toml::to_string(&stored).expect("serialize");
    let parsed: StoredAnimationClip2D = toml::from_str(&toml).expect("deserialize");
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
    assert!(toml::from_str::<StoredAnimationClip2D>(&missing_repeat).is_err());
    assert!(toml::from_str::<StoredAnimationClip2D>(&missing_direction).is_err());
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
    assert!(toml::from_str::<StoredAnimationClip2D>(&payload).is_err());
}

#[test]
fn cumulative_animation_offsets_wrap_indefinitely() {
    let anim = AnimationClip2D {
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
    let anim = AnimationClip2D {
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
    let anim = AnimationClip2D {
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
    let anim = AnimationClip2D::default();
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
