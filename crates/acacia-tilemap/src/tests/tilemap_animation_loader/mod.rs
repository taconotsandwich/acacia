use super::*;

fn encode(stored: &StoredAnimationClip) -> Vec<u8> {
    let value = acacia_binary::to_value(stored).expect("serialize stored clip");
    acacia_binary::binary_value::encode(&value)
}

fn stored() -> StoredAnimationClip {
    StoredAnimationClip {
        frames: vec![
            StoredTilemapAnimationFrame {
                tile_data: AssetId::new(),
                width: 4,
                height: 3,
                duration: 0.1,
            },
            StoredTilemapAnimationFrame {
                tile_data: AssetId::new(),
                width: 8,
                height: 2,
                duration: 0.25,
            },
        ],
        repeat_count: 3,
        direction: PlaybackDirection::PingPongReverse,
    }
}

#[test]
fn loader_preserves_order_sizes_durations_and_playback() {
    let stored = stored();
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = AnimationClipLoader
        .load(&encode(&stored), &mut ctx)
        .expect("load clip");

    assert_eq!(loaded.frames().len(), 2);
    assert_eq!(
        loaded.frames()[0].tile_data().id(),
        stored.frames[0].tile_data
    );
    assert_eq!(loaded.frames()[0].size(), UVec2::new(4, 3));
    assert_eq!(loaded.frame_offsets(), &[0.0, 0.1, 0.35]);
    assert_eq!(
        loaded.frames()[1].tile_data().id(),
        stored.frames[1].tile_data
    );
    assert_eq!(loaded.frames()[1].size(), UVec2::new(8, 2));
    assert_eq!(loaded.repeat_count(), 3);
    assert_eq!(loaded.direction(), PlaybackDirection::PingPongReverse);
    assert!((loaded.playback_duration().expect("finite") - 0.7).abs() < 1e-6);
    assert_eq!(loaded.frame_at(0.7), 0);
    assert_eq!(
        ctx.dependencies,
        vec![stored.frames[0].tile_data, stored.frames[1].tile_data]
    );
}

#[test]
fn loader_rejects_non_binary_text_bytes() {
    let mut ctx = LoadContext::new(AssetId::new());
    assert!(AnimationClipLoader.load(b"frames = []", &mut ctx).is_err());
}

#[test]
fn loader_rejects_invalid_duration() {
    let mut invalid = stored();
    invalid.frames[0].duration = 0.0;
    assert!(AnimationClipLoader
        .load(&encode(&invalid), &mut LoadContext::new(AssetId::new()))
        .is_err());
}

#[test]
fn stored_shape_rejects_missing_and_unknown_fields() {
    let frame = StoredTilemapAnimationFrame {
        tile_data: AssetId::new(),
        width: 1,
        height: 1,
        duration: 0.1,
    };
    let mut value = acacia_binary::to_value(&StoredAnimationClip {
        frames: vec![frame],
        repeat_count: 0,
        direction: PlaybackDirection::Forward,
    })
    .unwrap();
    let table = value.as_table_mut().unwrap();
    table.remove("repeat_count");
    assert!(acacia_binary::from_value::<StoredAnimationClip>(value).is_err());

    let mut value = acacia_binary::to_value(stored()).unwrap();
    value.as_table_mut().unwrap().insert(
        "schema".into(),
        acacia_binary::Value::String("other".into()),
    );
    assert!(acacia_binary::from_value::<StoredAnimationClip>(value).is_err());
}
