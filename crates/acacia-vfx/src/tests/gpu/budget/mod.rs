use super::*;

#[test]
fn byte_size_grows_with_capacity() {
    // capacity 0 is just the fixed overhead (dead header + indirect args).
    assert_eq!(emitter_byte_size(0), 4 + INDIRECT_ARGS_SIZE);
    // capacity 1 adds exactly the per-particle cost (72 bytes).
    assert_eq!(emitter_byte_size(1) - emitter_byte_size(0), 72);
}

#[test]
fn max_particles_inverts_byte_size() {
    // A budget exactly sized for 100 particles admits 100.
    let bytes = emitter_byte_size(100);
    assert_eq!(max_particles_for_budget(bytes), 100);
    // One byte short still admits 99 (not 100).
    assert_eq!(max_particles_for_budget(bytes - 1), 99);
}

#[test]
fn tiny_budget_admits_zero() {
    assert_eq!(max_particles_for_budget(0), 0);
    assert_eq!(max_particles_for_budget(4 + INDIRECT_ARGS_SIZE), 0);
}

#[test]
fn admit_when_it_fits_outright() {
    let state = BudgetState {
        budget_bytes: 1 << 20,
        used_bytes: 0,
        reclaimable_bytes: 0,
    };
    assert_eq!(
        decide_admission(state, 100),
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
        decide_admission(state, 100),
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
    match decide_admission(state, 100) {
        AdmissionDecision::ReclaimAndReduce { max_particles } => {
            assert_eq!(max_particles, 50);
        }
        other => panic!("expected ReclaimAndReduce, got {other:?}"),
    }
}

#[test]
fn fall_back_to_cpu_when_nothing_fits() {
    // Budget smaller than even one particle's footprint, no reclaim help.
    let state = BudgetState {
        budget_bytes: 8,
        used_bytes: 0,
        reclaimable_bytes: 0,
    };
    assert_eq!(
        decide_admission(state, 100),
        AdmissionDecision::FallBackToCpu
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
        decide_admission(state, 100),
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
