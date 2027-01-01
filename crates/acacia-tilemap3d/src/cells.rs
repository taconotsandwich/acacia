//! Tilemap3D cells: [`TileCell3D`], the 16x16x16 [`Chunk3D`] that holds
//! them, and [`TileData3D`], the sparse grid of chunks with cell bounds that
//! grow.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{BoundsInt, Vector3Int};
use std::collections::HashMap;

use glam::IVec3;

use super::orientation::CellOrientation;

/// Cells per chunk edge.
pub const CHUNK_SIZE: i32 = 16;

const OCCUPIED_BIT: u64 = 1 << 32;
const ORIENTATION_SHIFT: u32 = 33;

/// One Tilemap3D cell: a tile id and an orientation, packed like the 2D
/// `TileCell2D`. The low 32 bits are the tile id, bit 32
/// marks the cell occupied and bits 33 to 37 hold the orientation index.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct TileCell3D(u64);

impl TileCell3D {
    pub const EMPTY: Self = Self(0);

    pub const fn new(tile_id: u32, orientation: CellOrientation) -> Self {
        Self(tile_id as u64 | OCCUPIED_BIT | (orientation.index() as u64) << ORIENTATION_SHIFT)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn tile_id(self) -> Option<u32> {
        if self.0 & OCCUPIED_BIT == 0 {
            None
        } else {
            Some(self.0 as u32)
        }
    }

    /// The cell's orientation; the identity for an empty cell.
    pub fn orientation(self) -> CellOrientation {
        CellOrientation::new((self.0 >> ORIENTATION_SHIFT) as u8).expect("a packed cell holds a valid orientation")
    }
}

/// The chunk that holds `cell`: `cell.div_euclid(16)` on every axis.
pub fn chunk_key(cell: IVec3) -> IVec3 {
    cell.div_euclid(IVec3::splat(CHUNK_SIZE))
}

/// `cell`'s index inside its chunk, `x + 16 * (y + 16 * z)` of its local
/// position.
pub fn local_index(cell: IVec3) -> u16 {
    let local = cell.rem_euclid(IVec3::splat(CHUNK_SIZE));
    (local.x + CHUNK_SIZE * (local.y + CHUNK_SIZE * local.z)) as u16
}

/// The cell at `local` inside chunk `key`; the inverse of [`chunk_key`] and
/// [`local_index`].
pub fn chunk_cell(key: IVec3, local: u16) -> IVec3 {
    let local = i32::from(local);
    let offset = IVec3::new(
        local % CHUNK_SIZE,
        local / CHUNK_SIZE % CHUNK_SIZE,
        local / (CHUNK_SIZE * CHUNK_SIZE),
    );
    key * CHUNK_SIZE + offset
}

/// The cells of chunk `key`, cut at `i32::MAX` for the last chunk on an
/// axis, which no box reaches past.
fn chunk_box(key: IVec3) -> BoundsInt {
    let origin = key * CHUNK_SIZE;
    BoundsInt::try_from_min_max(
        origin.to_script(),
        origin.saturating_add(IVec3::splat(CHUNK_SIZE)).to_script(),
    )
    .expect("a chunk's cells up to i32::MAX form a box")
}

/// The occupied cells of one 16x16x16 block, sorted by local index.
#[derive(Debug, Clone, Default)]
pub struct Chunk3D {
    cells: Vec<(u16, TileCell3D)>,
    revision: u64,
}

impl Chunk3D {
    /// The occupied cells as `(local index, cell)`, sorted by local index.
    pub fn cells(&self) -> &[(u16, TileCell3D)] {
        &self.cells
    }

    /// The [`TileData3D::revision`] of the chunk's last change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn get(&self, local: u16) -> TileCell3D {
        self.cells
            .binary_search_by_key(&local, |&(index, _)| index)
            .map_or(TileCell3D::EMPTY, |i| self.cells[i].1)
    }

    /// Write `cell` at `local` (an empty cell removes the entry) and report
    /// whether the chunk changed.
    fn set(&mut self, local: u16, cell: TileCell3D) -> bool {
        match self.cells.binary_search_by_key(&local, |&(index, _)| index) {
            Ok(i) if cell.is_empty() => {
                self.cells.remove(i);
                true
            }
            Ok(i) => std::mem::replace(&mut self.cells[i].1, cell) != cell,
            Err(_) if cell.is_empty() => false,
            Err(i) => {
                self.cells.insert(i, (local, cell));
                true
            }
        }
    }
}

