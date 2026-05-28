//! GPU memory budget and graceful-degradation decision logic (spec §10
//! "Budget Enforcement").
//!
//! The GPU budget caps total GPU memory across all GPU-backed emitters. When a
//! new emitter's buffers would exceed the cap, the spec prescribes a fixed
//! order of remedies:
//!
//! 1. Reclaim the cool (warm) buffer pool and retry.
//! 2. If still over budget, reduce the new emitter's `max_particles` to fit
//!    (graceful degradation).
//! 3. As a last resort, reject the GPU backend and fall back to CPU.
//!
//! [`decide_admission`] is that decision as a pure function (no GPU, no I/O), so
//! it is fully unit-tested. The orchestrator runs it, performs the staged side
//! effects (drain the pool, allocate at the granted capacity, or flip the
//! emitter to CPU), and is itself compile-verified only.

use super::buffers::{
    alive_indices_size, dead_indices_size, particle_buffer_size, ALIVE_COUNT_SIZE,
    INDIRECT_ARGS_SIZE,
};

/// Total GPU bytes one emitter's buffer set occupies at `max_particles`.
///
/// Mirrors [`ParticleGpuBuffers::byte_size`](super::buffers::ParticleGpuBuffers::byte_size)
/// but as a pure function of capacity so it can size a candidate before any
/// allocation.
#[inline]
pub fn emitter_byte_size(max_particles: u32) -> u64 {
    particle_buffer_size(max_particles) * 2
        + ALIVE_COUNT_SIZE
        + dead_indices_size(max_particles)
        + alive_indices_size(max_particles)
        + INDIRECT_ARGS_SIZE
}

/// The largest `max_particles` whose buffer set fits within `budget_bytes`.
///
/// Inverts [`emitter_byte_size`]. Returns `0` when even a single particle's
/// fixed overhead exceeds the budget.
pub fn max_particles_for_budget(budget_bytes: u64) -> u32 {
    // Fixed (capacity-independent) overhead: alive_count + dead header +
    // indirect args. Per-particle cost: 2 * stride (ping-pong) + dead slot +
    // alive slot = 2*64 + 4 + 4 = 136 bytes.
    const PER_PARTICLE: u64 = 136;
    let fixed = ALIVE_COUNT_SIZE + 4 /* dead header */ + INDIRECT_ARGS_SIZE;
    if budget_bytes <= fixed {
        return 0;
    }
    ((budget_bytes - fixed) / PER_PARTICLE).min(u64::from(u32::MAX)) as u32
}

/// Outcome of admitting one GPU emitter under the memory budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmissionDecision {
    /// Admit at the full requested `max_particles` without reclaiming.
    Admit { max_particles: u32 },
    /// Reclaim the cool pool first, then admit at the full requested capacity.
    ReclaimThenAdmit { max_particles: u32 },
    /// Reclaim the cool pool, then admit at a reduced `max_particles`.
    ReclaimAndReduce { max_particles: u32 },
    /// Cannot fit even at one particle: reject GPU, fall back to CPU.
    FallBackToCpu,
}

/// Inputs describing the current GPU memory state for an admission decision.
#[derive(Clone, Copy, Debug)]
pub struct BudgetState {
    /// Hard cap on total GPU bytes across all GPU emitters.
    pub budget_bytes: u64,
    /// Bytes already committed to live (non-pooled) emitter buffers.
    pub used_bytes: u64,
    /// Bytes parked in the cool/warm pool, reclaimable on demand.
    pub reclaimable_bytes: u64,
}

impl BudgetState {
    /// Bytes free without reclaiming the pool.
    #[inline]
    pub fn free_bytes(&self) -> u64 {
        self.budget_bytes.saturating_sub(self.used_bytes)
    }

    /// Bytes free after reclaiming the whole cool pool.
    #[inline]
    pub fn free_after_reclaim(&self) -> u64 {
        self.budget_bytes
            .saturating_sub(self.used_bytes.saturating_sub(self.reclaimable_bytes))
    }
}

/// Decide how to admit a new GPU emitter requesting `requested_max` particles,
/// applying the spec's degradation order.
///
/// The returned [`AdmissionDecision`] tells the orchestrator which side effects
/// to perform, in order:
///
/// 1. If it fits in [`free_bytes`](BudgetState::free_bytes) -> `Admit`.
/// 2. Else if it fits after reclaiming the cool pool -> `ReclaimThenAdmit`.
/// 3. Else if a *reduced* capacity fits after reclaim (and is >= 1) ->
///    `ReclaimAndReduce`.
/// 4. Else -> `FallBackToCpu`.
pub fn decide_admission(state: BudgetState, requested_max: u32) -> AdmissionDecision {
    let requested_max = requested_max.max(1);
    let want = emitter_byte_size(requested_max);

    // 1. Fits as-is.
    if want <= state.free_bytes() {
        return AdmissionDecision::Admit {
            max_particles: requested_max,
        };
    }

    // 2. Fits after reclaiming the cool pool.
    let free_after = state.free_after_reclaim();
    if want <= free_after {
        return AdmissionDecision::ReclaimThenAdmit {
            max_particles: requested_max,
        };
    }

    // 3. A reduced capacity fits after reclaim.
    let reduced = max_particles_for_budget(free_after);
    if reduced >= 1 {
        return AdmissionDecision::ReclaimAndReduce {
            max_particles: reduced.min(requested_max),
        };
    }

    // 4. Nothing fits: fall back to CPU.
    AdmissionDecision::FallBackToCpu
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_size_grows_with_capacity() {
        // capacity 0 is just the fixed overhead.
        assert_eq!(
            emitter_byte_size(0),
            ALIVE_COUNT_SIZE + 4 + INDIRECT_ARGS_SIZE
        );
        // capacity 1 adds exactly the per-particle cost (136 bytes).
        assert_eq!(emitter_byte_size(1) - emitter_byte_size(0), 136);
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
        assert_eq!(
            max_particles_for_budget(ALIVE_COUNT_SIZE + 4 + INDIRECT_ARGS_SIZE),
            0
        );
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
            used_bytes: 10, // 10 bytes occupied -> free is `want - 10` (short)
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
            // Used = full budget (no free space) but ALL of it is reclaimable.
            used_bytes: want,
            reclaimable_bytes: want,
        };
        assert_eq!(
            decide_admission(state, 100),
            AdmissionDecision::ReclaimThenAdmit { max_particles: 100 }
        );
    }
}
