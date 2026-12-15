//! The wire message envelope.
//!
//! Every cross-language input or output is one contiguous byte message: a
//! fixed header, one root record, and one byte arena holding the strings and
//! lists the root refers to. Base pointer and byte length are function
//! arguments; no ABI record contains a pointer.

mod commands;
mod view;
mod writer;

pub use view::UIMessage;
pub use writer::UIMessageWriter;

use crate::abi::{AbiDecodeError, AbiType, UI_ABI_SCHEMA_VERSION, UIReserved32};
use crate::action::UIActionBatch;
use crate::command::{UIDirectResult, UIPresentationCommands};
use crate::snapshot::UIPresentationSnapshot;

/// Largest whole message, in bytes.
pub const UI_ABI_MAX_MESSAGE_BYTES: u32 = 64 * 1024 * 1024;

/// Largest message arena, in bytes.
pub const UI_ABI_MAX_ARENA_BYTES: u32 = UI_ABI_MAX_MESSAGE_BYTES;

/// Largest element count of any single list.
pub const UI_ABI_MAX_LIST_COUNT: u32 = 1024 * 1024;

/// Largest number of commands in one batch.
pub const UI_ABI_MAX_COMMAND_COUNT: u32 = 64 * 1024;

/// Largest number of actions published for one frame.
pub const UI_ABI_MAX_ACTION_COUNT: u32 = 64 * 1024;

/// Alignment every root record and message arena starts on.
pub const UI_ABI_MESSAGE_ALIGN: u32 = 8;

crate::abi_enum! {
    /// Which root record a message carries.
    pub enum UIMessageRootKind {
        /// A queued batch of presentation commands.
        PresentationCommands = 0,
        /// One frame's published presentation state.
        PresentationSnapshot = 1,
        /// One contiguous read of the retained action stream.
        ActionBatch = 2,
        /// The results of one direct call.
        DirectResult = 3,
    }
}

impl UIMessageRootKind {
    /// Declared size of the root record this kind names.
    pub const fn root_byte_len(self) -> u32 {
        match self {
            Self::PresentationCommands => <UIPresentationCommands as AbiType>::ABI_SIZE,
            Self::PresentationSnapshot => <UIPresentationSnapshot as AbiType>::ABI_SIZE,
            Self::ActionBatch => <UIActionBatch as AbiType>::ABI_SIZE,
            Self::DirectResult => <UIDirectResult as AbiType>::ABI_SIZE,
        }
    }
}

crate::abi_record! {
    /// The fixed header every wire message starts with.
    pub struct UIAbiMessageHeader {
        /// Schema the message was produced against.
        pub schema_version: u32,
        /// Which root record the message carries.
        pub root_kind: UIMessageRootKind,
        /// Total message length, including this header.
        pub total_byte_len: u32,
        /// Offset of the root record from byte zero of the message.
        pub root_offset: u32,
        /// Length of the root record.
        pub root_byte_len: u32,
        /// Offset of the arena from byte zero of the message.
        pub arena_offset: u32,
        /// Length of the arena.
        pub arena_byte_len: u32,
        /// Reserved; always zero.
        pub reserved: UIReserved32,
    }
}

impl UIAbiMessageHeader {
    /// Byte length of the header itself.
    pub const BYTE_LEN: u32 = <Self as AbiType>::ABI_SIZE;

    /// A header describing a message whose root and arena sit back to back
    /// immediately after the header.
    pub fn new(root_kind: UIMessageRootKind, arena_byte_len: u32) -> Self {
        let root_offset = Self::BYTE_LEN;
        let root_byte_len = root_kind.root_byte_len();
        let arena_offset = if arena_byte_len == 0 {
            0
        } else {
            crate::abi::abi_align_up(root_offset + root_byte_len, UI_ABI_MESSAGE_ALIGN)
        };
        Self {
            schema_version: UI_ABI_SCHEMA_VERSION,
            root_kind,
            total_byte_len: arena_offset.max(root_offset + root_byte_len) + arena_byte_len,
            root_offset,
            root_byte_len,
            arena_offset,
            arena_byte_len,
            reserved: UIReserved32::ZERO,
        }
    }

    /// Range the arena occupies, as `(offset, len)`. An empty arena is
    /// canonically `(0, 0)`.
    pub const fn arena_range(&self) -> (u32, u32) {
        (self.arena_offset, self.arena_byte_len)
    }

    /// Check the header against the externally supplied message length.
    pub fn validate(&self, message_byte_len: usize) -> Result<(), AbiDecodeError> {
        if self.schema_version != UI_ABI_SCHEMA_VERSION {
            return Err(AbiDecodeError::UnsupportedVersion {
                actual: self.schema_version,
            });
        }
        if message_byte_len < Self::BYTE_LEN as usize {
            return Err(AbiDecodeError::MalformedHeader {
                reason: "message is shorter than its header",
            });
        }
        if message_byte_len > UI_ABI_MAX_MESSAGE_BYTES as usize {
            return Err(AbiDecodeError::LimitExceeded {
                what: "message byte length",
                count: message_byte_len as u64,
                limit: UI_ABI_MAX_MESSAGE_BYTES,
            });
        }
        if u64::from(self.total_byte_len) != message_byte_len as u64 {
            return Err(AbiDecodeError::MalformedHeader {
                reason: "total_byte_len does not match the supplied byte length",
            });
        }
        if self.root_byte_len != self.root_kind.root_byte_len() {
            return Err(AbiDecodeError::MalformedHeader {
                reason: "root_byte_len is not the declared size of the root record",
            });
        }
        if self.arena_byte_len > UI_ABI_MAX_ARENA_BYTES {
            return Err(AbiDecodeError::LimitExceeded {
                what: "arena byte length",
                count: u64::from(self.arena_byte_len),
                limit: UI_ABI_MAX_ARENA_BYTES,
            });
        }
        if self.arena_byte_len == 0 && self.arena_offset != 0 {
            return Err(AbiDecodeError::MalformedHeader {
                reason: "an empty arena must have a zero offset",
            });
        }

        let root_end = check_range("root", self.root_offset, self.root_byte_len, self)?;
        if self.arena_byte_len == 0 {
            return Ok(());
        }
        let arena_end = check_range("arena", self.arena_offset, self.arena_byte_len, self)?;
        if self.root_offset < arena_end && self.arena_offset < root_end {
            return Err(AbiDecodeError::MalformedHeader {
                reason: "root and arena ranges overlap",
            });
        }
        Ok(())
    }
}

/// Check one range against the header, returning its exclusive end.
fn check_range(what: &'static str, offset: u32, len: u32, header: &UIAbiMessageHeader) -> Result<u32, AbiDecodeError> {
    if offset < UIAbiMessageHeader::BYTE_LEN {
        return Err(AbiDecodeError::ArenaOutOfBounds { what, offset, len });
    }
    if !offset.is_multiple_of(UI_ABI_MESSAGE_ALIGN) {
        return Err(AbiDecodeError::Misaligned {
            what,
            offset,
            align: UI_ABI_MESSAGE_ALIGN,
        });
    }
    let end = offset
        .checked_add(len)
        .ok_or(AbiDecodeError::ArenaOutOfBounds { what, offset, len })?;
    if end > header.total_byte_len {
        return Err(AbiDecodeError::ArenaOutOfBounds { what, offset, len });
    }
    Ok(end)
}

#[cfg(test)]
#[path = "tests/message/mod.rs"]
mod tests;
