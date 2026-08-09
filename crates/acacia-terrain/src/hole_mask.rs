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
mod tests {
    use super::*;
    use std::mem::size_of;

    fn linear_index(mask: &HoleMask, idx: usize) -> (u32, u32) {
        let res = mask.resolution() as usize;
        ((idx % res) as u32, (idx / res) as u32)
    }

    #[test]
    fn word_count_rounds_up() {
        // 8x8 = 64 bits exactly = 2 words.
        assert_eq!(HoleMask::word_count(8), 2);
        // 5x5 = 25 bits = 1 word (ceil(25/32) = 1).
        assert_eq!(HoleMask::word_count(5), 1);
        // 6x6 = 36 bits = 2 words (ceil(36/32) = 2).
        assert_eq!(HoleMask::word_count(6), 2);
        // 1x1 = 1 bit = 1 word (a degenerate but legal resolution).
        assert_eq!(HoleMask::word_count(1), 1);
        // 0x0 = 0 bits = 0 words.
        assert_eq!(HoleMask::word_count(0), 0);
    }

    #[test]
    fn new_mask_is_all_solid() {
        let mask = HoleMask::new(16);
        for y in 0..16 {
            for x in 0..16 {
                assert_eq!(mask.is_hole(x, y), Ok(false));
            }
        }
    }

    #[test]
    fn corner_vertices_round_trip() {
        // 129 is the smallest spec-legal heightmap resolution, exercised
        // here for the four corner vertices.
        let mut mask = HoleMask::new(129);
        for &(x, y) in &[(0u32, 0u32), (128, 0), (0, 128), (128, 128)] {
            mask.set_hole(x, y, true).unwrap();
            assert_eq!(mask.is_hole(x, y), Ok(true));
            mask.set_hole(x, y, false).unwrap();
            assert_eq!(mask.is_hole(x, y), Ok(false));
        }
    }

    #[test]
    fn interior_vertex_round_trip() {
        let mut mask = HoleMask::new(33);
        mask.set_hole(17, 9, true).unwrap();
        assert_eq!(mask.is_hole(17, 9), Ok(true));
        // Setting solid again actually clears the bit (no XOR confusion).
        mask.set_hole(17, 9, false).unwrap();
        assert_eq!(mask.is_hole(17, 9), Ok(false));
    }

    #[test]
    fn word_boundary_indices_are_correctly_addressed() {
        // 8x8 keeps the math obvious: row 0 covers bits 0..8 (word 0),
        // row 3 last bit is index 31 (word 0 / bit 31), row 4 first bit
        // is index 32 (word 1 / bit 0). Same for 63 / 64.
        let mut mask = HoleMask::new(8);
        let boundary_indices = [31usize, 32, 63];
        for &idx in &boundary_indices {
            let (x, y) = linear_index(&mask, idx);
            mask.set_hole(x, y, true).unwrap();
        }
        for &idx in &boundary_indices {
            let (x, y) = linear_index(&mask, idx);
            assert_eq!(mask.is_hole(x, y), Ok(true), "index {idx} should be hole");
        }
    }

    #[test]
    fn boundary_64_round_trip_on_larger_mask() {
        // 8x8 only has 64 bits total (indices 0..64), so index 64 is out
        // of bounds. Use a 16x16 mask (256 bits) to actually exercise
        // bit 0 of word 2.
        let mut mask = HoleMask::new(16);
        let (x, y) = linear_index(&mask, 64);
        mask.set_hole(x, y, true).unwrap();
        assert_eq!(mask.is_hole(x, y), Ok(true));
        // Bit 64 lives at the start of word 2; verify bit 63 (end of
        // word 1) and bit 65 (rest of word 2) are unaffected.
        let (x63, y63) = linear_index(&mask, 63);
        let (x65, y65) = linear_index(&mask, 65);
        assert_eq!(mask.is_hole(x63, y63), Ok(false));
        assert_eq!(mask.is_hole(x65, y65), Ok(false));
    }

    #[test]
    fn setting_one_bit_does_not_disturb_neighbours() {
        // Set every vertex in turn and confirm every other vertex is
        // still solid. This is the strongest possible form of the
        // "adjacent bit is not disturbed" invariant.
        let res: u32 = 16;
        for set_idx in 0..(res * res) {
            let mut mask = HoleMask::new(res);
            let (sx, sy) = linear_index(&mask, set_idx as usize);
            mask.set_hole(sx, sy, true).unwrap();
            for probe_idx in 0..(res * res) {
                let (px, py) = linear_index(&mask, probe_idx as usize);
                let expected = probe_idx == set_idx;
                assert_eq!(
                    mask.is_hole(px, py),
                    Ok(expected),
                    "set bit {set_idx} disturbed bit {probe_idx}",
                );
            }
        }
    }

