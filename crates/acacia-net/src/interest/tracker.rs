//! Per-client relevancy set tracking, rules table, and spawn/despawn queues.
//!
//! # Architecture
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────┐
//! │  InterestTracker (Resource)                             │
//! │                                                         │
//! │  ┌──────────────┐    ┌───────────────────────────────┐ │
//! │  │ SpatialGrid  │    │ RelevancyRules                │ │
//! │  │  entity→pos  │    │  entity → NetworkRelevancy    │ │
//! │  └──────────────┘    │  entity → owner ConnectionId  │ │
//! │                      │  entity → team TeamId         │ │
//! │                      └───────────────────────────────┘ │
//! │                                                         │
//! │  per client:                                            │
//! │  ┌───────────────────────────────────────────────────┐ │
//! │  │ client_sets: ConnectionId → HashSet<Entity>       │ │
//! │  └───────────────────────────────────────────────────┘ │
//! │                                                         │
//! │  client view origins:                                   │
//! │  ┌──────────────────────────────────────────────────┐  │
//! │  │ view_origins: ConnectionId → Vec3                │  │
//! │  └──────────────────────────────────────────────────┘  │
//! │                                                         │
//! │  pending queues (drained by replication each tick):     │
//! │  ┌──────────────────────────────────────────────────┐  │
//! │  │ spawn_queue:   Vec<(ConnectionId, Entity)>        │  │
//! │  │ despawn_queue: Vec<(ConnectionId, Entity)>        │  │
//! │  └──────────────────────────────────────────────────┘  │
//! └─────────────────────────────────────────────────────────┘
//! ```
//!
//! # Spawn/despawn payload contract
//!
//! `SpawnMessage` starts with an empty `payload: Vec<u8>`. A replication
//! consumer can populate it with serialized component state from
//! `ReplicationRegistry::dump_full` before sending it. The contract is:
//!
//! 1. Tracker detects entry  → pushes `(conn, entity)` onto `spawn_queue`.
//! 2. Tracker detects exit   → pushes `(conn, entity)` onto `despawn_queue`.
//! 3. Replication reads `drain_spawns()` / `drain_despawns()` and attaches
//!    the per-entity replicated-state payload to each spawn message before
//!    serializing onto the wire.
//!
//! # Thread safety
//!
//! `InterestTracker` is an ECS `Resource` accessed via `ResMut` inside a
//! single-threaded LateUpdate system. It is therefore `Send + Sync` but not
//! expected to be accessed concurrently.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::{Entity, Resource};
use acacia_ecs::World;
use glam::Vec3;

use crate::core::net::ConnectionId;
use crate::interest::grid::SpatialGrid;
use crate::interest::relevancy::{NetworkRelevancy, RelevancyPredicate, TeamId};

static NEXT_INTEREST_TRACKER_INSTANCE: AtomicU64 = AtomicU64::new(1);

fn take_interest_tracker_instance() -> u64 {
    NEXT_INTEREST_TRACKER_INSTANCE
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
            next.checked_add(1)
        })
        .unwrap_or(0)
}

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.append(source);
    drained
}

// ---------------------------------------------------------------------------
// Stub message types
// ---------------------------------------------------------------------------

/// Spawn notification queued for a replication consumer.
///
/// The `payload` starts empty and can carry serialized component state from
/// `ReplicationRegistry::dump_full` before the notification is sent.
#[derive(Debug, Clone)]
pub struct SpawnMessage {
    pub conn: ConnectionId,
    pub entity: Entity,
    /// Serialized component state attached by the replication consumer.
    pub payload: Vec<u8>,
}

/// Stub despawn notification (W4).
#[derive(Debug, Clone)]
pub struct DespawnMessage {
    pub conn: ConnectionId,
    pub entity: Entity,
}

// ---------------------------------------------------------------------------
// Rules table
// ---------------------------------------------------------------------------

/// Per-entity and per-entity-type relevancy defaults, with optional
/// per-entity overrides.
///
/// The rules table is independent of the spatial grid. A rule can be set
/// for any entity regardless of whether it has been inserted into the grid.
pub struct RelevancyRules {
    /// Per-entity relevancy overrides.
    entity_rules: HashMap<Entity, NetworkRelevancy>,
    /// Per-entity owner mapping (used for `NetworkRelevancy::OwnerOnly`).
    entity_owner: HashMap<Entity, ConnectionId>,
    /// Per-entity team mapping (used for `NetworkRelevancy::TeamOnly`).
    entity_team: HashMap<Entity, TeamId>,
    /// Per-connection team membership.
    conn_team: HashMap<ConnectionId, TeamId>,
}

