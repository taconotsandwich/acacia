use super::*;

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
            client_radii: HashMap::new(),
            subscriptions: HashMap::new(),
            bridge_generation: None,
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
        self.rules.entity_rules.remove(&entity);
        self.rules.entity_owner.remove(&entity);
        self.rules.entity_team.remove(&entity);
        for subscriptions in self.subscriptions.values_mut() {
            subscriptions.remove(&entity);
        }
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
        self.client_radii.remove(&conn);
        self.subscriptions.remove(&conn);
        self.rules.conn_team.remove(&conn);
        self.spawn_queue.retain(|message| message.conn != conn);
        self.despawn_queue.retain(|message| message.conn != conn);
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

        let mut new_sets: HashMap<ConnectionId, HashSet<Entity>> = HashMap::new();
        let mut pending_custom: Vec<PendingCustom> = Vec::new();

        for conn in conns {
            let origin = match self.view_origins.get(&conn) {
                Some(o) => *o,
                None => Vec3::ZERO,
            };

            // Spatial candidates: all entities within the interest radius.
            let radius = self
                .client_radii
                .get(&conn)
                .copied()
                .unwrap_or(Some(self.config.interest_radius));
            let mut candidates: HashSet<Entity> = radius
                .into_iter()
                .flat_map(|radius| self.grid.query_radius(origin, radius))
                .collect();
            if let Some(subscriptions) = self.subscriptions.get(&conn) {
                candidates.extend(subscriptions.iter().copied());
            }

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
