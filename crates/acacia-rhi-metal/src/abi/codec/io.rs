use super::super::MetalAbiError;

#[cfg(any(feature = "authoring", test))]
#[derive(Default)]
pub(super) struct Writer {
    output: Vec<u8>,
}

#[cfg(any(feature = "authoring", test))]
impl Writer {
    pub(super) fn finish(self) -> Vec<u8> {
        self.output
    }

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

    pub(super) fn count(&mut self, value: usize, field: &str) -> Result<(), MetalAbiError> {
        let value = u32::try_from(value)
            .map_err(|_| MetalAbiError::new(format!("Metal ABI {field} exceeds u32")))?;
        self.u32(value);
        Ok(())
    }

    pub(super) fn string(&mut self, value: &str, field: &str) -> Result<(), MetalAbiError> {
        let length = u16::try_from(value.len())
            .map_err(|_| MetalAbiError::new(format!("Metal ABI {field} exceeds u16")))?;
        self.u16(length);
        self.bytes(value.as_bytes());
        Ok(())
    }
}

pub(super) struct Reader<'a> {
    remaining: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self { remaining: bytes }
    }

    pub(super) const fn is_empty(&self) -> bool {
        self.remaining.is_empty()
    }

    fn take(&mut self, count: usize, field: &str) -> Result<&'a [u8], MetalAbiError> {
        if count > self.remaining.len() {
            return Err(MetalAbiError::new(format!("truncated Metal ABI {field}")));
        }
        let (value, rest) = self.remaining.split_at(count);
        self.remaining = rest;
        Ok(value)
    }

    pub(super) fn array<const N: usize>(&mut self, field: &str) -> Result<[u8; N], MetalAbiError> {
        self.take(N, field)?
            .try_into()
            .map_err(|_| MetalAbiError::new(format!("invalid Metal ABI {field}")))
    }

    pub(super) fn u8(&mut self, field: &str) -> Result<u8, MetalAbiError> {
        Ok(self.take(1, field)?[0])
    }

    pub(super) fn u16(&mut self, field: &str) -> Result<u16, MetalAbiError> {
        Ok(u16::from_le_bytes(self.array(field)?))
    }

    pub(super) fn u32(&mut self, field: &str) -> Result<u32, MetalAbiError> {
        Ok(u32::from_le_bytes(self.array(field)?))
    }

    pub(super) fn u64(&mut self, field: &str) -> Result<u64, MetalAbiError> {
        Ok(u64::from_le_bytes(self.array(field)?))
    }

    pub(super) fn count(&mut self, field: &str) -> Result<usize, MetalAbiError> {
        usize::try_from(self.u32(field)?)
            .map_err(|_| MetalAbiError::new(format!("Metal ABI {field} exceeds usize")))
    }

    pub(super) fn zero_u16(&mut self, field: &str) -> Result<(), MetalAbiError> {
        if self.u16(field)? == 0 {
            Ok(())
        } else {
            Err(MetalAbiError::new(format!("nonzero Metal ABI {field}")))
        }
    }

    pub(super) fn zero(&mut self, count: usize, field: &str) -> Result<(), MetalAbiError> {
        if self.take(count, field)?.iter().all(|byte| *byte == 0) {
            Ok(())
        } else {
            Err(MetalAbiError::new(format!("nonzero Metal ABI {field}")))
        }
    }

    pub(super) fn string(&mut self, field: &str) -> Result<String, MetalAbiError> {
        let length = usize::from(self.u16(field)?);
        let value = self.take(length, field)?;
        String::from_utf8(value.to_vec())
            .map_err(|_| MetalAbiError::new(format!("Metal ABI {field} is not UTF-8")))
    }

    pub(super) fn bounded_capacity(
        &self,
        count: usize,
        minimum_bytes: usize,
    ) -> Result<usize, MetalAbiError> {
        if count > self.remaining.len() / minimum_bytes {
            Err(MetalAbiError::new(
                "Metal ABI collection count exceeds remaining bytes",
            ))
        } else {
            Ok(count)
        }
    }
}
