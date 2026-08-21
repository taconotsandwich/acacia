//! Shared clipmap grid index buffer.
//!
//! Spec the design notes §5 ("Geometry and Rendering"): the terrain
//! renderer draws concentric square *rings* of grid geometry centred
//! on the camera. Every ring is a `base_resolution × base_resolution`
//! grid of vertices — the *positions* differ per ring (driven by
//! `RingUniform.world_offset` and `RingUniform.cell_scale` consumed in
//! the WGSL vertex shader) but the *topology* is identical. That lets
//! every draw call against every ring reuse a single shared index
//! buffer, keyed by `base_resolution`.
//!
//! ## Layout
//!
//! For `base_resolution = N`, the vertex grid has `N × N` positions in
//! row-major order: vertex `(x, y)` has index `y * N + x`. The
//! `(N − 1) × (N − 1)` cells each emit two triangles, yielding
//! `6 * (N − 1) * (N − 1)` indices total.
//!
//! Triangle winding is counter-clockwise viewed from `+Y` (matching
//! the GBuffer pipeline's default `FrontFace::Ccw`). The pipeline
//! disables culling so winding does not gate visibility, but
//! consistent CCW order keeps the convention straight for any future
//! `cull_mode` change and matches what the shader-side normal
//! reconstruction expects.
//!
//! ## Index format
//!
//! When `N * N <= 65_536` the buffer is `u16`; otherwise `u32`. The
//! breakpoint matters because every byte of the index buffer pages
//! through the GPU on every draw — at `N = 256` (the spec's largest
//! suggested ring) the `u16` path is 295 KiB vs `u32`'s 590 KiB.
//!
//! ## Multi-resolution scenes
//!
//! Different terrains can ship different `base_resolution` values
//! (the per-terrain `Terrain3D::clipmap_base_resolution` field).
//! `TerrainRenderResources::grid_mesh_for` keeps a `HashMap<u32,
//! ClipmapGridMesh>` and lazily builds a mesh per distinct resolution
//! the first time the GBuffer / Shadow / Debug draw closures see it.

use acacia_gpu::{GpuDevice, GpuError};

/// Hard lower bound on `base_resolution`.
///
/// A single cell (one quad) is the minimum useful ring; values below
/// `2` produce no triangles. Constructors clamp inputs up to this
/// floor so a malformed `terrain.toml` cannot turn the draw loop
/// into a no-op silently.
pub const MIN_BASE_RESOLUTION: u32 = 2;

/// Hard upper bound on `base_resolution`.
///
/// `1024 * 1024 = ~1M` vertices per ring is already past any sane
/// clipmap configuration (the spec defaults to 64). Capping at this
/// limit bounds the worst-case index buffer to ~24 MiB (`u32` * 6 *
/// 1023^2). Constructors clamp inputs down so a malformed or
/// adversarial asset cannot drive an OOM-class allocation.
pub const MAX_BASE_RESOLUTION: u32 = 1024;

/// Threshold below which a `u16` index buffer is sufficient. Values
/// at-or-below this resolution keep every index in `[0, 0xFFFF]`.
/// `N = 256` gives `N * N = 65_536` vertices (indices `0..65535`)
/// which still fits.
const U16_MAX_BASE_RESOLUTION: u32 = 256;

/// Shared index buffer + metadata for a single clipmap base
/// resolution. One instance is shared across every ring draw that
/// matches `base_resolution`.
#[derive(Debug)]
pub struct ClipmapGridMesh {
    /// GPU index buffer. Allocated with `INDEX | COPY_DST` usage and
    /// initialised from CPU-side data — never mutated afterwards.
    pub index_buffer: acacia_gpu::api::Buffer,
    /// Number of indices in the buffer.
    /// `6 * (base_resolution - 1) * (base_resolution - 1)`.
    pub index_count: u32,
    /// Resolution this mesh was built for, after clamping.
    pub base_resolution: u32,
    /// `U16` for resolutions `<= 256`, `U32` for larger.
    pub index_format: acacia_gpu::api::IndexFormat,
}

