//! Pinned-neighbor physics rollback (spec Con 7 mitigation, ~line 555).
//!
//! **Status: stub.** The full implementation requires `rapier3d` integration
//! through `acacia-physics` so the rollback machinery can:
//!
//! 1. Identify entities within `radius_m` of the predicted entity at the
//!    snapshot moment.
//! 2. Set neighbor bodies to `RigidBodyType::KinematicPositionBased` at
//!    their last-known server position/velocity.
//! 3. Step Rapier `n` times (one step per buffered input) with the
//!    predicted body still dynamic. Collision response against frozen
//!    neighbors is correct because they are static for the rollback
//!    window.
//! 4. Restore neighbor bodies to their pre-rollback state.
//!
//! The W4 deliverable ships the *API shape* and a no-op implementation
//! that simply runs the user-provided closure with a `RollbackContext`
//! whose stats record what would have been pinned. The physics module
//! (`acacia-physics`) exposes no kinematic-pinning API yet; once it does,
//! the body of `with_pinned_neighbors` swaps from no-op to real pin /
//! step / restore.
//!
//! TODO(W5): Wire to `acacia-physics::PhysicsWorld::pin_kinematic` (TBD)
//! and `acacia-physics::PhysicsWorld::step_for_rollback(n_steps)` once
//! those land. The required API on the physics side is:
//!
//! ```ignore
//! impl PhysicsWorld {
//!     /// Switch `body` to KinematicPositionBased and remember its prior
//!     /// type so it can be restored. Returns a token used by `unpin`.
//!     pub fn pin_kinematic(&mut self, body: BodyHandle) -> PinToken;
//!     pub fn unpin(&mut self, token: PinToken);
//!     /// Step the simulation for `dt` seconds with no integration on
//!     /// dynamic bodies that are not in `predicted`.
//!     pub fn step_for_rollback(&mut self, dt: f32, predicted: &[BodyHandle]);
//! }
//! ```
//!
//! Until that lands, `RollbackContext::with_pinned_neighbors` is a
//! pass-through: the closure runs, neighbors are *not* pinned, and the
//! returned `RollbackStats` reports `pinned_count = 0` with a `stub: true`
//! flag.

use std::marker::PhantomData;

/// Opaque entity-handle placeholder.
///
/// The real type is `acacia_ecs::Entity` once we depend on it transitively;
/// for the W4 cut we use a copy of the raw payload so this module does not
/// pull a new dependency in. The `From<u64>` and `into_raw` shape matches
/// the eventual `Entity`'s `to_bits`/`from_bits` API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct PredictedEntity(pub u64);

impl PredictedEntity {
    pub fn new(raw: u64) -> Self {
        Self(raw)
    }
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// Statistics returned by `with_pinned_neighbors`. Used by tests and by
/// the future physics integration to assert what got pinned.
#[derive(Debug, Clone, PartialEq)]
pub struct RollbackStats {
    /// Predicted entity whose neighbors were considered.
    pub predicted: PredictedEntity,
    /// Pin radius in metres.
    pub radius_m: f32,
    /// Number of neighbor bodies pinned. `0` while the stub is in effect.
    pub pinned_count: usize,
    /// `true` when no real pinning happened (W4 stub). Flips to `false`
    /// when the W5 Rapier integration lands.
    pub stub: bool,
}

/// Context handed to the user closure inside `with_pinned_neighbors`.
///
/// The closure may call helpers on this context to inspect what was
/// pinned (`stats()`) or to perform additional bookkeeping. The closure
/// itself is responsible for re-applying buffered inputs against the
/// predicted state.
pub struct RollbackContext<'a> {
    stats: RollbackStats,
    _marker: PhantomData<&'a ()>,
}

impl<'a> RollbackContext<'a> {
    fn new(predicted: PredictedEntity, radius_m: f32) -> Self {
        Self {
            stats: RollbackStats {
                predicted,
                radius_m,
                pinned_count: 0,
                stub: true,
            },
            _marker: PhantomData,
        }
    }

    /// Stats describing what got pinned. Read-only.
    pub fn stats(&self) -> &RollbackStats {
        &self.stats
    }
}

/// Run a rollback re-simulation with neighbors pinned to their last-known
/// server state.
///
/// `radius_m` is the pin radius in metres (spec default: 5.0). The closure
/// receives a `RollbackContext` that, when the real Rapier integration is
/// online, exposes the pin / step / restore primitives. Until then the
/// closure runs against an empty stats record and physics integration is
/// a no-op.
///
/// **Returns** the closure's return value. Use it to surface whether
/// reconciliation actually changed state, for telemetry, etc.
///
/// # Example
///
/// ```ignore
/// use acacia_net::prediction::rollback::{with_pinned_neighbors, PredictedEntity};
///
/// let stats = with_pinned_neighbors(PredictedEntity::new(42), 5.0, |ctx| {
///     // Re-apply buffered inputs against the predicted body here. The
///     // physics step happens inside the closure (W5+).
///     ctx.stats().clone()
/// });
/// assert!(stats.stub); // W4: stub-only
/// assert_eq!(stats.pinned_count, 0);
/// ```
pub fn with_pinned_neighbors<R>(
    predicted: PredictedEntity,
    radius_m: f32,
    f: impl FnOnce(&mut RollbackContext<'_>) -> R,
) -> R {
    let mut ctx = RollbackContext::new(predicted, radius_m);
    // TODO(W5): pin neighbors here via acacia-physics.
    let out = f(&mut ctx);
    // TODO(W5): unpin neighbors here.
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_pinned_neighbors_invokes_closure_with_correct_args() {
        let e = PredictedEntity::new(7);
        let stats = with_pinned_neighbors(e, 5.0, |ctx| ctx.stats().clone());
        assert_eq!(stats.predicted, e);
        assert!((stats.radius_m - 5.0).abs() < f32::EPSILON);
        assert_eq!(stats.pinned_count, 0);
        assert!(stats.stub);
    }

    #[test]
    fn with_pinned_neighbors_passes_through_return_value() {
        let result: i32 = with_pinned_neighbors(PredictedEntity::new(1), 3.5, |_| 42);
        assert_eq!(result, 42);
    }

    #[test]
    fn nested_rollback_contexts_independent() {
        let outer = with_pinned_neighbors(PredictedEntity::new(1), 4.0, |outer_ctx| {
            let inner = with_pinned_neighbors(PredictedEntity::new(2), 6.0, |inner_ctx| {
                inner_ctx.stats().clone()
            });
            (outer_ctx.stats().clone(), inner)
        });
        assert_eq!(outer.0.predicted, PredictedEntity::new(1));
        assert_eq!(outer.1.predicted, PredictedEntity::new(2));
        assert!((outer.0.radius_m - 4.0).abs() < f32::EPSILON);
        assert!((outer.1.radius_m - 6.0).abs() < f32::EPSILON);
    }
}
