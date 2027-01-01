use super::*;

#[test]
fn readers_commit_independently() {
    let clock = ChangeClock::from_cursor(ChangeCursor::START);
    let first = clock.next();
    let read = ChangeRead::new(ChangeCursor::START, first);
    let mut a = ChangeReader::from_start();
    let mut b = ChangeReader::from_start();

    assert!(read.contains(first));
    a.commit(read);

    assert_eq!(a.cursor(), first);
    assert_eq!(b.cursor(), ChangeCursor::START);
    b.commit(read);
    assert_eq!(b.cursor(), first);
}

#[test]
fn trackers_shrink_with_rows() {
    let mut trackers = ComponentChangeTrackers::new();
    trackers.push(RowChange {
        added: ChangeCursor(1),
        changed: ChangeCursor::START,
    });
    trackers.push(RowChange {
        added: ChangeCursor(2),
        changed: ChangeCursor(3),
    });

    trackers.swap_remove(0);

    assert_eq!(trackers.len(), 1);
    assert_eq!(
        trackers.get(0),
        RowChange {
            added: ChangeCursor(2),
            changed: ChangeCursor(3),
        }
    );
}

#[test]
fn candidate_chunks_skip_rows_older_than_reader() {
    let mut trackers = ComponentChangeTrackers::new();
    for row in 0..(CHANGE_CHUNK_ROWS * 3) {
        trackers.push(RowChange {
            added: ChangeCursor((row < CHANGE_CHUNK_ROWS) as u64),
            changed: ChangeCursor::START,
        });
    }
    trackers.mark_changed(CHANGE_CHUNK_ROWS * 2 + 3, ChangeCursor(9));

    let chunks: Vec<_> = trackers
        .candidate_chunks(ChangeRead::new(ChangeCursor(1), ChangeCursor(9)))
        .collect();
    assert_eq!(chunks, vec![(CHANGE_CHUNK_ROWS * 2)..(CHANGE_CHUNK_ROWS * 3)]);
}

#[test]
fn added_and_changed_chunk_summaries_are_independent() {
    let mut trackers = ComponentChangeTrackers::new();
    trackers.push(RowChange {
        added: ChangeCursor(5),
        changed: ChangeCursor::START,
    });

    let addition = ChangeRead::new(ChangeCursor(4), ChangeCursor(5));
    assert!(trackers.added_chunk_may_match(0, addition));
    assert!(!trackers.changed_chunk_may_match(0, addition));

    trackers.mark_changed(0, ChangeCursor(6));
    let mutation = ChangeRead::new(ChangeCursor(5), ChangeCursor(6));
    assert!(!trackers.added_chunk_may_match(0, mutation));
    assert!(trackers.changed_chunk_may_match(0, mutation));
}

#[test]
fn chunk_summary_is_conservative_past_read_through() {
    let mut trackers = ComponentChangeTrackers::new();
    trackers.push(RowChange {
        added: ChangeCursor(5),
        changed: ChangeCursor(5),
    });
    trackers.push(RowChange {
        added: ChangeCursor(20),
        changed: ChangeCursor(20),
    });

    let read = ChangeRead::new(ChangeCursor(4), ChangeCursor(10));
    assert!(trackers.added_chunk_may_match(0, read));
    assert!(trackers.changed_chunk_may_match(0, read));
}

#[test]
fn column_summaries_follow_additions_and_writes_in_any_chunk() {
    let mut trackers = ComponentChangeTrackers::new();
    let added_at = |cursor| RowChange {
        added: ChangeCursor(cursor),
        changed: ChangeCursor::START,
    };
    for _ in 0..(CHANGE_CHUNK_ROWS + 1) {
        trackers.push(added_at(1));
    }
    let after = |cursor| ChangeRead::new(ChangeCursor(cursor), ChangeCursor(9));
    assert!(trackers.added_may_match(after(0)));
    assert!(!trackers.added_may_match(after(1)));
    assert!(!trackers.changed_may_match(after(0)));

    trackers.mark_changed(CHANGE_CHUNK_ROWS, ChangeCursor(5));
    assert!(trackers.changed_may_match(after(4)));
    assert!(!trackers.changed_may_match(after(5)));
    trackers.mark_changed(0, ChangeCursor(3));
    assert!(
        trackers.changed_may_match(after(4)),
        "an older write leaves the latest one"
    );

    // A row moved from another table brings its own stamps.
    trackers.push(RowChange {
        added: ChangeCursor(6),
        changed: ChangeCursor(7),
    });
    assert!(trackers.added_may_match(after(5)));
    assert!(trackers.changed_may_match(after(6)));

    let copy = trackers.clone_deep();
    assert!(copy.added_may_match(after(5)) && !copy.added_may_match(after(6)));
    assert!(copy.changed_may_match(after(6)) && !copy.changed_may_match(after(7)));
}

#[test]
fn a_column_nothing_wrote_has_no_candidate_chunk() {
    let mut trackers = ComponentChangeTrackers::new();
    for _ in 0..(CHANGE_CHUNK_ROWS * 2) {
        trackers.push(RowChange {
            added: ChangeCursor(2),
            changed: ChangeCursor(4),
        });
    }
    let chunks = |after| {
        trackers
            .candidate_chunks(ChangeRead::new(ChangeCursor(after), ChangeCursor(9)))
            .count()
    };
    assert_eq!([chunks(1), chunks(3), chunks(4)], [2, 2, 0]);
}

#[test]
fn a_chunk_that_empties_leaves_no_summary_to_the_rows_that_refill_it() {
    let row = |cursor| RowChange {
        added: ChangeCursor(cursor),
        changed: ChangeCursor(cursor),
    };
    let mut trackers = ComponentChangeTrackers::new();
    for _ in 0..CHANGE_CHUNK_ROWS {
        trackers.push(row(1));
    }
    trackers.push(row(8));
    trackers.push(row(8));

    let read = ChangeRead::new(ChangeCursor(1), ChangeCursor(9));
    trackers.swap_remove(CHANGE_CHUNK_ROWS + 1);
    assert!(trackers.added_chunk_may_match(1, read) && trackers.changed_chunk_may_match(1, read));
    trackers.swap_remove(CHANGE_CHUNK_ROWS);
    trackers.push(row(1));
    assert!(!trackers.added_chunk_may_match(1, read) && !trackers.changed_chunk_may_match(1, read));

    trackers.push(row(8));
    trackers.swap_remove(0);
    assert!(
        trackers.added_chunk_may_match(0, read) && trackers.changed_chunk_may_match(0, read),
        "a row moved into a chunk brings its stamps"
    );
}
