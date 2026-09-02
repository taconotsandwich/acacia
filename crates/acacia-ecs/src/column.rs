use alloc::{boxed::Box, sync::Arc, vec::Vec};
use core::any::type_name;
use core::any::{Any, TypeId};
use core::mem;

use acacia_core::__private::panic::{catch_unwind, panicking, resume_unwind, AssertUnwindSafe};
use acacia_core::{CloneFn, ComponentTypeId, DropFn};

use crate::borrow::{Borrow, BorrowCell, BorrowMut};
use crate::owned_value::OwnedValue;

mod byte;
mod set;
mod slot;

pub(crate) use byte::ByteColumn;
pub(crate) use set::ColumnSet;
pub use set::SplitBorrow;
pub use slot::{ComponentSlot, ComponentSlotMut};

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

    fn swap_remove(&mut self, index: usize);
    fn swap_remove_forget(&mut self, index: usize);
    fn swap_remove_staged(&mut self, index: usize) -> Option<OwnedValue>;

    /// Move one value into a column with the same component type id.
    ///
    /// A matching id is the storage contract that both columns represent the
    /// same registered type. Implementations panic with a contract message if
    /// the ids or concrete column implementations differ.
    fn move_to(&mut self, index: usize, destination: &mut dyn ComponentColumn);
    fn push_boxed(&mut self, value: Box<dyn Any + Send + Sync>);
    fn swap_boxed(
        &mut self,
        row: usize,
        value: Box<dyn Any + Send + Sync>,
    ) -> Box<dyn Any + Send + Sync>;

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
        let was_panicking = panicking();
        let mut first_panic = None;

        while let Some(value) = self.values.pop() {
            let result = catch_unwind(AssertUnwindSafe(|| drop(value)));
            if first_panic.is_none() {
                first_panic = result.err();
            }
        }

        if !was_panicking {
            if let Some(payload) = first_panic {
                resume_unwind(payload);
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

    fn swap_remove(&mut self, index: usize) {
        drop(self.values.swap_remove(index));
    }

    fn swap_remove_forget(&mut self, index: usize) {
        mem::forget(self.values.swap_remove(index));
    }

    fn swap_remove_staged(&mut self, index: usize) -> Option<OwnedValue> {
        if mem::needs_drop::<T>() {
            Some(OwnedValue::typed(self.values.swap_remove(index)))
        } else {
            self.swap_remove_forget(index);
            None
        }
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

    fn push_boxed(&mut self, value: Box<dyn Any + Send + Sync>) {
        let value = value.downcast::<T>().unwrap_or_else(|_| {
            panic!(
                "boxed component value does not contain {}",
                type_name::<T>()
            )
        });
        self.values.push(*value);
    }

    fn swap_boxed(
        &mut self,
        row: usize,
        value: Box<dyn Any + Send + Sync>,
    ) -> Box<dyn Any + Send + Sync> {
        let value = value.downcast::<T>().unwrap_or_else(|_| {
            panic!(
                "boxed component value does not contain {}",
                type_name::<T>()
            )
        });
        Box::new(mem::replace(&mut self.values[row], *value))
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
}

impl OwnedColumn {
    fn new(column: Box<dyn ComponentColumn>) -> Self {
        Self { column }
    }

    pub(crate) fn get<'a>(&self) -> &(dyn ComponentColumn + 'a) {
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

    pub(crate) fn push_typed<T: Send + Sync + 'static>(&mut self, value: T) {
        self.column
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .expect("typed column insertion registration did not match storage")
            .push(value);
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

    /// The name every column cell reports when a borrow of it conflicts.
    pub(crate) fn cell_name() -> &'static str {
        core::any::type_name::<OwnedColumn>()
    }

    pub(crate) fn borrow(&self) -> Borrow<'_, OwnedColumn> {
        self.column.borrow()
    }

    pub(crate) fn borrow_mut(&self) -> BorrowMut<'_, OwnedColumn> {
        self.column.borrow_mut()
    }

    pub(crate) fn owned_mut(&mut self) -> &mut OwnedColumn {
        self.column.get_mut()
    }

    pub(crate) fn get_mut(&mut self) -> &mut dyn ComponentColumn {
        self.column.get_mut().get_mut()
    }

    pub(crate) fn raw_parts(&self) -> (*const u8, usize) {
        self.column.borrow().raw_parts()
    }

    pub(crate) fn ptr_at(&self, index: usize) -> *const u8 {
        self.column.borrow().ptr_at(index)
    }

    pub(crate) fn ptr_at_mut(&mut self, index: usize) -> *mut u8 {
        self.column.get_mut().ptr_at_mut(index)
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
type RowCloner = fn(&OwnedColumn, usize) -> OwnedValue;

#[derive(Clone)]
pub(crate) struct ColumnRegistration {
    kind: ColumnKind,
    factory: ColumnFactory,
    cloner: Option<ColumnCloner>,
    row_cloner: Option<RowCloner>,
}

impl ColumnRegistration {
    pub(crate) fn typed<T: Send + Sync + 'static>() -> Self {
        Self {
            kind: ColumnKind::Typed(TypeId::of::<T>()),
            factory: ColumnFactory::Typed(new_typed_column::<T>),
            cloner: None,
            row_cloner: None,
        }
    }

    pub(crate) fn typed_clonable<T: Clone + Send + Sync + 'static>() -> Self {
        Self {
            kind: ColumnKind::Typed(TypeId::of::<T>()),
            factory: ColumnFactory::Typed(new_typed_column::<T>),
            cloner: Some(clone_typed_column::<T>),
            row_cloner: Some(clone_typed_row::<T>),
        }
    }

    pub(crate) fn raw(
        type_id: ComponentTypeId,
        layout: core::alloc::Layout,
        drop_fn: Option<DropFn>,
        clone_fn: Option<CloneFn>,
    ) -> Self {
        let cloner = clone_fn
            .is_some()
            .then_some(clone_raw_column as ColumnCloner);
        let row_cloner = clone_fn.is_some().then_some(clone_raw_row as RowCloner);
        Self {
            kind: ColumnKind::Raw,
            factory: ColumnFactory::Raw(Arc::new(move || {
                OwnedColumn::new(Box::new(ByteColumn::new(
                    type_id,
                    layout,
                    drop_fn.clone(),
                    clone_fn.clone(),
                )))
            })),
            cloner,
            row_cloner,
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

    pub(crate) fn clone_row(&self, column: &OwnedColumn, row: usize) -> Option<OwnedValue> {
        self.row_cloner.map(|cloner| cloner(column, row))
    }
}

fn new_typed_column<T: Send + Sync + 'static>() -> OwnedColumn {
    OwnedColumn::new(Box::new(TypedColumn::<T>::new()))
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
    OwnedColumn::new(Box::new(cloned))
}

fn clone_raw_column(column: &OwnedColumn) -> OwnedColumn {
    let column = column
        .get()
        .as_any()
        .downcast_ref::<ByteColumn>()
        .expect("raw column clone registration did not match storage");
    OwnedColumn::new(Box::new(column.clone_from()))
}

fn clone_typed_row<T: Clone + Send + Sync + 'static>(
    column: &OwnedColumn,
    row: usize,
) -> OwnedValue {
    let values = column
        .get()
        .as_any()
        .downcast_ref::<TypedColumn<T>>()
        .expect("typed row clone registration did not match storage");
    OwnedValue::typed(values.as_slice()[row].clone())
}

