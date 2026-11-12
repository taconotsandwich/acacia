use super::{HandleTable, pack, unpack};

#[test]
fn an_inserted_value_is_found_by_its_id() {
    let mut table = HandleTable::new();
    let id = table.insert("acacia").expect("a free slot");
    assert_ne!(id, 0);
    assert_eq!(table.get(id), Some(&"acacia"));
    *table.get_mut(id).expect("a live id") = "tile";
    assert_eq!(table.remove(id), Some("tile"));
}

#[test]
fn zero_is_never_a_live_id() {
    let mut table = HandleTable::new();
    table.insert(7).expect("a free slot");
    assert_eq!(table.get(0), None);
    assert_eq!(table.get_mut(0), None);
    assert_eq!(table.remove(0), None);
}

#[test]
fn a_removed_id_is_stale() {
    let mut table = HandleTable::new();
    let id = table.insert(7).expect("a free slot");
    assert_eq!(table.remove(id), Some(7));
    assert_eq!(table.get(id), None);
    assert_eq!(table.get_mut(id), None);
}

#[test]
fn a_second_remove_finds_nothing() {
    let mut table = HandleTable::new();
    let id = table.insert(7).expect("a free slot");
    assert_eq!(table.remove(id), Some(7));
    assert_eq!(table.remove(id), None);
}

#[test]
fn a_reused_slot_gets_a_new_id_and_the_old_one_stays_stale() {
    let mut table = HandleTable::new();
    let old = table.insert(1).expect("a free slot");
    table.remove(old);
    let new = table.insert(2).expect("a free slot");
    assert_eq!(unpack(new).0, unpack(old).0, "the slot is reused");
    assert_ne!(new, old);
    assert_eq!(table.get(old), None);
    assert_eq!(table.remove(old), None);
    assert_eq!(table.get(new), Some(&2));
}

#[test]
fn an_id_with_the_wrong_generation_is_refused() {
    let mut table = HandleTable::new();
    let id = table.insert(7).expect("a free slot");
    let (index, generation) = unpack(id);
    for wrong in [0, generation + 1, u32::MAX] {
        let forged = pack(index, wrong);
        assert_eq!(table.get(forged), None);
        assert_eq!(table.get_mut(forged), None);
        assert_eq!(table.remove(forged), None);
    }
    assert_eq!(table.get(id), Some(&7));
}

#[test]
fn an_id_past_the_last_slot_is_refused() {
    let mut table = HandleTable::new();
    let id = table.insert(7).expect("a free slot");
    let past = pack(unpack(id).0 + 1, unpack(id).1);
    assert_eq!(table.get(past), None);
    assert_eq!(table.remove(past), None);
}

#[test]
fn a_slot_at_the_last_generation_is_retired_after_remove() {
    let mut table = HandleTable::new();
    let id = table.insert(7).expect("a free slot");
    table.remove(id);
    let index = unpack(id).0;
    table.free.clear();
    table.slots[index as usize].generation = u32::MAX;
    table.slots[index as usize].value = Some(8);
    let last = pack(index, u32::MAX);
    assert_eq!(table.remove(last), Some(8));
    assert!(table.free.is_empty(), "the slot is not offered again");
    let next = table.insert(9).expect("a free slot");
    assert_ne!(unpack(next).0, index);
    assert_eq!(table.get(last), None);
}
