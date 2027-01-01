use super::*;
use crate::change_detection::ChangeClock;

fn cursors(count: usize) -> Vec<ChangeCursor> {
    let clock = ChangeClock::from_cursor(ChangeCursor::START);
    (0..count).map(|_| clock.next()).collect()
}

fn filled(rows: usize, inactive: impl Fn(usize) -> bool) -> ActivityBits {
    let mut activity = ActivityBits::default();
    for row in 0..rows {
        activity.push(inactive(row), RowActivation::default());
    }
    activity
}

#[test]
fn push_and_set_track_bits_per_row() {
    let mut activity = filled(130, |row| row % 3 == 0);
    for row in 0..130 {
        assert_eq!(activity.inactive(row), row % 3 == 0, "row {row}");
    }
    activity.set_inactive(64, false);
    activity.set_inactive(65, true);
    assert!(!activity.inactive(64));
    assert!(activity.inactive(65));
}

#[test]
fn swap_remove_moves_last_row_bit_and_stamps() {
    let [first, second] = cursors(2)[..] else {
        unreachable!()
    };
    let mut activity = filled(65, |_| false);
    activity.set_inactive(64, true);
    activity.stamp(64, true, first);
    activity.stamp(64, false, second);

    activity.swap_remove(3);

    assert!(activity.inactive(3));
    assert_eq!(
        activity.activation(3),
        RowActivation {
            activated: first,
            deactivated: second,
        }
    );
    assert!(!activity.chunk_inactive(1));
}

#[test]
fn swap_remove_of_last_row_clears_its_bit() {
    let mut activity = filled(2, |row| row == 1);
    activity.swap_remove(1);
    activity.push(false, RowActivation::default());
    assert!(!activity.inactive(1));
}

#[test]
fn chunk_is_inactive_only_when_every_row_is() {
    let mut activity = filled(64 + 10, |_| true);
    assert!(activity.chunk_inactive(0));
    assert!(activity.chunk_inactive(1));
    assert!(!activity.chunk_inactive(2));

    activity.set_inactive(70, false);
    assert!(!activity.chunk_inactive(1));
    activity.set_inactive(70, true);
    activity.swap_remove(0);
    assert!(activity.chunk_inactive(0));
    assert!(activity.chunk_inactive(1));
}

#[test]
fn chunk_summaries_skip_stamps_older_than_the_read() {
    let [old, fresh] = cursors(2)[..] else { unreachable!() };
    let mut activity = filled(128, |_| false);
    activity.stamp(5, true, old);
    activity.stamp(70, false, fresh);

    let read = ChangeRead::new(old, fresh);
    assert!(!activity.activated_chunk_may_match(0, read));
    assert!(!activity.deactivated_chunk_may_match(0, read));
    assert!(activity.deactivated_chunk_may_match(1, read));
    assert!(!activity.activated_chunk_may_match(1, read));
    assert!(!activity.activated_chunk_may_match(2, read));
}

#[test]
fn chunk_has_an_inactive_row_until_the_last_one_is_cleared() {
    let mut activity = filled(64 + 10, |row| row == 70);
    assert!(!activity.chunk_any_inactive(0));
    assert!(activity.chunk_any_inactive(1));
    assert!(!activity.chunk_any_inactive(2));

    activity.set_inactive(70, false);
    assert!(!activity.chunk_any_inactive(1));
    activity.set_inactive(73, true);
    activity.swap_remove(73);
    assert!(!activity.chunk_any_inactive(1));
}

#[test]
fn the_track_summary_follows_the_latest_flip_of_each_kind() {
    let [first, second, third] = cursors(3)[..] else {
        unreachable!()
    };
    let mut activity = filled(65, |_| false);
    let after = |cursor| ChangeRead::new(cursor, third);
    assert!(!activity.activated_may_match(after(ChangeCursor::START)));
    assert!(!activity.deactivated_may_match(after(ChangeCursor::START)));

    activity.stamp(64, true, first);
    activity.stamp(2, false, second);

    assert!(activity.activated_may_match(after(ChangeCursor::START)));
    assert!(!activity.activated_may_match(after(first)));
    assert!(activity.deactivated_may_match(after(first)));
    assert!(!activity.deactivated_may_match(after(second)));
}

#[test]
fn a_chunk_that_empties_leaves_no_summary_to_the_rows_that_refill_it() {
    let [fresh] = cursors(1)[..] else { unreachable!() };
    let read = ChangeRead::new(ChangeCursor::START, fresh);
    let stamped = RowActivation {
        activated: fresh,
        deactivated: fresh,
    };
    let mut activity = filled(64, |_| false);
    activity.push(true, stamped);
    activity.push(true, stamped);

    activity.swap_remove(65);
    assert!(activity.activated_chunk_may_match(1, read) && activity.deactivated_chunk_may_match(1, read));
    assert!(activity.chunk_any_inactive(1));
    activity.swap_remove(64);
    activity.push(false, RowActivation::default());
    assert!(!activity.activated_chunk_may_match(1, read) && !activity.deactivated_chunk_may_match(1, read));
    assert!(!activity.chunk_any_inactive(1));
}
