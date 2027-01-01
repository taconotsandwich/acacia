use acacia_core::__private::collections::HashMap;
use alloc::{vec, vec::Vec};

use acacia_core::{ArchetypeId, ComponentTypeId, Entity};

use crate::change_detection::{ChangeCursor, RowChange};
use crate::column::{ColumnCell, ColumnRegistration};
use crate::id_map::IdMap;

// ---------------------------------------------------------------------------
// Archetypes
// ---------------------------------------------------------------------------

/// The collection of all archetype tables plus caches for structural-change
/// graph edges and identity lookups.
pub struct Archetypes {
    tables: Vec<ArchetypeTable>,
    column_registrations: IdMap<ComponentTypeId, ColumnRegistration>,
    /// Identity map: sorted component-type set -> archetype id.
    by_components: HashMap<Vec<ComponentTypeId>, ArchetypeId>,
    /// Graph edge cache for component additions:
    /// (source archetype, added component type) -> target archetype.
    add_edges: IdMap<(ArchetypeId, ComponentTypeId), ArchetypeId>,
    /// Graph edges for multi-component insertions, grouped by source so a
    /// canonical component slice can be borrowed for allocation-free lookup.
    bundle_add_edges: IdMap<ArchetypeId, IdMap<Vec<ComponentTypeId>, ArchetypeId>>,
    /// Graph edge cache for component removals:
    /// (source archetype, removed component type) -> target archetype.
    remove_edges: IdMap<(ArchetypeId, ComponentTypeId), ArchetypeId>,
    /// Graph edges for multi-component removals, grouped by source so a
    /// canonical component slice can be borrowed for allocation-free lookup.
    bundle_remove_edges: IdMap<ArchetypeId, IdMap<Vec<ComponentTypeId>, ArchetypeId>>,
    /// Stable-id-ordered archetypes that currently contain at least one row.
    active_ids: Vec<ArchetypeId>,
    /// Monotonically increasing counter bumped whenever a new archetype is created.
    generation: u32,
}

impl Archetypes {
    /// Create the `Archetypes` collection with the mandatory empty archetype
    /// pre-inserted at index 0 (`ArchetypeId::EMPTY`).
    pub fn new() -> Self {
        let column_registrations = IdMap::default();
        let empty_table = ArchetypeTable::new(ArchetypeId::EMPTY, &[], &column_registrations);
        let mut by_components = HashMap::new();
        by_components.insert(Vec::new(), ArchetypeId::EMPTY);

        Self {
            tables: vec![empty_table],
            column_registrations,
            by_components,
            add_edges: IdMap::default(),
            bundle_add_edges: IdMap::default(),
            remove_edges: IdMap::default(),
            bundle_remove_edges: IdMap::default(),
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

    /// Every table, indexed by id, for writing several at once.
    #[cfg(all(
        any(feature = "dimension-2d", feature = "dimension-3d"),
        feature = "parallel",
        not(target_arch = "wasm32")
    ))]
    pub(crate) fn tables_mut(&mut self) -> &mut [ArchetypeTable] {
        &mut self.tables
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

    pub(crate) fn register_column(&mut self, type_id: ComponentTypeId, registration: ColumnRegistration) {
        if let Some(existing) = self.column_registrations.get(&type_id) {
            assert!(
                existing.matches(&registration),
                "component type {type_id:?} was registered with a different column kind"
            );
            return;
        }
        self.column_registrations.insert(type_id, registration);
    }

    /// What `type_id` was registered with, or `None` before its registration.
    /// The component registry holds the same types: every registration goes
    /// through [`World::register_component`](crate::World::register_component)
    /// or [`ComponentRegistryMut`](crate::world::ComponentRegistryMut), which
    /// write both.
    #[inline]
    pub(crate) fn registered_column(&self, type_id: ComponentTypeId) -> Option<&ColumnRegistration> {
        self.column_registrations.get(&type_id)
    }

    pub(crate) fn register_enablement(&mut self, type_id: ComponentTypeId) {
        self.column_registrations
            .get_mut(&type_id)
            .expect("enableable component must be registered")
            .enableable = true;
        for table in &mut self.tables {
            if table.has_component(type_id) && !table.enableable.contains(&type_id) {
                table.enableable.push(type_id);
            }
        }
    }

    pub(crate) fn register_requirement(&mut self, type_id: ComponentTypeId) {
        self.column_registrations
            .get_mut(&type_id)
            .expect("a component with a requirement must be registered")
            .has_requirements = true;
    }

    pub(crate) fn column_registration(&self, type_id: ComponentTypeId) -> &ColumnRegistration {
        self.column_registrations
            .get(&type_id)
            .unwrap_or_else(|| panic!("component type {type_id:?} has no column registration"))
    }

    /// Check the add-edge cache for the archetype reached by adding `add` to
    /// `source`.
    #[inline]
    pub fn find_add_target(&self, source: ArchetypeId, add: ComponentTypeId) -> Option<ArchetypeId> {
        self.add_edges.get(&(source, add)).copied()
    }

    /// Check the remove-edge cache for the archetype reached by removing
    /// `remove` from `source`.
    #[inline]
    pub fn find_remove_target(&self, source: ArchetypeId, remove: ComponentTypeId) -> Option<ArchetypeId> {
        self.remove_edges.get(&(source, remove)).copied()
    }

    /// Record an add-edge in the cache.
    #[inline]
    pub fn cache_add_edge(&mut self, source: ArchetypeId, component: ComponentTypeId, target: ArchetypeId) {
        self.add_edges.insert((source, component), target);
    }

    #[inline]
    pub fn find_bundle_add_target(&self, source: ArchetypeId, components: &[ComponentTypeId]) -> Option<ArchetypeId> {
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
    pub fn cache_remove_edge(&mut self, source: ArchetypeId, component: ComponentTypeId, target: ArchetypeId) {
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
    pub(crate) fn tables_slice(&self) -> &[ArchetypeTable] {
        &self.tables
    }

    /// Iterate over every table, including the tables of entities that are
    /// disabled themselves; walk each with [`ArchetypeTable::rows`]. Read
    /// components under an activity policy through a query instead.
    pub fn tables(&self) -> impl Iterator<Item = &ArchetypeTable> {
        self.tables.iter()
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

mod activity;
mod clone;
mod occupancy;
mod table;
mod transfer;

pub(crate) use activity::{ActivityBits, RowActivation};
pub use table::ArchetypeTable;

#[cfg(test)]
#[path = "tests/archetype/mod.rs"]
mod tests;
