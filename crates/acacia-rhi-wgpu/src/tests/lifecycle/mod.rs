
use std::collections::HashSet;

use acacia_rhi::{table::Table, ObjectKind, SubmissionId};
use parking_lot::Mutex;

use crate::lifecycle::{remains_deferred, reserve_readback_handle};

#[test]
fn deferred_retirement_boundary_is_inclusive() {
    let id = SubmissionId::new(4).expect("nonzero");
    assert!(remains_deferred(Some(id), 3));
    assert!(!remains_deferred(Some(id), 4));
    assert!(!remains_deferred(None, 0));
}

#[test]
fn stale_handle_cannot_remove_a_new_generation() {
    let mut table = Table::new(ObjectKind::Sampler, 7);
    let first: acacia_rhi::SamplerHandle = table.insert(1u8);
    table.remove(first).expect("first generation is live");
    let second: acacia_rhi::SamplerHandle = table.insert(2u8);
    assert!(table.remove(first).is_err());
    assert_eq!(table.remove(second).expect("second is live"), 2);
}

#[test]
fn readback_reservation_rejects_a_second_map() {
    let active = Mutex::new(HashSet::new());
    assert!(reserve_readback_handle(&active, 7));
    assert!(!reserve_readback_handle(&active, 7));
    assert!(reserve_readback_handle(&active, 8));
}
