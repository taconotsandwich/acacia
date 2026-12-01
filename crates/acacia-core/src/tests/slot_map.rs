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
