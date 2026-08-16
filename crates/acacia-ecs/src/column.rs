use std::any::{Any, TypeId};
use std::mem;
use std::sync::Arc;

use acacia_core::{CloneFn, ComponentTypeId, DropFn};

use crate::borrow::{Borrow, BorrowCell, BorrowMut};

mod byte;

pub(crate) use byte::ByteColumn;

mod sealed {
    pub trait Sealed {}
}

/// Storage for one component type within an archetype or multi-instance entry.
///
/// This trait is sealed so every column is either a [`TypedColumn`] or the
/// crate-private raw column used for dynamically registered component blobs.
pub(crate) trait ComponentColumn: sealed::Sealed + Send + Sync {
    fn component_type_id(&self) -> ComponentTypeId;
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool;
    fn data_ptr(&self) -> *const u8;
    fn item_size(&self) -> usize;
    fn get(&self, index: usize) -> *const u8;
    fn get_mut(&mut self, index: usize) -> *mut u8;
    fn contains_element_ptr(&self, ptr: *const u8) -> bool;

    fn swap_remove(&mut self, index: usize);
    fn swap_remove_forget(&mut self, index: usize);

    /// Move one value into a column with the same component type id.
    ///
    /// A matching id is the storage contract that both columns represent the
    /// same registered type. Implementations panic with a contract message if
    /// the ids or concrete column implementations differ.
    fn move_to(&mut self, index: usize, destination: &mut dyn ComponentColumn);

    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// Contiguous storage for a statically registered component type.
pub(crate) struct TypedColumn<T> {
    values: Vec<T>,
}

impl<T> TypedColumn<T> {
    pub(crate) fn new() -> Self {
        Self { values: Vec::new() }
    }

    pub(crate) fn as_slice(&self) -> &[T] {
        &self.values
    }

    pub(crate) fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.values
    }

    pub(crate) fn push(&mut self, value: T) {
        self.values.push(value);
    }
}

impl<T> Default for TypedColumn<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Drop for TypedColumn<T> {
    fn drop(&mut self) {
        let was_panicking = std::thread::panicking();
        let mut first_panic = None;

        while let Some(value) = self.values.pop() {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(value)));
            if first_panic.is_none() {
                first_panic = result.err();
            }
        }

        if !was_panicking {
            if let Some(payload) = first_panic {
                std::panic::resume_unwind(payload);
            }
        }
    }
}

impl<T: Send + Sync + 'static> sealed::Sealed for TypedColumn<T> {}