impl RelevancyRules {
    fn new() -> Self {
        Self {
            entity_rules: HashMap::new(),
            entity_owner: HashMap::new(),
            entity_team: HashMap::new(),
            conn_team: HashMap::new(),
        }
    }

    /// Set a per-entity relevancy override. Replaces any existing rule.
    pub fn set_entity_override(&mut self, entity: Entity, rule: NetworkRelevancy) {
        self.entity_rules.insert(entity, rule);
    }

    /// Remove a per-entity relevancy override. The entity falls back to
    /// `NetworkRelevancy::Default`.
    pub fn clear_entity_override(&mut self, entity: Entity) {
        self.entity_rules.remove(&entity);
    }

    /// Register ownership of `entity` by `conn`.
    pub fn set_owner(&mut self, entity: Entity, conn: ConnectionId) {
        self.entity_owner.insert(entity, conn);
    }

    /// Register the team an entity belongs to.
    pub fn set_entity_team(&mut self, entity: Entity, team: TeamId) {
        self.entity_team.insert(entity, team);
    }

    /// Register the team a connection belongs to.
    pub fn set_conn_team(&mut self, conn: ConnectionId, team: TeamId) {
        self.conn_team.insert(conn, team);
    }

    /// Resolve the relevancy rule for `entity` (defaults to
    /// `NetworkRelevancy::Default` when no override exists).
    pub fn rule_for(&self, entity: Entity) -> &NetworkRelevancy {
        self.entity_rules
            .get(&entity)
            .unwrap_or(&NetworkRelevancy::Default)
    }

    /// World-free relevancy evaluation. Returns:
    ///
    /// - `Some(true)`  if the rule definitively accepts the entity for `conn`.
    /// - `Some(false)` if the rule definitively rejects.
    /// - `None`        if the rule is `Custom` and needs a `&World` to decide
    ///   (the caller resolves it in a separate phase, see
    ///   [`InterestUpdatePlan::resolve_custom`]).
    ///
    /// `in_radius` is the spatial-pass result already computed by the tracker.
    pub(crate) fn evaluate_static(
        &self,
        entity: Entity,
        conn: ConnectionId,
        in_radius: bool,
    ) -> StaticRuleOutcome {
        match self.rule_for(entity) {
            NetworkRelevancy::Default => StaticRuleOutcome::Decided(in_radius),
            NetworkRelevancy::AlwaysRelevant => StaticRuleOutcome::Decided(true),
            NetworkRelevancy::OwnerOnly => {
                StaticRuleOutcome::Decided(self.entity_owner.get(&entity).copied() == Some(conn))
            }
            NetworkRelevancy::TeamOnly(team) => {
                let entity_team = self.entity_team.get(&entity).copied();
                let conn_team = self.conn_team.get(&conn).copied();
                StaticRuleOutcome::Decided(
                    entity_team.is_some() && entity_team == conn_team && entity_team == Some(*team),
                )
            }
            NetworkRelevancy::Custom(f) => StaticRuleOutcome::Pending(f.clone()),
        }
    }

    /// Evaluate whether `entity` should be in `conn`'s relevancy set.
    ///
    /// This is a convenience wrapper around [`Self::evaluate_static`] that
    /// resolves `Custom` predicates inline against `world`. Prefer the
    /// two-phase API ([`InterestTracker::plan_update`] +
    /// [`InterestUpdatePlan::resolve_custom`]) when the caller holds a
    /// mutable borrow on a [`World`]-owned [`InterestTracker`] — the
    /// two-phase API avoids the aliased `&mut tracker` + `&World` borrow
    /// pattern that violates Stacked Borrows.
    pub fn is_relevant(
        &self,
        entity: Entity,
        conn: ConnectionId,
        in_radius: bool,
        world: &World,
    ) -> bool {
        match self.evaluate_static(entity, conn, in_radius) {
            StaticRuleOutcome::Decided(b) => b,
            StaticRuleOutcome::Pending(f) => f(world, entity, conn),
        }
    }
}

/// Outcome of evaluating a rule without consulting the ECS world.
///
/// `Decided(_)` is final; `Pending(_)` carries the `Custom` closure for the
/// caller to invoke once a non-aliasing `&World` is available.
pub(crate) enum StaticRuleOutcome {
    Decided(bool),
    Pending(RelevancyPredicate),
}

// ---------------------------------------------------------------------------
// Interest configuration
// ---------------------------------------------------------------------------

/// Configuration for the interest management system.
#[derive(Clone, Debug)]
pub struct InterestConfig {
    /// Default distance for `NetworkRelevancy::Default` entities. Entities
    /// within this radius of a client's view origin are considered relevant.
    pub interest_radius: f32,
    /// Spatial grid cell size. Should be ≥ `interest_radius / 2` for best
    /// performance. Defaults to `interest_radius`.
    pub cell_size: f32,
}

