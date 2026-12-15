//! Bounds-checked reading of one wire message.
//!
//! Every reference is resolved against the message's declared arena range
//! before any bytes are decoded, so a malformed message is rejected instead of
//! being exposed to a caller.

use crate::abi::{AbiDecodeError, AbiType};
use crate::arena::{UISliceRef, UIStringRef};

use super::{UI_ABI_MAX_LIST_COUNT, UIAbiMessageHeader};

/// One validated wire message, borrowed for the length of a call.
#[derive(Clone, Copy, Debug)]
pub struct UIMessage<'a> {
    bytes: &'a [u8],
    header: UIAbiMessageHeader,
}

impl<'a> UIMessage<'a> {
    /// Validate a message envelope and borrow it.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, AbiDecodeError> {
        if bytes.len() < UIAbiMessageHeader::BYTE_LEN as usize {
            return Err(AbiDecodeError::MalformedHeader {
                reason: "message is shorter than its header",
            });
        }
        let header = UIAbiMessageHeader::abi_read(bytes)?;
        header.validate(bytes.len())?;
        Ok(Self { bytes, header })
    }

    /// The validated header.
    pub const fn header(&self) -> &UIAbiMessageHeader {
        &self.header
    }

    /// The bytes of the root record.
    pub fn root_bytes(&self) -> &'a [u8] {
        let start = self.header.root_offset as usize;
        let end = start + self.header.root_byte_len as usize;
        &self.bytes[start..end]
    }

    /// Decode the root record. The requested type must be the one the header's
    /// root kind names.
    pub fn root<T: AbiType>(&self) -> Result<T, AbiDecodeError> {
        if T::ABI_SIZE != self.header.root_byte_len {
            return Err(AbiDecodeError::MalformedHeader {
                reason: "root record type does not match the declared root kind",
            });
        }
        T::abi_read(self.root_bytes())
    }

    /// Resolve UTF-8 text in the arena.
    pub fn string(&self, reference: UIStringRef) -> Result<&'a str, AbiDecodeError> {
        let bytes = self.arena_slice("string", reference.offset, reference.byte_len, 1)?;
        core::str::from_utf8(bytes).map_err(|_| AbiDecodeError::InvalidUtf8 { what: "string" })
    }

    /// Number of elements a list reference names, rejecting anything over the
    /// ABI list limit.
    pub fn list_len<T: AbiType>(&self, reference: UISliceRef<T>) -> Result<u32, AbiDecodeError> {
        if reference.count() > UI_ABI_MAX_LIST_COUNT {
            return Err(AbiDecodeError::LimitExceeded {
                what: "list element count",
                count: u64::from(reference.count()),
                limit: UI_ABI_MAX_LIST_COUNT,
            });
        }
        Ok(reference.count())
    }

    /// Decode one element of a list.
    pub fn element<T: AbiType>(&self, reference: UISliceRef<T>, index: u32) -> Result<T, AbiDecodeError> {
        let count = self.list_len(reference)?;
        if index >= count {
            return Err(AbiDecodeError::ArenaOutOfBounds {
                what: "list element",
                offset: reference.offset(),
                len: T::ABI_SIZE,
            });
        }
        let bytes = self.list_bytes(reference)?;
        let start = index as usize * T::ABI_SIZE as usize;
        T::abi_read(&bytes[start..start + T::ABI_SIZE as usize])
    }

    /// Decode a whole list.
    pub fn list<T: AbiType>(&self, reference: UISliceRef<T>) -> Result<Vec<T>, AbiDecodeError> {
        let count = self.list_len(reference)?;
        let bytes = self.list_bytes(reference)?;
        let size = T::ABI_SIZE as usize;
        let mut values = Vec::with_capacity(count as usize);
        for index in 0..count as usize {
            values.push(T::abi_read(&bytes[index * size..index * size + size])?);
        }
        Ok(values)
    }

    fn list_bytes<T: AbiType>(&self, reference: UISliceRef<T>) -> Result<&'a [u8], AbiDecodeError> {
        let byte_len = reference.byte_len()?;
        self.arena_slice("list", reference.offset(), byte_len, T::ABI_ALIGN)
    }

    fn arena_slice(&self, what: &'static str, offset: u32, len: u32, align: u32) -> Result<&'a [u8], AbiDecodeError> {
        if len == 0 {
            if offset != 0 {
                return Err(AbiDecodeError::ArenaOutOfBounds { what, offset, len });
            }
            return Ok(&[]);
        }
        if !offset.is_multiple_of(align) {
            return Err(AbiDecodeError::Misaligned { what, offset, align });
        }
        let (arena_offset, arena_len) = self.header.arena_range();
        let end = offset
            .checked_add(len)
            .ok_or(AbiDecodeError::ArenaOutOfBounds { what, offset, len })?;
        if offset < arena_offset || end > arena_offset + arena_len {
            return Err(AbiDecodeError::ArenaOutOfBounds { what, offset, len });
        }
        Ok(&self.bytes[offset as usize..end as usize])
    }
}
