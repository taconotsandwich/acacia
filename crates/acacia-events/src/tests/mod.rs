mod ids;
mod propagation;
mod queue;
mod wire;

use acacia_core::engine::EntityBits;
use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use acacia_core::{AssetId, Color, Entity, Quaternion, Vector2, Vector3, Vector4};
use acacia_value::{Length, Value, ValueShape};
use uuid::Uuid;

use crate::{
    ArenaReader, ArenaWriter, BATCH_STATUS_CURSOR_OVERRUN, BATCH_STATUS_INSUFFICIENT_BUFFER,
    BATCH_STATUS_INVALID_CURSOR, DRAIN_FLAG_ADVANCE_CURSOR, ENGINE_EVENT_TABLE, EngineEventQueue, EventBlock,
    EventDraft, EventDrainQuery, EventId, EventPhase, FfiEngineEvent, decode_value, encode_value, lookup_event_row,
};

#[test]
fn table_domain_blocks_and_uniqueness_are_sound() {
    let mut seen = BTreeSet::new();
    for row in ENGINE_EVENT_TABLE {
        let block_base = EventBlock::base(row.id);
        assert!(
            block_base <= EventBlock::VIDEO_NET && block_base.is_multiple_of(256),
            "unexpected block base {block_base:#06x} for {:?}",
            row.id
        );
        assert!(
            seen.insert((row.id.0, row.phase as u8)),
            "duplicate row ({:#06x}, {:?})",
            row.id.0,
            row.phase
        );
        assert_eq!(lookup_event_row(row.id, row.phase), Some(row));
    }
}

#[test]
fn ui_block_preserves_ids_and_reserved_entries() {
    assert_eq!(EventId::UI_HOVER.0, 0x0500 + 1);
    assert_eq!(EventId::UI_KEY.0, 0x0500 + 14);
    assert_eq!(EventId::UI_LOAD.0, 0x0500 + 18);

    for phase in [EventPhase::Start, EventPhase::End, EventPhase::Cancel] {
        let row = lookup_event_row(EventId::UI_KEY, phase).expect("UI_KEY phase should be published");
        assert_eq!(row.payload, crate::EventPayloadKind::UIKey);
    }
    assert_eq!(lookup_event_row(EventId::UI_KEY, EventPhase::Update), None);

    for phase in [
        EventPhase::Start,
        EventPhase::Update,
        EventPhase::End,
        EventPhase::Cancel,
    ] {
        assert_eq!(lookup_event_row(EventId::UI_LOAD, phase), None);
        assert_eq!(lookup_event_row(EventId::from_raw(EventBlock::UI), phase), None);
        assert_eq!(lookup_event_row(EventId::from_raw(EventBlock::UI + 17), phase), None);
    }
}

#[test]
fn ui_edits_and_wheels_are_discrete_while_dragover_coalesces() {
    use crate::EventPayloadKind as Kind;
    use EventId as Id;
    use EventPhase::{End, Update};
    let entries = [
        (Id::UI_INPUT, Kind::UIValue),
        (Id::UI_DOUBLE_CLICK, Kind::UIPointer),
        (Id::UI_CONTEXT_MENU, Kind::UIPointer),
        (Id::UI_WHEEL, Kind::UIWheel),
        (Id::UI_FOCUS_IN, Kind::UIFocus),
        (Id::UI_FOCUS_OUT, Kind::UIFocus),
        (Id::UI_RESET, Kind::None),
    ];
    for (offset, (id, kind)) in (19..).zip(entries) {
        assert_eq!(EventBlock::offset(id), offset);
        assert_eq!(lookup_event_row(id, End).unwrap().payload, kind);
    }
    assert_eq!(
        lookup_event_row(Id::UI_DRAG_OVER, Update).unwrap().payload,
        Kind::UIDrag
    );

    let mut queue = EngineEventQueue::new();
    for value in [1.0, 2.0] {
        for (id, phase) in [(Id::UI_INPUT, End), (Id::UI_WHEEL, End), (Id::UI_DRAG_OVER, Update)] {
            let mut draft = EventDraft::new(id, phase);
            draft.f32_0 = value;
            queue.push(draft).unwrap();
        }
    }

    let mut records = [FfiEngineEvent::default(); 6];
    let info = queue.read_batch(
        EventDrainQuery {
            domain_mask: EventBlock::mask_for(Id::UI_INPUT),
            ..Default::default()
        },
        &mut records,
        &mut [],
    );
    assert_eq!(info.read_count, 5);
    assert_eq!(records.map(|record| record.f32_0)[..5], [1.0, 1.0, 2.0, 2.0, 2.0]);
}

