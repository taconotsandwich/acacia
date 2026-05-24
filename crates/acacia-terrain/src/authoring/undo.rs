//! Undo/redo for authoring strokes.
//!
//! Spec the design notes §8 "Undo/Redo". Each snapshot captures the
//! before/after bytes for the affected rectangle only — not the
//! entire tile. This keeps memory usage proportional to edit size
//! rather than tile size (a 1025×1025 R32Float tile is 4 MiB; a
//! 16×16 sculpt stroke is a few KiB).
//!
//! The stack supports the standard editor flow:
//!
//! - Sculpt/paint/hole tool runs `apply` and gets back a `TexelRect`.
//! - Editor builds a [`TerrainEditSnapshot`] from the before/after
//!   bytes inside the rect plus the parent tile/terrain identity.
//! - Editor pushes the snapshot onto [`UndoStack`]. The redo stack
//!   is cleared (new edit invalidates the redo history).
//! - Undo pops from the undo stack, restores the `before` bytes, and
//!   pushes onto the redo stack.
//! - Redo pops from the redo stack, restores the `after` bytes, and
//!   pushes back onto the undo stack.
//!
//! The undo stack is bounded by [`UndoStack::capacity`] (default
//! 64). Pushing past the cap evicts the oldest entry — the editor's
//! "you can only undo 64 strokes" guarantee.

use crate::components::TexelRect;
use crate::hole_mask::HoleMask;
use crate::query::TileSampleData;
use glam::UVec2;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use thiserror::Error;

/// Default cap on the number of snapshots an [`UndoStack`] holds.
pub const DEFAULT_UNDO_CAPACITY: usize = 64;

/// Single before/after region snapshot. The struct holds copies of
/// the affected rectangle's bytes for every channel the stroke
/// modified.
///
/// Fields are `Option<...>` so a sculpt stroke only carries
/// heightmap data, a paint stroke only carries splatmap data, and a
/// hole stroke only carries the mask bits — no zero-sized vectors
/// for the untouched layers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainEditSnapshot {
    /// Tile that the stroke modified.
    pub tile_coord: UVec2,
    /// Rectangle inside the tile, in vertex coordinates.
    pub region: TexelRect,
    /// Cropped heightmap bytes before the edit. `None` if the stroke
    /// did not touch the heightmap.
    pub before_heightmap: Option<Vec<u8>>,
    /// Cropped heightmap bytes after the edit.
    pub after_heightmap: Option<Vec<u8>>,
    /// One `Vec<u8>` per splatmap chunk the stroke modified.
    /// `Vec::new()` (length 0 outer Vec) means no splatmap edits.
    pub before_splatmaps: Vec<SplatmapSnapshot>,
    /// Splatmap chunks after the edit, with the same layout.
    pub after_splatmaps: Vec<SplatmapSnapshot>,
    /// Cropped hole-mask bits before the edit. `None` if the stroke
    /// did not touch the hole mask.
    pub before_holes: Option<Vec<u32>>,
    /// Cropped hole-mask bits after the edit.
    pub after_holes: Option<Vec<u32>>,
}

/// Cropped bytes for one splatmap chunk inside an undo region.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplatmapSnapshot {
    /// Index into `TerrainTileData::splatmaps`.
    pub chunk_index: usize,
    /// `region.width * region.height * 4` bytes (RGBA8).
    pub bytes: Vec<u8>,
}

impl TerrainEditSnapshot {
    /// Construct a snapshot that only modifies the heightmap (e.g. a
    /// Raise/Lower/Smooth/Flatten stroke). Both `before` and `after`
    /// must contain the same number of bytes — one per texel in
    /// `region`, scaled by `bytes_per_texel`.
    pub fn for_heightmap(
        tile_coord: UVec2,
        region: TexelRect,
        before: Vec<u8>,
        after: Vec<u8>,
    ) -> Result<Self, SnapshotError> {
        if before.len() != after.len() {
            return Err(SnapshotError::HeightmapSizeMismatch {
                before: before.len(),
                after: after.len(),
            });
        }
        Ok(Self {
            tile_coord,
            region,
            before_heightmap: Some(before),
            after_heightmap: Some(after),
            before_splatmaps: Vec::new(),
            after_splatmaps: Vec::new(),
            before_holes: None,
            after_holes: None,
        })
    }

