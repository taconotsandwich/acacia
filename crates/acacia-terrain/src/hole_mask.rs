//! Per-vertex hole mask for terrain tiles.
//!
//! Spec the design notes section 3 ("Hole Mask"): 1 bit per vertex, packed
//! into a `u32` array of length `ceil(resolution * resolution / 32)`. Bit
//! `(y * resolution + x)` is set when vertex `(x, y)` is a hole. Holes are
//! rendered as `discard` fragments and are mapped to a sentinel height in
//! the Rapier `HeightField` so they remove collision as well.
//!
//! The Phase Gate calls out four invariants this module must uphold:
//! corner vertices, interior vertices, word-boundary crossings (indices
//! 31, 32, 63, 64), and the guarantee that mutating one bit never disturbs
//! an adjacent bit. The tests at the bottom of this file cover all four
//! exhaustively.

use serde::{Deserialize, Serialize};

use crate::MAX_RESOLUTION;

mod u32_le_bytes_serde;

/// Sentinel height value substituted for hole vertices wherever a hole's
/// height is sampled or encoded (query sampling, authoring gizmos, the
/// `[physics]` loader validation, and — when the `physics-3d` feature is
/// enabled — the Rapier heightfield collider, which interprets this value
/// as "no collision at this vertex"). Lives here rather than in
/// `crate::physics` because it is read by hole-sampling code that must
/// keep working regardless of whether `physics-3d` is enabled.
pub(crate) const HOLE_SENTINEL_HEIGHT: f32 = f32::MIN;

/// Returned from [`HoleMask::set_hole`] / [`HoleMask::is_hole`] when the
/// caller asks about a vertex outside the mask's resolution. The mask
/// silently saturating would mask bugs in the streaming/authoring layers,
/// so the API surfaces out-of-bounds as a `Result`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("hole mask coordinate ({x}, {y}) is outside resolution {resolution}")]
pub struct HoleMaskOutOfBounds {
    pub x: u32,
    pub y: u32,
    pub resolution: u32,
}

/// Returned from [`HoleMask::new`] / [`HoleMask::from_packed`] / the
/// validating `Deserialize` impl when the input would produce a
/// malformed mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HoleMaskError {
    /// `resolution == 0` or `resolution > MAX_RESOLUTION`.
    #[error("hole mask resolution {resolution} must be in 1..={max}")]
    InvalidResolution { resolution: u32, max: u32 },
    /// `bits.len() != word_count(resolution)`.
    #[error("hole mask bits length {actual} does not match word_count({resolution}) = {expected}")]
    BitsLengthMismatch {
        resolution: u32,
        expected: usize,
        actual: usize,
    },
}

/// Packed bit array of per-vertex hole flags for a single terrain tile.
///
/// Storage is `ceil(resolution * resolution / 32)` `u32` words. The bit
/// layout is row-major: vertex `(x, y)` lives in word
/// `(y * resolution + x) / 32`, bit `(y * resolution + x) % 32`.
///
/// `Deserialize` is implemented via the [`RawHoleMask`] intermediate so
/// a deserialised mask is always self-consistent (`resolution` bounded,
/// `bits.len()` matches `word_count(resolution)`). The naïve serde
/// derive would let a hostile payload produce a mask whose `bits` is
/// either too short (causing in-bounds reads to panic) or absurdly
/// long (causing the GPU upload path to misread state).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawHoleMask", into = "RawHoleMask")]
pub struct HoleMask {
    resolution: u32,
    bits: Vec<u32>,
}

/// Wire-format mirror used by [`HoleMask`]'s validating serde impls.
/// Public so external descriptor crates can inspect the on-wire layout,
/// but never construct a `HoleMask` directly from this — go through
/// [`HoleMask::from_packed`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawHoleMask {
    pub resolution: u32,
    #[serde(with = "u32_le_bytes_serde")]
    pub bits: Vec<u32>,
}

impl TryFrom<RawHoleMask> for HoleMask {
    type Error = HoleMaskError;
    fn try_from(raw: RawHoleMask) -> Result<Self, Self::Error> {
        HoleMask::from_packed(raw.resolution, raw.bits)
    }
}

impl From<HoleMask> for RawHoleMask {
    fn from(mask: HoleMask) -> Self {
        RawHoleMask {
            resolution: mask.resolution,
            bits: mask.bits,
        }
    }
}

