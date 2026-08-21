use alloc::boxed::Box;
use core::any::Any;

use acacia_core::ComponentInfo;

use crate::column::ByteColumn;

pub(crate) enum OwnedValue {
    Typed(Box<dyn Any + Send + Sync>),
    /// A staging column holding at most one row; dropping it runs the drop glue.
    Bytes(ByteColumn),
}

impl OwnedValue {
    pub(crate) fn from_bytes(info: &ComponentInfo, bytes: &[u8]) -> Self {
        assert!(info.byte_accessible, "component is not byte accessible");
        let mut column = ByteColumn::new(
            info.type_id,
            info.layout,
            info.drop_fn.clone(),
            info.clone_fn.clone(),
        );
        column.push_bytes(bytes);
        Self::Bytes(column)
    }

    pub(crate) fn typed<T: Send + Sync + 'static>(value: T) -> Self {
        Self::Typed(Box::new(value))
    }
}