    /// Construct a snapshot that only modifies one splatmap chunk
    /// (e.g. a `PaintTool` stroke).
    pub fn for_splatmap(
        tile_coord: UVec2,
        region: TexelRect,
        chunk_index: usize,
        before: Vec<u8>,
        after: Vec<u8>,
    ) -> Result<Self, SnapshotError> {
        if before.len() != after.len() {
            return Err(SnapshotError::SplatmapSizeMismatch {
                chunk: chunk_index,
                before: before.len(),
                after: after.len(),
            });
        }
        Ok(Self {
            tile_coord,
            region,
            before_heightmap: None,
            after_heightmap: None,
            before_splatmaps: vec![SplatmapSnapshot {
                chunk_index,
                bytes: before,
            }],
            after_splatmaps: vec![SplatmapSnapshot {
                chunk_index,
                bytes: after,
            }],
            before_holes: None,
            after_holes: None,
        })
    }

    /// Construct a snapshot that only modifies the hole mask (e.g. a
    /// `HoleTool` stroke).
    pub fn for_holes(
        tile_coord: UVec2,
        region: TexelRect,
        before: Vec<u32>,
        after: Vec<u32>,
    ) -> Result<Self, SnapshotError> {
        if before.len() != after.len() {
            return Err(SnapshotError::HolesSizeMismatch {
                before: before.len(),
                after: after.len(),
            });
        }
        Ok(Self {
            tile_coord,
            region,
            before_heightmap: None,
            after_heightmap: None,
            before_splatmaps: Vec::new(),
            after_splatmaps: Vec::new(),
            before_holes: Some(before),
            after_holes: Some(after),
        })
    }

    /// Heap-byte size estimate for memory-budget bookkeeping. Sums
    /// the actual buffer lengths (does not account for `Vec`
    /// over-allocation).
    pub fn estimated_bytes(&self) -> usize {
        let mut total = 0;
        if let Some(b) = &self.before_heightmap {
            total += b.len();
        }
        if let Some(b) = &self.after_heightmap {
            total += b.len();
        }
        for s in &self.before_splatmaps {
            total += s.bytes.len();
        }
        for s in &self.after_splatmaps {
            total += s.bytes.len();
        }
        if let Some(b) = &self.before_holes {
            total += b.len() * 4;
        }
        if let Some(b) = &self.after_holes {
            total += b.len() * 4;
        }
        total
    }
}

/// Errors returned by [`TerrainEditSnapshot`] constructors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SnapshotError {
    /// `before` and `after` heightmap buffers differed in length.
    #[error("heightmap before/after size mismatch: before={before}, after={after}")]
    HeightmapSizeMismatch { before: usize, after: usize },
    /// `before` and `after` splatmap buffers differed in length.
    #[error("splatmap chunk {chunk} before/after size mismatch: before={before}, after={after}")]
    SplatmapSizeMismatch {
        chunk: usize,
        before: usize,
        after: usize,
    },
    /// `before` and `after` hole-mask buffers differed in length.
    #[error("hole-mask before/after size mismatch: before={before}, after={after}")]
    HolesSizeMismatch { before: usize, after: usize },
}

/// Bounded undo/redo stack. Owns the [`TerrainEditSnapshot`] history
/// and provides `undo`/`redo` operations that return the next
/// snapshot the editor needs to apply.
///
/// Backed by `VecDeque` so eviction at capacity is O(1) — pushing a
/// 65th snapshot onto a `capacity=64` stack drops the oldest entry
/// without shifting the remaining 63 (potentially multi-MiB) entries.
#[derive(Debug, Clone)]
pub struct UndoStack {
    capacity: usize,
    undo: VecDeque<TerrainEditSnapshot>,
    redo: VecDeque<TerrainEditSnapshot>,
}