#[test]
fn update_coalesces_per_source_and_id_while_preserving_discrete_order() {
    let mut queue = EngineEventQueue::new();
    let entity_a = Entity::new(10, 1);
    let entity_b = Entity::new(20, 1);

    let mut d_start = EventDraft::new(EventId::UI_HOVER, EventPhase::Start);
    d_start.source_entity = entity_a;
    d_start.f32_0 = 1.0;
    queue.push(d_start).unwrap();

    for i in 1..=5 {
        let mut d_upd = EventDraft::new(EventId::UI_HOVER, EventPhase::Update);
        d_upd.source_entity = entity_a;
        d_upd.f32_0 = i as f32;
        queue.push(d_upd).unwrap();
    }

    // Distinct source entity does not coalesce with entity_a.
    let mut d_other = EventDraft::new(EventId::UI_HOVER, EventPhase::Update);
    d_other.source_entity = entity_b;
    d_other.f32_0 = 99.0;
    queue.push(d_other).unwrap();

    let mut d_end = EventDraft::new(EventId::UI_HOVER, EventPhase::End);
    d_end.source_entity = entity_a;
    d_end.f32_0 = 10.0;
    queue.push(d_end).unwrap();

    // Update after discrete End starts a fresh continuous run rather than folding backwards.
    let mut d_after_end = EventDraft::new(EventId::UI_HOVER, EventPhase::Update);
    d_after_end.source_entity = entity_a;
    d_after_end.f32_0 = 42.0;
    queue.push(d_after_end).unwrap();

    let mut out = [FfiEngineEvent::default(); 8];
    let info = queue.read_batch(
        EventDrainQuery {
            domain_mask: EventBlock::ALL_MASK,
            flags: DRAIN_FLAG_ADVANCE_CURSOR,
            ..Default::default()
        },
        &mut out,
        &mut [],
    );

    assert_eq!(info.read_count, 5);
    assert_eq!(out[0].phase, EventPhase::Start as u8);
    assert_eq!(out[0].source_entity, queue_entity_bits(entity_a));

    assert_eq!(out[1].phase, EventPhase::Update as u8);
    assert_eq!(out[1].source_entity, queue_entity_bits(entity_a));
    assert_eq!(out[1].f32_0, 5.0);

    assert_eq!(out[2].phase, EventPhase::Update as u8);
    assert_eq!(out[2].source_entity, queue_entity_bits(entity_b));
    assert_eq!(out[2].f32_0, 99.0);

    assert_eq!(out[3].phase, EventPhase::End as u8);
    assert_eq!(out[3].f32_0, 10.0);

    assert_eq!(out[4].phase, EventPhase::Update as u8);
    assert_eq!(out[4].f32_0, 42.0);
}

