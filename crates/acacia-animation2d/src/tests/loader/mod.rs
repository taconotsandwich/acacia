use super::*;
use acacia_loader::server::AssetServer;

use crate::PlaybackDirection;

fn load_stored<T: serde::Serialize>(stored: &T) -> Vec<u8> {
    let value = acacia_binary::to_value(stored).expect("serialize stored");
    acacia_binary::binary_value::encode(&value).unwrap()
}

#[test]
fn sprite_animation_clip_loader_resolves_handles_and_records_dependencies() {
    let frame_a = AssetId::new();
    let frame_b = AssetId::new();
    let stored = StoredSpriteAnimationClip {
        frames: vec![frame_a, frame_b],
        frame_durations: vec![0.125, 0.125],
        repeat_count: 0,
        direction: PlaybackDirection::Forward,
    };
    let bytes = load_stored(&stored);

    let mut ctx = LoadContext::new(AssetId::new());
    let anim = SpriteAnimationClipLoader
        .load(&bytes, &mut ctx)
        .expect("load sprite animation");
    assert_eq!(anim.frames.len(), 2);
    assert_eq!(anim.frames[0].id(), frame_a);
    assert_eq!(anim.frames[1].id(), frame_b);
    assert!(ctx.dependencies.contains(&frame_a));
    assert!(ctx.dependencies.contains(&frame_b));
    assert_eq!(anim.frame_offsets, vec![0.0, 0.125, 0.25]);
    assert_eq!(anim.repeat_count, 0);
}

#[test]
fn sprite_animation_clip_loader_converts_frame_durations_to_offsets() {
    let frame_a = AssetId::new();
    let frame_b = AssetId::new();
    let frame_c = AssetId::new();
    let stored = StoredSpriteAnimationClip {
        frames: vec![frame_a, frame_b, frame_c],
        frame_durations: vec![0.1, 0.2, 0.05],
        repeat_count: 3,
        direction: PlaybackDirection::Forward,
    };
    let bytes = load_stored(&stored);

    let mut ctx = LoadContext::new(AssetId::new());
    let anim = SpriteAnimationClipLoader
        .load(&bytes, &mut ctx)
        .expect("load sprite animation");

    // Cumulative offsets: 0.0, 0.1, 0.3, 0.35 (last entry = total duration).
    let expected: [f32; 4] = [0.0, 0.1, 0.3, 0.35];
    assert_eq!(anim.frame_offsets.len(), expected.len());
    for (got, want) in anim.frame_offsets.iter().zip(expected.iter()) {
        assert!(
            (got - want).abs() < 1e-5,
            "frame_offsets mismatch: got {got}, want {want}",
        );
    }
    assert!((anim.traversal_duration() - 0.35).abs() < 1e-5);
    assert!((anim.playback_duration().expect("finite") - 1.05).abs() < 1e-5);
    // frame_at honors the variable durations.
    assert_eq!(anim.frame_at(0.05), 0);
    assert_eq!(anim.frame_at(0.15), 1);
    assert_eq!(anim.frame_at(0.31), 2);
}

#[test]
fn sprite_animation_clip_loader_rejects_mismatched_frame_durations() {
    let frame_a = AssetId::new();
    let frame_b = AssetId::new();
    let stored = StoredSpriteAnimationClip {
        frames: vec![frame_a, frame_b],
        frame_durations: vec![0.1, 0.2, 0.3],
        repeat_count: 0,
        direction: PlaybackDirection::Forward,
    };
    let bytes = load_stored(&stored);

    let mut ctx = LoadContext::new(AssetId::new());
    let err = SpriteAnimationClipLoader
        .load(&bytes, &mut ctx)
        .expect_err("mismatched timing must fail");
    assert!(err.to_string().contains("2 frames but 3 frame durations"));
}

#[test]
fn sprite_animation_clip_loader_rejects_text_payload() {
    let frame_a = AssetId::new();
    let frame_b = AssetId::new();
    let schema_less_toml = format!(
        "frames = [\"{frame_a}\", \"{frame_b}\"]\n\
         frame_durations = [0.125, 0.125]\n\
         repeat_count = 0\n\
         direction = \"forward\"\n",
    );

    let mut ctx = LoadContext::new(AssetId::new());
    SpriteAnimationClipLoader
        .load(schema_less_toml.as_bytes(), &mut ctx)
        .expect_err("text payload must be rejected");
}

#[test]
fn sprite_animation_clip_loader_preserves_ping_pong_reverse_and_repeat_count() {
    let frame = AssetId::new();
    let stored = StoredSpriteAnimationClip {
        frames: vec![frame],
        frame_durations: vec![0.1],
        repeat_count: 7,
        direction: PlaybackDirection::PingPongReverse,
    };
    let payload = load_stored(&stored);
    let mut ctx = LoadContext::new(AssetId::new());
    let animation = SpriteAnimationClipLoader
        .load(&payload, &mut ctx)
        .expect("canonical animation payload");
    assert_eq!(animation.repeat_count, 7);
    assert_eq!(animation.direction, PlaybackDirection::PingPongReverse);
    assert!((animation.playback_duration().expect("finite") - 0.7).abs() < 1e-6);
}

#[test]
fn sprite_animation_clip_loader_rejects_nonfinite_authored_repeat_duration() {
    let stored = StoredSpriteAnimationClip {
        frames: vec![AssetId::new(), AssetId::new()],
        frame_durations: vec![f32::MAX / 4.0, f32::MAX / 4.0],
        repeat_count: 3,
        direction: PlaybackDirection::Forward,
    };
    let payload = load_stored(&stored);
    let mut ctx = LoadContext::new(AssetId::new());
    let error = SpriteAnimationClipLoader
        .load(&payload, &mut ctx)
        .expect_err("nonfinite authored repeat duration must fail");
    assert!(
        error
            .to_string()
            .contains("playback duration must be finite")
    );
}

#[test]
fn asset_server_accepts_animation_loader_registration() {
    let mut server = AssetServer::new();
    server.register_loader(SpriteAnimationClipLoader);
    let _ = server;
}
