use crate::AsepriteError;

#[derive(Clone)]
pub(super) struct ByteReader<'a> {
    data: &'a [u8],
    position: usize,
    base: usize,
}

impl<'a> ByteReader<'a> {
    pub(super) fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            position: 0,
            base: 0,
        }
    }

    fn with_base(data: &'a [u8], base: usize) -> Self {
        Self {
            data,
            position: 0,
            base,
        }
    }

    pub(super) fn offset(&self) -> usize {
        self.base + self.position
    }

    pub(super) fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.position)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    pub(super) fn bytes(&mut self, length: usize) -> Result<&'a [u8], AsepriteError> {
        let end = self
            .position
            .checked_add(length)
            .ok_or_else(|| AsepriteError::invalid(self.offset(), "byte range overflow"))?;
        if end > self.data.len() {
            return Err(AsepriteError::Truncated {
                offset: self.offset(),
                needed: end - self.data.len(),
            });
        }
        let bytes = &self.data[self.position..end];
        self.position = end;
        Ok(bytes)
    }

    pub(super) fn subreader(&mut self, length: usize) -> Result<Self, AsepriteError> {
        let base = self.offset();
        Ok(Self::with_base(self.bytes(length)?, base))
    }

    pub(super) fn u8(&mut self) -> Result<u8, AsepriteError> {
        Ok(self.bytes(1)?[0])
    }

    pub(super) fn i8(&mut self) -> Result<i8, AsepriteError> {
        Ok(self.u8()? as i8)
    }

    pub(super) fn u16(&mut self) -> Result<u16, AsepriteError> {
        let bytes: [u8; 2] = self.bytes(2)?.try_into().expect("exact length");
        Ok(u16::from_le_bytes(bytes))
    }

    pub(super) fn i16(&mut self) -> Result<i16, AsepriteError> {
        let bytes: [u8; 2] = self.bytes(2)?.try_into().expect("exact length");
        Ok(i16::from_le_bytes(bytes))
    }

    pub(super) fn u32(&mut self) -> Result<u32, AsepriteError> {
        let bytes: [u8; 4] = self.bytes(4)?.try_into().expect("exact length");
        Ok(u32::from_le_bytes(bytes))
    }

    pub(super) fn i32(&mut self) -> Result<i32, AsepriteError> {
        let bytes: [u8; 4] = self.bytes(4)?.try_into().expect("exact length");
        Ok(i32::from_le_bytes(bytes))
    }

    pub(super) fn u64(&mut self) -> Result<u64, AsepriteError> {
        let bytes: [u8; 8] = self.bytes(8)?.try_into().expect("exact length");
        Ok(u64::from_le_bytes(bytes))
    }

    pub(super) fn i64(&mut self) -> Result<i64, AsepriteError> {
        let bytes: [u8; 8] = self.bytes(8)?.try_into().expect("exact length");
        Ok(i64::from_le_bytes(bytes))
    }

    pub(super) fn f32(&mut self) -> Result<f32, AsepriteError> {
        Ok(f32::from_bits(self.u32()?))
    }

    pub(super) fn f64(&mut self) -> Result<f64, AsepriteError> {
        Ok(f64::from_bits(self.u64()?))
    }

    pub(super) fn fixed(&mut self) -> Result<f32, AsepriteError> {
        Ok(self.i32()? as f32 / 65_536.0)
    }

    pub(super) fn string(&mut self) -> Result<String, AsepriteError> {
        let length = usize::from(self.u16()?);
        let offset = self.offset();
        let bytes = self.bytes(length)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|error| {
                AsepriteError::invalid(offset, format!("invalid UTF-8 string: {error}"))
            })
    }

    pub(super) fn uuid(&mut self) -> Result<[u8; 16], AsepriteError> {
        Ok(self.bytes(16)?.try_into().expect("exact length"))
    }

    pub(super) fn reserved_zero(&mut self, length: usize) -> Result<(), AsepriteError> {
        let offset = self.offset();
        if self.bytes(length)?.iter().any(|byte| *byte != 0) {
            return Err(AsepriteError::invalid(
                offset,
                format!("reserved {length}-byte field is not zero"),
            ));
        }
        Ok(())
    }

    pub(super) fn finish(self, label: &str) -> Result<(), AsepriteError> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(AsepriteError::invalid(
                self.offset(),
                format!("{label} has {} trailing bytes", self.remaining()),
            ))
        }
    }
}
