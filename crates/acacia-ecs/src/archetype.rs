use std::collections::HashMap;

use acacia_core::{ArchetypeId, ComponentTypeId, Entity};

use crate::change_detection::{
    ChangeCursor, ChangeRead, ComponentChangeChunkIter, ComponentChangeTrackers, RowChange,
};
use crate::column::{ColumnCell, ColumnRegistration, ComponentColumn, OwnedColumn, TypedColumn};

// ---------------------------------------------------------------------------
// ArchetypeTable
// ---------------------------------------------------------------------------

/// A table that stores all entities sharing the exact same set of component
/// types. Storage is SoA (Structure of Arrays): each component type occupies
/// its own contiguous column, and all columns are kept in lockstep with the
/// `entities` vec.
pub struct ArchetypeTable {
    id: ArchetypeId,
    /// Sorted list of component types that define this archetype's identity.
    component_types: Vec<ComponentTypeId>,
    /// Entity handles, one per row. `entities[row]` owns the data at `columns[*][row]`.
    entities: Vec<Entity>,
    /// Component data columns, keyed by component type.
    columns: HashMap<ComponentTypeId, ColumnCell>,
    /// Per-component row versions. Storage is fixed per row and does not grow
    /// with the number of systems or external change readers.
    changes: HashMap<ComponentTypeId, ComponentChangeTrackers>,
}

impl ArchetypeTable {
    /// Create a new, empty table for the given archetype id and component types.
    ///
    fn new(
        id: ArchetypeId,
        component_type_ids: &[ComponentTypeId],
        registrations: &HashMap<ComponentTypeId, ColumnRegistration>,
    ) -> Self {
        let mut component_types = component_type_ids.to_vec();
        component_types.sort_unstable();

        let columns = component_types
            .iter()
            .map(|type_id| {
                let registration = registrations.get(type_id).unwrap_or_else(|| {
                    panic!("component type {type_id:?} has no column registration")
                });
                let column = registration.create();
                assert_eq!(
                    column.get().component_type_id(),
                    *type_id,
                    "component column constructor returned the wrong type id"
                );
                (*type_id, ColumnCell::new(column))
            })
            .collect();

        let changes = component_types
            .iter()
            .map(|type_id| (*type_id, ComponentChangeTrackers::new()))
            .collect();

        Self {
            id,
            component_types,
            entities: Vec::new(),
            columns,
            changes,
        }
    }

    /// Return this table's archetype id.
    #[inline]
    pub fn id(&self) -> ArchetypeId {
        self.id
    }

    /// Return the sorted set of component types that define this archetype.
    #[inline]
    pub fn component_types(&self) -> &[ComponentTypeId] {
        &self.component_types
    }

    /// Return the number of entities (rows) currently stored.
    #[inline]
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Return `true` if no entities are stored.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Return the slice of entity handles, indexed by row.
    #[inline]
    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// Push a new row: append `entity` to the entity list and push the
    /// corresponding component data into each column.
    ///
    /// `component_data` must contain exactly one entry for each component type
    /// in this archetype; extra or missing types will cause a panic.
    ///
    /// Returns the row index of the newly inserted entity.
    ///
    /// # Safety
    ///
    /// Each `*const u8` in `component_data` must point to a valid,
    /// fully-initialised value whose registered `Send + Sync + 'static`
    /// representation, layout, and glue match the corresponding column. For non-`Copy`
    /// representations, ownership transfers into the columns; sources must not
    /// be accessed or dropped afterward and must not alias another owned value.
    unsafe fn push_row(
        &mut self,
        entity: Entity,
        component_data: &[(ComponentTypeId, *const u8)],
        change_data: &[(ComponentTypeId, RowChange)],
    ) -> usize {
        assert_eq!(
            component_data.len(),
            self.component_types.len(),
            "component_data length ({}) does not match archetype column count ({})",
            component_data.len(),
            self.component_types.len(),
        );
        assert_eq!(
            change_data.len(),
            self.component_types.len(),
            "change_data length ({}) does not match archetype column count ({})",
            change_data.len(),
            self.component_types.len(),
        );

        let row = self.entities.len();
        self.entities.push(entity);

        for (type_id, ptr) in component_data {
            let col = self
                .columns
                .get_mut(type_id)
                .unwrap_or_else(|| panic!("component type {:?} not found in archetype", type_id));
            // SAFETY: The caller guarantees the column's full representation,
            // metadata, and ownership-transfer contract for `ptr`.
            unsafe { col.push(*ptr) };
        }

        for (type_id, change) in change_data {
            self.changes
                .get_mut(type_id)
                .unwrap_or_else(|| panic!("component type {:?} has no change tracker", type_id))
                .push(*change);
        }

        row
    }

