use std::num::NonZeroU64;

use super::{Cursor, EcsIrWireError};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EcsIrClockSample {
    pub nonce: NonZeroU64,
    pub tick: u64,
    pub elapsed_nanos: u64,
    pub step_nanos: NonZeroU64,
}

impl EcsIrClockSample {
    pub(super) fn encode(self, output: &mut Vec<u8>) {
        for value in [
            self.nonce.get(),
            self.tick,
            self.elapsed_nanos,
            self.step_nanos.get(),
        ] {
            output.extend_from_slice(&value.to_le_bytes());
        }
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, EcsIrWireError> {
        let mut cursor = Cursor::new(bytes);
        let sample = Self {
            nonce: NonZeroU64::new(cursor.read_u64()?).ok_or(EcsIrWireError::InvalidClock)?,
            tick: cursor.read_u64()?,
            elapsed_nanos: cursor.read_u64()?,
            step_nanos: NonZeroU64::new(cursor.read_u64()?).ok_or(EcsIrWireError::InvalidClock)?,
        };
        cursor.finish()?;
        Ok(sample)
    }
}