impl UndoStack {
    /// Create a stack with the default capacity
    /// ([`DEFAULT_UNDO_CAPACITY`] = 64).
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_UNDO_CAPACITY)
    }

    /// Create a stack with a custom capacity. Capacity `0` disables
    /// the undo history entirely (every push is a no-op).
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
        }
    }

    /// Number of undo entries available.
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Number of redo entries available.
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// Cap on the number of snapshots the stack will retain.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Record a new edit. Pushes onto the undo stack and clears the
    /// redo stack (the new edit invalidates any redo history). If
    /// the stack is at capacity, the oldest entry is evicted.
    ///
    /// A `capacity` of zero makes this a no-op. Eviction is O(1)
    /// via `VecDeque::pop_front`.
    pub fn push(&mut self, snapshot: TerrainEditSnapshot) {
        if self.capacity == 0 {
            return;
        }
        self.redo.clear();
        if self.undo.len() >= self.capacity {
            self.undo.pop_front();
        }
        self.undo.push_back(snapshot);
    }

    /// Pop the most recent undo entry and move it to the redo stack.
    /// Returns the snapshot the editor should restore (apply the
    /// `before` data). Returns `None` when the undo stack is empty.
    pub fn undo(&mut self) -> Option<&TerrainEditSnapshot> {
        let snapshot = self.undo.pop_back()?;
        self.redo.push_back(snapshot);
        self.redo.back()
    }

    /// Pop the most recent redo entry and move it back to the undo
    /// stack. Returns the snapshot the editor should restore (apply
    /// the `after` data). Returns `None` when the redo stack is empty.
    pub fn redo(&mut self) -> Option<&TerrainEditSnapshot> {
        let snapshot = self.redo.pop_back()?;
        self.undo.push_back(snapshot);
        self.undo.back()
    }

    /// Drop all history.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new()
    }
}

/// Crop the rectangle `region` out of a tile's heightmap into a
/// freshly-allocated `Vec<u8>`. Row-major, packed contiguously.
/// `bytes_per_texel` is `2` for R16Unorm and `4` for R32Float.
///
/// Returns the cropped bytes. Texels outside the source bounds are
/// zero-filled — the loader validates resolution so this should not
/// happen at runtime, but the function stays defensive for hand-built
/// `TerrainTileData`.
pub fn crop_heightmap(
    heightmap: &[u8],
    resolution: u32,
    region: TexelRect,
    bytes_per_texel: usize,
) -> Vec<u8> {
    let region = region.clip_to(resolution);
    if region.is_empty() {
        return Vec::new();
    }
    let row_stride = resolution as usize * bytes_per_texel;
    let row_bytes = region.width as usize * bytes_per_texel;
    let mut out = Vec::with_capacity(region.height as usize * row_bytes);
    for y in region.y..region.y_end() {
        let row_start = (y as usize) * row_stride + (region.x as usize) * bytes_per_texel;
        let row_end = row_start + row_bytes;
        if row_end <= heightmap.len() {
            out.extend_from_slice(&heightmap[row_start..row_end]);
        } else {
            out.resize(out.len() + row_bytes, 0);
        }
    }
    out
}

/// Write a cropped heightmap region back into the tile's heightmap.
/// The inverse of [`crop_heightmap`].
pub fn paste_heightmap(
    heightmap: &mut [u8],
    resolution: u32,
    region: TexelRect,
    bytes_per_texel: usize,
    cropped: &[u8],
) {
    let region = region.clip_to(resolution);
    if region.is_empty() {
        return;
    }
    let row_stride = resolution as usize * bytes_per_texel;
    let row_bytes = region.width as usize * bytes_per_texel;
    for (i, y) in (region.y..region.y_end()).enumerate() {
        let dst_start = (y as usize) * row_stride + (region.x as usize) * bytes_per_texel;
        let dst_end = dst_start + row_bytes;
        let src_start = i * row_bytes;
        let src_end = src_start + row_bytes;
        if dst_end <= heightmap.len() && src_end <= cropped.len() {
            heightmap[dst_start..dst_end].copy_from_slice(&cropped[src_start..src_end]);
        }
    }
}

