use std::any::{Any, TypeId};
use std::cell::UnsafeCell;
use std::mem;
use std::sync::Arc;

use acacia_core::ComponentTypeId;

use crate::blob_vec::BlobVec;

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
}

impl<T: Send + Sync + 'static> TypedColumn<T> {
    const OPS: ColumnOps = ColumnOps::typed::<T>();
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
        destination.values.push(value);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

pub(crate) struct RawColumn {
    type_id: ComponentTypeId,
    values: BlobVec,
}

impl RawColumn {
    fn new(
        type_id: ComponentTypeId,
        layout: std::alloc::Layout,
        drop_fn: Option<unsafe fn(*mut u8)>,
        clone_fn: Option<unsafe fn(*const u8, *mut u8)>,
    ) -> Self {
        Self {
            type_id,
            values: BlobVec::new(layout, drop_fn, clone_fn),
        }
    }
}

impl sealed::Sealed for RawColumn {}

impl ComponentColumn for RawColumn {
    fn component_type_id(&self) -> ComponentTypeId {
        self.type_id
    }

    fn len(&self) -> usize {
        self.values.len()
    }

    fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    fn swap_remove(&mut self, index: usize) {
        self.values.swap_remove(index);
    }

    fn swap_remove_forget(&mut self, index: usize) {
        self.values.swap_remove_forget(index);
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
            .expect("matching raw component id resolved to a different column type");
        let value = self.values.get(index);
        // SAFETY: equal registered ids guarantee identical representation and
        // glue; the source row is forgotten immediately after the push.
        unsafe { destination.values.push(value) };
        self.values.swap_remove_forget(index);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

struct ColumnOps {
    push: unsafe fn(&mut dyn ComponentColumn, *const u8),
    data_ptr: fn(&dyn ComponentColumn) -> *const u8,
    item_size: fn(&dyn ComponentColumn) -> usize,
    get: fn(&dyn ComponentColumn, usize) -> *const u8,
    get_mut: fn(&mut dyn ComponentColumn, usize) -> *mut u8,
    contains_element_ptr: fn(&dyn ComponentColumn, *const u8) -> bool,
}

impl ColumnOps {
    const fn typed<T: Send + Sync + 'static>() -> Self {
        Self {
            push: typed_push::<T>,
            data_ptr: typed_data_ptr::<T>,
            item_size: typed_item_size::<T>,
            get: typed_get::<T>,
            get_mut: typed_get_mut::<T>,
            contains_element_ptr: typed_contains_element_ptr::<T>,
        }
    }

    const fn raw() -> Self {
        Self {
            push: raw_push,
            data_ptr: raw_data_ptr,
            item_size: raw_item_size,
            get: raw_get,
            get_mut: raw_get_mut,
            contains_element_ptr: raw_contains_element_ptr,
        }
    }
}

/// An erased column inseparably paired with the operations generated by its
/// registration. Keeping the pair together makes the adapter casts below valid.
pub(crate) struct OwnedColumn {
    column: Box<dyn ComponentColumn>,
    ops: &'static ColumnOps,
}

impl OwnedColumn {
    fn new(column: Box<dyn ComponentColumn>, ops: &'static ColumnOps) -> Self {
        Self { column, ops }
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
        (
            (self.ops.data_ptr)(self.get()),
            (self.ops.item_size)(self.get()),
        )
    }

    pub(crate) fn ptr_at(&self, index: usize) -> *const u8 {
        (self.ops.get)(self.get(), index)
    }

    pub(crate) fn ptr_at_mut(&mut self, index: usize) -> *mut u8 {
        let get_mut = self.ops.get_mut;
        get_mut(self.get_mut(), index)
    }

    pub(crate) fn contains_element_ptr(&self, ptr: *const u8) -> bool {
        (self.ops.contains_element_ptr)(self.get(), ptr)
    }

    /// Append an owned value read from `value`.
    ///
    /// # Safety
    ///
    /// `value` must point to a live value of this column's registered type. It
    /// need not satisfy that type's alignment because required-component
    /// defaults are staged in byte buffers. Ownership transfers to the column
    /// and the source must not be used or dropped afterward.
    pub(crate) unsafe fn push(&mut self, value: *const u8) {
        let push = self.ops.push;
        unsafe { push(self.get_mut(), value) };
    }
}

fn typed_ref<T: Send + Sync + 'static>(column: &dyn ComponentColumn) -> &TypedColumn<T> {
    // SAFETY: `ColumnOps::typed::<T>` is paired with `TypedColumn<T>` only by
    // `ColumnRegistration`, and `OwnedColumn` never separates that pair.
    unsafe { &*((column as *const dyn ComponentColumn as *const ()).cast::<TypedColumn<T>>()) }
}

fn typed_mut<T: Send + Sync + 'static>(column: &mut dyn ComponentColumn) -> &mut TypedColumn<T> {
    // SAFETY: same pairing invariant as `typed_ref`.
    unsafe { &mut *((column as *mut dyn ComponentColumn as *mut ()).cast::<TypedColumn<T>>()) }
}

unsafe fn typed_push<T: Send + Sync + 'static>(column: &mut dyn ComponentColumn, value: *const u8) {
    // SAFETY: the caller guarantees `value` points to an owned `T`. Required
    // component defaults may be byte-aligned, so use an unaligned read.
    typed_mut::<T>(column)
        .values
        .push(unsafe { value.cast::<T>().read_unaligned() });
}

fn typed_data_ptr<T: Send + Sync + 'static>(column: &dyn ComponentColumn) -> *const u8 {
    typed_ref::<T>(column).values.as_ptr().cast()
}

