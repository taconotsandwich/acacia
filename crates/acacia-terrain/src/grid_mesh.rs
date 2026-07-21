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
//! (the per-terrain `Terrain::clipmap_base_resolution` field).
//! `TerrainRenderResources::grid_mesh_for` keeps a `HashMap<u32,
//! ClipmapGridMesh>` and lazily builds a mesh per distinct resolution
//! the first time the GBuffer / Shadow / Debug draw closures see it.

use wgpu::util::DeviceExt;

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
    pub index_buffer: wgpu::Buffer,
    /// Number of indices in the buffer.
    /// `6 * (base_resolution - 1) * (base_resolution - 1)`.
    pub index_count: u32,
    /// Resolution this mesh was built for, after clamping.
    pub base_resolution: u32,
    /// `U16` for resolutions `<= 256`, `U32` for larger.
    pub index_format: wgpu::IndexFormat,
}

impl ClipmapGridMesh {
    /// Build a shared grid index buffer for the given resolution.
    ///
    /// `base_resolution` is clamped to `MIN_BASE_RESOLUTION ..=
    /// MAX_BASE_RESOLUTION` — out-of-range inputs do not panic.
    pub fn build(device: &wgpu::Device, base_resolution: u32) -> Self {
        let resolution = base_resolution.clamp(MIN_BASE_RESOLUTION, MAX_BASE_RESOLUTION);
        let cells_per_edge = resolution - 1;
        let index_count = cells_per_edge * cells_per_edge * 6;

        if (resolution * resolution) <= 65_536 && resolution <= U16_MAX_BASE_RESOLUTION {
            let indices = build_u16_indices(resolution);
            debug_assert_eq!(indices.len(), index_count as usize);
            let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("acacia.terrain.clipmap_grid_indices_u16"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            });
            Self {
                index_buffer,
                index_count,
                base_resolution: resolution,
                index_format: wgpu::IndexFormat::Uint16,
            }
        } else {
            let indices = build_u32_indices(resolution);
            debug_assert_eq!(indices.len(), index_count as usize);
            let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("acacia.terrain.clipmap_grid_indices_u32"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            });
            Self {
                index_buffer,
                index_count,
                base_resolution: resolution,
                index_format: wgpu::IndexFormat::Uint32,
            }
        }
    }

    /// Bytes the index buffer occupies on the GPU. Useful for tests
    /// and memory-budget probes.
    pub fn index_byte_size(&self) -> u64 {
        let per_index: u64 = match self.index_format {
            wgpu::IndexFormat::Uint16 => 2,
            wgpu::IndexFormat::Uint32 => 4,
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
mod tests {
    use super::*;

    // ----- CPU-only tests -------------------------------------------------

    #[test]
    fn u16_index_count_for_default_resolution() {
        // base_resolution = 64 -> 63 * 63 * 6 = 23_814 indices.
        let indices = build_u16_indices(64);
        assert_eq!(indices.len(), 63 * 63 * 6);
        assert_eq!(indices.len(), 23_814);
    }

    #[test]
    fn u16_index_count_for_minimal_resolution() {
        // base_resolution = 2 -> 1 * 1 * 6 = 6 indices, one quad.
        let indices = build_u16_indices(2);
        assert_eq!(indices.len(), 6);
        // First triangle: 0, 1, 2  (bl, br, tl)
        assert_eq!(indices[0..3], [0, 1, 2]);
        // Second triangle: 1, 3, 2  (br, tr, tl)
        assert_eq!(indices[3..6], [1, 3, 2]);
    }

    #[test]
    fn u32_index_count_for_large_resolution() {
        // base_resolution = 512 -> 511 * 511 * 6 = 1_566_726 indices.
        // Past the u16 cap (65_536 vertices = N=256), must use u32.
        let indices = build_u32_indices(512);
        assert_eq!(indices.len(), 511 * 511 * 6);
        // Sanity: the largest index produced is `512 * 512 - 1 = 262_143`
        // — well past `u16::MAX` (65_535).
        assert!(*indices.iter().max().unwrap() > u16::MAX as u32);
    }

    #[test]
    fn ccw_winding_consistent_per_quad() {
        // For the single-quad case the winding is the literal pattern
        // documented in the file header. For larger resolutions every
        // quad must repeat that pattern.
        let n: u32 = 3;
        let indices = build_u16_indices(n);
        // Two triangles per quad, four quads in a 3x3 grid.
        assert_eq!(indices.len(), 2 * 2 * 6);
        for cell_y in 0..(n - 1) {
            for cell_x in 0..(n - 1) {
                let bl = (cell_y * n + cell_x) as u16;
                let br = (cell_y * n + (cell_x + 1)) as u16;
                let tl = ((cell_y + 1) * n + cell_x) as u16;
                let tr = ((cell_y + 1) * n + (cell_x + 1)) as u16;
                let offset = (cell_y * (n - 1) + cell_x) as usize * 6;
                assert_eq!(indices[offset], bl);
                assert_eq!(indices[offset + 1], br);
                assert_eq!(indices[offset + 2], tl);
                assert_eq!(indices[offset + 3], br);
                assert_eq!(indices[offset + 4], tr);
                assert_eq!(indices[offset + 5], tl);
            }
        }
    }

    // ----- Real-adapter tests --------------------------------------------

    fn try_device() -> Option<wgpu::Device> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok()?;
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let (device, _queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("acacia.terrain.grid_mesh.test.device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            }))
            .ok()?;
        Some(device)
    }

    #[test]
    fn build_default_resolution_on_real_adapter() {
        let Some(device) = try_device() else {
            eprintln!("skipping: no real wgpu adapter available");
            return;
        };
        let mesh = ClipmapGridMesh::build(&device, 64);
        assert_eq!(mesh.base_resolution, 64);
        assert_eq!(mesh.index_count, 63 * 63 * 6);
        assert_eq!(mesh.index_format, wgpu::IndexFormat::Uint16);
        assert_eq!(mesh.index_byte_size(), 2 * 23_814);
    }

    #[test]
    fn build_clamps_zero_resolution_up_to_minimum() {
        let Some(device) = try_device() else {
            eprintln!("skipping: no real wgpu adapter available");
            return;
        };
        let mesh = ClipmapGridMesh::build(&device, 0);
        assert_eq!(mesh.base_resolution, MIN_BASE_RESOLUTION);
        assert_eq!(mesh.index_count, 6);
    }

    #[test]
    fn build_clamps_one_resolution_up_to_minimum() {
        let Some(device) = try_device() else {
            eprintln!("skipping: no real wgpu adapter available");
            return;
        };
        let mesh = ClipmapGridMesh::build(&device, 1);
        assert_eq!(mesh.base_resolution, MIN_BASE_RESOLUTION);
    }

    #[test]
    fn build_clamps_excessive_resolution_down_to_maximum() {
        let Some(device) = try_device() else {
            eprintln!("skipping: no real wgpu adapter available");
            return;
        };
        let mesh = ClipmapGridMesh::build(&device, 10_000);
        assert_eq!(mesh.base_resolution, MAX_BASE_RESOLUTION);
    }

    #[test]
    fn build_picks_u32_format_past_u16_capacity() {
        let Some(device) = try_device() else {
            eprintln!("skipping: no real wgpu adapter available");
            return;
        };
        // N = 257 -> 257^2 = 66_049 vertices, past u16's 65_535 cap.
        let mesh = ClipmapGridMesh::build(&device, 257);
        assert_eq!(mesh.index_format, wgpu::IndexFormat::Uint32);
        assert_eq!(mesh.index_byte_size(), 4 * mesh.index_count as u64);
    }

    #[test]
    fn build_picks_u16_format_at_exactly_256_resolution() {
        let Some(device) = try_device() else {
            eprintln!("skipping: no real wgpu adapter available");
            return;
        };
        // N = 256 -> 256^2 = 65_536 vertices. Max index = 65_535 fits u16.
        let mesh = ClipmapGridMesh::build(&device, 256);
        assert_eq!(mesh.index_format, wgpu::IndexFormat::Uint16);
        assert_eq!(mesh.index_byte_size(), 2 * mesh.index_count as u64);
    }
}