/// Crop the affected hole-mask bits out into a packed `Vec<u32>`.
///
/// Storage layout: one bit per texel in row-major `region.width *
/// region.height` order, packed LSB-first into `u32` words. Word
/// boundaries align to the **cropped** rect, not the source mask's
/// word layout — so [`paste_hole_mask`] can write the snapshot back
/// without disturbing bits outside `region`.
///
/// A naive "copy whole `u32`s from the source mask" implementation
/// would silently include bits from adjacent rows whenever the row
/// stride is not a multiple of 32 (almost every realistic
/// resolution), making the snapshot unsafe to paste. The Phase
/// Gate undo round-trip relies on the lossless extract-then-paste
/// guarantee documented here.
pub fn crop_hole_mask(mask: &HoleMask, region: TexelRect) -> Vec<u32> {
    let region = region.clip_to(mask.resolution());
    if region.is_empty() {
        return Vec::new();
    }
    let bit_count = (region.width as usize) * (region.height as usize);
    let word_count = bit_count.div_ceil(32);
    let mut out = vec![0u32; word_count];
    let mut bit_idx = 0usize;
    for y in region.y..region.y_end() {
        for x in region.x..region.x_end() {
            // The clip above guarantees `(x, y)` is inside the mask
            // so `is_hole` cannot fail.
            let bit = mask
                .is_hole(x, y)
                .expect("clipped indices are inside the mask");
            if bit {
                out[bit_idx / 32] |= 1u32 << (bit_idx % 32);
            }
            bit_idx += 1;
        }
    }
    out
}

/// Write a cropped hole-mask region back into the mask. The inverse
/// of [`crop_hole_mask`].
///
/// `cropped` must have the same `Vec<u32>` layout produced by
/// [`crop_hole_mask`] (`region.width * region.height` bits packed
/// LSB-first into `u32` words). Bits outside `region` are left
/// untouched, so this is safe to call while concurrent edits modify
/// other parts of the same tile.
pub fn paste_hole_mask(mask: &mut HoleMask, region: TexelRect, cropped: &[u32]) {
    let region = region.clip_to(mask.resolution());
    if region.is_empty() {
        return;
    }
    let bit_count = (region.width as usize) * (region.height as usize);
    let word_count = bit_count.div_ceil(32);
    if cropped.len() < word_count {
        // Short input — silently truncate to avoid an OOB read. The
        // editor's undo flow never produces a short snapshot; this
        // branch guards against a manually-constructed snapshot from
        // a deserialised undo file.
        return;
    }
    let mut bit_idx = 0usize;
    for y in region.y..region.y_end() {
        for x in region.x..region.x_end() {
            let bit = (cropped[bit_idx / 32] >> (bit_idx % 32)) & 1 != 0;
            let _ = mask.set_hole(x, y, bit);
            bit_idx += 1;
        }
    }
}

/// Write a cropped splatmap region back into the tile's splatmap
/// chunk. The inverse of cropping a region out via
/// [`crop_splatmap`].
///
/// `cropped` must be `region.width * region.height * 4` bytes
/// (RGBA8). Pixels outside `region` are untouched.
pub fn paste_splatmap(splatmap: &mut [u8], resolution: u32, region: TexelRect, cropped: &[u8]) {
    paste_heightmap(splatmap, resolution, region, 4, cropped);
}

/// Crop a splatmap region. The inverse of [`paste_splatmap`].
/// Convenience wrapper that delegates to [`crop_heightmap`] with
/// `bytes_per_texel = 4`.
pub fn crop_splatmap(splatmap: &[u8], resolution: u32, region: TexelRect) -> Vec<u8> {
    crop_heightmap(splatmap, resolution, region, 4)
}

