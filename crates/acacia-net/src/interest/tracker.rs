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
//! In W4, `SpawnMessage` carries an empty `payload: Vec<u8>`. The sibling
//! replication module will replace it with serialized component state once
//! `ReplicatedState::dump(entity, world) -> Vec<u8>` is stabilised. The
//! contract is:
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
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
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

/// Stub spawn notification (W4).
///
/// The `payload` field will be populated by the replication module once it
/// exposes `ReplicatedState::dump`. Until then, callers should treat it as
/// an empty hint that a spawn event occurred.
#[derive(Debug, Clone)]
pub struct SpawnMessage {
    pub conn: ConnectionId,
    pub entity: Entity,
    /// Reserved for W5 replication: will carry serialized component state.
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
    spawn_queue: Vec<SpawnMessage>,
    despawn_queue: Vec<DespawnMessage>,
}

impl Resource for InterestTracker {}

impl InterestTracker {
    pub fn new(config: InterestConfig) -> Self {
        let cell_size = config.cell_size;
        Self {
            source_instance: take_interest_tracker_instance(),
            grid: SpatialGrid::new(cell_size),
            rules: RelevancyRules::new(),
            config,
            client_sets: HashMap::new(),
            client_revisions: HashMap::new(),
            next_client_revision: 1,
            view_origins: HashMap::new(),
            spawn_queue: Vec::new(),
            despawn_queue: Vec::new(),
        }
    }

    // -----------------------------------------------------------------------
    // Grid facade
    // -----------------------------------------------------------------------

    /// Insert `entity` at world position `pos`.
    pub fn track_entity(&mut self, entity: Entity, pos: Vec3) {
        self.grid.insert(entity, pos);
    }

    /// Remove `entity` from tracking. Also removes it from all client sets
    /// (which causes despawn messages to be enqueued for clients that had it).
    pub fn untrack_entity(&mut self, entity: Entity) {
        self.grid.remove(entity);
    }

    /// Update the world position of `entity`.
    pub fn update_position(&mut self, entity: Entity, pos: Vec3) {
        self.grid.move_entity(entity, pos);
    }

    // -----------------------------------------------------------------------
    // Client registration
    // -----------------------------------------------------------------------

    /// Register a connection. Must be called before calling `set_view_origin`
    /// or `update`.
    pub fn add_client(&mut self, conn: ConnectionId) {
        if self.client_sets.contains_key(&conn) {
            return;
        }
        self.client_sets.insert(conn, HashSet::new());
        let revision = self.take_client_revision();
        self.client_revisions.insert(conn, revision);
    }

    /// Remove a connection and clear its relevancy set (no despawn messages
    /// are generated for departed clients).
    pub fn remove_client(&mut self, conn: ConnectionId) {
        self.client_sets.remove(&conn);
        self.client_revisions.remove(&conn);
        self.view_origins.remove(&conn);
    }

    /// Set the view origin for `conn`. This is the position from which the
    /// spatial radius query is issued (typically the player's camera or
    /// character position).
    pub fn set_view_origin(&mut self, conn: ConnectionId, origin: Vec3) {
        self.view_origins.insert(conn, origin);
    }

    // -----------------------------------------------------------------------
    // Tick update
    // -----------------------------------------------------------------------

    // ---- Three-phase update API (W10 correctness #8) ----------------
    //
    // The interest tick is split into three phases so that the `&mut
    // InterestTracker` borrow (held by phase 3) and the `&World` borrow
    // (held by phase 2's `Custom` predicate evaluation) never overlap:
    //
    // ```text
    //   plan_update(&self)         -> InterestUpdatePlan         // phase 1
    //   plan.resolve_custom(&world)-> ResolvedInterestUpdate     // phase 2
    //   apply_update(&mut self,  ResolvedInterestUpdate)         // phase 3
    // ```
    //
    // The previous single-method `update(&mut self, &World)` API forced
    // call sites that fetch the tracker from a `World` resource (the
    // `net_interest` exclusive system) to synthesise an aliased
    // `&mut tracker` + `&World` borrow via a raw-pointer cast. That
    // pattern is undefined behaviour under Stacked Borrows because the
    // tracker lives inside `World::resources`. The three-phase split
    // removes the structural aliasing.

