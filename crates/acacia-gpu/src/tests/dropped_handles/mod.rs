use super::*;

struct Entry;

#[test]
fn clones_share_one_list_and_take_empties_it_in_push_order() {
    let dropped = DroppedHandles::<Entry>::new();
    let other = dropped.clone();
    let first = Handle::from_bits(1 << 32).unwrap();
    let second = Handle::from_bits((1 << 32) | 1).unwrap();

    dropped.push(first);
    other.push(second);

    assert_eq!(dropped.take(), vec![first, second]);
    assert!(other.take().is_empty());
    assert!(DroppedHandles::<Entry>::default().take().is_empty());
}
