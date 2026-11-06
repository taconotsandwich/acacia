use alloc::boxed::Box;
use core::any::{Any, type_name};
use core::mem;

use acacia_core::ComponentTypeId;

use super::{ByteColumn, ComponentColumn, TypedColumn};
use crate::owned_value::OwnedValue;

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