/// Borrowed sample of a tile produced for tests / readback. Mirrors
/// [`crate::query::TileSampleData`]'s field shape so callers can
/// pipe the result straight into the sampler.
pub fn tile_sample_data<'a>(
    tile: &'a crate::data::TerrainTileData,
    format: crate::data::HeightmapFormat,
    resolution: u32,
) -> TileSampleData<'a> {
    TileSampleData {
        heightmap: &tile.heightmap,
        format,
        hole_mask: Some(&tile.hole_mask),
        resolution,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_heightmap_snapshot(coord: UVec2, before: u8, after: u8) -> TerrainEditSnapshot {
        TerrainEditSnapshot::for_heightmap(
            coord,
            TexelRect::single(0, 0),
            vec![before; 2],
            vec![after; 2],
        )
        .unwrap()
    }

    #[test]
    fn snapshot_constructors_reject_size_mismatch() {
        let err = TerrainEditSnapshot::for_heightmap(
            UVec2::ZERO,
            TexelRect::single(0, 0),
            vec![1; 4],
            vec![2; 8],
        )
        .unwrap_err();
        assert!(matches!(
            err,
            SnapshotError::HeightmapSizeMismatch {
                before: 4,
                after: 8
            }
        ));

        let err = TerrainEditSnapshot::for_splatmap(
            UVec2::ZERO,
            TexelRect::single(0, 0),
            0,
            vec![1; 4],
            vec![2; 8],
        )
        .unwrap_err();
        assert!(matches!(
            err,
            SnapshotError::SplatmapSizeMismatch {
                chunk: 0,
                before: 4,
                after: 8
            }
        ));

        let err = TerrainEditSnapshot::for_holes(
            UVec2::ZERO,
            TexelRect::single(0, 0),
            vec![0; 1],
            vec![0; 2],
        )
        .unwrap_err();
        assert!(matches!(
            err,
            SnapshotError::HolesSizeMismatch {
                before: 1,
                after: 2
            }
        ));
    }

    #[test]
    fn estimated_bytes_sums_all_channels() {
        let s = TerrainEditSnapshot {
            tile_coord: UVec2::ZERO,
            region: TexelRect::single(0, 0),
            before_heightmap: Some(vec![0u8; 4]),
            after_heightmap: Some(vec![0u8; 4]),
            before_splatmaps: vec![SplatmapSnapshot {
                chunk_index: 0,
                bytes: vec![0u8; 16],
            }],
            after_splatmaps: vec![SplatmapSnapshot {
                chunk_index: 0,
                bytes: vec![0u8; 16],
            }],
            before_holes: Some(vec![0u32; 2]), // 2 * 4 bytes
            after_holes: Some(vec![0u32; 2]),
        };
        assert_eq!(s.estimated_bytes(), 4 + 4 + 16 + 16 + 8 + 8);
    }

    #[test]
    fn push_increments_undo_len_and_clears_redo() {
        let mut stack = UndoStack::new();
        assert_eq!(stack.undo_len(), 0);
        stack.push(dummy_heightmap_snapshot(UVec2::ZERO, 0, 1));
        assert_eq!(stack.undo_len(), 1);
        stack.undo();
        assert_eq!(stack.redo_len(), 1);
        // A new push must clear the redo stack.
        stack.push(dummy_heightmap_snapshot(UVec2::ZERO, 2, 3));
        assert_eq!(stack.redo_len(), 0);
    }

    #[test]
    fn capacity_zero_disables_history() {
        let mut stack = UndoStack::with_capacity(0);
        stack.push(dummy_heightmap_snapshot(UVec2::ZERO, 0, 1));
        assert_eq!(stack.undo_len(), 0);
        assert!(stack.undo().is_none());
    }

    #[test]
    fn capacity_caps_oldest_entry_eviction() {
        let mut stack = UndoStack::with_capacity(2);
        stack.push(dummy_heightmap_snapshot(UVec2::new(1, 0), 0, 1));
        stack.push(dummy_heightmap_snapshot(UVec2::new(2, 0), 0, 2));
        stack.push(dummy_heightmap_snapshot(UVec2::new(3, 0), 0, 3));
        assert_eq!(stack.undo_len(), 2);
        // The first snapshot should have been evicted; latest two
        // remain in insertion order.
        let s = stack.undo().unwrap();
        assert_eq!(s.tile_coord, UVec2::new(3, 0));
        let s = stack.undo().unwrap();
        assert_eq!(s.tile_coord, UVec2::new(2, 0));
        assert!(stack.undo().is_none());
    }

    #[test]
    fn undo_then_redo_returns_to_same_snapshot() {
        let mut stack = UndoStack::new();
        let s = dummy_heightmap_snapshot(UVec2::new(7, 0), 10, 20);
        stack.push(s.clone());
        let undone = stack.undo().unwrap().clone();
        assert_eq!(undone, s);
        let redone = stack.redo().unwrap().clone();
        assert_eq!(redone, s);
        assert_eq!(stack.undo_len(), 1);
        assert_eq!(stack.redo_len(), 0);
    }

    /// Spec §15 Phase Gate integration test (line 1861): sculpt a
    /// region, capture snapshot, undo, assert heightmap matches
    /// pre-edit, redo, assert heightmap matches post-edit.
    #[test]
    fn undo_redo_round_trip_restores_heightmap_bytes() {
        let resolution = 17u32;
        let before = vec![0u8; (resolution * resolution) as usize * 2];
        // Simulate a stroke that increased every byte to u16::MAX.
        let after = vec![0xFFu8; (resolution * resolution) as usize * 2];

        let region = TexelRect::new(2, 3, 5, 4);
        let crop_before = crop_heightmap(&before, resolution, region, 2);
        let crop_after = crop_heightmap(&after, resolution, region, 2);

        let snapshot = TerrainEditSnapshot::for_heightmap(
            UVec2::ZERO,
            region,
            crop_before.clone(),
            crop_after.clone(),
        )
        .unwrap();

        // Apply "after" to a fresh tile.
        let mut tile_bytes = before.clone();
        paste_heightmap(&mut tile_bytes, resolution, region, 2, &crop_after);
        // Undo: paste "before".
        paste_heightmap(
            &mut tile_bytes,
            resolution,
            region,
            2,
            snapshot.before_heightmap.as_ref().unwrap(),
        );
        assert_eq!(tile_bytes, before);
        // Redo: paste "after".
        paste_heightmap(
            &mut tile_bytes,
            resolution,
            region,
            2,
            snapshot.after_heightmap.as_ref().unwrap(),
        );
        // Affected region matches "after".
        for y in region.y..region.y_end() {
            for x in region.x..region.x_end() {
                let idx = ((y as usize) * resolution as usize + x as usize) * 2;
                assert_eq!(tile_bytes[idx], 0xFF);
                assert_eq!(tile_bytes[idx + 1], 0xFF);
            }
        }
        // Untouched region stays zero (probe texel (0, 0)).
        assert_eq!(tile_bytes[0], 0);
        assert_eq!(tile_bytes[1], 0);
    }

    #[test]
    fn crop_and_paste_heightmap_round_trip() {
        let resolution = 8u32;
        let mut source = vec![0u8; (resolution * resolution) as usize * 2];
        for (i, b) in source.iter_mut().enumerate() {
            *b = i as u8;
        }
        let region = TexelRect::new(1, 2, 3, 4);
        let crop = crop_heightmap(&source, resolution, region, 2);
        // Sanity: expected length.
        assert_eq!(crop.len(), 3 * 4 * 2);

        let mut dest = vec![0u8; (resolution * resolution) as usize * 2];
        paste_heightmap(&mut dest, resolution, region, 2, &crop);
        // Cropped region of `dest` should equal cropped region of
        // `source`.
        let recrop = crop_heightmap(&dest, resolution, region, 2);
        assert_eq!(recrop, crop);
    }

    #[test]
    fn crop_heightmap_clips_empty_for_out_of_bounds_region() {
        let resolution = 4u32;
        let source = vec![0u8; (resolution * resolution) as usize * 2];
        let region = TexelRect::new(100, 100, 5, 5);
        let crop = crop_heightmap(&source, resolution, region, 2);
        assert!(crop.is_empty());
    }

    #[test]
    fn crop_hole_mask_packs_bits_in_row_major_order() {
        let mut mask = HoleMask::new(8);
        // Inside the region: (2, 2) and (3, 3). Outside: (0, 0), (7, 7).
        mask.set_hole(2, 2, true).unwrap();
        mask.set_hole(3, 3, true).unwrap();
        mask.set_hole(0, 0, true).unwrap();
        mask.set_hole(7, 7, true).unwrap();
        let region = TexelRect::new(2, 2, 2, 2);
        let cropped = crop_hole_mask(&mask, region);
        // Layout: bit 0 = (2,2), bit 1 = (3,2), bit 2 = (2,3), bit 3 = (3,3).
        let bit = |i: usize| (cropped[i / 32] >> (i % 32)) & 1 != 0;
        assert!(bit(0), "(2,2) should be set");
        assert!(!bit(1), "(3,2) should be unset");
        assert!(!bit(2), "(2,3) should be unset");
        assert!(bit(3), "(3,3) should be set");
        // Region bit count is 4; cropped vector should be exactly one word.
        assert_eq!(cropped.len(), 1);
    }

    /// Critical fix: round-trip a hole-mask region through
    /// `crop_hole_mask` -> `paste_hole_mask` and verify that bits
    /// outside the region are untouched. The original word-aligned
    /// `crop_hole_mask` could write neighbouring rows' bits on
    /// paste, silently corrupting an undo stroke at any non-word
    /// resolution.
    #[test]
    fn hole_mask_crop_paste_round_trip_does_not_disturb_outside_bits() {
        let resolution = 17u32;
        // Sentinel bits OUTSIDE the region we will edit.
        let mut original = HoleMask::new(resolution);
        for &(x, y) in &[(0u32, 0), (16, 16), (15, 0), (0, 15), (8, 16)] {
            original.set_hole(x, y, true).unwrap();
        }
        // Edited mask: change only bits inside region (3, 4, 5, 5).
        let region = TexelRect::new(3, 4, 5, 5);
        let mut edited = original.clone();
        for y in region.y..region.y_end() {
            for x in region.x..region.x_end() {
                let new_bit = (x + y) % 2 == 0;
                edited.set_hole(x, y, new_bit).unwrap();
            }
        }
        // Snapshot before/after.
        let before_snap = crop_hole_mask(&original, region);
        let after_snap = crop_hole_mask(&edited, region);

        // Undo: apply the "before" snapshot to the edited mask and
        // assert it matches the original byte-for-byte.
        let mut undo_target = edited.clone();
        paste_hole_mask(&mut undo_target, region, &before_snap);
        for y in 0..resolution {
            for x in 0..resolution {
                assert_eq!(
                    undo_target.is_hole(x, y).unwrap(),
                    original.is_hole(x, y).unwrap(),
                    "undo: bit at ({x}, {y}) drifted from original",
                );
            }
        }

        // Redo: apply the "after" snapshot to the now-undone mask
        // and assert it matches the edited mask byte-for-byte.
        let mut redo_target = undo_target.clone();
        paste_hole_mask(&mut redo_target, region, &after_snap);
        for y in 0..resolution {
            for x in 0..resolution {
                assert_eq!(
                    redo_target.is_hole(x, y).unwrap(),
                    edited.is_hole(x, y).unwrap(),
                    "redo: bit at ({x}, {y}) drifted from edited",
                );
            }
        }
    }

    /// Critical fix: paint-stroke undo round-trip via
    /// `crop_splatmap` + `paste_splatmap`. Confirms paint strokes
    /// can be undone/redone losslessly.
    #[test]
    fn splatmap_crop_paste_round_trip() {
        let resolution = 17u32;
        let pixel_count = (resolution * resolution) as usize;
        let mut original = vec![0u8; pixel_count * 4];
        for (i, b) in original.iter_mut().enumerate() {
            *b = (i % 251) as u8;
        }
        let region = TexelRect::new(2, 3, 5, 4);
        let mut edited = original.clone();
        // Simulate a paint stroke: zero the region.
        for y in region.y..region.y_end() {
            for x in region.x..region.x_end() {
                let idx = ((y as usize) * resolution as usize + x as usize) * 4;
                edited[idx..idx + 4].copy_from_slice(&[0u8; 4]);
            }
        }
        let before_snap = crop_splatmap(&original, resolution, region);
        let after_snap = crop_splatmap(&edited, resolution, region);
        assert_eq!(before_snap.len(), 5 * 4 * 4);
        assert_eq!(after_snap.len(), 5 * 4 * 4);

        let mut undo_target = edited.clone();
        paste_splatmap(&mut undo_target, resolution, region, &before_snap);
        assert_eq!(undo_target, original, "undo must restore exact bytes");

        let mut redo_target = undo_target.clone();
        paste_splatmap(&mut redo_target, resolution, region, &after_snap);
        assert_eq!(redo_target, edited, "redo must restore the edit");
    }

    /// Word-boundary stress test for the hole-mask round-trip.
    /// The `HoleMask` packs 32 bits per word in row-major order, so
    /// any rectangle whose row stride is not a multiple of 32
    /// straddles word boundaries. Indices 31, 32, 63, 64 are the
    /// canonical regression cases per the original spec test for
    /// `HoleMask::set_hole`/`is_hole`. Round-tripping a region that
    /// crosses these boundaries must produce byte-identical bits.
    #[test]
    fn hole_mask_crop_paste_round_trip_at_word_boundaries() {
        // Resolution chosen so several rows cross word boundaries:
        // row 0 starts at bit 0, row 1 at bit 33, row 2 at bit 66,
        // ... which crosses 31/32, 63/64 etc.
        let resolution = 33u32;
        let mut original = HoleMask::new(resolution);
        // Punch sentinel bits at the spec's regression indices.
        for &(x, y) in &[
            (0, 0),
            (31, 0),
            (32, 0),
            (0, 1),
            (31, 1),
            (32, 1),
            (15, 2),
            (16, 2),
            (17, 2),
            (32, 32),
        ] {
            original.set_hole(x, y, true).unwrap();
        }
        // Edit a region whose origin is NOT word-aligned (x=3,
        // width=29 straddles the first word boundary at bit 32 in
        // every row but stays inside resolution=33).
        let region = TexelRect::new(3, 1, 29, 5);
        let mut edited = original.clone();
        for y in region.y..region.y_end() {
            for x in region.x..region.x_end() {
                let new_bit = (x ^ y) % 3 == 0;
                edited.set_hole(x, y, new_bit).unwrap();
            }
        }
        let before = crop_hole_mask(&original, region);
        let after = crop_hole_mask(&edited, region);

        // Undo edited -> original.
        let mut undo_target = edited.clone();
        paste_hole_mask(&mut undo_target, region, &before);
        for y in 0..resolution {
            for x in 0..resolution {
                assert_eq!(
                    undo_target.is_hole(x, y).unwrap(),
                    original.is_hole(x, y).unwrap(),
                    "undo: word-boundary bit at ({x}, {y}) drifted",
                );
            }
        }

        // Redo original -> edited.
        let mut redo_target = undo_target.clone();
        paste_hole_mask(&mut redo_target, region, &after);
        for y in 0..resolution {
            for x in 0..resolution {
                assert_eq!(
                    redo_target.is_hole(x, y).unwrap(),
                    edited.is_hole(x, y).unwrap(),
                    "redo: word-boundary bit at ({x}, {y}) drifted",
                );
            }
        }
    }

    #[test]
    fn paste_hole_mask_short_snapshot_is_noop() {
        // Snapshot smaller than the region's word count must not
        // panic or write partial garbage. The clip-then-noop branch
        // protects against malformed deserialised undo files.
        let mut mask = HoleMask::new(8);
        mask.set_hole(3, 3, true).unwrap();
        let region = TexelRect::new(3, 3, 4, 4);
        paste_hole_mask(&mut mask, region, &[]);
        // The single original bit must still be set.
        assert!(mask.is_hole(3, 3).unwrap());
    }

    #[test]
    fn tile_sample_data_borrows_tile_buffers() {
        use crate::data::HeightmapFormat;
        let tile = crate::data::TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: vec![0xFFu8; 17 * 17 * 2],
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(17),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        };
        let sample = tile_sample_data(&tile, HeightmapFormat::R16Unorm, 17);
        assert_eq!(sample.heightmap.len(), 17 * 17 * 2);
        assert_eq!(sample.format, HeightmapFormat::R16Unorm);
        assert_eq!(sample.resolution, 17);
        assert!(sample.hole_mask.is_some());
    }
}
