use alloc::{boxed::Box, sync::Arc, vec::Vec};
use core::any::type_name;
use core::any::{Any, TypeId};
use core::mem;
use core::ops::Range;

use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, panicking, resume_unwind};
use acacia_core::{CloneFn, ComponentTypeId, DropFn, Entity};

use crate::borrow::{Borrow, BorrowCell, BorrowMut};
use crate::component::Component;
use crate::owned_value::OwnedValue;

mod byte;
mod set;
mod slot;
mod source;

pub(crate) use byte::ByteColumn;
pub(crate) use set::ColumnSet;
pub use set::SplitBorrow;
pub use slot::{ComponentSlot, ComponentSlotMut};
pub(crate) use source::{BoxedSource, ByteSource, ComponentSource, OwnedSource, TypedSource};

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

    fn row_any(&self, _index: usize) -> Option<&dyn Any> {
        None
    }

    fn row_any_mut(&mut self, _index: usize) -> Option<&mut dyn Any> {
        None
    }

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
    fn swap_boxed(&mut self, row: usize, value: Box<dyn Any + Send + Sync>) -> Box<dyn Any + Send + Sync>;

    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// Contiguous storage for a statically registered component type.
pub(crate) struct TypedColumn<T> {
    type_id: ComponentTypeId,
    values: Vec<T>,
}

impl<T> TypedColumn<T> {
    pub(crate) fn new(type_id: ComponentTypeId) -> Self {
        Self {
            type_id,
            values: Vec::new(),
        }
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

impl<T: 'static> Default for TypedColumn<T> {
    fn default() -> Self {
        Self::new(ComponentTypeId::of::<T>())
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

        if !was_panicking && let Some(payload) = first_panic {
            resume_unwind(payload);
        }
    }
}

impl<T: Send + Sync + 'static> sealed::Sealed for TypedColumn<T> {}

impl<T: Send + Sync + 'static> ComponentColumn for TypedColumn<T> {
    fn component_type_id(&self) -> ComponentTypeId {
        self.type_id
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

    fn row_any(&self, index: usize) -> Option<&dyn Any> {
        self.values.get(index).map(|value| value as &dyn Any)
    }

    fn row_any_mut(&mut self, index: usize) -> Option<&mut dyn Any> {
        self.values.get_mut(index).map(|value| value as &mut dyn Any)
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
        let value = value
            .downcast::<T>()
            .unwrap_or_else(|_| panic!("boxed component value does not contain {}", type_name::<T>()));
        self.values.push(*value);
    }

    fn swap_boxed(&mut self, row: usize, value: Box<dyn Any + Send + Sync>) -> Box<dyn Any + Send + Sync> {
        let value = value
            .downcast::<T>()
            .unwrap_or_else(|_| panic!("boxed component value does not contain {}", type_name::<T>()));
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColumnKind {
    Typed(TypeId),
    Raw,
}

#[derive(Clone)]
enum ColumnFactory {
    Typed(fn(ComponentTypeId) -> OwnedColumn),
    Raw(Arc<dyn Fn() -> OwnedColumn + Send + Sync>),
}
type ColumnCloner = fn(&OwnedColumn) -> OwnedColumn;
type RowCloner = fn(&OwnedColumn, usize) -> OwnedValue;
type RowEntityMapper = fn(&mut OwnedColumn, Range<usize>, &dyn Fn(Entity) -> Entity);

#[derive(Clone)]
pub(crate) struct ColumnRegistration {
    pub(crate) enableable: bool,
    /// Whether the component registry lists requirements for the type.
    pub(crate) has_requirements: bool,
    kind: ColumnKind,
    factory: ColumnFactory,
    cloner: Option<ColumnCloner>,
    row_cloner: Option<RowCloner>,
    entity_mapper: Option<RowEntityMapper>,
}

impl ColumnRegistration {
    pub(crate) fn typed<T: Send + Sync + 'static>() -> Self {
        Self {
            enableable: false,
            has_requirements: false,
            kind: ColumnKind::Typed(TypeId::of::<T>()),
            factory: ColumnFactory::Typed(new_typed_column::<T>),
            cloner: None,
            row_cloner: None,
            entity_mapper: None,
        }
    }

    pub(crate) fn typed_clonable<T: Clone + Send + Sync + 'static>() -> Self {
        Self {
            cloner: Some(clone_typed_column::<T>),
            row_cloner: Some(clone_typed_row::<T>),
            ..Self::typed::<T>()
        }
    }

    /// The column of a Rust component, with the clone glue its
    /// [`Component::CLONE`] declaration asks for: copy glue for a copied
    /// component, plus an entity mapper when the copy redirects entities.
    pub(crate) fn component<T: Component>() -> Self {
        if T::CLONE.copy_fn().is_none() {
            return Self::typed::<T>();
        }
        Self {
            cloner: Some(clone_component_column::<T>),
            row_cloner: Some(clone_component_row::<T>),
            entity_mapper: T::CLONE
                .map_entities_fn()
                .map(|_| map_component_entities::<T> as RowEntityMapper),
            ..Self::typed::<T>()
        }
    }

    pub(crate) fn raw(
        type_id: ComponentTypeId,
        layout: core::alloc::Layout,
        drop_fn: Option<DropFn>,
        clone_fn: Option<CloneFn>,
    ) -> Self {
        let cloner = clone_fn.is_some().then_some(clone_raw_column as ColumnCloner);
        let row_cloner = clone_fn.is_some().then_some(clone_raw_row as RowCloner);
        Self {
            enableable: false,
            has_requirements: false,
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
            entity_mapper: None,
        }
    }

    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.kind == other.kind
    }