    #[test]
    fn clearing_one_bit_does_not_disturb_neighbours() {
        // Inverse of the prior test: fill the mask, clear one bit, check.
        let res: u32 = 8;
        let word_count = HoleMask::word_count(res);
        for clear_idx in 0..(res * res) {
            let mut mask = HoleMask::from_packed(res, vec![u32::MAX; word_count]).unwrap();
            // Trailing bits in the last word past res*res are also set
            // by the fill above. Mask them off so the invariant compares
            // apples to apples (the public API never reads those bits).
            let (cx, cy) = linear_index(&mask, clear_idx as usize);
            mask.set_hole(cx, cy, false).unwrap();
            for probe_idx in 0..(res * res) {
                let (px, py) = linear_index(&mask, probe_idx as usize);
                let expected = probe_idx != clear_idx;
                assert_eq!(
                    mask.is_hole(px, py),
                    Ok(expected),
                    "clear bit {clear_idx} disturbed bit {probe_idx}",
                );
            }
        }
    }

    #[test]
    fn out_of_bounds_x_is_reported() {
        let mask = HoleMask::new(8);
        assert_eq!(
            mask.is_hole(8, 0),
            Err(HoleMaskOutOfBounds {
                x: 8,
                y: 0,
                resolution: 8,
            }),
        );
    }

    #[test]
    fn out_of_bounds_y_is_reported() {
        let mut mask = HoleMask::new(8);
        assert_eq!(
            mask.set_hole(0, 8, true),
            Err(HoleMaskOutOfBounds {
                x: 0,
                y: 8,
                resolution: 8,
            }),
        );
    }

    #[test]
    fn from_packed_rejects_wrong_word_count() {
        assert!(HoleMask::from_packed(8, vec![0; 1]).is_err());
        assert!(HoleMask::from_packed(8, vec![0; 2]).is_ok());
        assert!(HoleMask::from_packed(8, vec![0; 3]).is_err());
    }

    // -----------------------------------------------------------------
    // Constructor and serde hardening (perfection pass)
    // -----------------------------------------------------------------

    #[test]
    fn try_new_rejects_zero_resolution() {
        let err = HoleMask::try_new(0).expect_err("zero must fail");
        assert!(matches!(err, HoleMaskError::InvalidResolution { .. }));
    }

    #[test]
    fn try_new_rejects_over_max_resolution() {
        let err = HoleMask::try_new(MAX_RESOLUTION + 1).expect_err("over-max must fail");
        assert!(matches!(err, HoleMaskError::InvalidResolution { .. }));
    }

    #[test]
    fn try_new_accepts_max_resolution() {
        // Doesn't allocate gigabytes — word_count(8192) = 2_097_152 = 8 MB.
        let mask = HoleMask::try_new(MAX_RESOLUTION).expect("max resolution");
        assert_eq!(mask.resolution(), MAX_RESOLUTION);
    }

    #[test]
    fn from_packed_rejects_zero_resolution() {
        let err = HoleMask::from_packed(0, Vec::new()).expect_err("zero must fail");
        assert!(matches!(err, HoleMaskError::InvalidResolution { .. }));
    }

    #[test]
    fn from_packed_rejects_over_max_resolution() {
        let err =
            HoleMask::from_packed(MAX_RESOLUTION + 1, Vec::new()).expect_err("over-max must fail");
        assert!(matches!(err, HoleMaskError::InvalidResolution { .. }));
    }

    #[test]
    #[should_panic(expected = "invalid resolution")]
    fn new_panics_on_zero_resolution() {
        // `new` is the trusted-input constructor; loaders should call
        // `try_new` instead. Tests pin the panic message so the
        // documented contract holds.
        let _ = HoleMask::new(0);
    }