    /// Phase 1: read-only computation of the next-tick relevancy sets.
    ///
    /// For each registered client, performs the spatial query, applies the
    /// per-rule decision for every candidate, and records `Custom`
    /// predicate calls that still need a `&World` to resolve. The returned
    /// [`InterestUpdatePlan`] is an owned value — it does *not* borrow
    /// `self`, so the caller is free to take any further borrow on the
    /// surrounding context (e.g. an `&World` reborrow) before continuing
    /// to phase 2.
    ///
    /// This is called once per tick by the `net_interest` system.
    pub fn plan_update(&self) -> InterestUpdatePlan {
        let conns: Vec<ConnectionId> = self.client_sets.keys().copied().collect();
        let radius = self.config.interest_radius;

        let mut new_sets: HashMap<ConnectionId, HashSet<Entity>> = HashMap::new();
        let mut pending_custom: Vec<PendingCustom> = Vec::new();

        for conn in conns {
            let origin = match self.view_origins.get(&conn) {
                Some(o) => *o,
                None => Vec3::ZERO,
            };

            // Spatial candidates: all entities within the interest radius.
            let candidates: HashSet<Entity> = self.grid.query_radius(origin, radius).collect();

            let new_set = new_sets.entry(conn).or_default();

            // Compute new set using rules evaluation. Custom predicates
            // are deferred to phase 2.
            for &entity in &candidates {
                match self.rules.evaluate_static(entity, conn, true) {
                    StaticRuleOutcome::Decided(true) => {
                        new_set.insert(entity);
                    }
                    StaticRuleOutcome::Decided(false) => {}
                    StaticRuleOutcome::Pending(predicate) => {
                        pending_custom.push(PendingCustom {
                            conn,
                            entity,
                            predicate,
                        });
                    }
                }
            }

            // Also evaluate entities whose registered rule may qualify them
            // outside the spatial radius:
            //   - AlwaysRelevant: always qualifies.
            //   - OwnerOnly / TeamOnly / Custom: evaluated with
            //     `in_radius = false`. The owner/team/predicate checks do not
            //     depend on spatial position; the entity is added if the rule
            //     accepts.
            //   - Default: explicitly excluded outside the radius (the spatial
            //     pass above already covered the in-radius case).
            for (&entity, rule) in &self.rules.entity_rules {
                if candidates.contains(&entity) {
                    // Already evaluated in the spatial pass above.
                    continue;
                }
                match rule {
                    NetworkRelevancy::Default => {
                        // Default + outside radius => not relevant. Skip.
                    }
                    NetworkRelevancy::AlwaysRelevant
                    | NetworkRelevancy::OwnerOnly
                    | NetworkRelevancy::TeamOnly(_)
                    | NetworkRelevancy::Custom(_) => {
                        match self.rules.evaluate_static(entity, conn, false) {
                            StaticRuleOutcome::Decided(true) => {
                                new_set.insert(entity);
                            }
                            StaticRuleOutcome::Decided(false) => {}
                            StaticRuleOutcome::Pending(predicate) => {
                                pending_custom.push(PendingCustom {
                                    conn,
                                    entity,
                                    predicate,
                                });
                            }
                        }
                    }
                }
            }
        }

        InterestUpdatePlan {
            new_sets,
            pending_custom,
        }
    }

    /// Phase 3: apply a resolved plan and produce spawn / despawn queue
    /// entries for every set transition.
    pub fn apply_update(&mut self, resolved: ResolvedInterestUpdate) {
        let ResolvedInterestUpdate { new_sets } = resolved;
        for (conn, new_set) in new_sets {
            let old_set = self.client_sets.entry(conn).or_default();
            // Entries = in new but not in old.
            let entered: Vec<Entity> = new_set.difference(old_set).copied().collect();
            // Exits = in old but not in new.
            let exited: Vec<Entity> = old_set.difference(&new_set).copied().collect();

            for entity in entered {
                self.spawn_queue.push(SpawnMessage {
                    conn,
                    entity,
                    payload: Vec::new(),
                });
            }
            for entity in exited {
                self.despawn_queue.push(DespawnMessage { conn, entity });
            }

            if *old_set != new_set {
                *old_set = new_set;
                let revision = self.take_client_revision();
                self.client_revisions.insert(conn, revision);
            }
        }
    }

