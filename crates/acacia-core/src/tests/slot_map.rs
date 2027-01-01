use super::*;

#[test]
fn saturating_generation_retires_slot_instead_of_recycling() {
    let mut table = SlotTable::new();
    let (index, generation) = table.insert("first").unwrap();
    assert_eq!(generation, 1);

    table.slots[index as usize].generation = u32::MAX;
    assert_eq!(table.remove(index, u32::MAX), Ok("first"));
    assert_eq!(table.get(index, u32::MAX), Err(u32::MAX));

    let (next_index, next_generation) = table.insert("second").unwrap();
    assert_ne!(next_index, index);
    assert_eq!(next_generation, 1);
}

#[test]
fn bounded_generation_range_retires_slot_without_crossing_upper_bound() {
    let first = 0x0003_0001;
    let last = 0x0003_0002;
    let mut table = SlotTable::with_generation_range(first, last);

    let (idx0, gen0) = table.insert("a").unwrap();
    assert_eq!((idx0, gen0), (0, first));
    assert_eq!(table.remove(idx0, gen0), Ok("a"));

    let (idx1, gen1) = table.insert("b").unwrap();
    assert_eq!((idx1, gen1), (0, last));
    assert_eq!(table.remove(idx1, gen1), Ok("b"));
    assert_eq!(table.get(idx1, gen1), Err(last));

    // Slot 0 reached `last` and retired instead of advancing to 0x0003_0003.
    let (idx2, gen2) = table.insert("c").unwrap();
    assert_eq!((idx2, gen2), (1, first));
}

#[test]
fn iter_gives_the_live_values_with_their_handles() {
    let mut table = SlotTable::new();
    let (first, generation) = table.insert("first").unwrap();
    table.insert("second").unwrap();
    table.insert("third").unwrap();
    assert_eq!(table.remove(first, generation), Ok("first"));
    assert_eq!(table.iter().collect::<Vec<_>>(), [(1, 1, &"second"), (2, 1, &"third")]);

    table.insert("fourth").unwrap();
    assert_eq!(table.iter().next(), Some((first, generation + 1, &"fourth")));
}
