use super::*;

fn encode(stored: &StoredTilemapAnimationClip) -> Vec<u8> {
    let value = acacia_binary::to_value(stored).expect("serialize stored clip");
    acacia_binary::binary_value::encode(&value).unwrap()
}

fn stored() -> StoredTilemapAnimationClip {
    StoredTilemapAnimationClip {
        frames: vec![
            StoredTilemapAnimationFrame {
                tile_data: AssetId::new(),
                duration: 0.1,
            },
            StoredTilemapAnimationFrame {
                tile_data: AssetId::new(),
                duration: 0.25,
            },
        ],
        repeat_count: 3,
        direction: PlaybackDirection::PingPongReverse,
    }
}

#[test]
fn loader_preserves_order_durations_and_playback() {
    let stored = stored();
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = TilemapAnimationClipLoader
        .load(&encode(&stored), &mut ctx)
        .expect("load clip");

    assert_eq!(loaded.frames().len(), 2);
    assert_eq!(loaded.frames()[0].tile_data().id(), stored.frames[0].tile_data);
    assert_eq!(loaded.offsets(), &[0.0, 0.1, 0.35]);
    assert_eq!(loaded.frames()[1].tile_data().id(), stored.frames[1].tile_data);
    assert_eq!(loaded.repeats(), 3);
    assert_eq!(loaded.playback_direction(), PlaybackDirection::PingPongReverse);
    assert!((loaded.playback_secs().expect("finite") - 0.7).abs() < 1e-6);
    assert_eq!(loaded.frame_index_at(0.7), 0);
    assert_eq!(
        ctx.dependencies,
        vec![stored.frames[0].tile_data, stored.frames[1].tile_data]
    );
}

#[test]
fn loader_rejects_non_binary_text_bytes() {
    let mut ctx = LoadContext::new(AssetId::new());
    assert!(TilemapAnimationClipLoader.load(b"frames = []", &mut ctx).is_err());
}

#[test]
fn loader_rejects_invalid_duration() {
    let mut invalid = stored();
    invalid.frames[0].duration = 0.0;
    assert!(
        TilemapAnimationClipLoader
            .load(&encode(&invalid), &mut LoadContext::new(AssetId::new()))
            .is_err()
    );
}

#[test]
fn stored_shape_rejects_missing_and_unknown_fields() {
    let frame = StoredTilemapAnimationFrame {
        tile_data: AssetId::new(),
        duration: 0.1,
    };
    let mut value = acacia_binary::to_value(&StoredTilemapAnimationClip {
        frames: vec![frame],
        repeat_count: 0,
        direction: PlaybackDirection::Forward,
    })
    .unwrap();
    let table = value.as_table_mut().unwrap();
    table.remove("repeat_count");
    assert!(acacia_binary::from_value::<StoredTilemapAnimationClip>(value).is_err());

    let mut value = acacia_binary::to_value(stored()).unwrap();
    value
        .as_table_mut()
        .unwrap()
        .insert("schema".into(), acacia_binary::Value::String("other".into()));
    assert!(acacia_binary::from_value::<StoredTilemapAnimationClip>(value).is_err());
}