#[test]
fn domain_filtered_drain_does_not_skip_other_domains_or_mutate_history() {
    let mut queue = EngineEventQueue::new();
    let entity = Entity::new(3, 1);

    let mut phys = EventDraft::new(EventId::PHYSICS3D_TRIGGER, EventPhase::Start);
    phys.source_entity = entity;
    queue.push(phys).unwrap();

    let mut tween = EventDraft::new(EventId::TWEEN_OUTPUT, EventPhase::End);
    tween.source_entity = entity;
    tween.f32_0 = 7.5;
    queue.push(tween).unwrap();

    let mut ui = EventDraft::new(EventId::UI_CLICK, EventPhase::End);
    ui.source_entity = entity;
    queue.push(ui).unwrap();

    // Drain only Tween (block 4).
    let mut out = [FfiEngineEvent::default(); 4];
    let tween_mask = EventBlock::mask_for(EventId::TWEEN_OUTPUT);
    let tween_info = queue.read_batch(
        EventDrainQuery {
            domain_mask: tween_mask,
            flags: DRAIN_FLAG_ADVANCE_CURSOR,
            ..Default::default()
        },
        &mut out,
        &mut [],
    );
    assert_eq!(tween_info.read_count, 1);
    assert_eq!(out[0].event_id, EventId::TWEEN_OUTPUT.0);
    assert_eq!(out[0].f32_0, 7.5);

    // Remaining drain across all domains still receives Physics and UI in order, without Tween replay.
    let all_info = queue.read_batch(
        EventDrainQuery {
            domain_mask: EventBlock::ALL_MASK,
            flags: DRAIN_FLAG_ADVANCE_CURSOR,
            ..Default::default()
        },
        &mut out,
        &mut [],
    );
    assert_eq!(all_info.read_count, 2);
    assert_eq!(out[0].event_id, EventId::PHYSICS3D_TRIGGER.0);
    assert_eq!(out[1].event_id, EventId::UI_CLICK.0);

    // Non-draining UI cursor read from 0 still observes the retained UI event.
    let ui_info = queue.read_batch(
        EventDrainQuery {
            domain_mask: EventBlock::mask_for(EventId::UI_CLICK),
            cursor: 0,
            flags: 0,
            ..Default::default()
        },
        &mut out,
        &mut [],
    );
    assert_eq!(ui_info.read_count, 1);
    assert_eq!(out[0].event_id, EventId::UI_CLICK.0);
}

#[test]
fn non_draining_cursor_reports_overrun_after_frame_window_retires() {
    let mut queue = EngineEventQueue::new();
    for frame_num in 0..=4 {
        queue.begin_frame();
        let mut draft = EventDraft::new(EventId::UI_CLICK, EventPhase::End);
        draft.u32_0 = frame_num;
        queue.push(draft).unwrap();
    }

    let mut out = [FfiEngineEvent::default(); 4];
    let info = queue.read_batch(
        EventDrainQuery {
            domain_mask: EventBlock::mask_for(EventId::UI_CLICK),
            cursor: 0,
            flags: 0,
            ..Default::default()
        },
        &mut out,
        &mut [],
    );
    assert_eq!(info.status_flags, BATCH_STATUS_CURSOR_OVERRUN);
    assert_eq!(info.oldest_available, 1);

    let future = queue.read_batch(
        EventDrainQuery {
            domain_mask: EventBlock::ALL_MASK,
            cursor: 999,
            flags: 0,
            ..Default::default()
        },
        &mut out,
        &mut [],
    );
    assert_eq!(future.status_flags, BATCH_STATUS_INVALID_CURSOR);
}

#[test]
fn arena_buffer_truncation_reports_insufficient_buffer_and_preserves_cursor() {
    let mut queue = EngineEventQueue::new();
    queue
        .push_with_arena(EventDraft::new(EventId::NET_ERROR, EventPhase::Cancel), |w| {
            w.write_str("connection timed out")
        })
        .unwrap();

    let mut out = [FfiEngineEvent::default(); 2];
    let mut tiny = [0u8; 4];
    let probe = queue.read_batch(
        EventDrainQuery {
            domain_mask: EventBlock::ALL_MASK,
            flags: DRAIN_FLAG_ADVANCE_CURSOR,
            ..Default::default()
        },
        &mut out,
        &mut tiny,
    );
    assert_eq!(probe.read_count, 0);
    assert_ne!(probe.status_flags & BATCH_STATUS_INSUFFICIENT_BUFFER, 0);
    assert!(probe.arena_written > 4);

    let mut arena = vec![0u8; probe.arena_written as usize];
    let ok = queue.read_batch(
        EventDrainQuery {
            domain_mask: EventBlock::ALL_MASK,
            flags: DRAIN_FLAG_ADVANCE_CURSOR,
            ..Default::default()
        },
        &mut out,
        &mut arena,
    );
    assert_eq!(ok.read_count, 1);
    let mut reader = ArenaReader::new(&arena[..ok.arena_written as usize]);
    assert_eq!(reader.read_str(), Some("connection timed out"));
}

