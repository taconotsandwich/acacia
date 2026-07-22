use super::PersistenceError;

pub(crate) fn invalid(message: impl Into<String>) -> PersistenceError {
    PersistenceError::InvalidData(message.into())
}

pub(crate) fn checked_u16_len(len: usize, label: &str) -> Result<u16, PersistenceError> {
    u16::try_from(len).map_err(|_| invalid(format!("{label} is too large")))
}

pub(crate) fn checked_u32_len(len: usize, label: &str) -> Result<u32, PersistenceError> {
    u32::try_from(len).map_err(|_| invalid(format!("{label} is too large")))
}

pub(crate) fn write_u16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn write_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn write_i64(output: &mut Vec<u8>, value: i64) {
    output.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn write_string(output: &mut Vec<u8>, value: &str) -> Result<(), PersistenceError> {
    write_u32(output, checked_u32_len(value.len(), "string")?);
    output.extend_from_slice(value.as_bytes());
    Ok(())
}

pub(crate) struct Reader<'a> {
    input: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(input: &'a [u8]) -> Self {
        Self { input, offset: 0 }
    }

    pub(crate) fn read_u8(&mut self) -> Result<u8, PersistenceError> {
        Ok(self.read_bytes(1)?[0])
    }

    pub(crate) fn read_u16(&mut self) -> Result<u16, PersistenceError> {
        Ok(u16::from_le_bytes(
            self.read_bytes(2)?.try_into().expect("two-byte slice"),
        ))
    }

    pub(crate) fn read_u32(&mut self) -> Result<u32, PersistenceError> {
        Ok(u32::from_le_bytes(
            self.read_bytes(4)?.try_into().expect("four-byte slice"),
        ))
    }

    pub(crate) fn read_i64(&mut self) -> Result<i64, PersistenceError> {
        Ok(i64::from_le_bytes(
            self.read_bytes(8)?.try_into().expect("eight-byte slice"),
        ))
    }

    pub(crate) fn read_string(&mut self) -> Result<String, PersistenceError> {
        let len = self.read_u32()? as usize;
        let bytes = self.read_bytes(len)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|error| invalid(format!("persistence string is not UTF-8: {error}")))
    }

    pub(crate) fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], PersistenceError> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or_else(|| invalid("persistence buffer offset overflow"))?;
        if end > self.input.len() {
            return Err(invalid("persistence buffer ended unexpectedly"));
        }
        let bytes = &self.input[self.offset..end];
        self.offset = end;
        Ok(bytes)
    }

    pub(crate) fn expect_magic(&mut self, expected: &[u8; 4]) -> Result<(), PersistenceError> {
        if self.read_bytes(expected.len())? == expected {
            Ok(())
        } else {
            Err(invalid("persistence document has invalid magic"))
        }
    }

    pub(crate) fn expect_end(&self) -> Result<(), PersistenceError> {
        if self.offset == self.input.len() {
            Ok(())
        } else {
            Err(invalid("persistence document has trailing bytes"))
        }
    }
}
