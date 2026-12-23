use super::*;

impl Vacant for i32 {
    fn empty() -> Self {
        0
    }
}

fn insert(arena: &mut Arena<i32>, value: i32) -> SlotId {
    let (id, slot) = arena.emplace().unwrap();
    *slot = value;
    id
}

#[test]
fn moved_entries_keep_their_handles_and_recycled_handles_stay_stale() {
    let mut arena = Arena::new(4).unwrap();
    let a = insert(&mut arena, 10);
    let b = insert(&mut arena, 20);
    let c = insert(&mut arena, 30);
    assert_eq!(arena.remove(b), Some(20));
    assert_eq!(arena.get(c), Some(&30));
    *arena.get_mut(c).unwrap() = 31;
    let replacement = insert(&mut arena, 40);
    assert_eq!(replacement.index, b.index);
    assert_ne!(replacement.generation, b.generation);
    assert!(arena.get(b).is_none());
    assert_eq!(arena.remove(a), Some(10));
    assert_eq!(arena.get(replacement), Some(&40));
    assert_eq!(arena.get(c), Some(&31));
}

#[test]
fn sparse_occupancy_iterates_only_dense_live_data() {
    let mut arena = Arena::new(65_536).unwrap();
    insert(&mut arena, 1);
    assert_eq!(arena.iter_mut().len(), 1);
    assert_eq!(arena.len(), 1);
}

#[test]
fn a_reserved_slot_is_neither_live_nor_free_until_filled() {
    let mut arena = Arena::new(2).unwrap();
    let reserved = arena.reserve().unwrap();
    assert!(arena.is_reserved(reserved));
    assert!(arena.get(reserved).is_none());
    assert_eq!(arena.len(), 0);
    let other = insert(&mut arena, 1);
    assert_ne!(other.index, reserved.index);
    assert!(!arena.has_space());
    *arena.fill(reserved).unwrap() = 2;
    assert!(!arena.is_reserved(reserved));
    assert_eq!(arena.get(reserved), Some(&2));
    assert_eq!(arena.len(), 2);
    assert!(arena.fill(reserved).is_none());
    assert!(!arena.release(reserved));
}

#[test]
fn a_released_reservation_goes_stale_and_frees_its_slot() {
    let mut arena = Arena::new(1).unwrap();
    let reserved = arena.reserve().unwrap();
    assert!(arena.reserve().is_none());
    assert!(arena.release(reserved));
    assert!(!arena.is_reserved(reserved));
    assert!(arena.fill(reserved).is_none());
    assert!(!arena.release(reserved));
    let replacement = insert(&mut arena, 3);
    assert_eq!(replacement.index, reserved.index);
    assert_ne!(replacement.generation, reserved.generation);
    assert!(!arena.is_reserved(replacement));
}
