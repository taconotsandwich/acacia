use crate::RangeInt;

#[test]
fn a_range_ends_after_its_last_index() {
    assert_eq!(RangeInt::new(5, 6).end(), 11);
    assert_eq!(RangeInt::default().end(), 0);
}
