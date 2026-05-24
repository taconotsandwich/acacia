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
#[derive(Debug, Clone)]
pub struct UndoStack {
    capacity: usize,
    undo: Vec<TerrainEditSnapshot>,
    redo: Vec<TerrainEditSnapshot>,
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
            undo: Vec::new(),
            redo: Vec::new(),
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
    /// A `capacity` of zero makes this a no-op.
    pub fn push(&mut self, snapshot: TerrainEditSnapshot) {
        if self.capacity == 0 {
            return;
        }
        self.redo.clear();
        if self.undo.len() >= self.capacity {
            self.undo.remove(0);
        }
        self.undo.push(snapshot);
    }

    /// Pop the most recent undo entry and move it to the redo stack.
    /// Returns the snapshot the editor should restore (apply the
    /// `before` data). Returns `None` when the undo stack is empty.
    pub fn undo(&mut self) -> Option<&TerrainEditSnapshot> {
        let snapshot = self.undo.pop()?;
        self.redo.push(snapshot);
        self.redo.last()
    }

    /// Pop the most recent redo entry and move it back to the undo
    /// stack. Returns the snapshot the editor should restore (apply
    /// the `after` data). Returns `None` when the redo stack is empty.
    pub fn redo(&mut self) -> Option<&TerrainEditSnapshot> {
        let snapshot = self.redo.pop()?;
        self.undo.push(snapshot);
        self.undo.last()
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
/// Each `u32` carries 32 bits; the function copies the entire word
/// for every word that intersects the region. This keeps the
/// snapshot lossless without per-bit packing complications.
pub fn crop_hole_mask(mask: &HoleMask, region: TexelRect) -> Vec<u32> {
    let region = region.clip_to(mask.resolution());
    if region.is_empty() {
        return Vec::new();
    }
    let bits = mask.bits();
    let resolution = mask.resolution() as usize;
    let bits_per_row = resolution;
    let mut out = Vec::new();
    for y in region.y..region.y_end() {
        let row_start_bit = (y as usize) * bits_per_row + region.x as usize;
        let row_end_bit = row_start_bit + region.width as usize;
        let first_word = row_start_bit / 32;
        let last_word = row_end_bit.div_ceil(32);
        for word_idx in first_word..last_word {
            out.push(bits.get(word_idx).copied().unwrap_or(0));
        }
    }
    out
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
    fn crop_hole_mask_returns_words_intersecting_region() {
        let mut mask = HoleMask::new(8);
        mask.set_hole(2, 2, true).unwrap();
        mask.set_hole(3, 3, true).unwrap();
        let region = TexelRect::new(2, 2, 2, 2);
        let cropped = crop_hole_mask(&mask, region);
        // At least one word touched.
        assert!(!cropped.is_empty());
        // The packed bits include the set ones somewhere in the words.
        let any_set = cropped.iter().any(|w| *w != 0);
        assert!(any_set, "expected at least one set bit in cropped words");
    }

    #[test]
    fn tile_sample_data_borrows_tile_buffers() {
        use crate::data::HeightmapFormat;
        let tile = crate::data::TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: vec![0xFFu8; 17 * 17 * 2],
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(17),
            detail_density: Vec::new(),
        };
        let sample = tile_sample_data(&tile, HeightmapFormat::R16Unorm, 17);
        assert_eq!(sample.heightmap.len(), 17 * 17 * 2);
        assert_eq!(sample.format, HeightmapFormat::R16Unorm);
        assert_eq!(sample.resolution, 17);
        assert!(sample.hole_mask.is_some());
    }
}
