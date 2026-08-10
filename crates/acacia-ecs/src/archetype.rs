use std::collections::HashMap;

use acacia_core::{ArchetypeId, ComponentInfo, ComponentTypeId, Entity};

use crate::blob_vec::BlobVec;
use crate::change_detection::{
    ChangeCursor, ChangeRead, ComponentChangeChunkIter, ComponentChangeTrackers, RowChange,
};

// ---------------------------------------------------------------------------
// ArchetypeTable
// ---------------------------------------------------------------------------

/// A table that stores all entities sharing the exact same set of component
/// types. Storage is SoA (Structure of Arrays): each component type occupies
/// its own `BlobVec` column, and all columns are kept in lockstep with the
/// `entities` vec.
pub struct ArchetypeTable {
    id: ArchetypeId,
    /// Sorted list of component types that define this archetype's identity.
    component_types: Vec<ComponentTypeId>,
    /// Entity handles, one per row. `entities[row]` owns the data at `columns[*][row]`.
    entities: Vec<Entity>,
    /// Component data columns, keyed by component type.
    columns: HashMap<ComponentTypeId, BlobVec>,
    /// Per-component row versions. Storage is fixed per row and does not grow
    /// with the number of systems or external change readers.
    changes: HashMap<ComponentTypeId, ComponentChangeTrackers>,
}

impl ArchetypeTable {
    /// Create a new, empty table for the given archetype id and component types.
    ///
    /// `component_infos` provides both the type ids and the memory/drop
    /// metadata needed to construct each `BlobVec` column.
    pub fn new(id: ArchetypeId, component_infos: &[(ComponentTypeId, &ComponentInfo)]) -> Self {
        let mut component_types: Vec<ComponentTypeId> =
            component_infos.iter().map(|(tid, _)| *tid).collect();
        component_types.sort_unstable();

        let columns = component_infos
            .iter()
            .map(|(tid, info)| {
                let blob = BlobVec::new(info.layout, info.drop_fn, info.clone_fn);
                (*tid, blob)
            })
            .collect();

        let changes = component_infos
            .iter()
            .map(|(tid, _)| (*tid, ComponentChangeTrackers::new()))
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
    /// corresponding component data into each column's `BlobVec`.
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
                col.swap_remove(row);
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

    /// Remove the entity at `row` using swap-remove across all columns
    /// WITHOUT calling drop on any column data. The caller has already
    /// transferred ownership (e.g. copied bytes to a new archetype).
    ///
    /// # Panics
    ///
    /// Panics if `row >= self.len()`.
    fn swap_remove_row_forget(&mut self, row: usize) -> Option<Entity> {
        let last = self.entities.len().checked_sub(1).expect("table is empty");

        self.entities.swap(row, last);
        self.entities.pop();

        for col in self.columns.values_mut() {
            col.swap_remove_forget(row);
        }

        for trackers in self.changes.values_mut() {
            trackers.swap_remove(row);
        }

        if row == last {
            None
        } else {
            Some(self.entities[row])
        }
    }

    /// Return a shared reference to the `BlobVec` column for `type_id`, if
    /// present.
    #[inline]
    pub fn get_column(&self, type_id: ComponentTypeId) -> Option<&BlobVec> {
        self.columns.get(&type_id)
    }

    /// Return an exclusive reference to the `BlobVec` column for `type_id`,
    /// if present.
    #[inline]
    pub fn get_column_mut(&mut self, type_id: ComponentTypeId) -> Option<&mut BlobVec> {
        self.columns.get_mut(&type_id)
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
    pub(crate) fn component_added_chunk_may_match(
        &self,
        component: ComponentTypeId,
        chunk: usize,
        read: ChangeRead,
    ) -> bool {
        self.changes
            .get(&component)
            .is_some_and(|trackers| trackers.added_chunk_may_match(chunk, read))
    }

    #[inline]
    pub(crate) fn component_changed_chunk_may_match(
        &self,
        component: ComponentTypeId,
        chunk: usize,
        read: ChangeRead,
    ) -> bool {
        self.changes
            .get(&component)
            .is_some_and(|trackers| trackers.changed_chunk_may_match(chunk, read))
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

    /// Produce a deep clone of this table.
    ///
    /// Every `BlobVec` column is deep-cloned via `BlobVec::clone_from`. This
    /// panics for any column whose component was not registered with clone
    /// glue.
    pub fn clone_deep(&self) -> Self {
        let columns = self
            .columns
            .iter()
            .map(|(tid, blob)| (*tid, blob.clone_from()))
            .collect();

        let changes = self
            .changes
            .iter()
            .map(|(tid, trackers)| (*tid, trackers.clone_deep()))
            .collect();

        Self {
            id: self.id,
            component_types: self.component_types.clone(),
            entities: self.entities.clone(),
            columns,
            changes,
        }
    }
}

// ---------------------------------------------------------------------------
// Archetypes
// ---------------------------------------------------------------------------

/// The collection of all archetype tables plus caches for structural-change
/// graph edges and identity lookups.
pub struct Archetypes {
    tables: Vec<ArchetypeTable>,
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
        let empty_table = ArchetypeTable::new(ArchetypeId::EMPTY, &[]);
        let mut by_components = HashMap::new();
        by_components.insert(Vec::new(), ArchetypeId::EMPTY);

        Self {
            tables: vec![empty_table],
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
    /// The component types in `component_infos` need not be sorted; this
    /// method sorts them internally for the identity lookup.
    pub fn get_or_insert(
        &mut self,
        component_infos: &[(ComponentTypeId, &ComponentInfo)],
    ) -> ArchetypeId {
        let mut key: Vec<ComponentTypeId> = component_infos.iter().map(|(tid, _)| *tid).collect();
        key.sort_unstable();

        if let Some(&id) = self.by_components.get(&key) {
            return id;
        }

        let new_id = ArchetypeId(self.tables.len() as u32);
        let table = ArchetypeTable::new(new_id, component_infos);
        self.tables.push(table);
        self.generation += 1;
        self.by_components.insert(key, new_id);
        new_id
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

    /// Produce a deep clone of all archetype tables and their edge caches.
    ///
    /// Delegates to `ArchetypeTable::clone_deep` for every table, which will
    /// panic for any component column that has no `clone_fn`.
    pub fn clone_deep(&self) -> Self {
        let tables = self.tables.iter().map(|t| t.clone_deep()).collect();
        Self {
            tables,
            by_components: self.by_components.clone(),
            add_edges: self.add_edges.clone(),
            bundle_add_edges: self.bundle_add_edges.clone(),
            remove_edges: self.remove_edges.clone(),
            bundle_remove_edges: self.bundle_remove_edges.clone(),
            active_ids: self.active_ids.clone(),
            generation: self.generation,
        }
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

mod occupancy;
mod transfer;

#[cfg(test)]
#[path = "archetype/tests.rs"]
mod tests;
