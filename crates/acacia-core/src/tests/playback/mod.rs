use super::*;
use uuid::Uuid;

fn begun(table: &mut PlaybackTable, owner: u64) -> PlaybackHandle {
    let handle = table.issue();
    assert!(table.begin(handle, PlaybackOwner::from_raw(owner)));
    handle
}

fn finished(table: &mut PlaybackTable) -> PlaybackHandle {
    let handle = begun(table, 0);
    assert!(table.finish(handle, PlaybackResult::Completed));
    handle
}

#[test]
fn a_record_remembers_its_owner_until_released() {
    let mut table = PlaybackTable::new();
    let handle = begun(&mut table, 7);
    assert_eq!(table.owner(handle), PlaybackOwner::from_raw(7));
    table.finish(handle, PlaybackResult::Completed);
    assert_eq!(table.owner(handle), PlaybackOwner::from_raw(7));
    table.release(handle);
    assert_eq!(table.owner(handle), PlaybackOwner::NONE);
    assert_eq!(table.owner(PlaybackHandle::INVALID), PlaybackOwner::NONE);
}

#[test]
fn handles_are_unique_nonzero_and_read_active_while_queued() {
    let table = PlaybackTable::new();
    let first = table.issue();
    let second = table.issue();
    assert!(first.is_valid());
    assert_ne!(first, second);
    assert_eq!(table.state(first).result, PlaybackResult::Active);
    assert_eq!(table.state(first).contribution, PlaybackContribution::None);
    assert_eq!(table.state(PlaybackHandle::INVALID), PlaybackStatus::UNKNOWN);
    assert_eq!(
        table.state(PlaybackHandle::from_raw(second.value() + 1)),
        PlaybackStatus::UNKNOWN
    );
}

#[test]
fn next_id_is_the_handle_the_table_issues_next() {
    let table = PlaybackTable::new();
    assert_eq!(table.next_id(), 1);
    let first = table.issue();
    table.issue();
    assert_eq!(first.value(), 1);
    assert_eq!(table.next_id(), 3);
}

#[test]
fn a_copy_equals_its_table_until_the_table_issues_a_handle() {
    let table = PlaybackTable::new();
    let copy = table.clone();
    assert_eq!(copy, table);
    table.issue();
    assert_ne!(copy, table);
    assert_eq!(table.clone(), table);
}

#[test]
fn begin_refuses_handles_it_did_not_issue_or_already_saw() {
    let mut table = PlaybackTable::new();
    assert!(!table.begin(PlaybackHandle::INVALID, PlaybackOwner::NONE));
    assert!(!table.begin(PlaybackHandle::from_raw(1), PlaybackOwner::NONE));
    let handle = table.issue();
    assert!(table.begin(handle, PlaybackOwner::NONE));
    assert!(!table.begin(handle, PlaybackOwner::NONE));
}

#[test]
fn a_queued_handle_passed_over_by_a_later_begin_reads_unknown() {
    let mut table = PlaybackTable::new();
    let dropped = table.issue();
    let later = table.issue();
    assert!(table.begin(later, PlaybackOwner::NONE));
    assert_eq!(table.state(dropped), PlaybackStatus::UNKNOWN);
}

#[test]
fn the_first_terminal_result_is_final_and_contribution_is_separate() {
    let mut table = PlaybackTable::new();
    let handle = begun(&mut table, 0);
    table.set_contribution(handle, PlaybackContribution::Active);
    assert!(table.finish(handle, PlaybackResult::Cancelled));
    table.set_contribution(handle, PlaybackContribution::Outgoing);
    assert!(!table.finish(handle, PlaybackResult::Completed));
    assert_eq!(
        table.state(handle),
        PlaybackStatus {
            result: PlaybackResult::Cancelled,
            contribution: PlaybackContribution::Outgoing,
        }
    );
}

