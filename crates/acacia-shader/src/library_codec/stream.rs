//! Byte-level primitives the baked shader library container is written with.
//! Every read is bounds-checked so a corrupt or truncated file fails cleanly.

use super::ShaderLibraryCodecError;

#[cfg(any(feature = "authoring", test))]
#[derive(Default)]
pub(super) struct Writer {
    pub(super) output: Vec<u8>,
}

#[cfg(any(feature = "authoring", test))]
impl Writer {
    pub(super) fn bytes(&mut self, value: &[u8]) {
        self.output.extend_from_slice(value);
    }

    pub(super) fn u8(&mut self, value: u8) {
        self.output.push(value);
    }

    pub(super) fn u16(&mut self, value: u16) {
        self.bytes(&value.to_le_bytes());
    }

    pub(super) fn u32(&mut self, value: u32) {
        self.bytes(&value.to_le_bytes());
    }

    pub(super) fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    pub(super) fn count(
        &mut self,
        value: usize,
        field: &str,
    ) -> Result<(), ShaderLibraryCodecError> {
        self.u32(u32::try_from(value).map_err(|_| {
            ShaderLibraryCodecError::new(format!("{field} exceeds the format limit"))
        })?);
        Ok(())
    }

    pub(super) fn sized_bytes(
        &mut self,
        value: &[u8],
        field: &str,
    ) -> Result<(), ShaderLibraryCodecError> {
        self.u64(u64::try_from(value.len()).map_err(|_| {
            ShaderLibraryCodecError::new(format!("{field} exceeds the format limit"))
        })?);
        self.bytes(value);
        Ok(())
    }

    pub(super) fn string(
        &mut self,
        value: &str,
        field: &str,
    ) -> Result<(), ShaderLibraryCodecError> {
        self.count(value.len(), field)?;
        self.bytes(value.as_bytes());
        Ok(())
    }

    pub(super) fn optional_string(
        &mut self,
        value: Option<&str>,
        field: &str,
    ) -> Result<(), ShaderLibraryCodecError> {
        match value {
            Some(value) => {
                self.u8(1);
                self.string(value, field)
            }
            None => {
                self.u8(0);
                Ok(())
            }
        }
    }
}

pub(super) struct Reader<'a> {
    remaining: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { remaining: bytes }
    }

    fn take(&mut self, length: usize, field: &str) -> Result<&'a [u8], ShaderLibraryCodecError> {
        if length > self.remaining.len() {
            return Err(ShaderLibraryCodecError::new(format!("truncated {field}")));
        }
        let (value, remaining) = self.remaining.split_at(length);
        self.remaining = remaining;
        Ok(value)
    }

    pub(super) fn array<const N: usize>(
        &mut self,
        field: &str,
    ) -> Result<[u8; N], ShaderLibraryCodecError> {
        self.take(N, field)?
            .try_into()
            .map_err(|_| ShaderLibraryCodecError::new(format!("truncated {field}")))
    }

    pub(super) fn u8(&mut self, field: &str) -> Result<u8, ShaderLibraryCodecError> {
        Ok(self.array::<1>(field)?[0])
    }

    pub(super) fn u16(&mut self, field: &str) -> Result<u16, ShaderLibraryCodecError> {
        Ok(u16::from_le_bytes(self.array(field)?))
    }

    pub(super) fn u32(&mut self, field: &str) -> Result<u32, ShaderLibraryCodecError> {
        Ok(u32::from_le_bytes(self.array(field)?))
    }

    pub(super) fn u64(&mut self, field: &str) -> Result<u64, ShaderLibraryCodecError> {
        Ok(u64::from_le_bytes(self.array(field)?))
    }

    pub(super) fn count(
        &mut self,
        field: &str,
        minimum_size: usize,
    ) -> Result<usize, ShaderLibraryCodecError> {
        let count = self.u32(field)? as usize;
        if minimum_size > 0 && count > self.remaining.len() / minimum_size {
            return Err(ShaderLibraryCodecError::new(format!(
                "{field} exceeds remaining input"
            )));
        }
        Ok(count)
    }

    pub(super) fn sized_bytes(&mut self, field: &str) -> Result<&'a [u8], ShaderLibraryCodecError> {
        let length = usize::try_from(self.u64(field)?)
            .map_err(|_| ShaderLibraryCodecError::new(format!("{field} is too large")))?;
        self.take(length, field)
    }

    pub(super) fn string(&mut self, field: &str) -> Result<String, ShaderLibraryCodecError> {
        let length = self.u32(field)? as usize;
        let bytes = self.take(length, field)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| ShaderLibraryCodecError::new(format!("{field} is not UTF-8")))
    }

    pub(super) fn optional_string(
        &mut self,
        field: &str,
    ) -> Result<Option<String>, ShaderLibraryCodecError> {
        match self.u8(field)? {
            0 => Ok(None),
            1 => self.string(field).map(Some),
            value => Err(ShaderLibraryCodecError::new(format!(
                "{field} has invalid presence tag {value}"
            ))),
        }
    }

    pub(super) fn zero(
        &mut self,
        length: usize,
        field: &str,
    ) -> Result<(), ShaderLibraryCodecError> {
        if self.take(length, field)?.iter().any(|byte| *byte != 0) {
            return Err(ShaderLibraryCodecError::new(format!("{field} is not zero")));
        }
        Ok(())
    }

    pub(super) fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.remaining)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.remaining.is_empty()
    }
}
