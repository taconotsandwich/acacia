use serde::{Deserialize, Deserializer, Serialize};

use crate::frame_ring::{FrameFormat, FrameRingError};

const ROW_ALIGNMENT: u32 = 256;
const BYTES_PER_PIXEL: u32 = 4;

/// The immutable pixel layout and identity shared by every part of a frame ring.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct FrameDescriptor {
    generation: u64,
    width: u32,
    height: u32,
    row_stride: u32,
    // Keep raw integers in mapped memory: even a malformed format must have
    // a valid Rust representation before the header can be checked.
    #[serde(deserialize_with = "deserialize_format")]
    format: u32,
}

impl FrameDescriptor {
    pub fn new(generation: u64, width: u32, height: u32) -> Result<Self, FrameRingError> {
        Ok(Self {
            generation,
            width,
            height,
            row_stride: row_stride(width, height)?,
            format: FrameFormat::Rgba8UnormSrgb.code(),
        })
    }

    pub const fn generation(self) -> u64 {
        self.generation
    }

    pub const fn width(self) -> u32 {
        self.width
    }

    pub const fn height(self) -> u32 {
        self.height
    }

    pub const fn row_stride(self) -> u32 {
        self.row_stride
    }

    pub fn format(self) -> FrameFormat {
        FrameFormat::from_code(self.format).expect("validated frame format")
    }

    pub const fn texture_size(self) -> acacia_rhi::Extent3d {
        acacia_rhi::Extent3d {
            width: self.width,
            height: self.height,
            depth_or_array_layers: 1,
        }
    }

    pub fn texture_format(self) -> acacia_rhi::TextureFormat {
        match self.format() {
            FrameFormat::Rgba8UnormSrgb => acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        }
    }

    /// Check metadata received from mapped memory or a transport before use.
    pub fn validate(self) -> Result<(), FrameRingError> {
        if FrameFormat::from_code(self.format).is_none() {
            return Err(FrameRingError::Format { found: self.format });
        }
        let expected = row_stride(self.width, self.height)?;
        if self.row_stride != expected {
            return Err(FrameRingError::Stride {
                expected,
                found: self.row_stride,
            });
        }
        Ok(())
    }
}

fn row_stride(width: u32, height: u32) -> Result<u32, FrameRingError> {
    let invalid = || FrameRingError::Size { width, height };
    if width == 0 || height == 0 {
        return Err(invalid());
    }
    width
        .checked_mul(BYTES_PER_PIXEL)
        .and_then(|row| row.checked_next_multiple_of(ROW_ALIGNMENT))
        .ok_or_else(invalid)
}

fn deserialize_format<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let found = u32::deserialize(deserializer)?;
    FrameFormat::from_code(found)
        .map(FrameFormat::code)
        .ok_or_else(|| serde::de::Error::custom(FrameRingError::Format { found }))
}
