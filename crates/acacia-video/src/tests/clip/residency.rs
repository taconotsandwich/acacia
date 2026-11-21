use crate::workloads::clip_allocations::{
    CLONE_ALLOCATION_BOUND, MAX_RESIDENCY_ALLOCATION_OVERHEAD, residency,
};

#[test]
fn loading_owns_one_compressed_copy_and_clones_share_it_until_last_drop() {
    let result = residency();
    assert!(
        result.allocation_growth >= result.payload_growth,
        "borrowed bytes must become owned"
    );
    assert!(
        result.allocation_growth <= result.payload_growth + MAX_RESIDENCY_ALLOCATION_OVERHEAD,
        "load made extra large copies: {} for {} added bytes",
        result.allocation_growth,
        result.payload_growth
    );
    assert!(
        result.clone_bytes < CLONE_ALLOCATION_BOUND,
        "clones copied compressed payload: {}",
        result.clone_bytes
    );
}