impl HoleMask {
    /// Allocate a hole mask with every vertex marked solid (no holes).
    ///
    /// Panics if `resolution == 0` or `resolution > MAX_RESOLUTION`.
    /// Use [`HoleMask::try_new`] when the resolution comes from
    /// untrusted input — the binary loader already validates before
    /// calling either constructor.
    ///
    /// # Examples
    ///
    /// ```
    /// use acacia_terrain::HoleMask;
    ///
    /// let mut mask = HoleMask::new(16);
    /// assert_eq!(mask.is_hole(3, 4), Ok(false));
    /// mask.set_hole(3, 4, true).unwrap();
    /// assert_eq!(mask.is_hole(3, 4), Ok(true));
    /// ```
    pub fn new(resolution: u32) -> Self {
        Self::try_new(resolution).expect("HoleMask::new: invalid resolution")
    }

    /// Fallible variant of [`HoleMask::new`].
    ///
    /// # Examples
    ///
    /// ```
    /// use acacia_terrain::{HoleMask, HoleMaskError, MAX_RESOLUTION};
    ///
    /// assert!(HoleMask::try_new(0).is_err());
    /// assert!(HoleMask::try_new(MAX_RESOLUTION + 1).is_err());
    /// assert!(HoleMask::try_new(513).is_ok());
    /// ```
    pub fn try_new(resolution: u32) -> Result<Self, HoleMaskError> {
        Self::validate_resolution(resolution)?;
        let word_count = Self::word_count(resolution);
        Ok(Self {
            resolution,
            bits: vec![0u32; word_count],
        })
    }

    /// Build a hole mask from a pre-packed word array. Returns
    /// [`HoleMaskError`] when `resolution` is out of bounds or
    /// `bits.len()` does not equal the word count implied by
    /// `resolution`.
    pub fn from_packed(resolution: u32, bits: Vec<u32>) -> Result<Self, HoleMaskError> {
        Self::validate_resolution(resolution)?;
        let expected = Self::word_count(resolution);
        if bits.len() != expected {
            return Err(HoleMaskError::BitsLengthMismatch {
                resolution,
                expected,
                actual: bits.len(),
            });
        }
        Ok(Self { resolution, bits })
    }

    fn validate_resolution(resolution: u32) -> Result<(), HoleMaskError> {
        if resolution == 0 || resolution > MAX_RESOLUTION {
            return Err(HoleMaskError::InvalidResolution {
                resolution,
                max: MAX_RESOLUTION,
            });
        }
        Ok(())
    }

    /// Vertices per edge of the tile this mask covers.
    pub fn resolution(&self) -> u32 {
        self.resolution
    }

    /// Read access to the packed word array, suitable for GPU upload.
    pub fn bits(&self) -> &[u32] {
        &self.bits
    }

    /// Number of `u32` words required to hold `resolution * resolution`
    /// bits. Uses ceiling division so a single straggler bit allocates a
    /// full word.
    pub fn word_count(resolution: u32) -> usize {
        let bit_count = (resolution as usize).saturating_mul(resolution as usize);
        bit_count.div_ceil(32)
    }

    /// True when vertex `(x, y)` is a hole. Returns
    /// [`HoleMaskOutOfBounds`] when the coordinate is outside the mask.
    pub fn is_hole(&self, x: u32, y: u32) -> Result<bool, HoleMaskOutOfBounds> {
        let (word, bit) = self.locate(x, y)?;
        Ok((self.bits[word] >> bit) & 1 == 1)
    }

    /// Set vertex `(x, y)` to hole / solid. Returns
    /// [`HoleMaskOutOfBounds`] when the coordinate is outside the mask.
    pub fn set_hole(&mut self, x: u32, y: u32, is_hole: bool) -> Result<(), HoleMaskOutOfBounds> {
        let (word, bit) = self.locate(x, y)?;
        if is_hole {
            self.bits[word] |= 1u32 << bit;
        } else {
            self.bits[word] &= !(1u32 << bit);
        }
        Ok(())
    }

    fn locate(&self, x: u32, y: u32) -> Result<(usize, u32), HoleMaskOutOfBounds> {
        if x >= self.resolution || y >= self.resolution {
            return Err(HoleMaskOutOfBounds {
                x,
                y,
                resolution: self.resolution,
            });
        }
        let idx = (y as usize) * (self.resolution as usize) + (x as usize);
        Ok((idx / 32, (idx % 32) as u32))
    }
}

#[cfg(test)]
#[path = "tests/hole_mask/mod.rs"]
mod tests;
