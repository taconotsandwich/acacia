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

use acacia_core::{Entity, Resource};
use acacia_ecs::World;
use glam::Vec3;

use crate::core::net::ConnectionId;
use crate::interest::grid::SpatialGrid;
use crate::interest::relevancy::{NetworkRelevancy, TeamId};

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

    /// Evaluate whether `entity` should be in `conn`'s relevancy set, given:
    /// - `in_radius`: whether the entity's position is within the client's
    ///   spatial interest radius (already computed by the tracker).
    /// - `world`: read-only ECS world for `Custom` predicates.
    pub fn is_relevant(
        &self,
        entity: Entity,
        conn: ConnectionId,
        in_radius: bool,
        world: &World,
    ) -> bool {
        match self.rule_for(entity) {
            NetworkRelevancy::Default => in_radius,
            NetworkRelevancy::AlwaysRelevant => true,
            NetworkRelevancy::OwnerOnly => self.entity_owner.get(&entity).copied() == Some(conn),
            NetworkRelevancy::TeamOnly(team) => {
                let entity_team = self.entity_team.get(&entity).copied();
                let conn_team = self.conn_team.get(&conn).copied();
                entity_team.is_some() && entity_team == conn_team && entity_team == Some(*team)
            }
            NetworkRelevancy::Custom(f) => f(world, entity, conn),
        }
    }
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
    grid: SpatialGrid,
    pub rules: RelevancyRules,
    config: InterestConfig,
    /// Per-connection current relevancy sets.
    client_sets: HashMap<ConnectionId, HashSet<Entity>>,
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
            grid: SpatialGrid::new(cell_size),
            rules: RelevancyRules::new(),
            config,
            client_sets: HashMap::new(),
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
        self.client_sets.entry(conn).or_default();
    }

    /// Remove a connection and clear its relevancy set (no despawn messages
    /// are generated for departed clients).
    pub fn remove_client(&mut self, conn: ConnectionId) {
        self.client_sets.remove(&conn);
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

    /// Recompute relevancy sets for all known connections.
    ///
    /// For each client, performs a spatial query and evaluates per-entity
    /// rules. Entities that enter the set get a `SpawnMessage` enqueued;
    /// entities that leave get a `DespawnMessage` enqueued.
    ///
    /// This is called once per tick by the `net_interest` system.
    pub fn update(&mut self, world: &World) {
        let conns: Vec<ConnectionId> = self.client_sets.keys().copied().collect();
        let radius = self.config.interest_radius;

        for conn in conns {
            let origin = match self.view_origins.get(&conn) {
                Some(o) => *o,
                None => Vec3::ZERO,
            };

            // Spatial candidates: all entities within the interest radius.
            let candidates: HashSet<Entity> = self.grid.query_radius(origin, radius).collect();

            // Compute new set using rules evaluation.
            let mut new_set: HashSet<Entity> = HashSet::new();
            for &entity in &candidates {
                if self.rules.is_relevant(entity, conn, true, world) {
                    new_set.insert(entity);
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
                        if self.rules.is_relevant(entity, conn, false, world) {
                            new_set.insert(entity);
                        }
                    }
                }
            }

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

            *old_set = new_set;
        }
    }

    // -----------------------------------------------------------------------
    // Queue access
    // -----------------------------------------------------------------------

    /// Drain all pending spawn messages. Called each tick by the replication
    /// module (or game systems) after `update`.
    pub fn drain_spawns(&mut self) -> Vec<SpawnMessage> {
        std::mem::take(&mut self.spawn_queue)
    }

    /// Drain all pending despawn messages. Called each tick by the replication
    /// module.
    pub fn drain_despawns(&mut self) -> Vec<DespawnMessage> {
        std::mem::take(&mut self.despawn_queue)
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
            tracker.update(&w);
            let s = tracker.drain_spawns();
            spawns += s.len();

            // Move entity outside radius.
            tracker.update_position(e, Vec3::new(1000.0, 0.0, 0.0));
            tracker.update(&w);
            let d = tracker.drain_despawns();
            despawns += d.len();

            let _ = cycle;
        }

        assert_eq!(spawns, 10, "expected 10 spawn events, got {spawns}");
        assert_eq!(despawns, 10, "expected 10 despawn events, got {despawns}");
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
        let behind_wall: Arc<dyn Fn(&World, Entity, ConnectionId) -> bool + Send + Sync> =
            Arc::new(|_world, _entity, _conn| false);
        tracker
            .rules_mut()
            .set_entity_override(e, NetworkRelevancy::Custom(behind_wall));

        tracker.update(&w);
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

        tracker.update(&w);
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

        tracker.update(&w);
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

        tracker.update(&w);
        let spawns = tracker.drain_spawns();

        let ca_spawned = spawns.iter().any(|s| s.conn == c_a && s.entity == e);
        let cb_spawned = spawns.iter().any(|s| s.conn == c_b && s.entity == e);

        assert!(ca_spawned, "team-a client must see entity");
        assert!(!cb_spawned, "non-team client must not see TeamOnly entity");
    }
}
