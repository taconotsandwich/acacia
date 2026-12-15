//! Assembling one wire message.
//!
//! A message is laid out back to front: the arena is filled first, because the
//! root record refers to it, and the header is written last, when the arena's
//! length is known. Arena references are message-relative, and the arena's own
//! offset is fixed by the root kind alone, so a reference handed out while the
//! arena is still growing is already final.

use crate::abi::{AbiDecodeError, AbiType, abi_align_up};
use crate::arena::{UiSliceRef, UiStringRef};

use super::{
    UI_ABI_MAX_ARENA_BYTES, UI_ABI_MAX_LIST_COUNT, UI_ABI_MAX_MESSAGE_BYTES, UI_ABI_MESSAGE_ALIGN, UiAbiMessageHeader,
    UiMessageRootKind,
};

/// Builds one contiguous wire message.
///
/// Strings and lists are pushed first and answer with the reference the root
/// record stores; [`finish`](Self::finish) then writes the header, the root,
/// and the arena into one buffer.
#[derive(Clone, Debug)]
pub struct UiMessageWriter {
    root_kind: UiMessageRootKind,
    arena_offset: u32,
    arena: Vec<u8>,
}

impl UiMessageWriter {
    /// A writer for a message carrying `root_kind`.
    pub fn new(root_kind: UiMessageRootKind) -> Self {
        let arena_offset = abi_align_up(
            UiAbiMessageHeader::BYTE_LEN + root_kind.root_byte_len(),
            UI_ABI_MESSAGE_ALIGN,
        );
        Self {
            root_kind,
            arena_offset,
            arena: Vec::new(),
        }
    }

    /// Copy UTF-8 text into the arena.
    ///
    /// The empty string is the canonical empty reference and consumes no
    /// arena bytes.
    pub fn push_str(&mut self, text: &str) -> Result<UiStringRef, AbiDecodeError> {
        if text.is_empty() {
            return Ok(UiStringRef::EMPTY);
        }
        let offset = self.reserve(text.len(), 1)?;
        self.arena.extend_from_slice(text.as_bytes());
        Ok(UiStringRef {
            offset,
            byte_len: text.len() as u32,
        })
    }

    /// Copy a list of records into the arena.
    ///
    /// The empty list is the canonical empty reference and consumes no arena
    /// bytes.
    pub fn push_list<T: AbiType>(&mut self, items: &[T]) -> Result<UiSliceRef<T>, AbiDecodeError> {
        if items.is_empty() {
            return Ok(UiSliceRef::EMPTY);
        }
        if items.len() as u64 > u64::from(UI_ABI_MAX_LIST_COUNT) {
            return Err(AbiDecodeError::LimitExceeded {
                what: "list element count",
                count: items.len() as u64,
                limit: UI_ABI_MAX_LIST_COUNT,
            });
        }
        let size = T::ABI_SIZE as usize;
        let offset = self.reserve(items.len() * size, T::ABI_ALIGN)?;
        for item in items {
            let start = self.arena.len();
            self.arena.resize(start + size, 0);
            item.abi_write(&mut self.arena[start..start + size]);
        }
        Ok(UiSliceRef::new(offset, items.len() as u32))
    }

    /// Write the message. `root` must be the record the writer's root kind
    /// names.
    pub fn finish<T: AbiType>(self, root: &T) -> Result<Vec<u8>, AbiDecodeError> {
        if T::ABI_SIZE != self.root_kind.root_byte_len() {
            return Err(AbiDecodeError::MalformedHeader {
                reason: "root record type does not match the declared root kind",
            });
        }
        let header = UiAbiMessageHeader::new(self.root_kind, self.arena.len() as u32);
        if !self.arena.is_empty() && header.arena_offset != self.arena_offset {
            return Err(AbiDecodeError::MalformedHeader {
                reason: "arena moved after its references were issued",
            });
        }
        let mut bytes = vec![0u8; header.total_byte_len as usize];
        header.abi_write(&mut bytes);
        let root_start = header.root_offset as usize;
        root.abi_write(&mut bytes[root_start..root_start + header.root_byte_len as usize]);
        let arena_start = header.arena_offset as usize;
        bytes[arena_start..arena_start + self.arena.len()].copy_from_slice(&self.arena);
        header.validate(bytes.len())?;
        Ok(bytes)
    }

    /// Grow the arena to `align` and answer the message-relative offset the
    /// next `len` bytes will occupy.
    fn reserve(&mut self, len: usize, align: u32) -> Result<u32, AbiDecodeError> {
        let padded = abi_align_up(self.arena_offset + self.arena.len() as u32, align.max(1)) - self.arena_offset;
        self.arena.resize(padded as usize, 0);
        let end = self.arena.len() as u64 + len as u64;
        let total = u64::from(self.arena_offset) + end;
        if end > u64::from(UI_ABI_MAX_ARENA_BYTES) {
            return Err(AbiDecodeError::LimitExceeded {
                what: "arena byte length",
                count: end,
                limit: UI_ABI_MAX_ARENA_BYTES,
            });
        }
        if total > u64::from(UI_ABI_MAX_MESSAGE_BYTES) {
            return Err(AbiDecodeError::LimitExceeded {
                what: "message byte length",
                count: total,
                limit: UI_ABI_MAX_MESSAGE_BYTES,
            });
        }
        Ok(self.arena_offset + self.arena.len() as u32)
    }
}
