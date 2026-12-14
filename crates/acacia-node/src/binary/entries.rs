use alloc::format;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec::Vec;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use crate::error::NodeError;

use super::layout::ENTRY_SIZE;
use super::read_fault::{ReadContext, ReadContextIssue, ReadFault};

pub(super) struct Entries<'a> {
    offsets: Vec<usize>,
    data: &'a [u8],
    count: usize,
    /// Canonicality bookkeeping: an entry no node references means the writer
    /// emitted dead bytes. Only a buggy writer can produce one and it is
    /// harmless to read, so a player build does not carry the bitmap.
    #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
    used: Vec<core::cell::Cell<bool>>,
    /// One shared string per entry, built on first resolve. The table already
    /// holds one entry per distinct payload, so this is one allocation per
    /// distinct string in the file rather than one per reference to it.
    strings: Vec<core::cell::OnceCell<Arc<str>>>,
}

impl<'a> Entries<'a> {
    pub(super) fn parse(table: &[u8], data: &'a [u8], count: usize) -> Result<Self, ReadFault<'a>> {
        let offset_count = count
            .checked_add(1)
            .ok_or(ReadFault::Static("entry offset count overflows"))?;
        let expected_len = offset_count
            .checked_mul(ENTRY_SIZE)
            .ok_or(ReadFault::Static("entry table size overflows"))?;
        if table.len() != expected_len {
            return Err(ReadFault::EntryTableLengthMismatch {
                actual: table.len(),
                expected: expected_len,
            });
        }

        let mut offsets = Vec::with_capacity(offset_count);
        for bytes in table.as_chunks::<ENTRY_SIZE>().0 {
            let offset = u32::from_le_bytes(*bytes);
            offsets.push(usize::try_from(offset).map_err(|_| ReadFault::EntryDataOffsetNotAddressable { offset })?);
        }

        if offsets.first() != Some(&0) {
            return Err(ReadFault::Static("entry offsets must start at zero"));
        }
        if offsets.last() != Some(&data.len()) {
            return Err(ReadFault::FinalEntryOffsetMismatch {
                actual: offsets.last().copied().unwrap_or(0),
                expected: data.len(),
            });
        }
        // Non-decreasing rather than increasing: an empty payload is a real
        // entry, and the writer deduplicates, so at most one pair can be equal.
        // Together with a zero first offset and a final offset equal to the
        // data length this bounds every offset by `data.len()`, which is what
        // keeps `resolve` from slicing out of range.
        for (index, pair) in offsets.windows(2).enumerate() {
            if pair[0] > pair[1] {
                return Err(ReadFault::EntryOffsetsDecrease {
                    first: index,
                    second: index + 1,
                });
            }
        }

        Ok(Self {
            offsets,
            data,
            count,
            #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
            used: (0..count).map(|_| core::cell::Cell::new(false)).collect(),
            strings: (0..count).map(|_| core::cell::OnceCell::new()).collect(),
        })
    }

    fn len(&self) -> usize {
        self.count
    }

    /// Validates an entry index and records the reference. Splitting this out
    /// of `resolve` lets the shared-string path reuse the bookkeeping while
    /// answering from its cache instead of the byte slice.
    fn slot(&self, index: u32) -> Result<usize, acacia_binary::BinaryError> {
        let count = self.len();
        let Some(addressable) = usize::try_from(index).ok().filter(|addressable| *addressable < count) else {
            return Err(acacia_binary::BinaryError::Deserialize(format!(
                "entry index {index} exceeds entry_count {count}"
            )));
        };
        #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
        self.used[addressable].set(true);
        Ok(addressable)
    }

    fn bytes(&self, addressable: usize) -> &'a [u8] {
        let start = self.offsets[addressable];
        let end = self.offsets[addressable + 1];
        &self.data[start..end]
    }

