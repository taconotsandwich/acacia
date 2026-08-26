struct Entries<'a> {
    offsets: Vec<usize>,
    data: &'a [u8],
    count: usize,
    /// Canonicality bookkeeping: an entry no node references means the writer
    /// emitted dead bytes. Only a buggy writer can produce one and it is
    /// harmless to read, so a player build does not carry the bitmap.
    #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
    used: Vec<core::cell::Cell<bool>>,
}

impl<'a> Entries<'a> {
    fn parse(table: &[u8], data: &'a [u8], count: usize) -> Result<Self, ReadFault<'a>> {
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
        for bytes in table.chunks_exact(ENTRY_SIZE) {
            let offset = u32::from_le_bytes(bytes.try_into().unwrap());
            offsets.push(
                usize::try_from(offset)
                    .map_err(|_| ReadFault::EntryDataOffsetNotAddressable { offset })?,
            );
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
        for (index, pair) in offsets.windows(2).enumerate() {
            let (start, end) = (pair[0], pair[1]);
            if start >= end {
                return Err(ReadFault::EntryOffsetsNotIncreasing {
                    first: index,
                    second: index + 1,
                });
            }
            // `end` is not yet known to land inside `data`. Only the pairs
            // walked so far are known to increase, so a later pair can still
            // decrease and leave this one out of range; index through `get` so
            // a malformed table cannot panic here. Walking both checks
            // together is what makes this reachable — the two-pass form
            // established full monotonicity before indexing at all.
            if data.get(end - 1) != Some(&0) {
                return Err(ReadFault::EntryNonzeroTerminator { index });
            }
        }

        Ok(Self {
            offsets,
            data,
            count,
            #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
            used: (0..count).map(|_| core::cell::Cell::new(false)).collect(),
        })
    }

    fn len(&self) -> usize {
        self.count
    }

    fn resolve(&self, index: u32) -> Result<&'a [u8], acacia_binary::BinaryError> {
        let count = self.len();
        let Some(addressable) = usize::try_from(index)
            .ok()
            .filter(|addressable| *addressable < count)
        else {
            return Err(acacia_binary::BinaryError::Deserialize(format!(
                "entry index {index} exceeds entry_count {count}"
            )));
        };
        #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
        self.used[addressable].set(true);
        let start = self.offsets[addressable];
        let end = self.offsets[addressable + 1] - 1;
        Ok(&self.data[start..end])
    }

    #[cfg(any(debug_assertions, feature = "authoring", all(test, feature = "std")))]
    fn finish(&self) -> Result<(), ReadFault<'a>> {
        if let Some(index) = self.used.iter().position(|used| !used.get()) {
            return Err(ReadFault::UnreferencedEntry { index });
        }
        Ok(())
    }

    #[cfg(not(any(debug_assertions, feature = "authoring", all(test, feature = "std"))))]
    fn finish(&self) -> Result<(), ReadFault<'a>> {
        Ok(())
    }
}

impl acacia_binary::binary_value::EntryResolver for Entries<'_> {
    fn resolve(&self, index: u32) -> Result<&[u8], acacia_binary::BinaryError> {
        Entries::resolve(self, index)
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
struct EntryBuilder {
    offsets: Vec<u32>,
    data: Vec<u8>,
    indices: std::collections::HashMap<Vec<u8>, u32>,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl EntryBuilder {
    fn new() -> Self {
        Self {
            offsets: Vec::new(),
            data: Vec::new(),
            indices: std::collections::HashMap::new(),
        }
    }

    fn add(&mut self, value: &str) -> Result<u32, NodeError> {
        self.add_bytes(value.as_bytes())
    }

    fn add_bytes(&mut self, bytes: &[u8]) -> Result<u32, NodeError> {
        if let Some(index) = self.indices.get(bytes) {
            return Ok(*index);
        }

        let next_count = self
            .offsets
            .len()
            .checked_add(1)
            .ok_or_else(|| NodeError::BinarySer("entry count overflows".to_string()))?;
        if next_count >= 1usize << 31 {
            return Err(NodeError::BinarySer(
                "entry_count must be less than 2^31".to_string(),
            ));
        }

        let terminated_len = bytes
            .len()
            .checked_add(1)
            .ok_or_else(|| NodeError::BinarySer("entry payload length overflows".to_string()))?;
        let new_data_len = self
            .data
            .len()
            .checked_add(terminated_len)
            .ok_or_else(|| NodeError::BinarySer("entry data length overflows".to_string()))?;
        u32::try_from(new_data_len).map_err(|_| {
            NodeError::BinarySer("entry data section exceeds 4 GiB".to_string())
        })?;

        let index = u32::try_from(self.offsets.len())
            .map_err(|_| NodeError::BinarySer("entry index exceeds u32".to_string()))?;
        let offset = u32::try_from(self.data.len()).map_err(|_| {
            NodeError::BinarySer("entry data offset exceeds 4 GiB".to_string())
        })?;
        self.offsets.push(offset);
        self.data.extend_from_slice(bytes);
        self.data.push(0);
        self.indices.insert(bytes.to_vec(), index);
        Ok(index)
    }

    fn count(&self) -> Result<u32, NodeError> {
        u32::try_from(self.offsets.len())
            .map_err(|_| NodeError::BinarySer("entry count exceeds u32::MAX".to_string()))
    }

    fn write_offsets(&self, output: &mut Vec<u8>) -> Result<(), NodeError> {
        for offset in &self.offsets {
            output.extend_from_slice(&offset.to_le_bytes());
        }
        let sentinel = u32::try_from(self.data.len()).map_err(|_| {
            NodeError::BinarySer("entry data section exceeds 4 GiB".to_string())
        })?;
        output.extend_from_slice(&sentinel.to_le_bytes());
        Ok(())
    }

    fn data(&self) -> &[u8] {
        &self.data
    }
}