fn typed_item_size<T: Send + Sync + 'static>(_column: &dyn ComponentColumn) -> usize {
    mem::size_of::<T>()
}

fn typed_get<T: Send + Sync + 'static>(column: &dyn ComponentColumn, index: usize) -> *const u8 {
    (typed_ref::<T>(column)
        .values
        .get(index)
        .unwrap_or_else(|| panic!("column index {index} out of bounds")) as *const T)
        .cast()
}

fn typed_get_mut<T: Send + Sync + 'static>(
    column: &mut dyn ComponentColumn,
    index: usize,
) -> *mut u8 {
    (typed_mut::<T>(column)
        .values
        .get_mut(index)
        .unwrap_or_else(|| panic!("column index {index} out of bounds")) as *mut T)
        .cast()
}

fn typed_contains_element_ptr<T: Send + Sync + 'static>(
    column: &dyn ComponentColumn,
    ptr: *const u8,
) -> bool {
    let values = &typed_ref::<T>(column).values;
    if values.is_empty() {
        return false;
    }
    if mem::size_of::<T>() == 0 {
        return ptr == values.as_ptr().cast();
    }

    let start = values.as_ptr() as usize;
    let candidate = ptr as usize;
    let size = mem::size_of::<T>();
    candidate >= start
        && candidate < start + values.len() * size
        && (candidate - start).is_multiple_of(size)
}

fn raw_ref(column: &dyn ComponentColumn) -> &RawColumn {
    // SAFETY: `ColumnOps::raw` is paired with `RawColumn` only.
    unsafe { &*((column as *const dyn ComponentColumn as *const ()).cast::<RawColumn>()) }
}

fn raw_mut(column: &mut dyn ComponentColumn) -> &mut RawColumn {
    // SAFETY: same pairing invariant as `raw_ref`.
    unsafe { &mut *((column as *mut dyn ComponentColumn as *mut ()).cast::<RawColumn>()) }
}

unsafe fn raw_push(column: &mut dyn ComponentColumn, value: *const u8) {
    // SAFETY: the caller upholds the raw column's registered representation.
    unsafe { raw_mut(column).values.push(value) };
}

fn raw_data_ptr(column: &dyn ComponentColumn) -> *const u8 {
    raw_ref(column).values.data_ptr()
}

fn raw_item_size(column: &dyn ComponentColumn) -> usize {
    raw_ref(column).values.item_size()
}

fn raw_get(column: &dyn ComponentColumn, index: usize) -> *const u8 {
    raw_ref(column).values.get(index)
}

fn raw_get_mut(column: &mut dyn ComponentColumn, index: usize) -> *mut u8 {
    raw_mut(column).values.get_mut(index)
}

fn raw_contains_element_ptr(column: &dyn ComponentColumn, ptr: *const u8) -> bool {
    raw_ref(column).values.contains_element_ptr(ptr)
}

pub(crate) struct ColumnCell {
    column: UnsafeCell<OwnedColumn>,
}

impl ColumnCell {
    pub(crate) fn new(column: OwnedColumn) -> Self {
        Self {
            column: UnsafeCell::new(column),
        }
    }

    pub(crate) fn get(&self) -> &dyn ComponentColumn {
        // SAFETY: safe callers only receive a shared projection. Mutating query
        // projections are created from `as_ptr` under its contract.
        self.owned().get()
    }

    pub(crate) fn owned(&self) -> &OwnedColumn {
        // SAFETY: safe callers only receive a shared projection.
        unsafe { &*self.column.get() }
    }

    pub(crate) fn owned_mut(&mut self) -> &mut OwnedColumn {
        self.column.get_mut()
    }

    pub(crate) fn get_mut(&mut self) -> &mut dyn ComponentColumn {
        self.column.get_mut().get_mut()
    }

    pub(crate) fn as_ptr(&self) -> *mut OwnedColumn {
        self.column.get()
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

// SAFETY: each stored component is Send + Sync. Shared mutation is exposed only
// through a raw pointer that callers may dereference under column exclusivity.
unsafe impl Sync for ColumnCell {}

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
        drop_fn: Option<unsafe fn(*mut u8)>,
        clone_fn: Option<unsafe fn(*const u8, *mut u8)>,
    ) -> Self {
        Self {
            kind: ColumnKind::Raw,
            factory: ColumnFactory::Raw(Arc::new(move || {
                OwnedColumn::new(
                    Box::new(RawColumn::new(type_id, layout, drop_fn, clone_fn)),
                    &RAW_COLUMN_OPS,
                )
            })),
            cloner: clone_fn.map(|_| clone_raw_column as ColumnCloner),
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

fn typed_column_ops<T: Send + Sync + 'static>() -> &'static ColumnOps {
    &TypedColumn::<T>::OPS
}

fn new_typed_column<T: Send + Sync + 'static>() -> OwnedColumn {
    OwnedColumn::new(Box::new(TypedColumn::<T>::new()), typed_column_ops::<T>())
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
        cloned.values.push(value.clone());
    }
    OwnedColumn::new(Box::new(cloned), typed_column_ops::<T>())
}

const RAW_COLUMN_OPS: ColumnOps = ColumnOps::raw();

fn clone_raw_column(column: &OwnedColumn) -> OwnedColumn {
    let column = column
        .get()
        .as_any()
        .downcast_ref::<RawColumn>()
        .expect("raw column clone registration did not match storage");
    OwnedColumn::new(
        Box::new(RawColumn {
            type_id: column.type_id,
            values: column.values.clone_from(),
        }),
        &RAW_COLUMN_OPS,
    )
}
