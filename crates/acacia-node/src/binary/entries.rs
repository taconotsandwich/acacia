struct Entries<'a> {
    offsets: Vec<usize>,
    data: &'a [u8],
    used: Vec<core::cell::Cell<bool>>,
}

impl<'a> Entries<'a> {
    fn parse(table: &[u8], data: &'a [u8], count: usize) -> Result<Self, NodeError> {
        let offset_count = count
            .checked_add(1)
            .ok_or_else(|| NodeError::BinaryDe("entry offset count overflows".to_string()))?;
        let expected_len = offset_count
            .checked_mul(ENTRY_SIZE)
            .ok_or_else(|| NodeError::BinaryDe("entry table size overflows".to_string()))?;
        if table.len() != expected_len {
            return Err(NodeError::BinaryDe(format!(
                "entry table has {} bytes, expected {expected_len}",
                table.len()
            )));
        }

        let mut offsets = Vec::with_capacity(offset_count);
        for bytes in table.chunks_exact(ENTRY_SIZE) {
            let offset = u32::from_le_bytes(bytes.try_into().unwrap());
            offsets.push(usize::try_from(offset).map_err(|_| {
                NodeError::BinaryDe(format!(
                    "entry data offset {offset} is not addressable on this platform"
                ))
            })?);
        }

        if offsets.first() != Some(&0) {
            return Err(NodeError::BinaryDe(
                "entry offsets must start at zero".to_string(),
            ));
        }
        if offsets.last() != Some(&data.len()) {
            return Err(NodeError::BinaryDe(format!(
                "final entry offset is {}, expected data section length {}",
                offsets.last().copied().unwrap_or(0),
                data.len()
            )));
        }
        for (index, pair) in offsets.windows(2).enumerate() {
            if pair[0] >= pair[1] {
                return Err(NodeError::BinaryDe(format!(
                    "entry offsets {index} and {} are not strictly increasing",
                    index + 1
                )));
            }
        }
        for (index, pair) in offsets.windows(2).enumerate() {
            if data[pair[1] - 1] != 0 {
                return Err(NodeError::BinaryDe(format!(
                    "entry {index} has a nonzero terminator"
                )));
            }
        }

        Ok(Self {
            offsets,
            data,
            used: (0..count).map(|_| core::cell::Cell::new(false)).collect(),
        })
    }

    fn len(&self) -> usize {
        self.used.len()
    }

    fn resolve(&self, index: u32) -> Result<&'a [u8], String> {
        let index = usize::try_from(index)
            .map_err(|_| format!("entry index {index} is not addressable on this platform"))?;
        if index >= self.len() {
            return Err(format!(
                "entry index {index} exceeds entry_count {}",
                self.len()
            ));
        }
        self.used[index].set(true);
        let start = self.offsets[index];
        let end = self.offsets[index + 1] - 1;
        Ok(&self.data[start..end])
    }

    fn resolve_string(&self, index: u32) -> Result<String, String> {
        let bytes = self.resolve(index)?;
        core::str::from_utf8(bytes)
            .map(ToString::to_string)
            .map_err(|error| format!("entry index {index} is not UTF-8: {error}"))
    }

    fn finish(&self) -> Result<(), NodeError> {
        if let Some(index) = self.used.iter().position(|used| !used.get()) {
            return Err(NodeError::BinaryDe(format!(
                "entry table contains unreferenced entry {index}"
            )));
        }
        Ok(())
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
