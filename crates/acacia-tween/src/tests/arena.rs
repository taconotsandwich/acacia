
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
    let mut arena = Arena::new(4);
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
    let mut arena = Arena::new(65_536);
    insert(&mut arena, 1);
    assert_eq!(arena.iter_mut().len(), 1);
    assert_eq!(arena.len(), 1);
}