#[test]
fn results_stay_until_retention_is_exceeded_then_read_unknown_oldest_first() {
    let mut table = PlaybackTable::new();
    let oldest = finished(&mut table);
    let next = finished(&mut table);
    for _ in 2..PLAYBACK_RESULT_RETENTION {
        finished(&mut table);
    }
    assert_eq!(table.state(oldest).result, PlaybackResult::Completed);
    let running = begun(&mut table, 0);
    finished(&mut table);
    assert_eq!(table.state(oldest), PlaybackStatus::UNKNOWN);
    assert_eq!(table.state(next).result, PlaybackResult::Completed);
    assert_eq!(table.state(running).result, PlaybackResult::Active);
    assert!(table.is_valid());
}

#[test]
fn eviction_follows_finish_order_not_handle_order() {
    let mut table = PlaybackTable::new();
    let early = begun(&mut table, 0);
    let late = finished(&mut table);
    assert!(table.finish(early, PlaybackResult::Interrupted));
    for _ in 2..=PLAYBACK_RESULT_RETENTION {
        finished(&mut table);
    }
    assert_eq!(table.state(late), PlaybackStatus::UNKNOWN);
    assert_eq!(table.state(early).result, PlaybackResult::Interrupted);
}

#[test]
fn releasing_reclaims_a_result_and_a_running_playback_leaves_no_record() {
    let mut table = PlaybackTable::new();
    let done = finished(&mut table);
    table.release(done);
    assert_eq!(table.state(done), PlaybackStatus::UNKNOWN);
    assert!(table.records.is_empty());

    let running = begun(&mut table, 0);
    table.release(running);
    assert_eq!(table.state(running), PlaybackStatus::UNKNOWN);
    assert_eq!(table.records.len(), 1);
    assert!(table.finish(running, PlaybackResult::Completed));
    assert!(table.records.is_empty());
    assert_eq!(table.state(running), PlaybackStatus::UNKNOWN);
}

#[test]
fn a_reading_that_saw_a_playback_run_learns_how_its_release_ended_it() {
    fn seen(handle: PlaybackHandle, result: PlaybackResult) -> PlaybackRow {
        PlaybackRow {
            handle,
            owner: PlaybackOwner::NONE,
            asset: None,
            source_node: None,
            time: Some(0.5),
            progress: None,
            phase: PlaybackPhase::Playing,
            result,
            contribution: PlaybackContribution::Active,
        }
    }

    let mut table = PlaybackTable::new();
    let owner = PlaybackOwner::from_raw(7);
    let stopped = begun(&mut table, 7);
    let released = begun(&mut table, 8);
    let given_up = begun(&mut table, 9);
    let running = begun(&mut table, 10);
    let unseen = begun(&mut table, 11);
    table.release(unseen);
    assert!(table.finish(unseen, PlaybackResult::Completed));
    let previous = [
        seen(stopped, PlaybackResult::Active),
        seen(released, PlaybackResult::Active),
        seen(given_up, PlaybackResult::Active),
        seen(running, PlaybackResult::Active),
    ];

    assert!(table.finish(stopped, PlaybackResult::Cancelled));
    table.release_owner(owner);
    assert!(table.finish(released, PlaybackResult::Interrupted));
    table.release(released);
    table.release(given_up);
    assert!(table.finish(given_up, PlaybackResult::Completed));
    assert_eq!(table.state(stopped), PlaybackStatus::UNKNOWN);
    assert_eq!(table.state(released), PlaybackStatus::UNKNOWN);

    let rows: Vec<PlaybackRow> = table.reclaimed_since(&previous).collect();
    let results: Vec<_> = rows.iter().map(|row| (row.handle, row.result)).collect();
    assert_eq!(
        results,
        [
            (stopped, PlaybackResult::Cancelled),
            (released, PlaybackResult::Interrupted),
            (given_up, PlaybackResult::Completed),
        ]
    );
    assert_eq!(rows[0].time, Some(0.5));
    assert_eq!(rows[0].phase, PlaybackPhase::Ended);
    assert_eq!(rows[0].contribution, PlaybackContribution::None);

    assert_eq!(table.reclaimed_since(&rows).count(), 0, "read once");
    assert!(table.is_valid());
}

