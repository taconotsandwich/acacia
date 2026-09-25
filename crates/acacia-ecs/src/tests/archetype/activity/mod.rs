use super::*;
use crate::change_detection::ChangeClock;

fn cursors(count: usize) -> Vec<ChangeCursor> {
    let clock = ChangeClock::new();
    (0..count).map(|_| clock.next()).collect()
}

fn filled(rows: usize, inactive: impl Fn(usize) -> bool) -> RowActivity {
    let mut activity = RowActivity::default();
    for row in 0..rows {
        activity.push(inactive(row), RowActivation::default());
    }
    activity
}

#[test]
fn push_and_set_track_bits_per_row() {
    let mut activity = filled(130, |row| row % 3 == 0);
    assert_eq!(activity.len(), 130);
    for row in 0..130 {
        assert_eq!(activity.inherited_inactive(row), row % 3 == 0, "row {row}");
    }
    activity.set_inherited_inactive(64, false);
    activity.set_inherited_inactive(65, true);
    assert!(!activity.inherited_inactive(64));
    assert!(activity.inherited_inactive(65));
}

#[test]
fn swap_remove_moves_last_row_bit_and_stamps() {
    let [first, second] = cursors(2)[..] else {
        unreachable!()
    };
    let mut activity = filled(65, |_| false);
    activity.set_inherited_inactive(64, true);
    activity.stamp_activated(64, first);
    activity.stamp_deactivated(64, second);

    activity.swap_remove(3);

    assert_eq!(activity.len(), 64);
    assert!(activity.inherited_inactive(3));
    assert_eq!(
        activity.activation(3),
        RowActivation {
            activated: first,
            deactivated: second,
        }
    );
    assert!(!activity.chunk_inherited_inactive(1));
}

#[test]
fn swap_remove_of_last_row_clears_its_bit() {
    let mut activity = filled(2, |row| row == 1);
    activity.swap_remove(1);
    activity.push(false, RowActivation::default());
    assert!(!activity.inherited_inactive(1));
}

#[test]
fn chunk_is_inherited_inactive_only_when_every_row_is() {
    let mut activity = filled(64 + 10, |_| true);
    assert!(activity.chunk_inherited_inactive(0));
    assert!(activity.chunk_inherited_inactive(1));
    assert!(!activity.chunk_inherited_inactive(2));

    activity.set_inherited_inactive(70, false);
    assert!(!activity.chunk_inherited_inactive(1));
    activity.set_inherited_inactive(70, true);
    activity.swap_remove(0);
    assert!(activity.chunk_inherited_inactive(0));
    assert!(activity.chunk_inherited_inactive(1));
}

#[test]
fn chunk_summaries_skip_stamps_older_than_the_read() {
    let [old, fresh] = cursors(2)[..] else {
        unreachable!()
    };
    let mut activity = filled(128, |_| false);
    activity.stamp_activated(5, old);
    activity.stamp_deactivated(70, fresh);

    let read = ChangeRead::new(old, fresh);
    assert!(!activity.activated_chunk_may_match(0, read));
    assert!(!activity.deactivated_chunk_may_match(0, read));
    assert!(activity.deactivated_chunk_may_match(1, read));
    assert!(!activity.activated_chunk_may_match(1, read));
    assert!(!activity.activated_chunk_may_match(2, read));
}
