//! GPU memory budget and its graceful-degradation decision.
//!
//! The budget caps the device memory of every GPU emitter's pools plus the
//! warm pool of released buffers parked for reuse (still allocated). When a
//! new emitter would exceed the cap, the remedies apply in a fixed order:
//!
//! 1. Reclaim the warm pool and retry.
//! 2. If still over budget, reduce the emitter's capacity to fit.
//! 3. Otherwise reject it: the emitter stays inactive (with a one-time
//!    warning) until memory frees up. It never moves to the CPU backend.
//!
//! [`decide_admission`] is that decision as a pure function, unit-tested
//! without a device; the executor performs the side effects.

/// What one emitter's device storage costs at a given capacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StorageCost {
    /// Bytes that do not scale with the emitter's capacity (its
    /// sub-emitters' pools, events, headers).
    pub fixed: u64,
    /// Bytes each particle slot of the emitter's own pool adds.
    pub per_particle: u64,
}

impl StorageCost {
    /// Bytes at `capacity` particles.
    pub(crate) fn bytes(&self, capacity: u32) -> u64 {
        self.fixed
            .saturating_add(self.per_particle.saturating_mul(u64::from(capacity)))
    }

    /// The largest capacity whose storage fits in `budget_bytes` (`0` when
    /// not even one particle does).
    pub(crate) fn capacity_for(&self, budget_bytes: u64) -> u32 {
        if budget_bytes <= self.fixed || self.per_particle == 0 {
            return 0;
        }
        ((budget_bytes - self.fixed) / self.per_particle).min(u64::from(u32::MAX)) as u32
    }
}

/// Outcome of admitting one GPU emitter under the memory budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AdmissionDecision {
    /// Admit at the full requested capacity.
    Admit { max_particles: u32 },
    /// Reclaim the warm pool first, then admit at the full capacity.
    ReclaimThenAdmit { max_particles: u32 },
    /// Reclaim the warm pool, then admit at a reduced capacity.
    ReclaimAndReduce { max_particles: u32 },
    /// Not even one particle fits: the emitter stays inactive.
    Reject,
}

/// The device memory state an admission decides against.
///
/// Pooled buffers are still allocated, so they count until reclaimed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BudgetState {
    /// Hard cap on the particle backend's device bytes.
    pub budget_bytes: u64,
    /// Bytes committed to live emitters (the warm pool excluded).
    pub used_bytes: u64,
    /// Bytes parked in the warm pool, still allocated but reclaimable.
    pub reclaimable_bytes: u64,
}

impl BudgetState {
    /// Bytes free without reclaiming the pool.
    pub(crate) fn free_bytes(&self) -> u64 {
        self.budget_bytes
            .saturating_sub(self.used_bytes.saturating_add(self.reclaimable_bytes))
    }

    /// Bytes free after reclaiming the whole warm pool.
    pub(crate) fn free_after_reclaim(&self) -> u64 {
        self.budget_bytes.saturating_sub(self.used_bytes)
    }
}

/// Decide how to admit an emitter requesting `requested_max` particles whose
/// storage costs `cost`, in the remedy order above.
pub(crate) fn decide_admission(
    state: BudgetState,
    requested_max: u32,
    cost: StorageCost,
) -> AdmissionDecision {
    let requested_max = requested_max.max(1);
    let want = cost.bytes(requested_max);
    if want <= state.free_bytes() {
        return AdmissionDecision::Admit {
            max_particles: requested_max,
        };
    }
    let free_after = state.free_after_reclaim();
    if want <= free_after {
        return AdmissionDecision::ReclaimThenAdmit {
            max_particles: requested_max,
        };
    }
    let reduced = cost.capacity_for(free_after);
    if reduced >= 1 {
        return AdmissionDecision::ReclaimAndReduce {
            max_particles: reduced.min(requested_max),
        };
    }
    AdmissionDecision::Reject
}

#[cfg(test)]
#[path = "../tests/gpu/budget/mod.rs"]
mod tests;
