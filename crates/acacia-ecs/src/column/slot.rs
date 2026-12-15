//! One component row projected out of a borrowed column.

use super::{ByteColumn, ComponentColumn, TypedColumn};
use core::any::Any;

/// Exclusive view of one component row, handed to the closure of a scoped
/// accessor such as `WorldAccess::with_component_mut_by_id`.
///
/// The column's exclusive guard is held for as long as this view exists, so
/// every projection below is backed by a live borrow: any other borrow of the
/// same column panics naming the cell instead of aliasing this row.
pub struct ComponentSlotMut<'a> {
    column: &'a mut dyn ComponentColumn,
    row: usize,
}

impl<'a> ComponentSlotMut<'a> {
    pub(crate) fn new(column: &'a mut dyn ComponentColumn, row: usize) -> Self {
        assert!(row < column.len(), "column index {row} out of bounds");
        Self { column, row }
    }

    /// Address of the row, the same one the raw pointer accessors yield. It is
    /// backed by the column guard only while this view is alive.
    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.column.get_mut(self.row)
    }

    pub fn any_mut(self) -> Option<&'a mut dyn Any> {
        self.column.row_any_mut(self.row)
    }

    /// Exclusive typed reference when the column stores `T` values; `None`
    /// when it stores another type or byte rows.
    pub fn typed_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.column
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .map(|values| &mut values.as_mut_slice()[self.row])
    }

    /// Exclusive bytes of the row when the column was registered by layout;
    /// `None` when it stores typed values.
    pub fn bytes_mut(&mut self) -> Option<&mut [u8]> {
        self.column
            .as_any_mut()
            .downcast_mut::<ByteColumn>()
            .map(|values| values.row_mut(self.row))
    }
}

/// Shared view of one component row, handed to the closure of a scoped
/// accessor such as `WorldAccess::with_split_borrow` for a declared read
/// column.
///
/// The column's shared guard is held for as long as this view exists, so every
/// projection below is backed by a live borrow: an exclusive borrow of the
/// same column panics naming the cell instead of writing under this row. The
/// projections carry the view's lifetime rather than a borrow of the view, so
/// a value read through one slot stays usable while another slot is written.
#[derive(Clone, Copy)]
pub struct ComponentSlot<'a> {
    column: &'a dyn ComponentColumn,
    row: usize,
}

impl<'a> ComponentSlot<'a> {
    pub(crate) fn new(column: &'a dyn ComponentColumn, row: usize) -> Self {
        assert!(row < column.len(), "column index {row} out of bounds");
        Self { column, row }
    }

    /// Address of the row, the same one the raw pointer accessors yield. It is
    /// backed by the column guard only while this view is alive.
    pub fn as_ptr(self) -> *const u8 {
        self.column.get(self.row)
    }

    pub fn any(self) -> Option<&'a dyn Any> {
        self.column.row_any(self.row)
    }

    /// Shared typed reference when the column stores `T` values; `None` when
    /// it stores another type or byte rows.
    pub fn typed<T: 'static>(self) -> Option<&'a T> {
        self.column
            .as_any()
            .downcast_ref::<TypedColumn<T>>()
            .map(|values| &values.as_slice()[self.row])
    }

    /// Bytes of the row when the column was registered by layout; `None` when
    /// it stores typed values.
    pub fn bytes(self) -> Option<&'a [u8]> {
        self.column
            .as_any()
            .downcast_ref::<ByteColumn>()
            .map(|values| values.row(self.row))
    }
}
