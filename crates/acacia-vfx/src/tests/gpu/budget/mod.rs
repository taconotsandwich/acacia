use super::*;

/// A pool costing 64 fixed bytes plus 100 per particle.
const COST: StorageCost = StorageCost {
    fixed: 64,
    per_particle: 100,
};

fn emitter_byte_size(capacity: u32) -> u64 {
    COST.bytes(capacity)
}

#[test]
fn byte_size_grows_with_capacity() {
    assert_eq!(emitter_byte_size(0), 64);
    assert_eq!(emitter_byte_size(1) - emitter_byte_size(0), 100);
}

#[test]
fn capacity_for_inverts_byte_size() {
    let bytes = emitter_byte_size(100);
    assert_eq!(COST.capacity_for(bytes), 100);
    // One byte short admits one fewer.
    assert_eq!(COST.capacity_for(bytes - 1), 99);
}

#[test]
fn tiny_budget_admits_zero() {
    assert_eq!(COST.capacity_for(0), 0);
    assert_eq!(COST.capacity_for(64), 0);
    let free = StorageCost {
        fixed: 0,
        per_particle: 0,
    };
    assert_eq!(free.capacity_for(1 << 20), 0, "a zero cost never divides");
}

#[test]
fn admit_when_it_fits_outright() {
    let state = BudgetState {
        budget_bytes: 1 << 20,
        used_bytes: 0,
        reclaimable_bytes: 0,
    };
    assert_eq!(
        decide_admission(state, 100, COST),
        AdmissionDecision::Admit { max_particles: 100 }
    );
}

#[test]
fn reclaim_then_admit_full_when_pool_frees_enough() {
    // Want 100 particles. Free space is short by a hair, but the cool pool
    // holds enough to cover the full request after reclaim.
    let want = emitter_byte_size(100);
    let state = BudgetState {
        budget_bytes: want,
        used_bytes: 0,
        // 10 pooled bytes still count -> free is `want - 10` (short).
        reclaimable_bytes: 10,
    };
    assert_eq!(
        decide_admission(state, 100, COST),
        AdmissionDecision::ReclaimThenAdmit { max_particles: 100 }
    );
}

#[test]
fn reclaim_and_reduce_when_only_partial_fits() {
    // Budget fits ~50 particles total. Request 100 -> reclaim + reduce to the
    // largest capacity that fits (50), never above the request.
    let budget = emitter_byte_size(50);
    let state = BudgetState {
        budget_bytes: budget,
        used_bytes: 0,
        reclaimable_bytes: 0,
    };
    match decide_admission(state, 100, COST) {
        AdmissionDecision::ReclaimAndReduce { max_particles } => {
            assert_eq!(max_particles, 50);
        }
        other => panic!("expected ReclaimAndReduce, got {other:?}"),
    }
}

#[test]
fn reject_when_nothing_fits() {
    // Budget smaller than even one particle's footprint, no reclaim help:
    // the emitter stays inactive (it never moves to the CPU).
    let state = BudgetState {
        budget_bytes: 8,
        used_bytes: 0,
        reclaimable_bytes: 0,
    };
    assert_eq!(
        decide_admission(state, 100, COST),
        AdmissionDecision::Reject
    );
}

#[test]
fn staged_order_reclaim_beats_reduce() {
    // When the pool can be reclaimed to fit the *full* request, prefer
    // ReclaimThenAdmit over reducing capacity.
    let want = emitter_byte_size(100);
    let state = BudgetState {
        budget_bytes: want,
        // The whole budget sits in the warm pool: no free space, but ALL of it
        // is reclaimable.
        used_bytes: 0,
        reclaimable_bytes: want,
    };
    assert_eq!(
        decide_admission(state, 100, COST),
        AdmissionDecision::ReclaimThenAdmit { max_particles: 100 }
    );
}

#[test]
fn warm_pool_counts_against_the_budget() {
    // Pooled buffers are still allocated: a pool that fills the budget leaves
    // nothing free until it is reclaimed.
    let state = BudgetState {
        budget_bytes: 1000,
        used_bytes: 400,
        reclaimable_bytes: 600,
    };
    assert_eq!(state.free_bytes(), 0);
    assert_eq!(state.free_after_reclaim(), 600);
}

#[test]
fn live_buffers_are_never_reclaimable() {
    // Reclaiming drops only the pool: live emitter bytes stay committed.
    let state = BudgetState {
        budget_bytes: 1000,
        used_bytes: 900,
        reclaimable_bytes: 50,
    };
    assert_eq!(state.free_bytes(), 50);
    assert_eq!(state.free_after_reclaim(), 100);
}

#[test]
fn a_zero_request_is_admitted_as_one_particle() {
    let state = BudgetState {
        budget_bytes: 1 << 20,
        used_bytes: 0,
        reclaimable_bytes: 0,
    };
    assert_eq!(
        decide_admission(state, 0, COST),
        AdmissionDecision::Admit { max_particles: 1 }
    );
}
