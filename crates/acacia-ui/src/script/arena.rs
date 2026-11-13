//! The byte arena a script-facing message owns.
//!
//! Every reference inside a presentation command or a published snapshot is an
//! offset into the message that carries it, never a pointer, so one buffer can
//! be written on one side of a plugin boundary and read on the other without
//! either side agreeing on an address. This is the only place that turns a
//! Rust value into such an offset and back.

use acacia_ui_api::{AbiType, UiSliceRef, UiStringRef};

/// A growable message arena.
///
/// Offsets are indices into [`bytes`](Self::bytes), which is what
/// `UiStringRef::offset` and `UiSliceRef::offset` mean for every record this
/// module writes.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct UiMessageArena {
    bytes: Vec<u8>,
}

impl UiMessageArena {
    /// An empty arena.
    pub fn new() -> Self {
        Self::default()
    }

    /// The bytes every reference into this arena names.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Forget everything written so far.
    pub fn clear(&mut self) {
        self.bytes.clear();
    }

    /// Whether nothing has been written.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Copy `text` in and answer the reference that names it.
    ///
    /// The empty string is canonically the zero reference, so an empty write
    /// costs no bytes and reads back as [`UiStringRef::EMPTY`].
    pub fn push_str(&mut self, text: &str) -> UiStringRef {
        if text.is_empty() {
            return UiStringRef::EMPTY;
        }
        let offset = self.bytes.len() as u32;
        self.bytes.extend_from_slice(text.as_bytes());
        UiStringRef {
            offset,
            byte_len: text.len() as u32,
        }
    }

    /// Encode `items` in and answer the reference that names them.
    pub fn push_slice<T: AbiType>(&mut self, items: &[T]) -> UiSliceRef<T> {
        if items.is_empty() {
            return UiSliceRef::EMPTY;
        }
        let size = T::ABI_SIZE as usize;
        let start = self.bytes.len().next_multiple_of(T::ABI_ALIGN as usize);
        let offset = start as u32;
        self.bytes.resize(start + items.len() * size, 0);
        for (index, item) in items.iter().enumerate() {
            let at = start + index * size;
            item.abi_write(&mut self.bytes[at..at + size]);
        }
        UiSliceRef::new(offset, items.len() as u32)
    }
}

/// Reading a style value back writes what it refers to into the message that
/// will carry it, which is this arena.
impl acacia_ui_style::property::to_value::UiValueArena for UiMessageArena {
    fn push_str(&mut self, text: &str) -> UiStringRef {
        Self::push_str(self, text)
    }

    fn push_slice<T: AbiType>(&mut self, items: &[T]) -> UiSliceRef<T> {
        Self::push_slice(self, items)
    }
}

/// The text `reference` names in `arena`, or `None` when it names bytes the
/// arena does not hold or bytes that are not UTF-8.
pub fn arena_str(arena: &[u8], reference: UiStringRef) -> Option<&str> {
    if reference.is_empty() {
        return Some("");
    }
    let start = reference.offset as usize;
    let end = start.checked_add(reference.byte_len as usize)?;
    core::str::from_utf8(arena.get(start..end)?).ok()
}

/// The `count` records `reference` names in `arena`, decoded, or `None` when
/// the arena does not hold them or one of them is not a valid record.
pub fn arena_slice<T: AbiType>(arena: &[u8], reference: UiSliceRef<T>) -> Option<Vec<T>> {
    if reference.is_empty() {
        return Some(Vec::new());
    }
    let size = T::ABI_SIZE as usize;
    let start = reference.offset() as usize;
    let count = reference.count() as usize;
    let end = start.checked_add(count.checked_mul(size)?)?;
    let bytes = arena.get(start..end)?;
    let mut items = Vec::with_capacity(count);
    for index in 0..count {
        let at = index * size;
        items.push(T::abi_read(&bytes[at..at + size]).ok()?);
    }
    Some(items)
}
