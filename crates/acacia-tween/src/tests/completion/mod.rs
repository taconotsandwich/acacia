use super::*;

#[test]
fn reserve_on_full_table_returns_sentinel() {
    let mut t = CompletionTable::new(0);
    assert_eq!(t.reserve(7), u32::MAX);
    assert_eq!(t.live(), 0);
    assert_eq!(t.capacity(), 0);
}

#[test]
fn reserve_take_round_trip_tracks_live() {
    let mut t = CompletionTable::new(2);
    assert_eq!(t.capacity(), 2);
    assert_eq!(t.live(), 0);

    let i = t.reserve(42);
    assert_ne!(i, u32::MAX);
    assert_eq!(t.live(), 1);

    assert_eq!(t.take(i), Some(42));
    assert_eq!(t.live(), 0);
}

#[test]
fn take_out_of_range_returns_none() {
    let mut t = CompletionTable::new(2);
    assert_eq!(t.take(5), None);
}
