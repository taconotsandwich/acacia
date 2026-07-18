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
#[path = "undo/tests.rs"]
mod tests;
