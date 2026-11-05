use super::*;
use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

impl Archetypes {
    /// Return nonempty archetype ids in stable id order.
    #[inline]
    pub fn active_ids(&self) -> &[ArchetypeId] {
        &self.active_ids
    }

    #[inline]
    pub(crate) fn should_scan_active(&self, cached_len: usize) -> bool {
        self.active_ids.len() < cached_len - cached_len / 2
    }

    /// Append one row and update nonempty-archetype occupancy.
    ///
    pub(crate) fn push_row(
        &mut self,
        archetype: ArchetypeId,
        entity: Entity,
        component_data: &mut [&mut dyn crate::column::ComponentSource],
        change_data: &[(ComponentTypeId, RowChange)],
    ) -> usize {
        let was_empty = self.get(archetype).is_empty();
        let row = self
            .get_mut(archetype)
            .push_row(entity, component_data, change_data);
        if was_empty {
            self.activate(archetype);
        }
        row
    }

    /// Append `entity` to the empty archetype, which has no columns and so
    /// takes no component data.
    pub(crate) fn push_empty_row(&mut self, entity: Entity) -> usize {
        self.push_row(ArchetypeId::EMPTY, entity, &mut [], &[])
    }

    pub(crate) fn swap_remove_row(&mut self, archetype: ArchetypeId, row: usize) -> Option<Entity> {
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.get_mut(archetype).swap_remove_row(row)
        }));
        if self.get(archetype).is_empty() {
            self.deactivate(archetype);
        }
        match result {
            Ok(swapped) => swapped,
            Err(payload) => resume_unwind(payload),
        }
    }

    pub(super) fn activate(&mut self, archetype: ArchetypeId) {
        match self
            .active_ids
            .binary_search_by_key(&archetype.0, |active| active.0)
        {
            Ok(_) => {}
            Err(index) => self.active_ids.insert(index, archetype),
        }
    }

    pub(super) fn deactivate(&mut self, archetype: ArchetypeId) {
        if let Ok(index) = self
            .active_ids
            .binary_search_by_key(&archetype.0, |active| active.0)
        {
            self.active_ids.remove(index);
        }
    }
}

#[cfg(test)]
#[path = "../tests/archetype/occupancy/mod.rs"]
mod tests;