#[test]
fn reclaimed_results_keep_only_the_latest() {
    let mut table = PlaybackTable::new();
    let oldest = finished(&mut table);
    table.release(oldest);
    for _ in 0..PLAYBACK_RESULT_RETENTION {
        let handle = finished(&mut table);
        table.release(handle);
    }
    assert_eq!(table.reclaimed.len(), PLAYBACK_RESULT_RETENTION);
    assert!(table.reclaimed.iter().all(|(handle, _)| *handle != oldest));
    assert!(table.is_valid());
}

#[test]
fn releasing_an_owner_touches_only_that_owner() {
    let mut table = PlaybackTable::new();
    let owned_running = begun(&mut table, 7);
    let owned_done = begun(&mut table, 7);
    assert!(table.finish(owned_done, PlaybackResult::Completed));
    let other = begun(&mut table, 8);

    let owner = PlaybackOwner::from_raw(7);
    assert_eq!(table.active_owned_by(owner).collect::<Vec<_>>(), [owned_running]);
    table.release_owner(owner);
    assert_eq!(table.state(owned_running), PlaybackStatus::UNKNOWN);
    assert_eq!(table.state(owned_done), PlaybackStatus::UNKNOWN);
    assert_eq!(table.state(other).result, PlaybackResult::Active);
    assert_eq!(table.records.len(), 2);
}

#[test]
fn a_decoded_table_must_be_consistent() {
    let mut table = PlaybackTable::new();
    finished(&mut table);
    assert!(table.is_valid());

    let mut zero_handle = table.clone();
    zero_handle.records[0].handle = PlaybackHandle::INVALID;
    assert!(!zero_handle.is_valid());

    let mut future = table.clone();
    future.records[0].handle = PlaybackHandle::from_raw(99);
    assert!(!future.is_valid());

    let mut unordered = table.clone();
    unordered.records[0].finish_order = 0;
    assert!(!unordered.is_valid());

    let mut no_next = table.clone();
    no_next.next = NextHandle(AtomicU64::new(0));
    assert!(!no_next.is_valid());

    let mut reclaimed_future = table.clone();
    reclaimed_future
        .reclaimed
        .push((PlaybackHandle::from_raw(99), PlaybackResult::Completed));
    assert!(!reclaimed_future.is_valid());

    let mut reclaimed_running = table.clone();
    reclaimed_running
        .reclaimed
        .push((PlaybackHandle::from_raw(1), PlaybackResult::Active));
    assert!(!reclaimed_running.is_valid());
}

#[test]
fn stop_modes_decode_from_their_raw_values() {
    assert_eq!(PlaybackStop::from_raw(0), Some(PlaybackStop::BlendOut));
    assert_eq!(PlaybackStop::from_raw(1), Some(PlaybackStop::Immediate));
    assert_eq!(PlaybackStop::from_raw(2), None);
}

const ENTITY: Uuid = Uuid::from_u128(1);

fn row(handle: PlaybackHandle, result: PlaybackResult) -> PlaybackRow {
    PlaybackRow {
        handle,
        owner: PlaybackOwner::NONE,
        asset: None,
        source_node: None,
        time: None,
        progress: None,
        phase: PlaybackPhase::Playing,
        result,
        contribution: PlaybackContribution::Active,
    }
}

fn events(history: &PlaybackHistory) -> Vec<PlaybackHistoryEvent> {
    history.entries().into_iter().map(|entry| entry.event).collect()
}

#[test]
fn entries_list_what_the_table_remembers_in_handle_order() {
    let mut table = PlaybackTable::new();
    let running = begun(&mut table, 7);
    let done = finished(&mut table);
    table.set_contribution(running, PlaybackContribution::Outgoing);
    let entries: Vec<PlaybackEntry> = table.entries().collect();
    assert_eq!(
        entries,
        [
            PlaybackEntry {
                handle: running,
                owner: PlaybackOwner::from_raw(7),
                result: PlaybackResult::Active,
                contribution: PlaybackContribution::Outgoing,
            },
            PlaybackEntry {
                handle: done,
                owner: PlaybackOwner::NONE,
                result: PlaybackResult::Completed,
                contribution: table.state(done).contribution,
            },
        ]
    );
}

