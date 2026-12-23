use alloc::vec::Vec;

use crate::{
    DRAIN_FLAG_ADVANCE_CURSOR, EngineEventQueue, EventBlock, EventDraft, EventDrainQuery, EventId, EventPhase,
    FfiEngineEvent, FfiEngineEventBatchInfo,
};

fn drain(
    queue: &mut EngineEventQueue,
    domain_mask: u32,
    out: &mut [FfiEngineEvent],
    arena: &mut [u8],
) -> FfiEngineEventBatchInfo {
    let query = EventDrainQuery {
        domain_mask,
        flags: DRAIN_FLAG_ADVANCE_CURSOR,
        ..Default::default()
    };
    queue.read_batch(query, out, arena)
}

#[test]
fn begin_frame_moves_the_open_frame_that_new_events_carry() {
    let mut queue = EngineEventQueue::new();
    assert_eq!(queue.frame(), 0);
    queue.begin_frame();
    queue.begin_frame();
    assert_eq!(queue.frame(), 2);

    queue.push(EventDraft::new(EventId::UI_RESET, EventPhase::End)).unwrap();
    let mut out = [FfiEngineEvent::default(); 1];
    assert_eq!(drain(&mut queue, EventBlock::ALL_MASK, &mut out, &mut []).read_count, 1);
    assert_eq!(out[0].frame, 2);
}

#[test]
fn a_drained_event_without_payload_points_at_the_start_of_the_arena() {
    let mut queue = EngineEventQueue::new();
    queue
        .push_with_arena(EventDraft::new(EventId::NET_ERROR, EventPhase::Cancel), |writer| {
            writer.write_str("lost")
        })
        .unwrap();
    queue
        .push(EventDraft::new(EventId::NET_CONNECTED, EventPhase::Start))
        .unwrap();

    let mut out = [FfiEngineEvent::default(); 2];
    let mut arena = [0u8; 16];
    let info = drain(&mut queue, EventBlock::ALL_MASK, &mut out, &mut arena);

    assert_eq!((info.read_count, info.arena_written), (2, 8));
    assert_eq!((out[0].payload_offset, out[0].payload_len), (0, 8));
    assert_eq!((out[1].payload_offset, out[1].payload_len), (0, 0));
}

#[test]
fn an_update_after_its_key_was_drained_is_a_new_event() {
    let mut queue = EngineEventQueue::new();
    let first = EventDraft {
        f32_0: 1.0,
        ..EventDraft::new(EventId::UI_HOVER, EventPhase::Update)
    };
    let first_sequence = queue.push(first).unwrap();
    let mut out = [FfiEngineEvent::default(); 2];
    assert_eq!(drain(&mut queue, EventBlock::ALL_MASK, &mut out, &mut []).read_count, 1);

    let second_sequence = queue.push(EventDraft { f32_0: 2.0, ..first }).unwrap();

    assert_eq!(second_sequence, first_sequence + 1);
    let info = drain(&mut queue, EventBlock::ALL_MASK, &mut out, &mut []);
    assert_eq!(info.read_count, 1);
    assert_eq!((out[0].sequence, out[0].f32_0), (second_sequence, 2.0));
}

#[test]
fn retained_len_counts_the_events_of_every_retained_frame() {
    let mut queue = EngineEventQueue::new();
    assert_eq!(queue.retained_len(), 0);
    queue.push(EventDraft::new(EventId::UI_RESET, EventPhase::End)).unwrap();
    queue.push(EventDraft::new(EventId::UI_CLICK, EventPhase::End)).unwrap();
    queue.begin_frame();
    queue.push(EventDraft::new(EventId::UI_RESET, EventPhase::End)).unwrap();
    assert_eq!(queue.retained_len(), 3);

    for _ in 0..3 {
        queue.begin_frame();
    }

    assert_eq!(queue.retained_len(), 1, "the first frame left the window");
}

#[test]
fn unread_counts_follow_each_domains_drain_cursor() {
    let mut queue = EngineEventQueue::new();
    queue
        .push(EventDraft::new(EventId::TWEEN_COMPLETED, EventPhase::End))
        .unwrap();
    queue.push(EventDraft::new(EventId::UI_CLICK, EventPhase::End)).unwrap();
    queue.push(EventDraft::new(EventId::UI_RESET, EventPhase::End)).unwrap();
    assert_eq!(queue.unread_len(EventBlock::ALL_MASK), 3);
    assert_eq!(queue.unread_len(EventBlock::TWEEN_MASK), 1);
    assert_eq!(queue.unread_len(EventBlock::UI_MASK), 2);
    let clicks = queue.unread_count_matching(EventBlock::UI_MASK, |record| record.event_id == EventId::UI_CLICK.0);
    assert_eq!(clicks, 1);

    let mut out = [FfiEngineEvent::default(); 4];
    drain(&mut queue, EventBlock::TWEEN_MASK, &mut out, &mut []);

    assert_eq!(queue.unread_len(EventBlock::TWEEN_MASK), 0);
    assert_eq!(queue.unread_len(EventBlock::UI_MASK), 2);
    assert_eq!(queue.unread_len(EventBlock::ALL_MASK), 2);
}

