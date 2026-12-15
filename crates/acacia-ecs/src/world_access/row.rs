//! Guard-carrying borrows of one entity's component row, by component id.
//!
//! These are the by-id counterparts of [`WorldAccess::get_component`]: a
//! [`ComponentRow`] / [`ComponentRowMut`] *keeps* the column guard while the
//! caller inspects or mutates the row. The borrow and any projection taken out
//! of it therefore share one lifetime and cannot outlive a structural change:
//! an overlapping borrow of the same column raises the cell's designed panic
//! instead of aliasing the row.
//!
//! The id-keyed shape exists for the boundaries that resolve components by
//! name rather than by `TypeId` - a plugin's script context, an FFI adapter -
//! which know a [`ComponentTypeId`] and the storage layout behind it, but not
//! the Rust type. Reinterpreting the row is therefore the caller's own
//! contract, while the guard stays alive for the whole access.
//!
//! [`WorldAccess::get_component`]: super::WorldAccess::get_component

use acacia_core::{ComponentTypeId, Entity};
use core::any::Any;

use super::WorldAccess;
#[cfg(debug_assertions)]
use super::{assert_component_read, assert_component_write};
use crate::borrow::{Borrow, BorrowMut};
use crate::column::{ComponentSlot, ComponentSlotMut, OwnedColumn};

/// A shared borrow of one entity's component row, holding the column's read
/// guard for as long as the value lives.
///
/// [`project`](Self::project) converts it into a guard over whatever the row
/// projects to, so the lock covers every read through the result.
pub struct ComponentRow<'w> {
    column: Borrow<'w, OwnedColumn>,
    row: usize,
}

impl<'w> ComponentRow<'w> {
    pub(crate) fn new(column: Borrow<'w, OwnedColumn>, row: usize) -> Self {
        Self { column, row }
    }

    /// Borrow this row as a [`ComponentSlot`].
    pub fn slot(&self) -> ComponentSlot<'_> {
        ComponentSlot::new(self.column.get(), self.row)
    }

    /// Address of the row. It is backed by this borrow's guard, so it stays
    /// valid for as long as the borrow is held and no longer; forming a
    /// reference from it is the boundary caller's own contract.
    pub fn as_ptr(&self) -> *const u8 {
        self.column.ptr_at(self.row)
    }

    /// Shared typed reference when the column stores `T` values; `None` when
    /// it stores another type or byte rows.
    pub fn typed<T: 'static>(&self) -> Option<&T> {
        self.slot().typed::<T>()
    }

    /// Bytes of the row when the column was registered by layout; `None` when
    /// it stores typed values.
    pub fn bytes(&self) -> Option<&[u8]> {
        self.slot().bytes()
    }

    /// Project the row into a guard over `U`: `project` receives the row as a
    /// [`ComponentSlot`] and returns the reference the guard hands out, which
    /// stays covered by this borrow for the guard's whole life.
    pub fn project<U: ?Sized, F>(self, project: F) -> Borrow<'w, U>
    where
        F: for<'a> FnOnce(ComponentSlot<'a>) -> &'a U,
    {
        let row = self.row;
        Borrow::map(self.column, move |column| {
            project(ComponentSlot::new(column.get(), row))
        })
    }

    pub fn any(&self) -> Option<&dyn Any> {
        self.column.get().row_any(self.row)
    }
}

/// An exclusive borrow of one entity's component row, holding the column's
/// write guard for as long as the value lives.
///
/// The row is marked changed once, when the borrow is taken, exactly as
/// [`WorldAccess::with_component_mut_by_id`] marks it.
///
/// [`WorldAccess::with_component_mut_by_id`]: super::WorldAccess::with_component_mut_by_id
pub struct ComponentRowMut<'w> {
    column: BorrowMut<'w, OwnedColumn>,
    row: usize,
}

impl<'w> ComponentRowMut<'w> {
    pub(crate) fn new(column: BorrowMut<'w, OwnedColumn>, row: usize) -> Self {
        Self { column, row }
    }

    /// Exclusive view of this row as a [`ComponentSlotMut`].
    pub fn slot_mut(&mut self) -> ComponentSlotMut<'_> {
        ComponentSlotMut::new(self.column.get_mut(), self.row)
    }

    /// Address of the row. It is backed by this borrow's guard, so it stays
    /// valid for as long as the borrow is held and no longer; forming a
    /// reference from it is the boundary caller's own contract.
    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.column.ptr_at_mut(self.row)
    }

    pub fn any_mut(&mut self) -> Option<&mut dyn Any> {
        self.column.get_mut().row_any_mut(self.row)
    }

    pub fn typed_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.any_mut()?.downcast_mut::<T>()
    }

    /// Exclusive bytes of the row when the column was registered by layout;
    /// `None` when it stores typed values.
    pub fn bytes_mut(&mut self) -> Option<&mut [u8]> {
        self.column
            .get_mut()
            .as_any_mut()
            .downcast_mut::<crate::column::ByteColumn>()
            .map(|values| values.row_mut(self.row))
    }
}

impl<'w> WorldAccess<'w> {
    /// Shared borrow of `entity`'s `type_id` component row, or `None` if the
    /// entity is dead or lacks the column. The column's read guard is held by
    /// the returned value, so an exclusive borrow of that column taken while
    /// it lives raises the cell's designed panic.
    ///
    /// The caller must have declared read access to `type_id`.
    pub fn component_row_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> Option<ComponentRow<'w>> {
        #[cfg(debug_assertions)]
        assert_component_read(type_id);
        self.component_row_by_id_unasserted(entity, type_id)
    }

    /// [`component_row_by_id`](Self::component_row_by_id) without the debug
    /// access assertion, for a boundary whose declaration is enforced one
    /// level up rather than by the ecs `Access` of the running node.
    pub fn component_row_by_id_unasserted(&self, entity: Entity, type_id: ComponentTypeId) -> Option<ComponentRow<'w>> {
        let (archetype_id, row) = self.world.entity_location(entity)?;
        let table = self.world.archetypes().get(archetype_id);
        Some(ComponentRow::new(table.get_owned_column(type_id)?, row))
    }

    /// Exclusive borrow of `entity`'s `type_id` component row, or `None` if the
    /// entity is dead or lacks the column. The column's write guard is held by
    /// the returned value, so any other borrow of that column taken while it
    /// lives raises the cell's designed panic.
    ///
    /// The row is marked changed through the same `&self` change-tracker path
    /// [`with_component_mut_by_id`](Self::with_component_mut_by_id) uses, after
    /// the guard is taken so a refused borrow marks nothing.
    ///
    /// The caller must have declared write access to `type_id`.
    pub fn component_row_mut_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> Option<ComponentRowMut<'w>> {
        #[cfg(debug_assertions)]
        assert_component_write(type_id);
        self.component_row_mut_by_id_unasserted(entity, type_id)
    }

    /// [`component_row_mut_by_id`](Self::component_row_mut_by_id) without the
    /// debug access assertion, for a boundary whose declaration is enforced one
    /// level up rather than by the ecs `Access` of the running node.
    pub fn component_row_mut_by_id_unasserted(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<ComponentRowMut<'w>> {
        let (archetype_id, row) = self.world.entity_location(entity)?;
        let table = self.world.archetypes().get(archetype_id);
        let column = table.get_owned_column_mut(type_id)?;
        let cursor = self.next_change_cursor();
        table.mark_changed(type_id, row, cursor);
        Some(ComponentRowMut::new(column, row))
    }
}