    fn take_client_revision(&mut self) -> u64 {
        let revision = self.next_client_revision;
        if revision != 0 {
            self.next_client_revision = revision.checked_add(1).unwrap_or(0);
        }
        revision
    }

    /// Convenience: run all three phases against a non-aliasing `&World`.
    ///
    /// SAFETY CONTRACT: `world` must not be the `World` that owns `self` as
    /// a resource. This wrapper is intended for unit tests and other
    /// stand-alone usage where `self` is a free local (not a `World`
    /// resource). The `net_interest` system uses the explicit three-phase
    /// form because in that context `self` *is* a `World` resource and
    /// taking `&mut self` alongside `&world` would alias.
    pub fn tick(&mut self, world: &World) {
        let plan = self.plan_update();
        let resolved = plan.resolve_custom(world);
        self.apply_update(resolved);
    }

    // -----------------------------------------------------------------------
    // Queue access
    // -----------------------------------------------------------------------

    /// Drain all pending spawn messages. Called each tick by the replication
    /// module (or game systems) after `update`.
    pub fn drain_spawns(&mut self) -> Vec<SpawnMessage> {
        drain_vec_preserving_capacity(&mut self.spawn_queue)
    }

    /// Drain all pending despawn messages. Called each tick by the replication
    /// module.
    pub fn drain_despawns(&mut self) -> Vec<DespawnMessage> {
        drain_vec_preserving_capacity(&mut self.despawn_queue)
    }

    /// Peek at pending spawn messages without draining.
    pub fn pending_spawns(&self) -> &[SpawnMessage] {
        &self.spawn_queue
    }

    /// Peek at pending despawn messages without draining.
    pub fn pending_despawns(&self) -> &[DespawnMessage] {
        &self.despawn_queue
    }

    /// The current relevancy set for `conn` (empty slice if unknown).
    pub fn client_set(&self, conn: ConnectionId) -> impl Iterator<Item = Entity> + '_ {
        self.client_sets
            .get(&conn)
            .into_iter()
            .flat_map(|s| s.iter().copied())
    }

    /// True iff `conn` has been registered via [`Self::add_client`]. Used
    /// by sibling modules (replication's interest gating) to distinguish
    /// "this client opted into interest filtering" from "this client is
    /// not tracked at all".
    pub fn has_client(&self, conn: ConnectionId) -> bool {
        self.client_sets.contains_key(&conn)
    }

    /// Exact registration-incarnation and relevancy-set revision for a
    /// registered client.
    ///
    /// Re-registering a removed client always receives a fresh revision, so a
    /// consumer cannot miss an ABA remove/re-add transition. Zero means the
    /// global monotonic revision space was exhausted; consumers must then
    /// compare the exact set instead of treating the revision as stable.
    pub fn client_revision(&self, conn: ConnectionId) -> Option<u64> {
        self.client_revisions.get(&conn).copied()
    }

    pub(crate) fn client_source_token(&self, conn: ConnectionId) -> Option<(u64, u64)> {
        self.client_revision(conn)
            .map(|revision| (self.source_instance, revision))
    }

    /// Read-only access to the rules table.
    pub fn rules(&self) -> &RelevancyRules {
        &self.rules
    }

    /// Mutable access to the rules table.
    pub fn rules_mut(&mut self) -> &mut RelevancyRules {
        &mut self.rules
    }

    /// Read-only access to the underlying spatial grid.
    pub fn grid(&self) -> &SpatialGrid {
        &self.grid
    }
}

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
mod tests {
    use std::sync::Arc;

    use acacia_core::Entity;
    use acacia_ecs::World;
    use glam::Vec3;

    use super::*;
    use crate::core::net::ConnectionId;
    use crate::interest::relevancy::NetworkRelevancy;

    fn entity(n: u32) -> Entity {
        Entity::new(n, 1)
    }

    fn conn(n: u64) -> ConnectionId {
        ConnectionId(n)
    }

    fn world() -> World {
        World::new()
    }

