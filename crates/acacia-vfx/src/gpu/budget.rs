//! GPU memory budget and graceful-degradation decision logic (spec §10
//! "Budget Enforcement").
//!
//! The GPU budget caps total GPU memory across all GPU-backed emitters and the
//! warm pool of released buffers parked for reuse (they are still allocated).
//! When a new emitter's buffers would exceed the cap, the spec prescribes a
//! fixed order of remedies:
//!
//! 1. Reclaim the cool (warm) buffer pool and retry.
//! 2. If still over budget, reduce the new emitter's `max_particles` to fit
//!    (graceful degradation).
//! 3. As a last resort, reject the GPU backend; the emitter then runs on the
//!    CPU without its authored backend being rewritten.
//!
//! [`decide_admission`] is that decision as a pure function (no GPU, no I/O), so
//! it is fully unit-tested. The orchestrator runs it, performs the staged side
//! effects (drain the pool, allocate at the granted capacity, or route the
//! emitter to the CPU), and is itself compile-verified only.

use super::buffers::{
    alive_indices_size, dead_indices_size, particle_buffer_size, INDIRECT_ARGS_SIZE,
};

/// Total GPU bytes one emitter's buffer set occupies at `max_particles`.
///
/// Mirrors [`ParticleGpuBuffers::byte_size`](super::buffers::ParticleGpuBuffers::byte_size)
/// but as a pure function of capacity so it can size a candidate before any
/// allocation.
#[inline]
pub fn emitter_byte_size(max_particles: u32) -> u64 {
    particle_buffer_size(max_particles)
        + dead_indices_size(max_particles)
        + alive_indices_size(max_particles)
        + INDIRECT_ARGS_SIZE
}

/// The largest `max_particles` whose buffer set fits within `budget_bytes`.
///
/// Inverts [`emitter_byte_size`]. Returns `0` when even a single particle's
/// fixed overhead exceeds the budget.
pub fn max_particles_for_budget(budget_bytes: u64) -> u32 {
    // Fixed (capacity-independent) overhead: dead header + indirect args (the
    // alive count rides in indirect_args.instance_count, no separate buffer).
    // Per-particle cost: stride + dead slot + alive slot = 64 + 4 + 4 = 72
    // bytes.
    const PER_PARTICLE: u64 = 72;
    let fixed = 4 /* dead header */ + INDIRECT_ARGS_SIZE;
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
///
/// The budget covers everything the particle backend holds on the device: the
/// live emitters' buffers *and* the warm pool parked for reuse. Pooled buffers
/// are still allocated, so they count until they are reclaimed.
#[derive(Clone, Copy, Debug)]
pub struct BudgetState {
    /// Hard cap on total GPU bytes across all GPU emitters and the warm pool.
    pub budget_bytes: u64,
    /// Bytes committed to live emitter buffers (the pool excluded).
    pub used_bytes: u64,
    /// Bytes parked in the warm pool, still allocated but reclaimable.
    pub reclaimable_bytes: u64,
}

impl BudgetState {
    /// Bytes free without reclaiming the pool.
    #[inline]
    pub fn free_bytes(&self) -> u64 {
        self.budget_bytes
            .saturating_sub(self.used_bytes.saturating_add(self.reclaimable_bytes))
    }

    /// Bytes free after reclaiming the whole warm pool.
    #[inline]
    pub fn free_after_reclaim(&self) -> u64 {
        self.budget_bytes.saturating_sub(self.used_bytes)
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
#[path = "../tests/gpu/budget/mod.rs"]
mod tests;
