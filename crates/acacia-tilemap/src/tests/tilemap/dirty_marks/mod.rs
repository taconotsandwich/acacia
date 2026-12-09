use super::*;

#[test]
fn marks_are_deduplicated_and_revision_filtered() {
    let mut dirty = DirtyMarks::<u32>::all(1);
    dirty.mark(0, 2);
    dirty.mark(0, 3);
    dirty.mark(1, 4);

    assert_eq!(dirty.since(0), DirtyInvalidation::All);
    assert_eq!(dirty.since(1), DirtyInvalidation::Keys(vec![0, 1]));
    assert_eq!(dirty.since(3), DirtyInvalidation::Keys(vec![1]));
}

#[test]
fn marks_come_back_in_key_order() {
    let mut dirty = DirtyMarks::<u32>::all(1);
    dirty.mark(9, 2);
    dirty.mark(3, 3);
    dirty.mark(5, 4);

    assert_eq!(dirty.since(1), DirtyInvalidation::Keys(vec![3, 5, 9]));
}

#[test]
fn full_mark_supersedes_older_marks() {
    let mut dirty = DirtyMarks::<u32>::all(1);
    dirty.mark(0, 2);
    dirty.mark_all(3);

    assert_eq!(dirty.since(2), DirtyInvalidation::All);
    assert_eq!(dirty.since(3), DirtyInvalidation::None);
}

#[test]
fn revision_filter_handles_wraparound() {
    let mut dirty = DirtyMarks::<u32>::all(u64::MAX);
    dirty.mark(0, 1);

    assert_eq!(dirty.since(u64::MAX), DirtyInvalidation::Keys(vec![0]));
}

#[test]
fn a_revision_is_newer_up_to_half_the_counter_ahead() {
    assert!(revision_is_newer(u64::MAX / 2, 0));
    assert!(!revision_is_newer(u64::MAX / 2 + 1, 0));
    assert!(!revision_is_newer(7, 7));
}

#[cfg(feature = "render")]
#[test]
fn every_history_and_every_clone_of_one_is_its_own() {
    let first = DirtyHistory::new();
    let second = DirtyHistory::new();
    let clone = first.clone();

    assert_ne!(first.id(), second.id());
    assert_ne!(first.id(), clone.id());
    assert_ne!(second.id(), clone.id());
}