    #[test]
    fn client_revision_changes_only_with_exact_relevancy_membership() {
        let mut tracker = InterestTracker::new(InterestConfig::new(50.0));
        let client = conn(1);
        let relevant = entity(7);
        tracker.add_client(client);
        assert_eq!(tracker.client_revision(client), Some(1));

        tracker.apply_update(ResolvedInterestUpdate {
            new_sets: HashMap::from([(client, HashSet::new())]),
        });
        assert_eq!(tracker.client_revision(client), Some(1));

        tracker.apply_update(ResolvedInterestUpdate {
            new_sets: HashMap::from([(client, HashSet::from([relevant]))]),
        });
        assert_eq!(tracker.client_revision(client), Some(2));

        tracker.apply_update(ResolvedInterestUpdate {
            new_sets: HashMap::from([(client, HashSet::from([relevant]))]),
        });
        assert_eq!(tracker.client_revision(client), Some(2));

        tracker.remove_client(client);
        assert_eq!(tracker.client_revision(client), None);

        tracker.add_client(client);
        assert_eq!(tracker.client_revision(client), Some(3));
    }

    #[test]
    fn tracker_replacement_changes_the_client_source_token() {
        let client = conn(1);
        let mut first = InterestTracker::new(InterestConfig::new(50.0));
        first.add_client(client);
        let mut replacement = InterestTracker::new(InterestConfig::new(50.0));
        replacement.add_client(client);

        assert_eq!(
            first.client_revision(client),
            replacement.client_revision(client)
        );
        assert_ne!(
            first.client_source_token(client),
            replacement.client_source_token(client)
        );
    }

    #[test]
    fn entity_enters_and_leaves_10_times() {
        let config = InterestConfig::new(50.0);
        let mut tracker = InterestTracker::new(config);
        let w = world();
        let c = conn(1);
        let e = entity(0);

        tracker.add_client(c);
        tracker.set_view_origin(c, Vec3::ZERO);
        tracker.track_entity(e, Vec3::new(1000.0, 0.0, 0.0));

        let mut spawns = 0usize;
        let mut despawns = 0usize;

        for cycle in 0..10 {
            // Move entity inside radius.
            tracker.update_position(e, Vec3::new(10.0, 0.0, 0.0));
            tracker.tick(&w);
            let s = tracker.drain_spawns();
            spawns += s.len();

            // Move entity outside radius.
            tracker.update_position(e, Vec3::new(1000.0, 0.0, 0.0));
            tracker.tick(&w);
            let d = tracker.drain_despawns();
            despawns += d.len();

            let _ = cycle;
        }

        assert_eq!(spawns, 10, "expected 10 spawn events, got {spawns}");
        assert_eq!(despawns, 10, "expected 10 despawn events, got {despawns}");
    }

    #[test]
    fn queue_drains_preserve_pending_capacity() {
        let config = InterestConfig::new(50.0);
        let mut tracker = InterestTracker::new(config);
        tracker.spawn_queue.reserve(4);
        tracker.despawn_queue.reserve(4);
        let capacities = (
            tracker.spawn_queue.capacity(),
            tracker.despawn_queue.capacity(),
        );

        tracker.spawn_queue.push(SpawnMessage {
            conn: conn(1),
            entity: entity(1),
            payload: Vec::new(),
        });
        tracker.despawn_queue.push(DespawnMessage {
            conn: conn(1),
            entity: entity(1),
        });

        assert_eq!(tracker.drain_spawns().len(), 1);
        assert_eq!(tracker.drain_despawns().len(), 1);
        assert!(tracker.spawn_queue.is_empty());
        assert!(tracker.despawn_queue.is_empty());
        assert_eq!(tracker.spawn_queue.capacity(), capacities.0);
        assert_eq!(tracker.despawn_queue.capacity(), capacities.1);
    }

