use super::*;
use crate::query::mark_on_write::MutRef;

impl World {
    // ------------------------------------------------------------------
    // Resources
    // ------------------------------------------------------------------

    /// Insert a resource, in place of the one of its type if there is one.
    /// Either way it counts as changed.
    pub fn insert_resource<R: Resource>(&mut self, resource: R) {
        self.resources.insert(resource);
    }

    /// Get a shared reference to a resource. Panics if not present.
    pub fn resource<R: Resource>(&self) -> Borrow<'_, R> {
        self.resources
            .borrow::<R>()
            .unwrap_or_else(|| panic!("resource {} not found", core::any::type_name::<R>()))
    }

    /// Exclusive access to a resource, which counts as changed on the first
    /// write. Panics if not present.
    pub fn resource_mut<R: Resource>(&mut self) -> MutRef<'_, R> {
        self.resources
            .get_mut::<R>()
            .unwrap_or_else(|| panic!("resource {} not found", core::any::type_name::<R>()))
    }

    pub fn get_resource<R: Resource>(&self) -> Option<Borrow<'_, R>> {
        self.resources.borrow::<R>()
    }

    /// [`Self::resource_mut`], or nothing if the resource is not present.
    pub fn get_resource_mut<R: Resource>(&mut self) -> Option<MutRef<'_, R>> {
        self.resources.get_mut::<R>()
    }

    pub fn remove_resource<R: Resource>(&mut self) -> Option<R> {
        self.resources.remove::<R>()
    }

    /// Temporarily remove a resource so the closure can access it and the
    /// world exclusively. Preserve its box and cloning metadata, including
    /// when the closure unwinds. The closure must not insert another `R`. The
    /// resource counts as changed when the closure has written it.
    #[cfg(feature = "std")]
    pub fn resource_scope<R: Resource, T>(&mut self, run: impl FnOnce(&mut Self, MutRef<'_, R>) -> T) -> Option<T> {
        let mut slot = self.resources.take_slot::<R>()?;
        let mut written = false;
        let resource = MutRef::scoped(slot.value_mut::<R>(), &mut written);
        let result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| run(self, resource)));
        let replaced = self.resources.restore_slot(slot, written);
        match result {
            Ok(value) => {
                assert!(!replaced, "resource_scope must not insert its scoped resource type");
                Some(value)
            }
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    // ------------------------------------------------------------------
    // Events
    // ------------------------------------------------------------------

    pub fn register_event<E: Event>(&mut self) {
        self.events.register::<E>();
    }

    pub fn send_event<E: Event>(&mut self, event: E) {
        self.events.send(event);
    }

    pub fn send_event_to<E: Event>(&mut self, target: Entity, event: E) -> bool {
        if !self.is_alive(target) {
            return false;
        }
        self.events.send_to(target, event);
        true
    }

    pub fn read_events<E: Event>(&self) -> Option<Borrow<'_, [E]>> {
        self.events.read_queue::<E>()
    }

    pub fn read_events_for<E: Event>(&self, target: Entity) -> Option<Borrow<'_, [E]>> {
        self.events.read_queue_for::<E>(target)
    }

    pub fn swap_events(&mut self) {
        self.events.swap_all();
        self.despawn_log.swap();
    }

    // ------------------------------------------------------------------
    // Commands
    // ------------------------------------------------------------------

    /// Flush a single command queue against the world.
    pub fn flush_command_queue(&mut self, queue: &mut crate::command::CommandQueue) -> bool {
        queue.apply(self)
    }

    pub fn change_cursor(&self) -> ChangeCursor {
        self.resources.clock.current()
    }

    pub fn component_added_at(&self, entity: Entity, type_id: ComponentTypeId) -> Option<ChangeCursor> {
        let (archetype, row) = self.entity_location(entity)?;
        self.archetypes
            .get(archetype)
            .row_change(type_id, row)
            .map(|change| change.added)
    }

    pub fn change_read(&self, reader: &ChangeReader) -> ChangeRead {
        ChangeRead::new(reader.cursor(), self.change_cursor())
    }

    /// Structural: visits inactive rows too, and activation alone is not a
    /// change. Activity transitions come from [`World::iter_activity_changes`].
    pub fn iter_component_changes_by_id(
        &self,
        type_id: ComponentTypeId,
        read: ChangeRead,
    ) -> impl Iterator<Item = ComponentChange> + '_ {
        self.archetypes
            .active_ids()
            .iter()
            .map(|id| self.archetypes.get(*id))
            .filter(move |table| table.has_component(type_id))
            .filter_map(move |table| Some((table, table.change_trackers(type_id)?)))
            .flat_map(move |(table, trackers)| {
                trackers.candidate_chunks(read).flat_map(move |rows| {
                    rows.filter_map(move |row| {
                        let change = trackers.get(row);
                        let added = read.contains(change.added);
                        let changed = read.contains(change.changed);
                        (added || changed).then(|| ComponentChange {
                            entity: table.entity_at(row),
                            added,
                            changed,
                        })
                    })
                })
            })
    }

    pub fn component_change_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
        read: ChangeRead,
    ) -> Option<ComponentChange> {
        let (archetype_id, row) = self.entity_location(entity)?;
        let table = self.archetypes.get(archetype_id);
        if !table.has_component(type_id) {
            return None;
        }
        let change = table.row_change(type_id, row);
        Some(ComponentChange {
            entity,
            added: change.is_some_and(|change| read.contains(change.added)),
            changed: change.is_some_and(|change| read.contains(change.changed)),
        })
    }

    pub(crate) fn next_change_cursor(&self) -> ChangeCursor {
        self.resources.clock.next()
    }
}