    /// Remove the entity at `row` using swap-remove across all columns.
    ///
    /// Returns the entity that was swapped into the vacated slot (the entity
    /// that previously occupied the last row), or `None` if the removed entity
    /// was already the last row.
    ///
    /// # Panics
    ///
    /// Panics if `row >= self.len()`.
    fn swap_remove_row(&mut self, row: usize) -> Option<Entity> {
        let last = self.entities.len().checked_sub(1).expect("table is empty");

        self.entities.swap(row, last);
        self.entities.pop();

        let mut first_panic = None;
        for col in self.columns.values_mut() {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                col.get_mut().swap_remove(row);
            }));
            if first_panic.is_none() {
                first_panic = result.err();
            }
        }

        for trackers in self.changes.values_mut() {
            trackers.swap_remove(row);
        }

        if let Some(payload) = first_panic {
            std::panic::resume_unwind(payload);
        }

        if row == last {
            None
        } else {
            Some(self.entities[row])
        }
    }

    /// Return a shared erased column for raw-id APIs.
    #[inline]
    pub(crate) fn get_column(&self, type_id: ComponentTypeId) -> Option<&dyn ComponentColumn> {
        self.columns.get(&type_id).map(ColumnCell::get)
    }

    #[inline]
    pub(crate) fn get_owned_column(&self, type_id: ComponentTypeId) -> Option<&OwnedColumn> {
        self.columns.get(&type_id).map(ColumnCell::owned)
    }

    #[inline]
    pub(crate) fn column_and_changes_mut(
        &mut self,
        type_id: ComponentTypeId,
    ) -> Option<(&mut OwnedColumn, &mut ComponentChangeTrackers)> {
        let column = self.columns.get_mut(&type_id)?.owned_mut();
        let trackers = self
            .changes
            .get_mut(&type_id)
            .expect("component column must have change trackers");
        Some((column, trackers))
    }

    /// Return the base pointer and item size for a shared erased column.
    ///
    /// The pointer remains valid only while this table is not structurally
    /// mutated. Obtaining it does not grant permission to mutate the column.
    #[inline]
    pub fn column_raw_parts(&self, type_id: ComponentTypeId) -> Option<(*const u8, usize)> {
        self.columns.get(&type_id).map(ColumnCell::raw_parts)
    }

    #[inline]
    pub(crate) fn column_ptr_at(&self, type_id: ComponentTypeId, row: usize) -> Option<*const u8> {
        self.columns.get(&type_id).map(|column| column.ptr_at(row))
    }

    #[inline]
    pub(crate) fn column_ptr_at_mut(
        &mut self,
        type_id: ComponentTypeId,
        row: usize,
    ) -> Option<*mut u8> {
        self.columns
            .get_mut(&type_id)
            .map(|column| column.ptr_at_mut(row))
    }

    /// Resolve a mutable column through its interior-mutability boundary.
    ///
    /// # Safety
    ///
    /// The caller must have exclusive access to this component column for the
    /// returned pointer's use and must prevent structural table mutation.
    #[inline]
    pub(crate) unsafe fn column_ptr_at_mut_unchecked(
        &self,
        type_id: ComponentTypeId,
        row: usize,
    ) -> Option<*mut u8> {
        let column = self.columns.get(&type_id)?;
        // SAFETY: the caller guarantees exclusive access to the column.
        Some(unsafe { (&mut *column.as_ptr()).ptr_at_mut(row) })
    }

    #[inline]
    pub(crate) fn column_contains_element_ptr(
        &self,
        type_id: ComponentTypeId,
        ptr: *const u8,
    ) -> bool {
        self.columns
            .get(&type_id)
            .is_some_and(|column| column.contains_element_ptr(ptr))
    }

    #[inline]
    pub(crate) fn typed_slice<T: 'static>(&self) -> Option<&[T]> {
        self.typed_slice_by_id(ComponentTypeId::of::<T>())
    }

    #[inline]
    pub(crate) fn typed_slice_by_id<T: 'static>(&self, type_id: ComponentTypeId) -> Option<&[T]> {
        let column = self.columns.get(&type_id)?;
        Some(
            column
                .get()
                .as_any()
                .downcast_ref::<TypedColumn<T>>()
                .expect("typed component id resolved to a non-typed column")
                .as_slice(),
        )
    }

    #[inline]
    pub(crate) fn typed_slice_mut_by_id<T: 'static>(
        &mut self,
        type_id: ComponentTypeId,
    ) -> Option<&mut [T]> {
        self.columns
            .get_mut(&type_id)?
            .get_mut()
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .map(TypedColumn::as_mut_slice)
    }

    /// Resolve a statically typed column through a shared table projection.
    ///
    /// # Safety
    ///
    /// The caller must have exclusive scheduler access to `T` in this table
    /// for the returned slice's lifetime.
    #[inline]
    pub(crate) unsafe fn typed_slice_mut_ptr<T: 'static>(&self) -> Option<*mut [T]> {
        let column = self.columns.get(&ComponentTypeId::of::<T>())?;
        // SAFETY: the caller provides exclusive access to this component column.
        let column = unsafe { (&mut *column.as_ptr()).get_mut() };
        column
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .map(|typed| typed.as_mut_slice() as *mut [T])
    }

    #[inline]
    pub(crate) fn row_change(&self, component: ComponentTypeId, row: usize) -> Option<RowChange> {
        self.changes
            .get(&component)
            .map(|trackers| trackers.get(row))
    }

    #[inline]
    pub(crate) fn row_changed_since(
        &self,
        component: ComponentTypeId,
        row: usize,
        read: ChangeRead,
    ) -> bool {
        self.row_change(component, row)
            .is_some_and(|change| read.contains(change.changed))
    }

    #[inline]
    pub(crate) fn row_added_since(
        &self,
        component: ComponentTypeId,
        row: usize,
        read: ChangeRead,
    ) -> bool {
        self.row_change(component, row)
            .is_some_and(|change| read.contains(change.added))
    }

    pub(crate) fn component_change_candidate_chunks(
        &self,
        component: ComponentTypeId,
        read: ChangeRead,
    ) -> Option<ComponentChangeChunkIter<'_>> {
        self.changes
            .get(&component)
            .map(|trackers| trackers.candidate_chunks(read))
    }

    #[inline]
    pub(crate) fn mark_changed(
        &self,
        component: ComponentTypeId,
        row: usize,
        cursor: ChangeCursor,
    ) {
        self.changes
            .get(&component)
            .expect("component change tracker must exist")
            .mark_changed(row, cursor);
    }

    #[inline]
    pub(crate) fn change_trackers(
        &self,
        component: ComponentTypeId,
    ) -> Option<&ComponentChangeTrackers> {
        self.changes.get(&component)
    }

    #[cfg(test)]
    pub(crate) fn change_tracker_len(&self, component: ComponentTypeId) -> Option<usize> {
        self.changes
            .get(&component)
            .map(ComponentChangeTrackers::len)
    }

    /// Return the entity handle stored at `row`.
    ///
    /// # Panics
    ///
    /// Panics if `row >= self.len()`.
    #[inline]
    pub fn entity_at(&self, row: usize) -> Entity {
        self.entities[row]
    }

    /// Return `true` if this archetype contains a column for `type_id`.
    #[inline]
    pub fn has_component(&self, type_id: ComponentTypeId) -> bool {
        self.columns.contains_key(&type_id)
    }
}

