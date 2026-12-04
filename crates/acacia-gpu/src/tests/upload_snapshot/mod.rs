use super::*;

#[test]
fn update_reports_only_byte_changes() {
    let mut snapshot = UploadSnapshot::default();

    assert!(snapshot.update(&[]));
    assert!(!snapshot.update(&[]));
    assert!(snapshot.update(&[1, 2, 3]));
    assert!(!snapshot.update(&[1, 2, 3]));
    assert!(snapshot.update(&[1, 2, 4]));
}

#[test]
fn grow_capacity_pow2_starts_at_floor_and_doubles() {
    // The cases that grow come first: a loop that stops at the wrong bound
    // then fails on them rather than spinning on a case that needs no growth.
    assert_eq!(grow_capacity_pow2(0, 65, 64), 128);
    assert_eq!(grow_capacity_pow2(128, 129, 64), 256);
    assert_eq!(grow_capacity_pow2(256, 1000, 64), 1024);
    assert_eq!(grow_capacity_pow2(0, 1, 64), 64);
    assert_eq!(grow_capacity_pow2(0, 64, 64), 64);
    assert_eq!(grow_capacity_pow2(256, 100, 64), 256);
}
