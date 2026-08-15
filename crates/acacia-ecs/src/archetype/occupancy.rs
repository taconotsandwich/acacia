use super::*;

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
    /// # Safety
    ///
    /// The safety requirements are identical to [`ArchetypeTable::push_row`].
    pub(crate) unsafe fn push_row(
        &mut self,
        archetype: ArchetypeId,
        entity: Entity,
        component_data: &[(ComponentTypeId, *const u8)],
        change_data: &[(ComponentTypeId, RowChange)],
    ) -> usize {
        let was_empty = self.get(archetype).is_empty();
        let row = unsafe {
            self.get_mut(archetype)
                .push_row(entity, component_data, change_data)
        };
        if was_empty {
            self.activate(archetype);
        }
        row
    }

    /// Append `entity` to the empty archetype, which has no columns and so
    /// takes no component data.
    pub(crate) fn push_empty_row(&mut self, entity: Entity) -> usize {
        // SAFETY: the empty archetype has zero columns, so `push_row` reads no
        // pointer; the empty lists match its column count exactly.
        unsafe { self.push_row(ArchetypeId::EMPTY, entity, &[], &[]) }
    }

    pub(crate) fn swap_remove_row(&mut self, archetype: ArchetypeId, row: usize) -> Option<Entity> {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.get_mut(archetype).swap_remove_row(row)
        }));
        if self.get(archetype).is_empty() {
            self.deactivate(archetype);
        }
        match result {
            Ok(swapped) => swapped,
            Err(payload) => std::panic::resume_unwind(payload),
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
mod tests {
    use super::*;

    #[test]
    fn active_ids_track_empty_boundary_and_threshold() {
        let mut archetypes = Archetypes::new();
        assert!(archetypes.active_ids().is_empty());
        assert!(!archetypes.should_scan_active(0));
        assert!(archetypes.should_scan_active(1));

        archetypes.push_empty_row(Entity::new(1, 1));
        archetypes.push_empty_row(Entity::new(2, 1));
        assert_eq!(archetypes.active_ids(), &[ArchetypeId::EMPTY]);
        assert!(!archetypes.should_scan_active(2));
        assert!(archetypes.should_scan_active(3));

        archetypes.swap_remove_row(ArchetypeId::EMPTY, 0);
        assert_eq!(archetypes.active_ids(), &[ArchetypeId::EMPTY]);
        archetypes.swap_remove_row(ArchetypeId::EMPTY, 0);
        assert!(archetypes.active_ids().is_empty());

        archetypes.push_empty_row(Entity::new(3, 1));
        assert_eq!(archetypes.active_ids(), &[ArchetypeId::EMPTY]);
        assert_eq!(
            archetypes.clone_deep().active_ids(),
            archetypes.active_ids()
        );
    }
}
