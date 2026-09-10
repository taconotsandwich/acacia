use super::*;

impl World {
    // ------------------------------------------------------------------
    // Reservation lifecycle
    // ------------------------------------------------------------------

    /// Reserve an entity handle without inserting into any archetype.
    /// The entity is marked alive (generation set, alive_count incremented)
    /// so `is_alive(e)` returns true immediately. Archetype insertion
    /// happens when `flush_reserved_entity` is called.
    pub fn reserve_entity(&mut self) -> Entity {
        self.materialize_reserved();
        let entity = if let Some(index) = self.free_list.pop() {
            let meta = &mut self.entities[index as usize];
            meta.alive = true;
            meta.archetype_id = ArchetypeId::EMPTY;
            meta.row = u32::MAX;
            Entity::new(index, meta.generation)
        } else {
            let index = self.next_index.fetch_add(1, Ordering::Relaxed);
            debug_assert_eq!(index, self.entities.len() as u32);
            let meta = EntityMeta {
                generation: 1,
                alive: true,
                archetype_id: ArchetypeId::EMPTY,
                row: u32::MAX,
            };
            self.entities.push(meta);
            Entity::new(index, 1)
        };
        self.alive_count += 1;
        entity
    }

    /// Whether this handle is alive and has not entered component storage.
    pub fn is_reserved_entity(&self, entity: Entity) -> bool {
        self.entity_location(entity)
            .is_some_and(|(_, row)| row == u32::MAX as usize)
            && !self.pending_reserved_releases.lock().contains(&entity)
    }

    /// Release an entity that was reserved but never inserted into an archetype.
    ///
    /// This is rollback, not despawn: no component storage exists and despawn
    /// observers must not see an attachment that was never committed.
    ///
    /// Returns true only for a live reservation that has not been flushed into
    /// an archetype. A flushed entity, a dead entity, a stale generation and a
    /// second release all return false. On success the entity is no longer
    /// alive, its generation is bumped, and its index goes back on the free list
    /// for the next [`reserve_entity`](Self::reserve_entity) or
    /// [`spawn`](Self::spawn) to reuse. Any release queued through
    /// [`release_reserved_entity_shared`](Self::release_reserved_entity_shared)
    /// is applied first, so releasing the same handle both ways yields true once.
    #[doc(hidden)]
    pub fn release_reserved_entity(&mut self, entity: Entity) -> bool {
        self.materialize_reserved();
        self.finish_reserved_release(entity)
    }

    /// Queue the rollback of a reservation without exclusive world access.
    ///
    /// This is the shared-handle counterpart of
    /// [`release_reserved_entity`](Self::release_reserved_entity), reached from
    /// [`WorldAccess::release_reserved_entity`](crate::world_access::WorldAccess::release_reserved_entity).
    /// A shared reference cannot touch the entity table, so the release is
    /// parked in interior mutability and applied by
    /// [`materialize_reserved`](Self::materialize_reserved) at the next
    /// exclusive allocator entry point -- `spawn`, `reserve_entity`,
    /// `release_reserved_entity`, `flush_reserved_entity`, `despawn`, or a
    /// `CommandQueue::apply` flush -- each of which drains the queue before it
    /// does anything else. Until one of those runs the entity still reads as
    /// alive; afterwards `is_alive` is false, the generation is bumped, and the
    /// next reservation or spawn reuses the index.
    ///
    /// Returns true only when `entity` is, at the time of this call, a live
    /// reservation that has not been flushed into an archetype and is not
    /// already queued for release. A flushed entity, a dead entity, a stale
    /// generation and a second release all return false.
    #[doc(hidden)]
    pub fn release_reserved_entity_shared(&self, entity: Entity) -> bool {
        let Some((_, row)) = self.entity_location(entity) else {
            return false;
        };
        if row != u32::MAX as usize {
            return false;
        }
        let mut pending = self.pending_reserved_releases.lock();
        if pending.contains(&entity) {
            return false;
        }
        pending.push(entity);
        true
    }

    /// Apply one reserved-entity release. Callers must have materialized the
    /// cursor reservations first, so every reserved index owns an `EntityMeta`.
    fn finish_reserved_release(&mut self, entity: Entity) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        let meta = &mut self.entities[entity.index() as usize];
        if meta.row != u32::MAX {
            return false;
        }
        meta.generation = meta
            .generation
            .checked_add(1)
            .expect("entity generation exhausted");
        meta.alive = false;
        meta.archetype_id = ArchetypeId::EMPTY;
        self.free_list.push(entity.index());
        self.alive_count -= 1;
        self.bump_structural_epoch();
        true
    }

    pub(crate) fn reservation_cursor(&self) -> &AtomicU32 {
        &self.next_index
    }

    /// Bring the entity table in line with the atomic reservation cursor and
    /// apply every release queued through a shared world handle. This is the
    /// single point where a shared-handle release becomes visible, and every
    /// exclusive allocator entry point calls it before doing anything else.
    pub(crate) fn materialize_reserved(&mut self) {
        let target = *self.next_index.get_mut() as usize;
        debug_assert!(self.entities.len() <= target);
        while self.entities.len() < target {
            self.entities.push(EntityMeta {
                generation: 1,
                alive: true,
                archetype_id: ArchetypeId::EMPTY,
                row: u32::MAX,
            });
            self.alive_count += 1;
        }
        self.drain_pending_reserved_releases();
    }

    /// Apply the releases parked by `release_reserved_entity_shared`. A queued
    /// release whose entity was flushed or despawned in the meantime is dropped.
    fn drain_pending_reserved_releases(&mut self) {
        if self.pending_reserved_releases.get_mut().is_empty() {
            return;
        }
        let pending = core::mem::take(self.pending_reserved_releases.get_mut());
        for entity in pending {
            self.finish_reserved_release(entity);
        }
    }

    /// Insert a previously reserved entity into the empty archetype.
    /// Called during a command flush. No-op if already flushed.
    pub fn flush_reserved_entity(&mut self, entity: Entity) {
        self.materialize_reserved();
        if !self.is_alive(entity) {
            return;
        }
        let meta = self.entities[entity.index() as usize];
        if meta.row != u32::MAX {
            return;
        }
        let row = self.archetypes.push_empty_row(entity);
        self.entities[entity.index() as usize].row = row as u32;
        // Deferred archetype insertion: the column push may reallocate.
        self.bump_structural_epoch();
    }
}
