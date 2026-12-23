use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use crate::TweenError;

/// Separate limits for leaf roots, composition roots, compiled nodes, callback
/// registrations, and queued deliveries. A delay/callback root counts as a tween.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TweenCapacity {
    pub tweens: u32,
    pub sequences: u32,
    pub timeline_nodes: u32,
    pub callbacks: u32,
    pub pending_notifications: u32,
}

impl Default for TweenCapacity {
    fn default() -> Self {
        4096.into()
    }
}

impl From<u32> for TweenCapacity {
    fn from(roots: u32) -> Self {
        Self {
            tweens: roots,
            sequences: roots,
            timeline_nodes: roots.saturating_mul(16),
            callbacks: roots.saturating_mul(4),
            pending_notifications: roots.saturating_mul(8),
        }
    }
}

impl TweenCapacity {
    pub(crate) fn validate(self) -> Result<u32, TweenError> {
        let roots = self
            .tweens
            .checked_add(self.sequences)
            .ok_or(TweenError::InvalidValue)?;
        if roots == 0 || self.timeline_nodes == 0 || self.pending_notifications == 0 {
            return Err(TweenError::InvalidValue);
        }
        Ok(roots)
    }
}

/// An empty vector with room for exactly `capacity` items. Capacities come
/// from scripts, so the room is reserved fallibly: an allocator that refuses
/// fails the install with [`TweenError::Allocation`] instead of aborting.
pub(crate) fn reserved<T>(capacity: usize) -> Result<Vec<T>, TweenError> {
    let mut items = Vec::new();
    items.try_reserve_exact(capacity).map_err(|_| TweenError::Allocation)?;
    Ok(items)
}

/// `capacity` copies of `value`, reserved as [`reserved`] reserves.
pub(crate) fn filled<T: Clone>(capacity: usize, value: T) -> Result<Vec<T>, TweenError> {
    let mut items = reserved(capacity)?;
    items.resize(capacity, value);
    Ok(items)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TweenStatistics {
    pub live_tweens: u32,
    pub live_sequences: u32,
    pub reserved_callbacks: u32,
    pub pending_notifications: u32,
}

pub(crate) struct CallbackBudget {
    limit: u32,
    used: AtomicU32,
}

impl CallbackBudget {
    pub(crate) fn new(limit: u32) -> Arc<Self> {
        Arc::new(Self {
            limit,
            used: AtomicU32::new(0),
        })
    }

    pub(crate) fn used(&self) -> u32 {
        self.used.load(Ordering::Acquire)
    }

    pub(crate) fn reserve(self: &Arc<Self>, count: u32) -> Result<CallbackReservation, TweenError> {
        self.used
            .try_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                used.checked_add(count).filter(|&total| total <= self.limit)
            })
            .map_err(|_| TweenError::CapacityExceeded)?;
        Ok(CallbackReservation {
            budget: self.clone(),
            count,
        })
    }
}

pub(crate) struct CallbackReservation {
    budget: Arc<CallbackBudget>,
    count: u32,
}

impl CallbackReservation {
    pub(crate) fn split_one(&mut self) -> Self {
        assert!(self.count > 0);
        self.count -= 1;
        Self {
            budget: self.budget.clone(),
            count: 1,
        }
    }
}

impl Drop for CallbackReservation {
    fn drop(&mut self) {
        self.budget.used.fetch_sub(self.count, Ordering::AcqRel);
    }
}
