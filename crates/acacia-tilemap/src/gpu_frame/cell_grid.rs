//! A tilemap's whole cell grid, resident in a GPU storage buffer.
//!
//! The grid mirrors `Tilemap2D::tiles()` row-major over the tilemap's bounds,
//! one `[tile_id, flags]` pair per cell. It is written only when the
//! tilemap's revision moves, with the rows the tilemap marked dirty since the
//! uploaded revision. A bounds change marks every row; a tilemap of another
//! history, a replaced or cloned component, is written in full.

use acacia_gpu::api::Buffer;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::{BufferDescriptor, BufferUsages};
use bytemuck::cast_slice;

use crate::tile_data::TileCell2D;
use crate::tilemap::Tilemap2D;
use crate::tilemap::dirty_marks::DirtyInvalidation;

use super::next_buffer_capacity;

/// Bytes of one grid cell.
pub(super) const CELL_BYTES: u64 = 8;

/// Cells converted per `write_buffer`, bounding the staging copy.
pub(super) const WRITE_CHUNK_CELLS: usize = 1 << 20;

/// Bound as storage, written by row, and read back by the tests.
const GRID_USAGES: BufferUsages = BufferUsages::STORAGE
    .union(BufferUsages::COPY_DST)
    .union(BufferUsages::COPY_SRC);

/// The largest storage binding `gpu` allows, in bytes.
pub(super) fn storage_binding_limit(gpu: &GpuDevice) -> u64 {
    let limits = gpu.limits();
    limits.max_storage_buffer_binding_size.min(limits.max_buffer_size)
}

/// The tilemap history and revision whose cells a grid buffer holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UploadedCells {
    history: u64,
    revision: u64,
}

pub(super) struct TilemapCellGrid {
    buffer: Option<Buffer>,
    capacity: u64,
    pub(super) buffer_revision: u64,
    uploaded: Option<UploadedCells>,
    /// Bytes a grid over the binding limit asked for, warned about once.
    pub(super) rejected_bytes: Option<u64>,
    pub(super) full_uploads: u64,
    /// Runs of dirty rows written.
    pub(super) row_writes: u64,
    /// Cells written, in full uploads and row runs together.
    pub(super) written_cells: u64,
}

impl TilemapCellGrid {
    pub(super) fn new() -> Self {
        Self {
            buffer: None,
            capacity: 0,
            buffer_revision: 0,
            uploaded: None,
            rejected_bytes: None,
            full_uploads: 0,
            row_writes: 0,
            written_cells: 0,
        }
    }

    pub(super) fn buffer(&self) -> &Buffer {
        self.buffer.as_ref().expect("cell grid synced before binding")
    }

    /// Bring the buffer up to `tilemap`'s cells. `false` when the grid is
    /// larger than `limit`, the largest storage binding the device allows;
    /// the tilemap can't draw then.
    pub(super) fn sync(
        &mut self,
        gpu: &GpuDevice,
        tilemap: &Tilemap2D,
        limit: u64,
        scratch: &mut Vec<[u32; 2]>,
    ) -> Result<bool, GpuError> {
        let cells = tilemap.tiles();
        let required = cells.len().max(1) as u64 * CELL_BYTES;
        if required > limit {
            if self.rejected_bytes != Some(required) {
                tracing::warn!(
                    required,
                    limit,
                    "tilemap cell grid exceeds the device's storage binding limit; not drawn"
                );
                self.rejected_bytes = Some(required);
            }
            return Ok(false);
        }
        self.rejected_bytes = None;

        if self.buffer.is_none() || self.capacity < required {
            let capacity = next_buffer_capacity(required).min(limit);
            self.buffer = Some(gpu.create_buffer(&BufferDescriptor::labeled(
                "acacia.render2d.tile_cells",
                capacity,
                GRID_USAGES,
            ))?);
            self.capacity = capacity;
            self.buffer_revision += 1;
            // Only a grown cell count outgrows the buffer, and growing the
            // bounds marks every row, so a new buffer is written in full.
        }

        let current = UploadedCells {
            history: tilemap.render_history(),
            revision: tilemap.content_revision(),
        };
        let rows = match self.uploaded {
            Some(uploaded) if uploaded.history == current.history => tilemap.render_rows_since(uploaded.revision),
            _ => DirtyInvalidation::All,
        };

        let buffer = self.buffer.as_ref().expect("allocated above");
        match rows {
            DirtyInvalidation::None => {}
            DirtyInvalidation::All => {
                let padding = [TileCell2D::EMPTY];
                let cells = if cells.is_empty() { &padding[..] } else { cells };
                write_cells(gpu, buffer, 0, cells, scratch)?;
                self.full_uploads += 1;
                self.written_cells += cells.len() as u64;
            }
            DirtyInvalidation::Keys(rows) => {
                // Marks since a bounds change are rows of the current bounds.
                let width = tilemap.cell_bounds().size().x as usize;
                for (first, end) in row_runs(&rows) {
                    let span = first as usize * width..end as usize * width;
                    self.written_cells += span.len() as u64;
                    write_cells(gpu, buffer, span.start, &cells[span], scratch)?;
                    self.row_writes += 1;
                }
            }
        }
        self.uploaded = Some(current);
        Ok(true)
    }
}

/// Contiguous `[first, end)` runs of the ascending `rows`.
pub(super) fn row_runs(rows: &[u32]) -> impl Iterator<Item = (u32, u32)> + '_ {
    let mut index = 0;
    std::iter::from_fn(move || {
        let first = *rows.get(index)?;
        let mut end = first + 1;
        index += 1;
        while rows.get(index) == Some(&end) {
            end += 1;
            index += 1;
        }
        Some((first, end))
    })
}

/// Write `cells` into the grid starting at cell `first_cell`, converting
/// through `scratch` one bounded chunk at a time.
fn write_cells(
    gpu: &GpuDevice,
    buffer: &Buffer,
    first_cell: usize,
    cells: &[TileCell2D],
    scratch: &mut Vec<[u32; 2]>,
) -> Result<(), GpuError> {
    let mut offset = first_cell as u64 * CELL_BYTES;
    for chunk in cells.chunks(WRITE_CHUNK_CELLS) {
        scratch.clear();
        scratch.extend(chunk.iter().map(|cell| cell.gpu_words()));
        gpu.write_buffer(buffer, offset, cast_slice(scratch.as_slice()))?;
        offset += chunk.len() as u64 * CELL_BYTES;
    }
    Ok(())
}
