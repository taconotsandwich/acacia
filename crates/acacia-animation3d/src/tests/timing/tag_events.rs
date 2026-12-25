use std::collections::HashMap;

use acacia_events::{
    ArenaReader, EventDraft, EventDrainQuery, EventId, EventPhase, FfiEngineEvent, MAX_FRAME_ARENA_BYTES,
};
use acacia_value::Value;
use glam::Vec2;

use super::*;

#[test]
fn tag_events_encode_supported_payloads_and_reject_unsupported_ones() {
    let ids = SceneIds::new();
    let (mut app, _) = scene_with(AnimationUpdateMode::Frame, ids);
    app.add_resource(acacia_events::EngineEventQueue::new());

    let asset_id = AssetId::new();
    let clip_handle = app
        .world
        .resource::<AssetServer>()
        .get_handle::<AnimationClip3D>(ids.clip)
        .unwrap();
    let mut clip = clip_handle.get().unwrap().as_ref().clone();
    clip.tags = vec![
        AnimationTag {
            name: "plain".into(),
            start_time: 0.1,
            end_time: 0.1,
            payload: TagPayload::None,
        },
        AnimationTag {
            name: "rich".into(),
            start_time: 0.1,
            end_time: 0.1,
            payload: TagPayload::Map(HashMap::from([
                ("a_float".into(), Value::Float(1.5)),
                ("b_int".into(), Value::Int(-7)),
                ("c_bool".into(), Value::Bool(true)),
                ("d_str".into(), Value::String("hi".into())),
                ("e_vec3".into(), Value::Vec3(Vec3::new(1.0, 2.0, 3.0))),
                ("f_asset".into(), Value::Asset(asset_id)),
            ])),
        },
        AnimationTag {
            name: "unsupported".into(),
            start_time: 0.1,
            end_time: 0.1,
            payload: TagPayload::Map(HashMap::from([("v2".into(), Value::Vec2(Vec2::new(1.0, 2.0)))])),
        },
    ];
    assert!(acacia_loader::engine::handle_reload_with(&clip_handle, clip));

    tick(&mut app, 0.25, FrameExecution::UpdateOnly);

    let mut records = [FfiEngineEvent::default(); 8];
    let mut arena = vec![0u8; 4096];
    let query = EventDrainQuery {
        domain_mask: u32::MAX,
        ..EventDrainQuery::default()
    };
    let info = app
        .world
        .resource_mut::<acacia_events::EngineEventQueue>()
        .read_batch(query, &mut records, &mut arena);
    assert_eq!(info.read_count, 4);

    let mut plain_reader = ArenaReader::new(
        &arena[records[0].payload_offset as usize..(records[0].payload_offset + records[0].payload_len) as usize],
    );
    assert_eq!(plain_reader.read_str(), Some("plain"));
    assert_eq!(plain_reader.read_u32(), Some(0));
    assert_eq!(plain_reader.remaining(), 0);

    let mut rich_reader = ArenaReader::new(
        &arena[records[2].payload_offset as usize..(records[2].payload_offset + records[2].payload_len) as usize],
    );
    assert_eq!(rich_reader.read_str(), Some("rich"));
    assert_eq!(rich_reader.read_u32(), Some(6));
    assert_eq!(rich_reader.read_str(), Some("a_float"));
    assert_eq!(rich_reader.read_u8(), Some(0));
    assert_eq!(rich_reader.read_f32(), Some(1.5));
    assert_eq!(rich_reader.read_str(), Some("b_int"));
    assert_eq!(rich_reader.read_u8(), Some(1));
    assert_eq!(rich_reader.read_i32(), Some(-7));
    assert_eq!(rich_reader.read_str(), Some("c_bool"));
    assert_eq!(rich_reader.read_u8(), Some(2));
    assert_eq!(rich_reader.read_u8(), Some(1));
    assert_eq!(rich_reader.read_str(), Some("d_str"));
    assert_eq!(rich_reader.read_u8(), Some(3));
    assert_eq!(rich_reader.read_str(), Some("hi"));
    assert_eq!(rich_reader.read_str(), Some("e_vec3"));
    assert_eq!(rich_reader.read_u8(), Some(4));
    assert_eq!(
        (rich_reader.read_f32(), rich_reader.read_f32(), rich_reader.read_f32()),
        (Some(1.0), Some(2.0), Some(3.0))
    );
    assert_eq!(rich_reader.read_str(), Some("f_asset"));
    assert_eq!(rich_reader.read_u8(), Some(5));
    let actual_uuid = [(); 16].map(|()| rich_reader.read_u8().unwrap());
    assert_eq!(&actual_uuid, asset_id.value().as_bytes());
    assert_eq!(rich_reader.remaining(), 0);
}

#[test]
fn asset_tag_payload_rolls_back_when_arena_exhausted_before_uuid_bytes() {
    let ids = SceneIds::new();
    let (mut app, _) = scene_with(AnimationUpdateMode::Frame, ids);

    let mut queue = acacia_events::EngineEventQueue::new();
    // Leave 25 bytes in the arena: enough for the 15-byte header + tag byte 5,
    // not enough for the 16-byte asset UUID.
    let filler = vec![0u8; MAX_FRAME_ARENA_BYTES - 25];
    assert!(
        queue
            .push_with_arena(EventDraft::new(EventId::ANIMATION_TAG, EventPhase::Start), |writer| {
                writer.write_bytes(&filler)
            },)
            .is_some()
    );
    app.add_resource(queue);

    let asset_id = AssetId::new();
    let clip_handle = app
        .world
        .resource::<AssetServer>()
        .get_handle::<AnimationClip3D>(ids.clip)
        .unwrap();
    let mut clip = clip_handle.get().unwrap().as_ref().clone();
    clip.tags = vec![AnimationTag {
        name: "a".into(),
        start_time: 0.1,
        end_time: 0.9,
        payload: TagPayload::Map(HashMap::from([("k".into(), Value::Asset(asset_id))])),
    }];
    assert!(acacia_loader::engine::handle_reload_with(&clip_handle, clip));

    tick(&mut app, 0.25, FrameExecution::UpdateOnly);

    let mut records = [FfiEngineEvent::default(); 4];
    let query = EventDrainQuery {
        domain_mask: u32::MAX,
        ..EventDrainQuery::default()
    };
    let info = app
        .world
        .resource_mut::<acacia_events::EngineEventQueue>()
        .read_batch(query, &mut records, &mut []);
    assert_eq!(info.total_available, 1);
}