impl ClipmapGridMesh {
    /// Build a shared grid index buffer for the given resolution.
    ///
    /// `base_resolution` is clamped to `MIN_BASE_RESOLUTION ..=
    /// MAX_BASE_RESOLUTION` — out-of-range inputs do not panic.
    pub fn build(gpu: &GpuDevice, base_resolution: u32) -> Result<Self, GpuError> {
        let resolution = base_resolution.clamp(MIN_BASE_RESOLUTION, MAX_BASE_RESOLUTION);
        let cells_per_edge = resolution - 1;
        let index_count = cells_per_edge * cells_per_edge * 6;

        if (resolution * resolution) <= 65_536 && resolution <= U16_MAX_BASE_RESOLUTION {
            let indices = build_u16_indices(resolution);
            debug_assert_eq!(indices.len(), index_count as usize);
            let index_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some("acacia.terrain.clipmap_grid_indices_u16"),
                contents: bytemuck::cast_slice(&indices),
                usage: acacia_gpu::api::BufferUsages::INDEX
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            })?;
            Ok(Self {
                index_buffer,
                index_count,
                base_resolution: resolution,
                index_format: acacia_gpu::api::IndexFormat::Uint16,
            })
        } else {
            let indices = build_u32_indices(resolution);
            debug_assert_eq!(indices.len(), index_count as usize);
            let index_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some("acacia.terrain.clipmap_grid_indices_u32"),
                contents: bytemuck::cast_slice(&indices),
                usage: acacia_gpu::api::BufferUsages::INDEX
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            })?;
            Ok(Self {
                index_buffer,
                index_count,
                base_resolution: resolution,
                index_format: acacia_gpu::api::IndexFormat::Uint32,
            })
        }
    }

    /// Bytes the index buffer occupies on the GPU. Useful for tests
    /// and memory-budget probes.
    pub fn index_byte_size(&self) -> u64 {
        let per_index: u64 = match self.index_format {
            acacia_gpu::api::IndexFormat::Uint16 => 2,
            acacia_gpu::api::IndexFormat::Uint32 => 4,
        };
        per_index * (self.index_count as u64)
    }
}

/// CPU-side index list for a row-major `N x N` vertex grid, `u16`
/// width. CCW winding viewed from `+Y`.
fn build_u16_indices(n: u32) -> Vec<u16> {
    let cells = (n - 1) as usize;
    let mut out = Vec::with_capacity(cells * cells * 6);
    for y in 0..(n - 1) {
        for x in 0..(n - 1) {
            let bl = (y * n + x) as u16;
            let br = (y * n + (x + 1)) as u16;
            let tl = ((y + 1) * n + x) as u16;
            let tr = ((y + 1) * n + (x + 1)) as u16;
            // Triangle 1: bl -> br -> tl (CCW from +Y)
            out.push(bl);
            out.push(br);
            out.push(tl);
            // Triangle 2: br -> tr -> tl (CCW from +Y)
            out.push(br);
            out.push(tr);
            out.push(tl);
        }
    }
    out
}

/// CPU-side index list for a row-major `N x N` vertex grid, `u32`
/// width. CCW winding viewed from `+Y`.
fn build_u32_indices(n: u32) -> Vec<u32> {
    let cells = (n - 1) as usize;
    let mut out = Vec::with_capacity(cells * cells * 6);
    for y in 0..(n - 1) {
        for x in 0..(n - 1) {
            let bl = y * n + x;
            let br = y * n + (x + 1);
            let tl = (y + 1) * n + x;
            let tr = (y + 1) * n + (x + 1);
            out.push(bl);
            out.push(br);
            out.push(tl);
            out.push(br);
            out.push(tr);
            out.push(tl);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/grid_mesh/mod.rs"]
mod tests;