#[test]
fn value_binary_codec_round_trips_all_canonical_shapes() {
    let values = [
        Value::Bool(true),
        Value::Int(-42),
        Value::Float(3.5),
        Value::Vec2(Vector2::new(1.0, -2.0)),
        Value::Vec3(Vector3::new(1.0, 2.0, 3.0)),
        Value::Vec4(Vector4::new(1.0, 2.0, 3.0, 4.0)),
        Value::Quat(Quaternion::new(0.0, 0.0, 0.0, 1.0)),
        Value::Color(Color::new(0.1, 0.2, 0.3, 0.9)),
        Value::Length(Length::percent(75.0)),
        Value::Asset(AssetId::from_uuid(Uuid::from_bytes([7; 16]))),
        Value::Id(0xDEAD_BEEF),
        Value::String(String::from("acacia")),
        Value::List(vec![Value::Int(1), Value::String(String::from("nested"))]),
    ];
    for (index, expected) in values.iter().enumerate() {
        assert_eq!(expected.shape(), ValueShape::ALL[index]);
        let mut buf = Vec::new();
        {
            let mut writer = ArenaWriter::new(&mut buf, 4096);
            assert!(encode_value(expected, &mut writer));
        }
        let mut reader = ArenaReader::new(&buf);
        let decoded = decode_value(&mut reader).expect("decode value");
        assert_eq!(&decoded, expected);
        assert_eq!(reader.remaining(), 0);
    }
}

fn queue_entity_bits(entity: Entity) -> u64 {
    crate::queue::entity_to_u64(entity)
}

#[test]
fn all_ten_domain_blocks_round_trip_through_single_queue_in_order() {
    let mut queue = EngineEventQueue::new();
    let entity = Entity::new(42, 3);

    let mut tag = EventDraft::new(EventId::ANIMATION_TAG, EventPhase::Start);
    tag.source_entity = entity;

    let mut drafts = [
        (EventDraft::new(EventId::APP_FOCUS_GAINED, EventPhase::Start), None),
        (
            EventDraft::new(EventId::INPUT_SCHEME_CHANGED, EventPhase::End),
            Some("Gamepad"),
        ),
        (
            EventDraft {
                f32_0: 12.5,
                f32_1: 4.0,
                ..EventDraft::new(EventId::PHYSICS2D_JOINT_BROKEN, EventPhase::End)
            },
            None,
        ),
        (
            EventDraft {
                f32_0: 33.0,
                f32_1: 7.5,
                ..EventDraft::new(EventId::PHYSICS3D_JOINT_BROKEN, EventPhase::End)
            },
            None,
        ),
        (EventDraft::new(EventId::TWEEN_COMPLETED, EventPhase::End), None),
        (EventDraft::new(EventId::UI_CLICK, EventPhase::End), Some("ui-click")),
        (tag, Some("HitBox")),
        (EventDraft::new(EventId::AUDIO_BEAT, EventPhase::End), None),
        (EventDraft::new(EventId::PARTICLE_FINISHED_2D, EventPhase::End), None),
        (EventDraft::new(EventId::VIDEO_READY, EventPhase::Start), None),
        (
            EventDraft::new(EventId::NET_CONNECTED, EventPhase::Start),
            Some("127.0.0.1"),
        ),
    ];
    for (draft, text) in &mut drafts {
        match text {
            Some(s) => queue.push_with_arena(*draft, |w| w.write_str(s)).unwrap(),
            None => queue.push(*draft).unwrap(),
        };
    }

    let mut out = [FfiEngineEvent::default(); 16];
    let mut arena = [0u8; 512];
    let info = queue.read_batch(
        EventDrainQuery {
            domain_mask: EventBlock::ALL_MASK,
            flags: DRAIN_FLAG_ADVANCE_CURSOR,
            ..Default::default()
        },
        &mut out,
        &mut arena,
    );
    assert_eq!(info.read_count, 11);
    let blocks: Vec<usize> = out[..11]
        .iter()
        .map(|r| EventId::from_raw(r.event_id).block_index())
        .collect();
    assert_eq!(blocks, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9]);
    assert_eq!(out[2].f32_0, 12.5);
    assert_eq!(out[3].f32_0, 33.0);
    assert_eq!(out[6].source_entity, queue_entity_bits(entity));

    let tag_slice = &arena[out[6].payload_offset as usize..(out[6].payload_offset + out[6].payload_len) as usize];
    assert_eq!(ArenaReader::new(tag_slice).read_str(), Some("HitBox"));
}
