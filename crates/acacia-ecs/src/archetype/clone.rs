use super::*;

impl ArchetypeTable {
    pub(super) fn clone_deep_with_registrations(
        &self,
        registrations: &HashMap<ComponentTypeId, ColumnRegistration>,
    ) -> Self {
        let columns = self
            .columns
            .iter()
            .map(|(type_id, column)| {
                let column = column.borrow();
                let registration = registrations
                    .get(type_id)
                    .expect("stored component column has no registration");
                (
                    *type_id,
                    ColumnCell::new(registration.clone_column(&column)),
                )
            })
            .collect();

        let changes = self
            .changes
            .iter()
            .map(|(type_id, trackers)| (*type_id, trackers.clone_deep()))
            .collect();

        Self {
            enableable: self.enableable.clone(),
            id: self.id,
            component_types: self.component_types.clone(),
            entities: self.entities.clone(),
            columns,
            changes,
            activity: self.activity.clone(),
        }
    }
}

impl Archetypes {
    /// Produce a deep clone of all archetype tables and their edge caches.
    ///
    /// Panics if any component column was not registered as clonable.
    pub fn clone_deep(&self) -> Self {
        let tables = self
            .tables
            .iter()
            .map(|table| table.clone_deep_with_registrations(&self.column_registrations))
            .collect();
        Self {
            tables,
            column_registrations: self.column_registrations.clone(),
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