    pub(super) fn resolve(&self, index: u32) -> Result<&'a [u8], acacia_binary::BinaryError> {
        self.slot(index).map(|addressable| self.bytes(addressable))
    }

    /// Resolves an entry as a string every reference to it can share. The file
    /// interns its payloads; without this the loader deep-copied a string once
    /// per reference, so a name appearing on twenty nodes cost twenty
    /// allocations.
    pub(super) fn resolve_shared(&self, index: u32, context: ReadContext<'a>) -> Result<Arc<str>, ReadFault<'a>> {
        let addressable = self.slot(index).map_err(|error| ReadFault::Context {
            context,
            issue: ReadContextIssue::Binary(error),
        })?;
        if let Some(shared) = self.strings[addressable].get() {
            return Ok(shared.clone());
        }
        let text = core::str::from_utf8(self.bytes(addressable)).map_err(|error| ReadFault::Context {
            context,
            issue: ReadContextIssue::EntryUtf8 { index, error },
        })?;
        let shared = Arc::<str>::from(text);
        let _ = self.strings[addressable].set(Arc::clone(&shared));
        Ok(shared)
    }

    #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
    pub(super) fn finish(&self) -> Result<(), ReadFault<'a>> {
        if let Some(index) = self.used.iter().position(|used| !used.get()) {
            return Err(ReadFault::UnreferencedEntry { index });
        }
        Ok(())
    }

    #[cfg(not(any(debug_assertions, feature = "authoring", all(test, feature = "std"))))]
    pub(super) fn finish(&self) -> Result<(), ReadFault<'a>> {
        Ok(())
    }
}

impl acacia_binary::binary_value::EntryResolver for Entries<'_> {
    fn resolve(&self, index: u32) -> Result<&[u8], acacia_binary::BinaryError> {
        Entries::resolve(self, index)
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) struct EntryBuilder {
    offsets: Vec<u32>,
    data: Vec<u8>,
    indices: std::collections::HashMap<Vec<u8>, u32>,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl EntryBuilder {
    pub(super) fn new() -> Self {
        Self {
            offsets: Vec::new(),
            data: Vec::new(),
            indices: std::collections::HashMap::new(),
        }
    }

    pub(super) fn add(&mut self, value: &str) -> Result<u32, NodeError> {
        self.add_bytes(value.as_bytes())
    }

    pub(super) fn add_bytes(&mut self, bytes: &[u8]) -> Result<u32, NodeError> {
        if let Some(index) = self.indices.get(bytes) {
            return Ok(*index);
        }

        let next_count = self
            .offsets
            .len()
            .checked_add(1)
            .ok_or_else(|| NodeError::BinarySer("entry count overflows".to_string()))?;
        if next_count >= 1usize << 31 {
            return Err(NodeError::BinarySer("entry_count must be less than 2^31".to_string()));
        }

        let new_data_len = self
            .data
            .len()
            .checked_add(bytes.len())
            .ok_or_else(|| NodeError::BinarySer("entry data length overflows".to_string()))?;
        u32::try_from(new_data_len)
            .map_err(|_| NodeError::BinarySer("entry data section exceeds 4 GiB".to_string()))?;

        let index = u32::try_from(self.offsets.len())
            .map_err(|_| NodeError::BinarySer("entry index exceeds u32".to_string()))?;
        let offset = u32::try_from(self.data.len())
            .map_err(|_| NodeError::BinarySer("entry data offset exceeds 4 GiB".to_string()))?;
        self.offsets.push(offset);
        self.data.extend_from_slice(bytes);
        self.indices.insert(bytes.to_vec(), index);
        Ok(index)
    }

    pub(super) fn count(&self) -> Result<u32, NodeError> {
        u32::try_from(self.offsets.len()).map_err(|_| NodeError::BinarySer("entry count exceeds u32::MAX".to_string()))
    }

    pub(super) fn write_offsets(&self, output: &mut Vec<u8>) -> Result<(), NodeError> {
        for offset in &self.offsets {
            output.extend_from_slice(&offset.to_le_bytes());
        }
        let sentinel = u32::try_from(self.data.len())
            .map_err(|_| NodeError::BinarySer("entry data section exceeds 4 GiB".to_string()))?;
        output.extend_from_slice(&sentinel.to_le_bytes());
        Ok(())
    }

    pub(super) fn data(&self) -> &[u8] {
        &self.data
    }
}
