//! Arena-relative references. A wire message owns one byte arena; strings and
//! lists inside its records are offsets into that arena, never pointers.

use core::marker::PhantomData;

use crate::abi::{AbiDecodeError, AbiFieldDesc, AbiRecord, AbiType};

crate::abi_record! {
    /// UTF-8 text stored in the owning message arena.
    ///
    /// The empty string is canonically zero offset and zero length.
    pub struct UiStringRef {
        /// Byte offset from the start of the owning message.
        pub offset: u32,
        /// Length in bytes.
        pub byte_len: u32,
    }
    validate(this) {
        if this.byte_len == 0 && this.offset != 0 {
            return Err(AbiDecodeError::OutOfRange {
                record: "UiStringRef",
                field: "offset",
            });
        }
    }
}

impl UiStringRef {
    /// The canonical empty string.
    pub const EMPTY: Self = Self { offset: 0, byte_len: 0 };

    /// Whether this reference names no bytes.
    pub const fn is_empty(self) -> bool {
        self.byte_len == 0
    }
}

/// A list of `T` stored in the owning message arena.
///
/// The element type is fixed by the field that holds the reference, so the
/// reference itself carries only an offset and a count. An empty list is
/// canonically zero offset and zero count.
#[repr(C)]
pub struct UiSliceRef<T: AbiType> {
    offset: u32,
    count: u32,
    element: PhantomData<fn() -> T>,
}

impl<T: AbiType> UiSliceRef<T> {
    /// The canonical empty list.
    pub const EMPTY: Self = Self {
        offset: 0,
        count: 0,
        element: PhantomData,
    };

    /// A list of `count` elements starting at `offset`.
    pub const fn new(offset: u32, count: u32) -> Self {
        Self {
            offset,
            count,
            element: PhantomData,
        }
    }

    /// Byte offset from the start of the owning message.
    pub const fn offset(self) -> u32 {
        self.offset
    }

    /// Number of elements.
    pub const fn count(self) -> u32 {
        self.count
    }

    /// Whether this reference names no elements.
    pub const fn is_empty(self) -> bool {
        self.count == 0
    }

    /// Total byte length of the referenced elements, rejecting overflow.
    pub fn byte_len(self) -> Result<u32, AbiDecodeError> {
        self.count
            .checked_mul(T::ABI_SIZE)
            .ok_or(AbiDecodeError::LimitExceeded {
                what: "UiSliceRef.count",
                count: u64::from(self.count),
                limit: u32::MAX / T::ABI_SIZE.max(1),
            })
    }
}

impl<T: AbiType> Clone for UiSliceRef<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: AbiType> Copy for UiSliceRef<T> {}

impl<T: AbiType> PartialEq for UiSliceRef<T> {
    fn eq(&self, other: &Self) -> bool {
        self.offset == other.offset && self.count == other.count
    }
}

impl<T: AbiType> Eq for UiSliceRef<T> {}

impl<T: AbiType> core::fmt::Debug for UiSliceRef<T> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("UiSliceRef")
            .field("offset", &self.offset)
            .field("count", &self.count)
            .field("element", &T::ABI_NAME)
            .finish()
    }
}

impl<T: AbiType> AbiType for UiSliceRef<T> {
    const ABI_NAME: &'static str = "UiSliceRef";
    const ABI_SIZE: u32 = 8;
    const ABI_ALIGN: u32 = 4;
    const ABI_ELEMENT: Option<&'static str> = Some(T::ABI_NAME);

    fn abi_write(&self, out: &mut [u8]) {
        self.offset.abi_write(&mut out[0..4]);
        self.count.abi_write(&mut out[4..8]);
    }

    fn abi_read(input: &[u8]) -> Result<Self, AbiDecodeError> {
        crate::abi::abi_require_len(Self::ABI_NAME, input, Self::ABI_SIZE)?;
        let offset = u32::abi_read(&input[0..4])?;
        let count = u32::abi_read(&input[4..8])?;
        if count == 0 && offset != 0 {
            return Err(AbiDecodeError::OutOfRange {
                record: "UiSliceRef",
                field: "offset",
            });
        }
        let value = Self::new(offset, count);
        value.byte_len()?;
        Ok(value)
    }
}

impl<T: AbiType> AbiRecord for UiSliceRef<T> {
    const ABI_FIELDS: &'static [AbiFieldDesc] = &[
        AbiFieldDesc {
            name: "offset",
            ty: "u32",
            element: None,
            constraint: None,
            offset: 0,
            size: 4,
            align: 4,
        },
        AbiFieldDesc {
            name: "count",
            ty: "u32",
            element: None,
            constraint: None,
            offset: 4,
            size: 4,
            align: 4,
        },
    ];
}

const _: () = {
    assert!(core::mem::size_of::<UiSliceRef<UiStringRef>>() == 8);
    assert!(core::mem::align_of::<UiSliceRef<UiStringRef>>() == 4);
};

/// Decode UTF-8 text from `arena` for a wire string reference.
pub(crate) fn resolve_str(arena: &[u8], reference: UiStringRef) -> Option<&str> {
    if reference.is_empty() {
        return (reference.offset == 0).then_some("");
    }
    let start = reference.offset as usize;
    let end = start.checked_add(reference.byte_len as usize)?;
    core::str::from_utf8(arena.get(start..end)?).ok()
}

/// Decode `reference.count()` ABI elements from `arena`.
pub(crate) fn resolve_slice<T: AbiType>(arena: &[u8], reference: UiSliceRef<T>) -> Option<Vec<T>> {
    if reference.is_empty() {
        return (reference.offset() == 0).then(Vec::new);
    }
    let size = T::ABI_SIZE as usize;
    let count = reference.count() as usize;
    let start = reference.offset() as usize;
    let end = start.checked_add(count.checked_mul(size)?)?;
    let bytes = arena.get(start..end)?;
    let mut items = Vec::with_capacity(count);
    for index in 0..count {
        let at = index * size;
        items.push(T::abi_read(&bytes[at..at + size]).ok()?);
    }
    Some(items)
}