// ---------------------------------------------------------------------------
// Archetypes
// ---------------------------------------------------------------------------

/// The collection of all archetype tables plus caches for structural-change
/// graph edges and identity lookups.
pub struct Archetypes {
    tables: Vec<ArchetypeTable>,
    column_registrations: HashMap<ComponentTypeId, ColumnRegistration>,
    /// Identity map: sorted component-type set -> archetype id.
    by_components: HashMap<Vec<ComponentTypeId>, ArchetypeId>,
    /// Graph edge cache for component additions:
    /// (source archetype, added component type) -> target archetype.
    add_edges: HashMap<(ArchetypeId, ComponentTypeId), ArchetypeId>,
    /// Graph edges for multi-component insertions, grouped by source so a
    /// canonical component slice can be borrowed for allocation-free lookup.
    bundle_add_edges: HashMap<ArchetypeId, HashMap<Vec<ComponentTypeId>, ArchetypeId>>,
    /// Graph edge cache for component removals:
    /// (source archetype, removed component type) -> target archetype.
    remove_edges: HashMap<(ArchetypeId, ComponentTypeId), ArchetypeId>,
    /// Graph edges for multi-component removals, grouped by source so a
    /// canonical component slice can be borrowed for allocation-free lookup.
    bundle_remove_edges: HashMap<ArchetypeId, HashMap<Vec<ComponentTypeId>, ArchetypeId>>,
    /// Stable-id-ordered archetypes that currently contain at least one row.
    active_ids: Vec<ArchetypeId>,
    /// Monotonically increasing counter bumped whenever a new archetype is created.
    generation: u32,
}

