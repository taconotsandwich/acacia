//! Simultaneous borrows of one entity's declared component columns.

use acacia_core::Entity;

use super::WorldAccess;
#[cfg(debug_assertions)]
use super::{assert_component_read, assert_component_write};
use crate::column::{ColumnSet, SplitBorrow};
use crate::query::access::Access;

impl<'w> WorldAccess<'w> {
    /// Run `f` on `entity` with every component column that `access` declares
    /// borrowed at once: an exclusive [`ComponentSlotMut`] per declared write
    /// column and a shared [`ComponentSlot`] per declared read column the
    /// entity has, every column guard held for the whole of `f`. This is the
    /// multi-column form of [`with_component_mut_by_id`].
    ///
    /// Disjointness is a set operation over the declared ids, settled before
    /// any guard is taken and before the entity is looked up: an id declared
    /// for both writing and reading, as [`Access::merge`] can produce, panics
    /// naming the column cell in the words `BorrowCell` uses. Inside `f`, a
    /// nested borrow of a held write column, or a nested exclusive borrow of a
    /// held read column, panics naming the cell; columns outside the request
    /// stay borrowable.
    ///
    /// `None` without running `f` when the entity is dead or lacks a declared
    /// write column; nothing is marked in that case. A declared read column
    /// the entity lacks is skipped: [`SplitBorrow::read`] returns `None` for
    /// it and `f` still runs, so a read set wider than the archetype, as an
    /// optional component gives, costs nothing. Every write column of the row
    /// is marked changed with one fresh cursor, as `with_component_mut_by_id`
    /// does; reads mark nothing, and a request without writes leaves the
    /// change clock untouched.
    ///
    /// The caller must have declared write access to every write id and read
    /// access to every read id; debug builds assert this per column.
    ///
    /// [`ComponentSlotMut`]: crate::column::ComponentSlotMut
    /// [`ComponentSlot`]: crate::column::ComponentSlot
    /// [`with_component_mut_by_id`]: Self::with_component_mut_by_id
    pub fn with_split_borrow<R>(
        &self,
        entity: Entity,
        access: &Access,
        f: impl FnOnce(SplitBorrow<'_>) -> R,
    ) -> Option<R> {
        let set = ColumnSet::declared(
            access.component_writes().iter().copied(),
            access.component_reads().iter().copied(),
        );
        #[cfg(debug_assertions)]
        {
            for &type_id in set.writes() {
                assert_component_write(type_id);
            }
            for &type_id in set.reads() {
                assert_component_read(type_id);
            }
        }
        let (archetype_id, row) = self.world.entity_location(entity)?;
        let table = self.world.archetypes().get(archetype_id);
        table.with_column_set(&set, row, |view| {
            if !set.writes().is_empty() {
                let cursor = self.next_change_cursor();
                for &type_id in set.writes() {
                    table.mark_changed(type_id, row, cursor);
                }
            }
            f(view)
        })
    }
}
