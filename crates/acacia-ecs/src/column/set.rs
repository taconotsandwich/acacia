//! A declared set of write and read columns, checked for overlap before any
//! guard is taken, and the view of one row across all of them.

use alloc::vec::Vec;

use acacia_core::ComponentTypeId;

use super::{ColumnCell, ComponentSlot, ComponentSlotMut};

/// The write and read column ids of one split borrow, each list sorted by id.
///
/// Building one is the disjointness check: an id may appear once across both
/// lists, and a repeat panics naming the column cell, in the words the cell
/// itself would use once the guards were taken. Nothing is deduplicated: a
/// write that is also a read, a doubled write and a doubled read all panic.
pub(crate) struct ColumnSet {
    writes: Vec<ComponentTypeId>,
    reads: Vec<ComponentTypeId>,
}

impl ColumnSet {
    /// Collect and sort the declared ids, panicking on the first id declared
    /// twice.
    pub(crate) fn declared(
        writes: impl IntoIterator<Item = ComponentTypeId>,
        reads: impl IntoIterator<Item = ComponentTypeId>,
    ) -> Self {
        let mut writes: Vec<ComponentTypeId> = writes.into_iter().collect();
        let mut reads: Vec<ComponentTypeId> = reads.into_iter().collect();
        writes.sort_unstable();
        reads.sort_unstable();

        let mut all: Vec<ComponentTypeId> = writes.iter().chain(&reads).copied().collect();
        all.sort_unstable();
        if let Some(repeated) = all.windows(2).find(|pair| pair[0] == pair[1]) {
            panic!(
                "{} is already borrowed: component id {:?} is declared twice in one split borrow",
                ColumnCell::cell_name(),
                repeated[0],
            );
        }

        Self { writes, reads }
    }

    /// Ids declared for writing, ascending.
    pub(crate) fn writes(&self) -> &[ComponentTypeId] {
        &self.writes
    }

    /// Ids declared for reading, ascending.
    pub(crate) fn reads(&self) -> &[ComponentTypeId] {
        &self.reads
    }
}

/// Every column of one entity's declared access set, borrowed at once: an
/// exclusive [`ComponentSlotMut`] per declared write column and a shared
/// [`ComponentSlot`] per declared read column the entity has, each backed by a
/// column guard held for the whole extent of the closure that receives the
/// view. Slots are ordered by component id.
pub struct SplitBorrow<'a> {
    writes: Vec<(ComponentTypeId, ComponentSlotMut<'a>)>,
    reads: Vec<(ComponentTypeId, ComponentSlot<'a>)>,
}

impl<'a> SplitBorrow<'a> {
    pub(crate) fn new(
        writes: Vec<(ComponentTypeId, ComponentSlotMut<'a>)>,
        reads: Vec<(ComponentTypeId, ComponentSlot<'a>)>,
    ) -> Self {
        Self { writes, reads }
    }

    /// Exclusive slot of the column declared for writing as `type_id`; `None`
    /// for any other id, including one declared for reading.
    pub fn write(&mut self, type_id: ComponentTypeId) -> Option<&mut ComponentSlotMut<'a>> {
        self.writes
            .iter_mut()
            .find(|(id, _)| *id == type_id)
            .map(|(_, slot)| slot)
    }

    /// Every write slot, keyed by component id, so a closure can hold all of
    /// them at once.
    pub fn writes_mut(&mut self) -> &mut [(ComponentTypeId, ComponentSlotMut<'a>)] {
        &mut self.writes
    }

    /// Shared slot of the column declared for reading as `type_id`; `None` for
    /// any other id, including one declared for writing, and for a declared
    /// read column the entity lacks.
    pub fn read(&self, type_id: ComponentTypeId) -> Option<ComponentSlot<'a>> {
        self.reads
            .iter()
            .find(|(id, _)| *id == type_id)
            .map(|(_, slot)| *slot)
    }

    /// Every read slot the entity has, keyed by component id.
    pub fn reads(&self) -> &[(ComponentTypeId, ComponentSlot<'a>)] {
        &self.reads
    }
}