impl Archetypes {
    /// Create the `Archetypes` collection with the mandatory empty archetype
    /// pre-inserted at index 0 (`ArchetypeId::EMPTY`).
    pub fn new() -> Self {
        let column_registrations = HashMap::new();
        let empty_table = ArchetypeTable::new(ArchetypeId::EMPTY, &[], &column_registrations);
        let mut by_components = HashMap::new();
        by_components.insert(Vec::new(), ArchetypeId::EMPTY);

        Self {
            tables: vec![empty_table],
            column_registrations,
            by_components,
            add_edges: HashMap::new(),
            bundle_add_edges: HashMap::new(),
            remove_edges: HashMap::new(),
            bundle_remove_edges: HashMap::new(),
            active_ids: Vec::new(),
            generation: 0,
        }
    }

    /// Return a shared reference to the table with the given id.
    ///
    /// # Panics
    ///
    /// Panics if `id` is out of range.
    #[inline]
    pub fn get(&self, id: ArchetypeId) -> &ArchetypeTable {
        &self.tables[id.0 as usize]
    }

    /// Return an exclusive reference to the table with the given id.
    ///
    /// # Panics
    ///
    /// Panics if `id` is out of range.
    #[inline]
    pub fn get_mut(&mut self, id: ArchetypeId) -> &mut ArchetypeTable {
        &mut self.tables[id.0 as usize]
    }

    /// Look up the archetype for the given set of component types, creating a
    /// new table if one does not yet exist.
    ///
    /// The component types in `component_type_ids` need not be sorted; this
    /// method sorts them internally for the identity lookup.
    pub(crate) fn get_or_insert(&mut self, component_type_ids: &[ComponentTypeId]) -> ArchetypeId {
        let mut key = component_type_ids.to_vec();
        key.sort_unstable();

        if let Some(&id) = self.by_components.get(&key) {
            return id;
        }

        let new_id = ArchetypeId(self.tables.len() as u32);
        let table = ArchetypeTable::new(new_id, component_type_ids, &self.column_registrations);
        self.tables.push(table);
        self.generation += 1;
        self.by_components.insert(key, new_id);
        new_id
    }