    #[test]
    fn serde_round_trips_a_valid_mask() {
        let mut mask = HoleMask::new(16);
        mask.set_hole(0, 0, true).unwrap();
        mask.set_hole(15, 15, true).unwrap();
        let json = serde_json::to_string(&mask).expect("serialize");
        let back: HoleMask = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, mask);
    }

    #[test]
    fn serde_rejects_mask_with_mismatched_bits_length() {
        // Hand-craft a RawHoleMask where bits.len() does not match
        // word_count(resolution). Going through serde_json::from_value
        // exercises the validating TryFrom impl rather than the raw
        // derive — the latter would have silently produced a malformed
        // HoleMask and any later `is_hole` call could panic on an
        // out-of-bounds word read.
        let raw = serde_json::json!({
            "resolution": 8,
            "bits": [0u8, 0, 0, 0],
        });
        let err = serde_json::from_value::<HoleMask>(raw).expect_err("must reject");
        assert!(
            err.to_string().contains("bits length"),
            "expected length-mismatch message, got {err}",
        );
    }

    #[test]
    fn serde_rejects_mask_with_zero_resolution() {
        let raw = serde_json::json!({
            "resolution": 0,
            "bits": [],
        });
        let err = serde_json::from_value::<HoleMask>(raw).expect_err("must reject");
        assert!(err.to_string().contains("must be in 1"));
    }

    #[test]
    fn serde_rejects_mask_with_over_max_resolution() {
        let raw = serde_json::json!({
            "resolution": MAX_RESOLUTION + 1,
            "bits": [],
        });
        let err = serde_json::from_value::<HoleMask>(raw).expect_err("must reject");
        assert!(err.to_string().contains("must be in 1"));
    }

    #[test]
    fn serde_rejects_non_word_aligned_packed_bytes() {
        let raw = serde_json::json!({
            "resolution": 8,
            "bits": [0u8, 0, 0],
        });
        let error = serde_json::from_value::<HoleMask>(raw).expect_err("partial word must fail");
        assert!(error.to_string().contains("not divisible by 4"));
    }

    #[test]
    fn fully_set_max_resolution_mask_uses_fixed_width_postcard_words() {
        const TYPE_NAME: &str = "HoleMask";
        const ENVELOPE_PREFIX_LEN: usize = 4 + 2 + 4 + TYPE_NAME.len();
        const POSTCARD_METADATA_LEN: usize = 2 + 4;

        let word_count = HoleMask::word_count(MAX_RESOLUTION);
        let mask = HoleMask::from_packed(MAX_RESOLUTION, vec![u32::MAX; word_count]).unwrap();
        let encoded = acacia_binary::typed_payload::encode(TYPE_NAME, &mask);
        let fixed_width_bytes = word_count * size_of::<u32>();

        assert_eq!(fixed_width_bytes, 8_388_608);
        assert_eq!(
            encoded.len(),
            ENVELOPE_PREFIX_LEN + POSTCARD_METADATA_LEN + fixed_width_bytes,
        );
    }

    // -----------------------------------------------------------------
    // Property-based tests (verification harness, pre-slice-3)
    // -----------------------------------------------------------------
    //
    // Hand-written tests can only exercise the cases the author thought
    // of. These proptest sweeps run the same invariants against
    // hundreds of randomly generated inputs each `cargo test` run, so a
    // case the author missed has a chance to surface.

    mod properties {
        use super::*;
        use proptest::collection::vec;
        use proptest::prelude::*;
        use std::collections::HashSet;

        proptest! {
            /// For any legal resolution and any in-range vertex, the
            /// set/get round-trip preserves the bit. Drives every
            /// resolution `1..=64` to keep test runs fast while still
            /// exercising every word-boundary index.
            #[test]
            fn set_then_get_round_trips(
                resolution in 1u32..=64,
                x in 0u32..64,
                y in 0u32..64,
            ) {
                prop_assume!(x < resolution && y < resolution);
                let mut mask = HoleMask::new(resolution);
                mask.set_hole(x, y, true).unwrap();
                prop_assert_eq!(mask.is_hole(x, y), Ok(true));
                mask.set_hole(x, y, false).unwrap();
                prop_assert_eq!(mask.is_hole(x, y), Ok(false));
            }

            /// A sequence of set / clear operations against the packed
            /// HoleMask must agree with a HashSet reference implementation
            /// at every step. Catches any case where one bit operation
            /// silently corrupts a neighbour.
            #[test]
            fn matches_hashset_reference_under_arbitrary_ops(
                resolution in 1u32..=32,
                ops in vec((0u32..32, 0u32..32, any::<bool>()), 0..200),
            ) {
                let mut mask = HoleMask::new(resolution);
                let mut reference: HashSet<(u32, u32)> = HashSet::new();
                for (x, y, set) in ops {
                    if x >= resolution || y >= resolution {
                        continue;
                    }
                    mask.set_hole(x, y, set).unwrap();
                    if set {
                        reference.insert((x, y));
                    } else {
                        reference.remove(&(x, y));
                    }
                }
                for y in 0..resolution {
                    for x in 0..resolution {
                        let expected = reference.contains(&(x, y));
                        prop_assert_eq!(mask.is_hole(x, y), Ok(expected));
                    }
                }
            }

            /// Any well-formed (resolution, bits) pair survives the
            /// serde round-trip. Sized inputs ensure `from_packed`
            /// validation passes during deserialise.
            #[test]
            fn serde_round_trip_preserves_any_valid_mask(
                resolution in 1u32..=64,
                seed in any::<u64>(),
            ) {
                // Generate deterministic bits of the correct word count
                // from `seed` so every property iteration has a unique
                // payload without bloating the shrinker.
                let word_count = HoleMask::word_count(resolution);
                let mut bits = Vec::with_capacity(word_count);
                let mut state = seed;
                for _ in 0..word_count {
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    bits.push((state >> 33) as u32);
                }
                let mask = HoleMask::from_packed(resolution, bits).unwrap();
                let json = serde_json::to_string(&mask).unwrap();
                let back: HoleMask = serde_json::from_str(&json).unwrap();
                prop_assert_eq!(back, mask);
            }

            /// Any bits.len() that does not match word_count(resolution)
            /// must be rejected by from_packed. Catches off-by-one
            /// regressions in word_count or the equality check.
            #[test]
            fn from_packed_rejects_any_wrong_length(
                resolution in 1u32..=64,
                wrong_offset in -3i32..=3,
            ) {
                let expected = HoleMask::word_count(resolution) as i32;
                let actual = expected + wrong_offset;
                prop_assume!(actual != expected && actual >= 0);
                let result = HoleMask::from_packed(resolution, vec![0u32; actual as usize]);
                let is_length_err = matches!(result, Err(HoleMaskError::BitsLengthMismatch { .. }));
                prop_assert!(is_length_err);
            }
        }
    }
}