    #[test]
    fn custom_predicate_excludes_entity() {
        let config = InterestConfig::new(100.0);
        let mut tracker = InterestTracker::new(config);
        let w = world();
        let c = conn(1);
        let e = entity(42);

        tracker.add_client(c);
        tracker.set_view_origin(c, Vec3::ZERO);
        tracker.track_entity(e, Vec3::new(5.0, 0.0, 0.0));

        // Predicate: always false ("behind wall").
        let behind_wall: RelevancyPredicate = Arc::new(|_world, _entity, _conn| false);
        tracker
            .rules_mut()
            .set_entity_override(e, NetworkRelevancy::Custom(behind_wall));

        tracker.tick(&w);
        let spawns = tracker.drain_spawns();
        assert!(
            spawns.is_empty(),
            "entity behind wall should not have spawned"
        );
    }

    #[test]
    fn always_relevant_entity_outside_radius() {
        let config = InterestConfig::new(10.0);
        let mut tracker = InterestTracker::new(config);
        let w = world();
        let c = conn(1);
        let e = entity(5);

        tracker.add_client(c);
        tracker.set_view_origin(c, Vec3::ZERO);
        // Entity is far outside the interest radius.
        tracker.track_entity(e, Vec3::new(9999.0, 0.0, 0.0));
        tracker
            .rules_mut()
            .set_entity_override(e, NetworkRelevancy::AlwaysRelevant);

        tracker.tick(&w);
        let spawns = tracker.drain_spawns();
        assert_eq!(
            spawns.len(),
            1,
            "AlwaysRelevant entity must spawn regardless of distance"
        );
        assert_eq!(spawns[0].entity, e);
        assert_eq!(spawns[0].conn, c);
    }

    #[test]
    fn owner_only_relevancy() {
        let config = InterestConfig::new(100.0);
        let mut tracker = InterestTracker::new(config);
        let w = world();
        let owner = conn(1);
        let other = conn(2);
        let e = entity(7);

        tracker.add_client(owner);
        tracker.add_client(other);
        tracker.set_view_origin(owner, Vec3::ZERO);
        tracker.set_view_origin(other, Vec3::ZERO);
        tracker.track_entity(e, Vec3::new(5.0, 0.0, 0.0));

        tracker
            .rules_mut()
            .set_entity_override(e, NetworkRelevancy::OwnerOnly);
        tracker.rules_mut().set_owner(e, owner);

        tracker.tick(&w);
        let spawns = tracker.drain_spawns();

        let owner_spawned = spawns.iter().any(|s| s.conn == owner && s.entity == e);
        let other_spawned = spawns.iter().any(|s| s.conn == other && s.entity == e);

        assert!(owner_spawned, "owner must see entity");
        assert!(!other_spawned, "other client must not see OwnerOnly entity");
    }

    #[test]
    fn team_only_relevancy() {
        let config = InterestConfig::new(100.0);
        let mut tracker = InterestTracker::new(config);
        let w = world();
        let team_a = TeamId(1);
        let c_a = conn(1);
        let c_b = conn(2);
        let e = entity(9);

        tracker.add_client(c_a);
        tracker.add_client(c_b);
        tracker.set_view_origin(c_a, Vec3::ZERO);
        tracker.set_view_origin(c_b, Vec3::ZERO);
        tracker.track_entity(e, Vec3::new(5.0, 0.0, 0.0));

        tracker
            .rules_mut()
            .set_entity_override(e, NetworkRelevancy::TeamOnly(team_a));
        tracker.rules_mut().set_entity_team(e, team_a);
        tracker.rules_mut().set_conn_team(c_a, team_a);
        // c_b has no team assigned.

        tracker.tick(&w);
        let spawns = tracker.drain_spawns();

        let ca_spawned = spawns.iter().any(|s| s.conn == c_a && s.entity == e);
        let cb_spawned = spawns.iter().any(|s| s.conn == c_b && s.entity == e);

        assert!(ca_spawned, "team-a client must see entity");
        assert!(!cb_spawned, "non-team client must not see TeamOnly entity");
    }

    // -----------------------------------------------------------------------
    // W10 correctness #8: three-phase update shape regression tests.
    //
    // These tests exercise the three-phase API directly (plan_update ->
    // resolve_custom -> apply_update) to lock in the structural shape that
    // removes the prior Stacked-Borrows UB at the `net_interest` system call
    // site. The convenience `tick(&world)` wrapper exists for ergonomic
    // standalone use; the production code path uses the explicit phases.
    // -----------------------------------------------------------------------