impl InterestConfig {
    pub fn new(interest_radius: f32) -> Self {
        Self {
            interest_radius,
            cell_size: interest_radius,
        }
    }

    pub fn with_cell_size(mut self, cell_size: f32) -> Self {
        self.cell_size = cell_size;
        self
    }
}

impl Default for InterestConfig {
    fn default() -> Self {
        Self::new(200.0)
    }
}

// ---------------------------------------------------------------------------
// Tracker
// ---------------------------------------------------------------------------

/// ECS resource: owns the spatial grid, rules table, per-client relevancy
/// sets, and the spawn/despawn queues consumed by the replication module.
///
/// Register via [`InterestPlugin`](crate::interest::plugin::InterestPlugin).
pub struct InterestTracker {
    source_instance: u64,
    grid: SpatialGrid,
    pub rules: RelevancyRules,
    config: InterestConfig,
    /// Per-connection current relevancy sets.
    client_sets: HashMap<ConnectionId, HashSet<Entity>>,
    client_revisions: HashMap<ConnectionId, u64>,
    next_client_revision: u64,
    /// Per-connection view origins (the "camera" position used for radius
    /// queries).
    view_origins: HashMap<ConnectionId, Vec3>,
    client_radii: HashMap<ConnectionId, Option<f32>>,
    subscriptions: HashMap<ConnectionId, HashSet<Entity>>,
    bridge_generation: Option<u64>,
    spawn_queue: Vec<SpawnMessage>,
    despawn_queue: Vec<DespawnMessage>,
}

impl Resource for InterestTracker {}

mod implementation;
mod scripting;

pub use scripting::InterestError;

// ---------------------------------------------------------------------------
// Three-phase update plan / outcome types (W10 correctness #8)
// ---------------------------------------------------------------------------

/// One `Custom` predicate evaluation queued by [`InterestTracker::plan_update`]
/// for resolution in [`InterestUpdatePlan::resolve_custom`].
///
/// The `Arc<dyn Fn>` is cloned out of the rules table so the plan is owned
/// and does not borrow the tracker.
struct PendingCustom {
    conn: ConnectionId,
    entity: Entity,
    predicate: RelevancyPredicate,
}

/// Phase 1 output: per-connection new relevancy sets, plus the `Custom`
/// predicate calls that still need a `&World` to decide.
///
/// `InterestUpdatePlan` is owned: it carries `Arc` clones of the `Custom`
/// closures, not borrows of the tracker's rules table, so the call site
/// is free to drop its `&InterestTracker` borrow before invoking
/// [`Self::resolve_custom`].
///
/// See [`InterestTracker::plan_update`] for the wider three-phase contract.
pub struct InterestUpdatePlan {
    new_sets: HashMap<ConnectionId, HashSet<Entity>>,
    pending_custom: Vec<PendingCustom>,
}

impl InterestUpdatePlan {
    /// Phase 2: resolve every pending `Custom` predicate against `world`.
    ///
    /// This consumes the plan and returns a [`ResolvedInterestUpdate`] ready
    /// for [`InterestTracker::apply_update`]. The caller must hold no
    /// borrow on the tracker while this runs — that is the entire point
    /// of the three-phase split, since `world` may be the same `World`
    /// whose resources own the tracker.
    pub fn resolve_custom(self, world: &World) -> ResolvedInterestUpdate {
        let InterestUpdatePlan {
            mut new_sets,
            pending_custom,
        } = self;
        for pc in pending_custom {
            if (pc.predicate)(world, pc.entity, pc.conn) {
                new_sets.entry(pc.conn).or_default().insert(pc.entity);
            }
        }
        ResolvedInterestUpdate { new_sets }
    }

    /// Number of pending `Custom` predicate calls. Exposed for tests and
    /// diagnostics; production code consumes the plan via
    /// [`Self::resolve_custom`].
    pub fn pending_custom_len(&self) -> usize {
        self.pending_custom.len()
    }

    /// Number of connections this plan covers.
    pub fn conn_count(&self) -> usize {
        self.new_sets.len()
    }
}

/// Phase 2 output: per-connection finalised relevancy sets, ready for
/// [`InterestTracker::apply_update`].
pub struct ResolvedInterestUpdate {
    new_sets: HashMap<ConnectionId, HashSet<Entity>>,
}

impl ResolvedInterestUpdate {
    /// Returns the finalised set for `conn`, if any. Exposed for tests
    /// and diagnostics.
    pub fn set_for(&self, conn: ConnectionId) -> Option<&HashSet<Entity>> {
        self.new_sets.get(&conn)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/interest/tracker/mod.rs"]
mod tests;