    pub(crate) fn register_column(
        &mut self,
        type_id: ComponentTypeId,
        registration: ColumnRegistration,
    ) {
        if let Some(existing) = self.column_registrations.get(&type_id) {
            assert!(
                existing.matches(&registration),
                "component type {type_id:?} was registered with a different column kind"
            );
            return;
        }
        self.column_registrations.insert(type_id, registration);
    }

    pub(crate) fn column_registration(&self, type_id: ComponentTypeId) -> &ColumnRegistration {
        self.column_registrations
            .get(&type_id)
            .unwrap_or_else(|| panic!("component type {type_id:?} has no column registration"))
    }

    /// Check the add-edge cache for the archetype reached by adding `add` to
    /// `source`.
    #[inline]
    pub fn find_add_target(
        &self,
        source: ArchetypeId,
        add: ComponentTypeId,
    ) -> Option<ArchetypeId> {
        self.add_edges.get(&(source, add)).copied()
    }

    /// Check the remove-edge cache for the archetype reached by removing
    /// `remove` from `source`.
    #[inline]
    pub fn find_remove_target(
        &self,
        source: ArchetypeId,
        remove: ComponentTypeId,
    ) -> Option<ArchetypeId> {
        self.remove_edges.get(&(source, remove)).copied()
    }

    /// Record an add-edge in the cache.
    #[inline]
    pub fn cache_add_edge(
        &mut self,
        source: ArchetypeId,
        component: ComponentTypeId,
        target: ArchetypeId,
    ) {
        self.add_edges.insert((source, component), target);
    }

    #[inline]
    pub fn find_bundle_add_target(
        &self,
        source: ArchetypeId,
        components: &[ComponentTypeId],
    ) -> Option<ArchetypeId> {
        self.bundle_add_edges
            .get(&source)
            .and_then(|edges| edges.get(components))
            .copied()
    }

    #[inline]
    pub fn cache_bundle_add_edge(
        &mut self,
        source: ArchetypeId,
        components: Vec<ComponentTypeId>,
        target: ArchetypeId,
    ) {
        self.bundle_add_edges
            .entry(source)
            .or_default()
            .insert(components, target);
    }

    /// Record a remove-edge in the cache.
    #[inline]
    pub fn cache_remove_edge(
        &mut self,
        source: ArchetypeId,
        component: ComponentTypeId,
        target: ArchetypeId,
    ) {
        self.remove_edges.insert((source, component), target);
    }

    #[inline]
    pub fn find_bundle_remove_target(
        &self,
        source: ArchetypeId,
        components: &[ComponentTypeId],
    ) -> Option<ArchetypeId> {
        self.bundle_remove_edges
            .get(&source)
            .and_then(|edges| edges.get(components))
            .copied()
    }

    #[inline]
    pub fn cache_bundle_remove_edge(
        &mut self,
        source: ArchetypeId,
        components: Vec<ComponentTypeId>,
        target: ArchetypeId,
    ) {
        self.bundle_remove_edges
            .entry(source)
            .or_default()
            .insert(components, target);
    }

    /// Return the total number of archetype tables, including the empty one.
    #[inline]
    pub fn len(&self) -> usize {
        self.tables.len()
    }

    /// Return `true` if no archetypes exist (always false in practice since
    /// the empty archetype is pre-inserted).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }

    /// Return the current generation counter. This is bumped every time a new
    /// archetype is created, allowing caches to detect staleness.
    #[inline]
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// Return the underlying slice of all archetype tables.
    #[inline]
    pub fn tables_slice(&self) -> &[ArchetypeTable] {
        &self.tables
    }

    /// Iterate over all archetype tables.
    pub fn tables_iter(&self) -> impl Iterator<Item = &ArchetypeTable> {
        self.tables.iter()
    }

    /// Iterate over all archetype tables mutably.
    pub fn tables_iter_mut(&mut self) -> impl Iterator<Item = &mut ArchetypeTable> {
        self.tables.iter_mut()
    }
}

impl Default for Archetypes {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

mod clone;
mod occupancy;
mod transfer;

#[cfg(test)]
#[path = "archetype/tests.rs"]
mod tests;