impl<T: Send + Sync + 'static> ComponentColumn for TypedColumn<T> {
    fn component_type_id(&self) -> ComponentTypeId {
        ComponentTypeId::of::<T>()
    }

    fn len(&self) -> usize {
        self.values.len()
    }

    fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    fn data_ptr(&self) -> *const u8 {
        self.values.as_ptr().cast()
    }

    fn item_size(&self) -> usize {
        mem::size_of::<T>()
    }

    fn get(&self, index: usize) -> *const u8 {
        (self
            .values
            .get(index)
            .unwrap_or_else(|| panic!("column index {index} out of bounds")) as *const T)
            .cast()
    }

    fn get_mut(&mut self, index: usize) -> *mut u8 {
        (self
            .values
            .get_mut(index)
            .unwrap_or_else(|| panic!("column index {index} out of bounds")) as *mut T)
            .cast()
    }

    fn contains_element_ptr(&self, ptr: *const u8) -> bool {
        if self.values.is_empty() {
            return false;
        }
        if mem::size_of::<T>() == 0 {
            return ptr == self.values.as_ptr().cast();
        }

        let start = self.values.as_ptr() as usize;
        let candidate = ptr as usize;
        let size = mem::size_of::<T>();
        candidate >= start
            && candidate < start + self.values.len() * size
            && (candidate - start).is_multiple_of(size)
    }

    fn swap_remove(&mut self, index: usize) {
        drop(self.values.swap_remove(index));
    }

    fn swap_remove_forget(&mut self, index: usize) {
        mem::forget(self.values.swap_remove(index));
    }

    fn move_to(&mut self, index: usize, destination: &mut dyn ComponentColumn) {
        assert_eq!(
            self.component_type_id(),
            destination.component_type_id(),
            "cannot move between component columns with different type ids"
        );
        let destination = destination
            .as_any_mut()
            .downcast_mut::<Self>()
            .expect("matching typed component id resolved to a different column type");
        let value = self.values.swap_remove(index);
        destination.push(value);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// An owned, type-erased component column.
pub(crate) struct OwnedColumn {
    column: Box<dyn ComponentColumn>,
    push_fn: unsafe fn(&mut dyn ComponentColumn, *const u8),
}

impl OwnedColumn {
    fn new(
        column: Box<dyn ComponentColumn>,
        push_fn: unsafe fn(&mut dyn ComponentColumn, *const u8),
    ) -> Self {
        Self { column, push_fn }
    }

    pub(crate) fn get(&self) -> &dyn ComponentColumn {
        &*self.column
    }

    pub(crate) fn get_mut(&mut self) -> &mut dyn ComponentColumn {
        &mut *self.column
    }

    pub(crate) fn len(&self) -> usize {
        self.column.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.column.is_empty()
    }

    pub(crate) fn swap_remove(&mut self, index: usize) {
        self.column.swap_remove(index);
    }

    pub(crate) fn raw_parts(&self) -> (*const u8, usize) {
        (self.column.data_ptr(), self.column.item_size())
    }

    pub(crate) fn ptr_at(&self, index: usize) -> *const u8 {
        self.column.get(index)
    }

    pub(crate) fn ptr_at_mut(&mut self, index: usize) -> *mut u8 {
        self.column.get_mut(index)
    }

    pub(crate) fn row(&self, index: usize) -> &[u8] {
        let size = self.column.item_size();
        let data = self.column.get(index);
        // SAFETY: `get` checked the row and returned a non-null pointer valid
        // for one item. Raw and typed ZST columns use aligned dangling pointers.
        unsafe { std::slice::from_raw_parts(data, size) }
    }

    pub(crate) fn write_row(&mut self, index: usize, source: &[u8]) {
        let size = self.column.item_size();
        assert_eq!(
            source.len(),
            size,
            "erased row source length does not match the column item size"
        );
        let destination = self.column.get_mut(index);
        // SAFETY: `get_mut` checked the row and returned storage for one item.
        // `copy` permits overlap, and the equal-length assertion bounds access.
        unsafe { std::ptr::copy(source.as_ptr(), destination, size) };
    }

    pub(crate) fn contains_element_ptr(&self, ptr: *const u8) -> bool {
        self.column.contains_element_ptr(ptr)
    }

    pub(crate) fn push_typed<T: Send + Sync + 'static>(&mut self, value: T) {
        self.column
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .expect("typed column insertion registration did not match storage")
            .push(value);
    }

    /// Append an owned value read from `value`.
    ///
    /// # Safety
    ///
    /// `value` must point to a live value of this column's registered type. It
    /// need not satisfy that type's alignment. Ownership transfers to the
    /// column, and the source must not be used or dropped afterward.
    pub(crate) unsafe fn push(&mut self, value: *const u8) {
        unsafe { (self.push_fn)(&mut *self.column, value) };
    }
}

pub(crate) struct ColumnCell {
    column: BorrowCell<OwnedColumn>,
}

impl ColumnCell {
    pub(crate) fn new(column: OwnedColumn) -> Self {
        Self {
            column: BorrowCell::new(column),
        }
    }