/// Cells a [`TileData3D`], or the [`Tilemap3D`](crate::Tilemap3D) that
/// edits one, cannot take.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TilemapBoundsError3D {
    /// Growing `bounds` to hold `cell` overflows `i32`.
    #[error("cell ({}, {}, {}) is too far from tilemap bounds {bounds} to grow them", .cell.x, .cell.y, .cell.z)]
    Overflow { bounds: BoundsInt, cell: Vector3Int },
    /// The chunks that filling `area` needs cannot be allocated.
    #[error("cannot allocate the chunks of tilemap area {area}")]
    Allocation { area: BoundsInt },
}

/// A sparse grid of [`TileCell3D`] in 16x16x16 chunks, with cell bounds that
/// grow.
///
/// Only chunks that held a cell exist. Setting a tile outside
/// [`Self::cell_bounds`] grows them to hold it, and every cell outside them
/// reads as empty. A chunk that empties stays allocated until
/// [`Self::compress_bounds`], so paint-erase-paint does not churn.
///
/// Each change bumps [`Self::revision`] and stamps the chunks it touched
/// with it, so a consumer that remembers a chunk's revision can tell when to
/// rebuild it. Equality compares the bounds and the occupied cells only.
#[derive(Debug, Clone, Default)]
pub struct TileData3D {
    chunks: HashMap<IVec3, Chunk3D>,
    bounds: BoundsInt,
    used: usize,
    revision: u64,
}

impl PartialEq for TileData3D {
    fn eq(&self, other: &Self) -> bool {
        self.bounds == other.bounds
            && self.used == other.used
            && self
                .chunks
                .iter()
                .filter(|(_, chunk)| !chunk.is_empty())
                .all(|(key, chunk)| other.chunks.get(key).is_some_and(|o| o.cells == chunk.cells))
    }
}

impl TileData3D {
    /// Empty cells and an empty box at the origin.
    pub fn new() -> Self {
        Self::default()
    }

    /// The box of cells that can hold a tile.
    pub fn cell_bounds(&self) -> BoundsInt {
        self.bounds
    }

    /// The number of occupied cells.
    pub fn used_cell_count(&self) -> usize {
        self.used
    }

    /// The change counter: bumped by every edit that changes a cell, the
    /// bounds or the allocated chunks.
    pub(crate) fn content_revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn chunk_by_key(&self, key: IVec3) -> Option<&Chunk3D> {
        self.chunks.get(&key)
    }

    /// The allocated chunk keys, sorted by `(x, y, z)`.
    pub(crate) fn chunk_keys(&self) -> Vec<IVec3> {
        let mut keys: Vec<IVec3> = self.chunks.keys().copied().collect();
        keys.sort_unstable_by_key(|key| key.to_array());
        keys
    }