fn clone_raw_row(column: &OwnedColumn, row: usize) -> OwnedValue {
    let column = column
        .get()
        .as_any()
        .downcast_ref::<ByteColumn>()
        .expect("raw row clone registration did not match storage");
    let mut staged = column.empty_like();
    staged.push_clone(column.row(row));
    OwnedValue::Bytes(staged)
}

/// One component value staged on the caller's frame, ready to enter a column.
pub(crate) trait ComponentSource {
    fn type_id(&self) -> ComponentTypeId;
    fn push_into(&mut self, column: &mut dyn ComponentColumn);
    fn swap_into(&mut self, column: &mut dyn ComponentColumn, row: usize);
    fn drop_staged(&mut self);
}

pub(crate) struct TypedSource<T> {
    type_id: ComponentTypeId,
    value: Option<T>,
}

impl<T: Send + Sync + 'static> TypedSource<T> {
    pub(crate) fn new(value: T) -> Self {
        Self {
            type_id: ComponentTypeId::of::<T>(),
            value: Some(value),
        }
    }
}

impl<T: Send + Sync + 'static> ComponentSource for TypedSource<T> {
    fn type_id(&self) -> ComponentTypeId {
        self.type_id
    }
    fn push_into(&mut self, column: &mut dyn ComponentColumn) {
        let column = column
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .unwrap_or_else(|| {
                panic!(
                    "component source for {} met another column type",
                    type_name::<T>()
                )
            });
        column.push(self.value.take().expect("typed source has no staged value"));
    }
    fn swap_into(&mut self, column: &mut dyn ComponentColumn, row: usize) {
        let column = column
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .unwrap_or_else(|| {
                panic!(
                    "component source for {} met another column type",
                    type_name::<T>()
                )
            });
        let value = self.value.take().expect("typed source has no staged value");
        self.value = Some(mem::replace(&mut column.as_mut_slice()[row], value));
    }
    fn drop_staged(&mut self) {
        self.value = None;
    }
}