#[test]
fn a_released_playback_lists_until_it_ends() {
    let mut table = PlaybackTable::new();
    let handle = begun(&mut table, 0);
    table.release(handle);
    assert_eq!(table.state(handle), PlaybackStatus::UNKNOWN);
    assert_eq!(table.entries().count(), 1);
    table.finish(handle, PlaybackResult::Completed);
    assert_eq!(table.entries().count(), 0);
}

#[test]
fn a_history_records_a_start_and_one_end() {
    let handle = PlaybackHandle::from_raw(1);
    let mut history = PlaybackHistory::default();
    let active = [row(handle, PlaybackResult::Active)];
    let done = [row(handle, PlaybackResult::Completed)];
    history.observe(1, ENTITY, &[], &active);
    history.observe(2, ENTITY, &active, &active);
    history.observe(3, ENTITY, &active, &done);
    history.observe(4, ENTITY, &done, &done);
    assert_eq!(
        events(&history),
        [
            PlaybackHistoryEvent::Started {
                handle,
                owner: PlaybackOwner::NONE,
                asset: None,
            },
            PlaybackHistoryEvent::Ended {
                handle,
                result: PlaybackResult::Completed,
            },
        ]
    );
    assert_eq!(
        history
            .entries()
            .iter()
            .map(|entry| (entry.sequence, entry.frame, entry.entity))
            .collect::<Vec<_>>(),
        [(0, 1, ENTITY), (1, 3, ENTITY)]
    );
}

#[test]
fn a_playback_seen_ended_at_once_records_both() {
    let handle = PlaybackHandle::from_raw(1);
    let mut history = PlaybackHistory::default();
    history.observe(1, ENTITY, &[], &[row(handle, PlaybackResult::Rejected)]);
    assert_eq!(
        events(&history)[1],
        PlaybackHistoryEvent::Ended {
            handle,
            result: PlaybackResult::Rejected,
        }
    );
}

#[test]
fn a_running_playback_that_stops_listing_ends_unknown() {
    let handle = PlaybackHandle::from_raw(1);
    let mut history = PlaybackHistory::default();
    let finished = [row(PlaybackHandle::from_raw(2), PlaybackResult::Completed)];
    history.observe(1, ENTITY, &[row(handle, PlaybackResult::Active)], &[]);
    history.observe(2, ENTITY, &finished, &[]);
    assert_eq!(
        events(&history),
        [PlaybackHistoryEvent::Ended {
            handle,
            result: PlaybackResult::Unknown,
        }]
    );
}

#[test]
fn an_animator_leaving_loses_what_it_ran_and_tears_down() {
    let handle = PlaybackHandle::from_raw(1);
    let done = PlaybackHandle::from_raw(2);
    let mut history = PlaybackHistory::default();
    history.observe_gone(
        9,
        ENTITY,
        &[
            row(handle, PlaybackResult::Active),
            row(done, PlaybackResult::Completed),
        ],
    );
    assert_eq!(
        events(&history),
        [
            PlaybackHistoryEvent::Ended {
                handle,
                result: PlaybackResult::TargetLost,
            },
            PlaybackHistoryEvent::TornDown,
        ]
    );
}

#[test]
fn a_history_keeps_only_its_newest_entries() {
    let mut history = PlaybackHistory::default();
    for frame in 0..(PLAYBACK_HISTORY_CAPACITY as u64 + 3) {
        history.push(frame, ENTITY, PlaybackHistoryEvent::TornDown);
    }
    let entries = history.entries();
    assert_eq!(entries.len(), PLAYBACK_HISTORY_CAPACITY);
    assert_eq!(entries[0].sequence, 3);
    assert_eq!(
        entries.last().map(|entry| entry.sequence),
        Some(PLAYBACK_HISTORY_CAPACITY as u64 + 2)
    );
}
