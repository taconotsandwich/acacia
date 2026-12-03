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

    queue
        .push(EventDraft::new(EventId::UI_LAYOUT, EventPhase::End))
        .unwrap();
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
    queue
        .push(EventDraft::new(EventId::UI_LAYOUT, EventPhase::End))
        .unwrap();
    queue.push(EventDraft::new(EventId::UI_CLICK, EventPhase::End)).unwrap();
    queue.begin_frame();
    queue
        .push(EventDraft::new(EventId::UI_LAYOUT, EventPhase::End))
        .unwrap();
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
    queue
        .push(EventDraft::new(EventId::UI_LAYOUT, EventPhase::End))
        .unwrap();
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
    queue
        .push(EventDraft::new(EventId::UI_LAYOUT, EventPhase::End))
        .unwrap();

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
            (EventId::UI_LAYOUT, 7)
        ]
    );
}

#[cfg(feature = "std")]
mod thread_proxy {
    use core::mem::MaybeUninit;

    use crate::{
        EventDrainQuery, FfiEngineEvent, FfiEngineEventBatchInfo, read_thread_event_proxy, set_thread_event_proxy,
    };

    fn answer(
        query: EventDrainQuery,
        _: &mut [MaybeUninit<FfiEngineEvent>],
        _: &mut [MaybeUninit<u8>],
    ) -> Option<FfiEngineEventBatchInfo> {
        Some(FfiEngineEventBatchInfo {
            first_cursor: query.cursor,
            read_count: 3,
            ..Default::default()
        })
    }

    #[test]
    fn the_thread_proxy_answers_drains_until_it_is_handed_back() {
        let query = EventDrainQuery {
            cursor: 9,
            ..Default::default()
        };
        assert_eq!(read_thread_event_proxy(query, &mut [], &mut []), None);
        assert!(set_thread_event_proxy(Some(answer)).is_none());

        let info = read_thread_event_proxy(query, &mut [], &mut []).expect("the installed proxy answers");
        assert_eq!((info.first_cursor, info.read_count), (9, 3));

        let previous = set_thread_event_proxy(None).expect("the installed proxy is handed back");
        assert_eq!(previous(query, &mut [], &mut []), Some(info));
        assert_eq!(read_thread_event_proxy(query, &mut [], &mut []), None);
    }
}