    /// Every occupied cell and its tile, chunk by chunk in [`Self::chunk_keys`]
    /// order and by local index inside a chunk.
    pub fn get_used_cells(&self) -> impl Iterator<Item = (Vector3Int, TileCell3D)> + '_ {
        self.chunk_keys().into_iter().flat_map(move |key| {
            self.chunks[&key]
                .cells
                .iter()
                .map(move |&(local, cell)| (chunk_cell(key, local).to_script(), cell))
        })
    }

    /// The occupied cells that hold `tile_id`, in [`Self::get_used_cells`] order.
    pub(crate) fn used_cells_by_tile(&self, tile_id: u32) -> impl Iterator<Item = Vector3Int> + '_ {
        self.get_used_cells()
            .filter(move |(_, cell)| cell.tile_id() == Some(tile_id))
            .map(|(cell, _)| cell)
    }

    /// The tile at `cell`; empty outside the bounds.
    pub fn get_tile(&self, cell: Vector3Int) -> TileCell3D {
        self.chunks
            .get(&chunk_key(cell.to_glam()))
            .map_or(TileCell3D::EMPTY, |chunk| chunk.get(local_index(cell.to_glam())))
    }

    /// Set the tile at `cell` and report whether the cell changed. A tile
    /// outside the bounds grows them to hold it; clearing a cell outside
    /// them changes nothing. Fails, leaving the data unchanged, only when
    /// the grown bounds overflow `i32`.
    pub fn set_tile(&mut self, cell: Vector3Int, tile: TileCell3D) -> Result<bool, TilemapBoundsError3D> {
        if !self.bounds.contains(cell) {
            if tile.is_empty() {
                return Ok(false);
            }
            // Cells outside the bounds are empty, so the write below
            // changes the cell and bumps the revision.
            self.bounds = self.grown_bounds(cell.to_glam())?;
        }
        let stamp = self.revision + 1;
        let changed = self.write(cell.to_glam(), tile, stamp);
        if changed {
            self.revision = stamp;
        }
        Ok(changed)
    }

    /// Set every cell of `area` to `tile` and report whether any cell
    /// changed. Filling grows the bounds to hold `area`; clearing only
    /// touches the cells inside the bounds. Fails, leaving the data
    /// unchanged, when the grown bounds overflow `i32` or the chunks the
    /// fill needs cannot be allocated.
    pub fn box_fill(&mut self, area: BoundsInt, tile: TileCell3D) -> Result<bool, TilemapBoundsError3D> {
        if area.is_empty() {
            return Ok(false);
        }
        let area = if tile.is_empty() {
            area.intersect(self.bounds)
        } else {
            let grown = self.grown_bounds(area.min().to_glam())?;
            let last = area.max().to_glam() - IVec3::ONE;
            let grown = grown
                .encapsulate(last.to_script())
                .ok_or(TilemapBoundsError3D::Overflow {
                    bounds: self.bounds,
                    cell: last.to_script(),
                })?;
            let fresh = self
                .reserve_fill(area)
                .ok_or(TilemapBoundsError3D::Allocation { area })?;
            self.chunks.extend(fresh);
            // A cell the bounds gain is empty, so filling it changes it.
            self.bounds = grown;
            area
        };
        let stamp = self.revision + 1;
        let mut changed = false;
        for cell in area.cells() {
            changed |= self.write(cell.to_glam(), tile, stamp);
        }
        if changed {
            self.revision = stamp;
        }
        Ok(changed)
    }

    /// Empty every cell, keeping the bounds and the allocated chunks, and
    /// report whether any cell changed.
    pub(crate) fn clear_cells(&mut self) -> bool {
        if self.used == 0 {
            return false;
        }
        self.revision += 1;
        for chunk in self.chunks.values_mut().filter(|chunk| !chunk.is_empty()) {
            chunk.cells.clear();
            chunk.revision = self.revision;
        }
        self.used = 0;
        true
    }

    /// Set the bounds to `bounds`, removing the cells outside them, and
    /// report whether anything changed. Chunks that empty stay allocated.
    pub fn resize_bounds(&mut self, bounds: BoundsInt) -> bool {
        if bounds == self.bounds {
            return false;
        }
        self.bounds = bounds;
        self.revision += 1;
        let stamp = self.revision;
        let mut removed = 0;
        for (&key, chunk) in &mut self.chunks {
            let before = chunk.cells.len();
            chunk
                .cells
                .retain(|&(local, _)| bounds.contains(chunk_cell(key, local).to_script()));
            if chunk.cells.len() != before {
                removed += before - chunk.cells.len();
                chunk.revision = stamp;
            }
        }
        self.used -= removed;
        true
    }

    /// Shrink the bounds to the smallest box that holds every tile, or to
    /// the empty box at the origin when no cell holds one, free the empty
    /// chunks, and report whether anything changed.
    pub fn compress_bounds(&mut self) -> bool {
        let before = self.chunks.len();
        self.chunks.retain(|_, chunk| !chunk.is_empty());
        let freed = self.chunks.len() != before;
        let used = self.get_used_cells().fold(BoundsInt::default(), |used, (cell, _)| {
            used.encapsulate(cell)
                .expect("a box inside the bounds is representable")
        });
        let resized = used != self.bounds;
        self.bounds = used;
        if freed || resized {
            self.revision += 1;
        }
        freed || resized
    }

    /// Stamp every allocated chunk with a new revision, for changes that
    /// move every cell (cell size, anchor, a reloaded tileset).
    pub(crate) fn touch_all(&mut self) {
        self.revision += 1;
        for chunk in self.chunks.values_mut() {
            chunk.revision = self.revision;
        }
    }

    /// Take `data`'s bounds and cells, stamped past both revisions so every
    /// consumer of either rebuilds.
    pub(crate) fn replace_with(&mut self, data: &TileData3D) {
        let revision = self.revision.max(data.revision);
        *self = data.clone();
        self.revision = revision;
        self.touch_all();
    }

    fn grown_bounds(&self, cell: IVec3) -> Result<BoundsInt, TilemapBoundsError3D> {
        self.bounds
            .encapsulate(cell.to_script())
            .ok_or(TilemapBoundsError3D::Overflow {
                bounds: self.bounds,
                cell: cell.to_script(),
            })
    }

    /// Reserve every chunk entry and chunk cell that filling `area` with a
    /// tile needs, so the fill cannot allocate, and return the empty chunks
    /// it adds. `None`, with no cell or chunk changed, when the allocator
    /// refuses them: a script picks the area.
    fn reserve_fill(&mut self, area: BoundsInt) -> Option<Vec<(IVec3, Chunk3D)>> {
        let first = chunk_key(area.min().to_glam());
        let keys = BoundsInt::try_from_min_max(
            first.to_script(),
            (chunk_key(area.max().to_glam() - IVec3::ONE) + IVec3::ONE).to_script(),
        )
        .expect("the chunk keys of a box form a box");
        // Counted from the smaller side, so a small fill on a large map
        // stays as cheap as its cells.
        let present = if keys.cell_count() <= self.chunks.len() {
            keys.cells()
                .filter(|key| self.chunks.contains_key(&key.to_glam()))
                .count()
        } else {
            self.chunks
                .keys()
                .filter(|&&key| keys.contains(key.to_script()))
                .count()
        };
        // `cell_count` saturates, so a key count past `usize` asks for more
        // than any reservation can give.
        let missing = keys.cell_count() - present;
        self.chunks.try_reserve(missing).ok()?;
        let mut fresh = Vec::new();
        fresh.try_reserve_exact(missing).ok()?;
        for key in keys.cells().map(|key| key.to_glam()) {
            let covered = area.intersect(chunk_box(key)).cell_count();
            match self.chunks.get_mut(&key) {
                Some(chunk) => {
                    let inside = chunk
                        .cells
                        .iter()
                        .filter(|&&(local, _)| area.contains(chunk_cell(key, local).to_script()))
                        .count();
                    chunk.cells.try_reserve_exact(covered - inside).ok()?;
                }
                None => {
                    let mut chunk = Chunk3D::default();
                    chunk.cells.try_reserve_exact(covered).ok()?;
                    fresh.push((key, chunk));
                }
            }
        }
        Some(fresh)
    }

    /// Apply a batch of cell writes atomically: bounds growth and chunk/cell
    /// reservations are checked up front, so an overflow or allocation failure
    /// leaves every cell and bound unchanged.
    pub(crate) fn apply_batch(&mut self, writes: &[(IVec3, TileCell3D)]) -> Result<bool, TilemapBoundsError3D> {
        let mut grown = self.bounds;
        let mut by_chunk: std::collections::BTreeMap<(i32, i32, i32), Vec<u16>> = std::collections::BTreeMap::new();
        for &(cell, tile) in writes {
            if !tile.is_empty() {
                grown = grown
                    .encapsulate(cell.to_script())
                    .ok_or(TilemapBoundsError3D::Overflow {
                        bounds: self.bounds,
                        cell: cell.to_script(),
                    })?;
                let key = chunk_key(cell);
                let local = local_index(cell);
                let list = by_chunk.entry((key.x, key.y, key.z)).or_default();
                if !list.contains(&local) {
                    list.push(local);
                }
            }
        }

        let missing = by_chunk
            .keys()
            .filter(|&&(x, y, z)| !self.chunks.contains_key(&IVec3::new(x, y, z)))
            .count();
        self.chunks
            .try_reserve(missing)
            .map_err(|_| TilemapBoundsError3D::Allocation { area: grown })?;
        let mut fresh = Vec::new();
        fresh
            .try_reserve_exact(missing)
            .map_err(|_| TilemapBoundsError3D::Allocation { area: grown })?;

        for ((x, y, z), locals) in by_chunk {
            let key = IVec3::new(x, y, z);
            match self.chunks.get_mut(&key) {
                Some(chunk) => {
                    let needed = locals.iter().filter(|&&local| chunk.get(local).is_empty()).count();
                    chunk
                        .cells
                        .try_reserve_exact(needed)
                        .map_err(|_| TilemapBoundsError3D::Allocation { area: grown })?;
                }
                None => {
                    let mut chunk = Chunk3D::default();
                    chunk
                        .cells
                        .try_reserve_exact(locals.len())
                        .map_err(|_| TilemapBoundsError3D::Allocation { area: grown })?;
                    fresh.push((key, chunk));
                }
            }
        }

        self.chunks.extend(fresh);
        self.bounds = grown;
        let stamp = self.revision + 1;
        let mut changed = false;
        for &(cell, tile) in writes {
            changed |= self.write(cell, tile, stamp);
        }
        if changed {
            self.revision = stamp;
        }
        Ok(changed)
    }

    /// Write one cell inside the bounds, stamping its chunk when it changes.
    fn write(&mut self, cell: IVec3, tile: TileCell3D, stamp: u64) -> bool {
        let key = chunk_key(cell);
        let chunk = if tile.is_empty() {
            match self.chunks.get_mut(&key) {
                Some(chunk) => chunk,
                None => return false,
            }
        } else {
            self.chunks.entry(key).or_default()
        };
        let was_empty = chunk.get(local_index(cell)).is_empty();
        if !chunk.set(local_index(cell), tile) {
            return false;
        }
        chunk.revision = stamp;
        match (was_empty, tile.is_empty()) {
            (true, false) => self.used += 1,
            (false, true) => self.used -= 1,
            _ => {}
        }
        true
    }
}
