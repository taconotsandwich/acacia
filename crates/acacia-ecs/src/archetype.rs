use std::collections::HashMap;

use smallvec::SmallVec;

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
    /// fully-initialised value whose type matches the corresponding column.
    pub(crate) unsafe fn push_row(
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
            // SAFETY: caller guarantees `ptr` is valid for a read of the
            // column's item layout.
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
    pub fn swap_remove_row(&mut self, row: usize) -> Option<Entity> {
        let last = self.entities.len().checked_sub(1).expect("table is empty");

        self.entities.swap(row, last);
        self.entities.pop();

        for col in self.columns.values_mut() {
            col.swap_remove(row);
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

    /// Remove the entity at `row` using swap-remove across all columns
    /// WITHOUT calling drop on any column data. The caller has already
    /// transferred ownership (e.g. copied bytes to a new archetype).
    ///
    /// # Panics
    ///
    /// Panics if `row >= self.len()`.
    pub fn swap_remove_row_forget(&mut self, row: usize) -> Option<Entity> {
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
    /// panics for any column whose `clone_fn` was not set (i.e. whose
    /// component type does not implement `Clone`).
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

    /// Copy one row into another archetype and forget the source ownership.
    ///
    /// Returns the new row and the entity swapped into the vacated source row.
    ///
    /// # Safety
    ///
    /// `source_row` must identify a live source row. Every added pointer must
    /// reference an initialized value compatible with its destination column
    /// and remain valid for the duration of this call.
    pub(crate) unsafe fn transfer_row(
        &mut self,
        source: ArchetypeId,
        source_row: usize,
        target: ArchetypeId,
        entity: Entity,
        added_components: &[(ComponentTypeId, *const u8)],
        added_cursor: Option<ChangeCursor>,
    ) -> (usize, Option<Entity>) {
        assert_ne!(source, target, "structural move must change archetype");

        let source_index = source.0 as usize;
        let target_index = target.0 as usize;
        let (source_table, target_table) = if source_index < target_index {
            let (before_target, target_and_after) = self.tables.split_at_mut(target_index);
            (&mut before_target[source_index], &mut target_and_after[0])
        } else {
            let (before_source, source_and_after) = self.tables.split_at_mut(source_index);
            (&mut source_and_after[0], &mut before_source[target_index])
        };

        let mut component_data: SmallVec<[(ComponentTypeId, *const u8); 16]> =
            SmallVec::with_capacity(target_table.component_types().len());
        let mut change_data: SmallVec<[(ComponentTypeId, RowChange); 16]> =
            SmallVec::with_capacity(target_table.component_types().len());
        for &type_id in target_table.component_types() {
            if let Some((_, data)) = added_components
                .iter()
                .find(|(added_type, _)| *added_type == type_id)
            {
                component_data.push((type_id, *data));
                change_data.push((
                    type_id,
                    RowChange {
                        added: added_cursor.expect("new components require an addition cursor"),
                        changed: ChangeCursor::START,
                    },
                ));
                continue;
            }

            let column = source_table
                .get_column(type_id)
                .expect("retained component must exist in source archetype");
            component_data.push((type_id, column.get(source_row)));
            change_data.push((
                type_id,
                source_table
                    .row_change(type_id, source_row)
                    .expect("retained component must have change state"),
            ));
        }

        let new_row = unsafe { target_table.push_row(entity, &component_data, &change_data) };
        let swapped = source_table.swap_remove_row_forget(source_row);
        (new_row, swapped)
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

#[cfg(test)]
mod tests {
    use std::ptr;

    use acacia_core::{ArchetypeId, ComponentInfo, ComponentTypeId, Entity};

    use super::{ArchetypeTable, Archetypes};
    use crate::change_detection::RowChange;

    fn test_info<T: 'static>(name: &'static str) -> (ComponentTypeId, ComponentInfo) {
        let info = ComponentInfo::of::<T>(name);
        (info.type_id, info)
    }

    fn unchanged(ids: &[ComponentTypeId]) -> Vec<(ComponentTypeId, RowChange)> {
        ids.iter()
            .copied()
            .map(|id| (id, RowChange::default()))
            .collect()
    }

    unsafe fn read_val<T: Copy>(ptr: *const u8) -> T {
        ptr::read(ptr.cast::<T>())
    }

    // --- empty_archetype_is_valid ---

    #[test]
    fn empty_archetype_is_valid() {
        let archetypes = Archetypes::new();
        let empty = archetypes.get(ArchetypeId::EMPTY);

        assert_eq!(empty.id(), ArchetypeId::EMPTY);
        assert_eq!(empty.component_types(), &[]);
        assert_eq!(empty.len(), 0);
        assert!(empty.is_empty());
    }

    // --- push_and_read_row ---

    #[test]
    fn push_and_read_row() {
        let (u32_tid, u32_info) = test_info::<u32>("u32");
        let (f32_tid, f32_info) = test_info::<f32>("f32");

        let mut table = ArchetypeTable::new(
            ArchetypeId(1),
            &[(u32_tid, &u32_info), (f32_tid, &f32_info)],
        );

        let entity = Entity::new(0, 1);
        let u32_val: u32 = 42;
        let f32_val: f32 = 2.72;

        let row = unsafe {
            table.push_row(
                entity,
                &[
                    (u32_tid, &u32_val as *const u32 as *const u8),
                    (f32_tid, &f32_val as *const f32 as *const u8),
                ],
                &unchanged(&[u32_tid, f32_tid]),
            )
        };

        assert_eq!(row, 0);
        assert_eq!(table.len(), 1);
        assert_eq!(table.entity_at(0), entity);

        let u32_col = table.get_column(u32_tid).expect("u32 column missing");
        let f32_col = table.get_column(f32_tid).expect("f32 column missing");

        let got_u32 = unsafe { read_val::<u32>(u32_col.get(0)) };
        let got_f32 = unsafe { read_val::<f32>(f32_col.get(0)) };

        assert_eq!(got_u32, 42);
        assert!((got_f32 - 2.72f32).abs() < f32::EPSILON);
    }

    // --- swap_remove_preserves_data ---

    #[test]
    fn swap_remove_preserves_data() {
        let (u32_tid, u32_info) = test_info::<u32>("u32");

        let mut table = ArchetypeTable::new(ArchetypeId(1), &[(u32_tid, &u32_info)]);

        let e0 = Entity::new(0, 1);
        let e1 = Entity::new(1, 1);
        let e2 = Entity::new(2, 1);

        let vals: [(Entity, u32); 3] = [(e0, 10), (e1, 20), (e2, 30)];
        for (entity, val) in &vals {
            unsafe {
                table.push_row(
                    *entity,
                    &[(u32_tid, val as *const u32 as *const u8)],
                    &unchanged(&[u32_tid]),
                );
            }
        }

        // Remove middle row (index 1, entity e1, value 20).
        // e2 (value 30) should be swapped into index 1.
        let swapped = table.swap_remove_row(1);
        assert_eq!(swapped, Some(e2), "e2 should have been swapped into slot 1");

        assert_eq!(table.len(), 2);
        assert_eq!(table.entity_at(0), e0);
        assert_eq!(table.entity_at(1), e2);

        let col = table.get_column(u32_tid).expect("column missing");
        let v0 = unsafe { read_val::<u32>(col.get(0)) };
        let v1 = unsafe { read_val::<u32>(col.get(1)) };
        assert_eq!(v0, 10);
        assert_eq!(v1, 30);
    }

    // --- swap_remove_last_no_swap ---

    #[test]
    fn swap_remove_last_no_swap() {
        let (u32_tid, u32_info) = test_info::<u32>("u32");

        let mut table = ArchetypeTable::new(ArchetypeId(1), &[(u32_tid, &u32_info)]);

        let e0 = Entity::new(0, 1);
        let e1 = Entity::new(1, 1);

        let v0: u32 = 1;
        let v1: u32 = 2;

        unsafe {
            table.push_row(
                e0,
                &[(u32_tid, &v0 as *const u32 as *const u8)],
                &unchanged(&[u32_tid]),
            );
            table.push_row(
                e1,
                &[(u32_tid, &v1 as *const u32 as *const u8)],
                &unchanged(&[u32_tid]),
            );
        }

        // Remove the last row (index 1); no entity should be swapped.
        let swapped = table.swap_remove_row(1);
        assert_eq!(swapped, None);
        assert_eq!(table.len(), 1);
        assert_eq!(table.entity_at(0), e0);
    }

    // --- all_columns_same_length ---

    #[test]
    fn all_columns_same_length() {
        let (u32_tid, u32_info) = test_info::<u32>("u32");
        let (f32_tid, f32_info) = test_info::<f32>("f32");

        let mut table = ArchetypeTable::new(
            ArchetypeId(1),
            &[(u32_tid, &u32_info), (f32_tid, &f32_info)],
        );

        for i in 0..5u32 {
            let entity = Entity::new(i, 1);
            let f = i as f32;
            unsafe {
                table.push_row(
                    entity,
                    &[
                        (u32_tid, &i as *const u32 as *const u8),
                        (f32_tid, &f as *const f32 as *const u8),
                    ],
                    &unchanged(&[u32_tid, f32_tid]),
                );
            }
        }

        let n = table.len();
        assert_eq!(n, 5);
        assert_eq!(table.get_column(u32_tid).unwrap().len(), n);
        assert_eq!(table.get_column(f32_tid).unwrap().len(), n);
    }

    #[test]
    fn change_trackers_follow_live_rows_after_high_water_churn() {
        let (u32_tid, u32_info) = test_info::<u32>("u32");
        let mut table = ArchetypeTable::new(ArchetypeId(1), &[(u32_tid, &u32_info)]);

        for index in 0..1024u32 {
            let value = index;
            unsafe {
                table.push_row(
                    Entity::new(index, 1),
                    &[(u32_tid, &value as *const u32 as *const u8)],
                    &unchanged(&[u32_tid]),
                );
            }
        }
        assert_eq!(table.change_tracker_len(u32_tid), Some(1024));

        while !table.is_empty() {
            table.swap_remove_row(0);
        }
        assert_eq!(table.change_tracker_len(u32_tid), Some(0));

        let value = 7u32;
        unsafe {
            table.push_row(
                Entity::new(2048, 1),
                &[(u32_tid, &value as *const u32 as *const u8)],
                &unchanged(&[u32_tid]),
            );
        }
        assert_eq!(table.change_tracker_len(u32_tid), Some(1));
    }

    // --- archetype_identity_order_independent ---

    #[test]
    fn archetype_identity_order_independent() {
        let (u32_tid, u32_info) = test_info::<u32>("u32");
        let (f32_tid, f32_info) = test_info::<f32>("f32");

        let mut archetypes = Archetypes::new();

        let id_a = archetypes.get_or_insert(&[(u32_tid, &u32_info), (f32_tid, &f32_info)]);
        let id_b = archetypes.get_or_insert(&[(f32_tid, &f32_info), (u32_tid, &u32_info)]);

        assert_eq!(
            id_a, id_b,
            "same component set must yield the same archetype id regardless of input order"
        );
        // Only one new archetype should have been created (plus the empty one).
        assert_eq!(archetypes.len(), 2);
    }

    // --- graph_edge_caching ---

    #[test]
    fn graph_edge_caching() {
        let (u32_tid, _) = test_info::<u32>("u32");

        let mut archetypes = Archetypes::new();
        let target = ArchetypeId(1);

        archetypes.cache_add_edge(ArchetypeId::EMPTY, u32_tid, target);

        assert_eq!(
            archetypes.find_add_target(ArchetypeId::EMPTY, u32_tid),
            Some(target),
        );
        assert_eq!(
            archetypes.find_remove_target(ArchetypeId::EMPTY, u32_tid),
            None,
            "add edge must not appear as remove edge",
        );
    }

    // --- get_or_insert_creates_once ---

    #[test]
    fn get_or_insert_creates_once() {
        let (u32_tid, u32_info) = test_info::<u32>("u32");

        let mut archetypes = Archetypes::new();

        let id1 = archetypes.get_or_insert(&[(u32_tid, &u32_info)]);
        let id2 = archetypes.get_or_insert(&[(u32_tid, &u32_info)]);

        assert_eq!(id1, id2);
        // Empty archetype + one new archetype = 2 total.
        assert_eq!(archetypes.len(), 2);
    }

    // --- push_row_wrong_component_count (panic test) ---

    #[test]
    #[should_panic]
    fn push_row_wrong_component_count() {
        let (u32_tid, u32_info) = test_info::<u32>("u32");
        let (f32_tid, f32_info) = test_info::<f32>("f32");

        let mut table = ArchetypeTable::new(
            ArchetypeId(1),
            &[(u32_tid, &u32_info), (f32_tid, &f32_info)],
        );

        let entity = Entity::new(0, 1);
        let u32_val: u32 = 99;

        unsafe {
            table.push_row(
                entity,
                &[(u32_tid, &u32_val as *const u32 as *const u8)],
                &unchanged(&[u32_tid]),
            );
        }
    }
}