    pub(crate) fn borrow(&self) -> Borrow<'_, OwnedColumn> {
        self.column.borrow()
    }

    pub(crate) fn borrow_mut(&self) -> BorrowMut<'_, OwnedColumn> {
        self.column.borrow_mut()
    }

    pub(crate) fn get(&self) -> &dyn ComponentColumn {
        self.owned().get()
    }

    pub(crate) fn owned(&self) -> &OwnedColumn {
        // SAFETY: safe callers only receive a shared projection.
        unsafe { &*self.column.as_ptr() }
    }

    pub(crate) fn owned_mut(&mut self) -> &mut OwnedColumn {
        self.column.get_mut()
    }

    pub(crate) fn get_mut(&mut self) -> &mut dyn ComponentColumn {
        self.column.get_mut().get_mut()
    }

    pub(crate) fn as_ptr(&self) -> *mut OwnedColumn {
        self.column.as_ptr()
    }

    pub(crate) unsafe fn push(&mut self, value: *const u8) {
        unsafe { self.column.get_mut().push(value) };
    }

    pub(crate) fn raw_parts(&self) -> (*const u8, usize) {
        self.owned().raw_parts()
    }

    pub(crate) fn ptr_at(&self, index: usize) -> *const u8 {
        self.owned().ptr_at(index)
    }

    pub(crate) fn ptr_at_mut(&mut self, index: usize) -> *mut u8 {
        self.column.get_mut().ptr_at_mut(index)
    }

    pub(crate) fn contains_element_ptr(&self, ptr: *const u8) -> bool {
        self.owned().contains_element_ptr(ptr)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColumnKind {
    Typed(TypeId),
    Raw,
}

#[derive(Clone)]
enum ColumnFactory {
    Typed(fn() -> OwnedColumn),
    Raw(Arc<dyn Fn() -> OwnedColumn + Send + Sync>),
}
type ColumnCloner = fn(&OwnedColumn) -> OwnedColumn;

#[derive(Clone)]
pub(crate) struct ColumnRegistration {
    kind: ColumnKind,
    factory: ColumnFactory,
    cloner: Option<ColumnCloner>,
}

impl ColumnRegistration {
    pub(crate) fn typed<T: Send + Sync + 'static>() -> Self {
        Self {
            kind: ColumnKind::Typed(TypeId::of::<T>()),
            factory: ColumnFactory::Typed(new_typed_column::<T>),
            cloner: None,
        }
    }

    pub(crate) fn typed_clonable<T: Clone + Send + Sync + 'static>() -> Self {
        Self {
            kind: ColumnKind::Typed(TypeId::of::<T>()),
            factory: ColumnFactory::Typed(new_typed_column::<T>),
            cloner: Some(clone_typed_column::<T>),
        }
    }

    pub(crate) fn raw(
        type_id: ComponentTypeId,
        layout: std::alloc::Layout,
        drop_fn: Option<DropFn>,
        clone_fn: Option<CloneFn>,
    ) -> Self {
        let cloner = clone_fn
            .is_some()
            .then_some(clone_raw_column as ColumnCloner);
        Self {
            kind: ColumnKind::Raw,
            factory: ColumnFactory::Raw(Arc::new(move || {
                OwnedColumn::new(
                    Box::new(ByteColumn::new(
                        type_id,
                        layout,
                        drop_fn.clone(),
                        clone_fn.clone(),
                    )),
                    push_raw_column,
                )
            })),
            cloner,
        }
    }

    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.kind == other.kind
    }

    pub(crate) fn create(&self) -> OwnedColumn {
        match &self.factory {
            ColumnFactory::Typed(factory) => factory(),
            ColumnFactory::Raw(factory) => factory(),
        }
    }

    pub(crate) fn clone_column(&self, column: &OwnedColumn) -> OwnedColumn {
        self.cloner
            .expect("component column was not registered as clonable")(column)
    }
}

fn new_typed_column<T: Send + Sync + 'static>() -> OwnedColumn {
    OwnedColumn::new(Box::new(TypedColumn::<T>::new()), push_typed_column::<T>)
}

unsafe fn push_typed_column<T: Send + Sync + 'static>(
    column: &mut dyn ComponentColumn,
    value: *const u8,
) {
    let column = column
        .as_any_mut()
        .downcast_mut::<TypedColumn<T>>()
        .expect("typed column insertion registration did not match storage");
    let mut owned = mem::MaybeUninit::<T>::uninit();
    // SAFETY: the insertion contract guarantees that `value` points to the
    // bytes of one live `T`. Copying through `u8` does not require source
    // alignment, and the local destination is aligned for `T` before it is
    // assumed initialized and transferred into the column.
    unsafe {
        std::ptr::copy_nonoverlapping(value, owned.as_mut_ptr().cast(), mem::size_of::<T>());
        column.push(owned.assume_init());
    }
}

unsafe fn push_raw_column(column: &mut dyn ComponentColumn, value: *const u8) {
    let column = column
        .as_any_mut()
        .downcast_mut::<ByteColumn>()
        .expect("raw column insertion registration did not match storage");
    // SAFETY: the insertion contract guarantees the raw column's registered
    // representation and ownership-transfer requirements.
    unsafe { column.push(value) };
}

fn clone_typed_column<T: Clone + Send + Sync + 'static>(column: &OwnedColumn) -> OwnedColumn {
    let column = column
        .get()
        .as_any()
        .downcast_ref::<TypedColumn<T>>()
        .expect("typed column clone registration did not match storage");
    let mut cloned = TypedColumn::new();
    cloned.values.reserve(column.values.len());
    for value in &column.values {
        cloned.push(value.clone());
    }
    OwnedColumn::new(Box::new(cloned), push_typed_column::<T>)
}

fn clone_raw_column(column: &OwnedColumn) -> OwnedColumn {
    let column = column
        .get()
        .as_any()
        .downcast_ref::<ByteColumn>()
        .expect("raw column clone registration did not match storage");
    OwnedColumn::new(Box::new(column.clone_from()), push_raw_column)
}