    /// Regression: the `Custom` predicate must run during phase 2
    /// (`resolve_custom`) -- AFTER `plan_update` has returned and the
    /// `&InterestTracker` borrow has been dropped. This is the property that
    /// makes the restructure sound: the `&mut tracker` borrow needed by
    /// phase 3 cannot overlap with the `&world` borrow needed by phase 2,
    /// because each is held in a separate statement.
    #[test]
    fn interest_custom_predicate_evaluates_after_update_returns() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let config = InterestConfig::new(100.0);
        let mut tracker = InterestTracker::new(config);
        let w = world();
        let c = conn(11);
        let e = entity(123);

        tracker.add_client(c);
        tracker.set_view_origin(c, Vec3::ZERO);
        tracker.track_entity(e, Vec3::new(5.0, 0.0, 0.0));

        // The closure records the order in which it was invoked. We compare
        // against a counter that we bump at the boundary between phase 1
        // (plan_update) and phase 2 (resolve_custom). If the closure ran
        // during phase 1, the recorded value would be 0 (pre-bump). The
        // contract is that the closure only runs during phase 2, so the
        // recorded value must be >= 1.
        let phase_marker = Arc::new(AtomicUsize::new(0));
        let observed = Arc::new(AtomicUsize::new(0));
        let pm = phase_marker.clone();
        let obs = observed.clone();
        let predicate: RelevancyPredicate = Arc::new(move |_world, _e, _c| {
            obs.store(pm.load(Ordering::SeqCst), Ordering::SeqCst);
            true
        });
        tracker
            .rules_mut()
            .set_entity_override(e, NetworkRelevancy::Custom(predicate));

        // Phase 1: read-only.
        let plan = tracker.plan_update();
        assert_eq!(
            plan.pending_custom_len(),
            1,
            "plan_update must defer Custom predicate evaluation, not run it inline"
        );
        assert_eq!(
            observed.load(Ordering::SeqCst),
            0,
            "predicate must NOT have been invoked during plan_update"
        );

        // Boundary: tracker borrow is dead, world borrow not yet taken.
        phase_marker.store(1, Ordering::SeqCst);

        // Phase 2: resolve custom against &world.
        let resolved = plan.resolve_custom(&w);
        assert_eq!(
            observed.load(Ordering::SeqCst),
            1,
            "predicate must have been invoked during resolve_custom (after the \
             phase-1 borrow was dropped)"
        );

        // Phase 3: apply.
        tracker.apply_update(resolved);

        let spawns = tracker.drain_spawns();
        assert_eq!(
            spawns.len(),
            1,
            "predicate returned true; entity must spawn"
        );
        assert_eq!(spawns[0].conn, c);
        assert_eq!(spawns[0].entity, e);
    }

    /// Regression: a `Custom` predicate that observes shared `&World` state
    /// still receives the same world the rest of the system sees. The
    /// restructure must not silently swap in an empty / unrelated world.
    #[test]
    fn interest_custom_predicate_sees_real_world_in_phase_two() {
        let config = InterestConfig::new(100.0);
        let mut tracker = InterestTracker::new(config);
        let mut w = world();
        // Spawn a real entity in the world so the predicate has something
        // observable to confirm it received the right `&World`.
        let world_entity = w.spawn();

        let c = conn(7);
        let e = entity(123);

        tracker.add_client(c);
        tracker.set_view_origin(c, Vec3::ZERO);
        tracker.track_entity(e, Vec3::new(2.0, 0.0, 0.0));

        let predicate: RelevancyPredicate = Arc::new(move |world, _entity, _conn| {
            // The predicate is `true` only if the world contains the
            // spawned entity. If the restructure passed an empty world
            // by mistake, this would return `false` and the entity
            // would not spawn.
            world.is_alive(world_entity)
        });
        tracker
            .rules_mut()
            .set_entity_override(e, NetworkRelevancy::Custom(predicate));

        let plan = tracker.plan_update();
        let resolved = plan.resolve_custom(&w);
        tracker.apply_update(resolved);

        let spawns = tracker.drain_spawns();
        assert_eq!(
            spawns.len(),
            1,
            "Custom predicate must receive the same &World we passed to resolve_custom"
        );
    }
}