    /// Whether the column holds rows registered by layout.
    pub(crate) fn is_raw(&self) -> bool {
        self.kind == ColumnKind::Raw
    }

    pub(crate) fn accepts_boxed(&self, value: &dyn Any) -> bool {
        self.kind == ColumnKind::Typed(value.type_id())
    }

    pub(crate) fn create(&self, type_id: ComponentTypeId) -> OwnedColumn {
        match &self.factory {
            ColumnFactory::Typed(factory) => factory(type_id),
            ColumnFactory::Raw(factory) => factory(),
        }
    }

    pub(crate) fn clone_column(&self, column: &OwnedColumn) -> OwnedColumn {
        self.cloner.expect("component column has no copy glue")(column)
    }

    pub(crate) fn clone_row(&self, column: &OwnedColumn, row: usize) -> Option<OwnedValue> {
        self.row_cloner.map(|cloner| cloner(column, row))
    }

    /// Whether a copy of this component holds entities a clone redirects.
    pub(crate) fn maps_entities(&self) -> bool {
        self.entity_mapper.is_some()
    }

    /// Redirect the entities that `rows` of `column` hold through `map`.
    pub(crate) fn map_entities(&self, column: &mut OwnedColumn, rows: Range<usize>, map: &dyn Fn(Entity) -> Entity) {
        if let Some(mapper) = self.entity_mapper {
            mapper(column, rows, map);
        }
    }
}

fn new_typed_column<T: Send + Sync + 'static>(type_id: ComponentTypeId) -> OwnedColumn {
    OwnedColumn::new(Box::new(TypedColumn::<T>::new(type_id)))
}

fn clone_typed_column<T: Clone + Send + Sync + 'static>(column: &OwnedColumn) -> OwnedColumn {
    copy_typed_column(column, T::clone)
}

fn clone_component_column<T: Component>(column: &OwnedColumn) -> OwnedColumn {
    copy_typed_column(column, component_copy_fn::<T>())
}

fn copy_typed_column<T: Send + Sync + 'static>(column: &OwnedColumn, copy: fn(&T) -> T) -> OwnedColumn {
    let column = column
        .get()
        .as_any()
        .downcast_ref::<TypedColumn<T>>()
        .expect("typed column clone registration did not match storage");
    let mut cloned = TypedColumn::new(column.type_id);
    cloned.values.reserve(column.values.len());
    for value in &column.values {
        cloned.push(copy(value));
    }
    OwnedColumn::new(Box::new(cloned))
}

fn component_copy_fn<T: Component>() -> fn(&T) -> T {
    T::CLONE
        .copy_fn()
        .expect("only a component declared copy registers copy glue")
}

fn clone_raw_column(column: &OwnedColumn) -> OwnedColumn {
    let column = column
        .get()
        .as_any()
        .downcast_ref::<ByteColumn>()
        .expect("raw column clone registration did not match storage");
    OwnedColumn::new(Box::new(column.clone_from()))
}

fn clone_typed_row<T: Clone + Send + Sync + 'static>(column: &OwnedColumn, row: usize) -> OwnedValue {
    copy_typed_row(column, row, T::clone)
}

fn clone_component_row<T: Component>(column: &OwnedColumn, row: usize) -> OwnedValue {
    copy_typed_row(column, row, component_copy_fn::<T>())
}

fn copy_typed_row<T: Send + Sync + 'static>(column: &OwnedColumn, row: usize, copy: fn(&T) -> T) -> OwnedValue {
    let values = column
        .get()
        .as_any()
        .downcast_ref::<TypedColumn<T>>()
        .expect("typed row clone registration did not match storage");
    OwnedValue::typed(copy(&values.as_slice()[row]))
}

fn map_component_entities<T: Component>(column: &mut OwnedColumn, rows: Range<usize>, map: &dyn Fn(Entity) -> Entity) {
    let map_entities = T::CLONE
        .map_entities_fn()
        .expect("only a component that maps entities registers an entity mapper");
    let column = column
        .get_mut()
        .as_any_mut()
        .downcast_mut::<TypedColumn<T>>()
        .expect("typed entity mapper registration did not match storage");
    for value in &mut column.as_mut_slice()[rows] {
        map_entities(value, map);
    }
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
