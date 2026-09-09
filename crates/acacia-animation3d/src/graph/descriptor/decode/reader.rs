use super::AnimationGraphDecodeError;
use acacia_core::AssetId;
use uuid::Uuid;

pub(super) struct GraphReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> GraphReader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    pub(super) fn read_exact<const N: usize>(
        &mut self,
    ) -> Result<[u8; N], AnimationGraphDecodeError> {
        let end = self
            .offset
            .checked_add(N)
            .ok_or(AnimationGraphDecodeError::UnexpectedEof)?;
        if end > self.bytes.len() {
            return Err(AnimationGraphDecodeError::UnexpectedEof);
        }
        let mut out = [0u8; N];
        out.copy_from_slice(&self.bytes[self.offset..end]);
        self.offset = end;
        Ok(out)
    }

    pub(super) fn read_u8(&mut self) -> Result<u8, AnimationGraphDecodeError> {
        Ok(self.read_exact::<1>()?[0])
    }

    pub(super) fn read_bool(&mut self) -> Result<bool, AnimationGraphDecodeError> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            value => Err(AnimationGraphDecodeError::InvalidBool(value)),
        }
    }

    pub(super) fn read_u16(&mut self) -> Result<u16, AnimationGraphDecodeError> {
        Ok(u16::from_le_bytes(self.read_exact::<2>()?))
    }

    pub(super) fn read_i16(&mut self) -> Result<i16, AnimationGraphDecodeError> {
        Ok(i16::from_le_bytes(self.read_exact::<2>()?))
    }

    pub(super) fn read_u32(&mut self) -> Result<u32, AnimationGraphDecodeError> {
        Ok(u32::from_le_bytes(self.read_exact::<4>()?))
    }

    pub(super) fn read_i32(&mut self) -> Result<i32, AnimationGraphDecodeError> {
        Ok(i32::from_le_bytes(self.read_exact::<4>()?))
    }

    pub(super) fn read_f32(&mut self) -> Result<f32, AnimationGraphDecodeError> {
        Ok(f32::from_le_bytes(self.read_exact::<4>()?))
    }

    pub(super) fn read_string(&mut self) -> Result<String, AnimationGraphDecodeError> {
        let len = self.read_u32()? as usize;
        let end = self
            .offset
            .checked_add(len)
            .ok_or(AnimationGraphDecodeError::UnexpectedEof)?;
        if end > self.bytes.len() {
            return Err(AnimationGraphDecodeError::UnexpectedEof);
        }
        let text = std::str::from_utf8(&self.bytes[self.offset..end])
            .map_err(|_| AnimationGraphDecodeError::InvalidUtf8)?
            .to_string();
        self.offset = end;
        Ok(text)
    }

    pub(super) fn read_asset_id(&mut self) -> Result<AssetId, AnimationGraphDecodeError> {
        Ok(AssetId::from_uuid(Uuid::from_bytes(
            self.read_exact::<16>()?,
        )))
    }

    pub(super) fn finish(&self) -> Result<(), AnimationGraphDecodeError> {
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(AnimationGraphDecodeError::TrailingBytes)
        }
    }
}