pub(crate) struct ByteSource<'a> {
    type_id: ComponentTypeId,
    /// The incoming value; taken by `push_into` or `swap_into`.
    bytes: Option<&'a [u8]>,
    /// The value `swap_into` replaced, held until `drop_staged`.
    staged: Option<ByteColumn>,
}

impl<'a> ByteSource<'a> {
    pub(crate) fn new(type_id: ComponentTypeId, bytes: &'a [u8]) -> Self {
        Self {
            type_id,
            bytes: Some(bytes),
            staged: None,
        }
    }
}

impl ComponentSource for ByteSource<'_> {
    fn type_id(&self) -> ComponentTypeId {
        self.type_id
    }
    fn push_into(&mut self, column: &mut dyn ComponentColumn) {
        let destination = column
            .as_any_mut()
            .downcast_mut::<ByteColumn>()
            .expect("byte source met a typed column");
        destination.push_bytes(self.bytes.take().expect("byte source has no staged value"));
    }
    fn swap_into(&mut self, column: &mut dyn ComponentColumn, row: usize) {
        let destination = column
            .as_any_mut()
            .downcast_mut::<ByteColumn>()
            .expect("byte source met a typed column");
        let incoming = self.bytes.take().expect("byte source has no staged value");
        let mut staged = destination.empty_like();
        staged.push_bytes(destination.row(row));
        destination.row_mut(row).copy_from_slice(incoming);
        self.staged = Some(staged);
    }
    fn drop_staged(&mut self) {
        if let Some(mut staged) = self.staged.take() {
            if !staged.is_empty() {
                staged.swap_remove(0);
            }
        }
    }
}

pub(crate) struct BoxedSource {
    type_id: ComponentTypeId,
    value: Option<Box<dyn Any + Send + Sync>>,
}

impl BoxedSource {
    pub(crate) fn new(type_id: ComponentTypeId, value: Box<dyn Any + Send + Sync>) -> Self {
        Self {
            type_id,
            value: Some(value),
        }
    }
}

impl ComponentSource for BoxedSource {
    fn type_id(&self) -> ComponentTypeId {
        self.type_id
    }
    fn push_into(&mut self, column: &mut dyn ComponentColumn) {
        column.push_boxed(self.value.take().expect("boxed source has no staged value"));
    }
    fn swap_into(&mut self, _column: &mut dyn ComponentColumn, _row: usize) {
        unreachable!("requirement defaults are only ever added")
    }
    fn drop_staged(&mut self) {
        self.value = None;
    }
}

pub(crate) struct OwnedSource {
    type_id: ComponentTypeId,
    value: Option<OwnedValue>,
}

impl OwnedSource {
    pub(crate) fn new(type_id: ComponentTypeId, value: OwnedValue) -> Self {
        Self {
            type_id,
            value: Some(value),
        }
    }
}

impl ComponentSource for OwnedSource {
    fn type_id(&self) -> ComponentTypeId {
        self.type_id
    }
    fn push_into(&mut self, column: &mut dyn ComponentColumn) {
        match self.value.take().expect("owned source has no staged value") {
            OwnedValue::Typed(value) => column.push_boxed(value),
            OwnedValue::Bytes(mut staged) => staged.move_to(0, column),
        }
    }
    fn swap_into(&mut self, column: &mut dyn ComponentColumn, row: usize) {
        match self
            .value
            .as_mut()
            .expect("owned source has no staged value")
        {
            OwnedValue::Typed(value) => {
                let incoming = mem::replace(value, Box::new(()));
                *value = column.swap_boxed(row, incoming);
            }
            OwnedValue::Bytes(staged) => {
                let destination = column
                    .as_any_mut()
                    .downcast_mut::<ByteColumn>()
                    .expect("byte owned source met a typed column");
                destination.row_mut(row).swap_with_slice(staged.row_mut(0));
            }
        }
    }
    fn drop_staged(&mut self) {
        self.value = None;
    }
}