#[test]
fn map_open_domain_rewrites_only_the_unread_events_of_its_domains() {
    let mut queue = EngineEventQueue::new();
    queue.push(EventDraft::new(EventId::UI_CLICK, EventPhase::End)).unwrap();
    let mut out = [FfiEngineEvent::default(); 4];
    drain(&mut queue, EventBlock::UI_MASK, &mut out, &mut []);
    queue
        .push(EventDraft::new(EventId::TWEEN_COMPLETED, EventPhase::End))
        .unwrap();
    queue.push(EventDraft::new(EventId::UI_RESET, EventPhase::End)).unwrap();

    queue.map_open_domain(EventBlock::UI_MASK, |record| record.u32_0 = 7);

    let history = EventDrainQuery {
        domain_mask: EventBlock::ALL_MASK,
        cursor: 0,
        ..Default::default()
    };
    let info = queue.read_batch(history, &mut out, &mut []);
    assert_eq!(info.read_count, 3);
    let marks: Vec<(EventId, u32)> = out[..3]
        .iter()
        .map(|record| (EventId(record.event_id), record.u32_0))
        .collect();
    assert_eq!(
        marks,
        [
            (EventId::UI_CLICK, 0),
            (EventId::TWEEN_COMPLETED, 0),
            (EventId::UI_RESET, 7)
        ]
    );
}

fn hover_update(subject: u64) -> EventDraft {
    EventDraft {
        subject_u64: subject,
        ..EventDraft::new(EventId::UI_HOVER, EventPhase::Update)
    }
}

#[test]
fn updates_that_merge_past_the_arena_size_leave_room_for_other_events() {
    let mut queue = EngineEventQueue::new();
    let payload = [7u8; 1024];
    let pushes = crate::MAX_FRAME_ARENA_BYTES / payload.len() + 8;
    let mut sequences = alloc::collections::BTreeSet::new();
    for push in 0..pushes {
        let sequence = queue
            .push_with_arena(hover_update(1), |writer| writer.write_bytes(&payload))
            .unwrap_or_else(|| panic!("update {push} of {pushes} was refused although every update merged"));
        sequences.insert(sequence);
    }

    let other = queue.push_with_arena(EventDraft::new(EventId::NET_ERROR, EventPhase::Cancel), |writer| {
        writer.write_str("lost")
    });

    assert_eq!(sequences.len(), 1, "the updates merge into one event");
    assert!(
        other.is_some(),
        "the payloads merged updates replaced still fill the arena"
    );
}

#[test]
fn reclaiming_replaced_payloads_keeps_every_payload_a_record_points_at() {
    let mut queue = EngineEventQueue::new();
    queue
        .push_with_arena(EventDraft::new(EventId::NET_ERROR, EventPhase::Cancel), |writer| {
            writer.write_bytes(b"before")
        })
        .unwrap();
    queue
        .push_with_arena(hover_update(3), |writer| writer.write_bytes(b"read"))
        .unwrap();
    let mut out = [FfiEngineEvent::default(); 2];
    let mut arena = [0u8; 64];
    assert_eq!(
        drain(&mut queue, EventBlock::ALL_MASK, &mut out, &mut arena).read_count,
        2
    );
    queue
        .push_with_arena(hover_update(3), |writer| writer.write_bytes(b"unread"))
        .unwrap();

    let rounds = crate::MAX_FRAME_ARENA_BYTES / 1024;
    for round in 0..rounds {
        for subject in [1u64, 2] {
            let payload = [(round % 251) as u8 + subject as u8; 1024];
            queue
                .push_with_arena(hover_update(subject), |writer| writer.write_bytes(&payload))
                .unwrap_or_else(|| panic!("update {subject} of round {round} was refused"));
        }
    }
    let last = ((rounds - 1) % 251) as u8;

    let stored: Vec<(u16, u64, Vec<u8>)> = queue
        .iter_from(EventBlock::ALL_MASK, 0)
        .map(|entry| (entry.record.event_id, entry.record.subject_u64, entry.payload.to_vec()))
        .collect();
    assert_eq!(
        stored,
        [
            (EventId::NET_ERROR.0, 0, b"before".to_vec()),
            (EventId::UI_HOVER.0, 3, b"read".to_vec()),
            (EventId::UI_HOVER.0, 3, b"unread".to_vec()),
            (EventId::UI_HOVER.0, 1, [last + 1; 1024].to_vec()),
            (EventId::UI_HOVER.0, 2, [last + 2; 1024].to_vec()),
        ]
    );
    assert!(
        queue.open_arena_len() < crate::MAX_FRAME_ARENA_BYTES,
        "the arena kept the replaced payloads"
    );
}
