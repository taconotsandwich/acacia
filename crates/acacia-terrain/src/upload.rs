//! Tile-texture GPU upload.
//!
//! Spec the design notes §5 plus the §14 file-tree entry for
//! `upload.rs`. The render pass reads tile heightmaps, splatmaps, and
//! the layer textures as texture arrays. Each tile slot is one layer
//! index into the corresponding texture array. The streaming system
//! decides which tile occupies which slot (the streaming/asset
//! integration that wires slot reuse lives with slice 6+).
//!
//! Slice 5b ships allocation and upload helpers that use [`GpuDevice`].
//! Texture lifetimes remain owned by [`TerrainGpuTextures`].
//!
//! Two design choices documented here:
//! - **Heightmap format on GPU**: this slice uploads as `R16Unorm` or
//!   `R32Float` to match the source format. `R16Unorm` saves memory
//!   (the spec's preferred default) and decodes via `height_range`
//!   in the shader; `R32Float` lets the shader read absolute heights
//!   without remapping.
//! - **Splatmap format on GPU**: always `Rgba8Unorm` — one splatmap
//!   per slot, four layer channels per splatmap, up to 4 slots per
//!   tile = 16 layers total (spec §3 "Splatmap Format").

use acacia_gpu::api::{
    Extent3d, Texture, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDimension,
};
use acacia_gpu::GpuDevice;

use crate::components::TexelRect;
use crate::data::HeightmapFormat;

/// Spec §3 "Splatmap Format" maxima: 4 splatmap chunks per tile,
/// each chunk packing 4 RGBA layer weights -> 16 material layers
/// per terrain. The GPU storage reserves this many array layers
/// per tile so every chunk has somewhere to land without
/// reallocating.
pub const SPLATMAP_CHUNKS_PER_TILE: u32 = 4;

/// Compute the array-layer index for `(tile_slot, chunk_index)`.
/// Chunk 0 of tile slot 5 lives at array layer 20; chunk 3 of
/// slot 5 lives at layer 23. The shader's slot lookup multiplies
/// by [`SPLATMAP_CHUNKS_PER_TILE`] and adds the chunk index.
pub fn splatmap_layer_index(tile_slot: u32, chunk_index: u32) -> u32 {
    tile_slot * SPLATMAP_CHUNKS_PER_TILE + chunk_index
}

/// GPU resources for a single terrain's tile texture arrays.
///
/// The textures are sized at allocation time for the maximum number
/// of resident tiles + the per-tile resolution. The streaming system
/// uploads / evicts tile data by writing into specific array slots
/// rather than reallocating textures.
#[derive(Debug)]
pub struct TerrainGpuTextures {
    pub heightmap: Texture,
    pub splatmap: Texture,
    pub layer_albedo: Texture,
    pub layer_normal: Texture,
    /// Per-tile precomputed world-space normal map (spec §5 / §11
    /// `TERRAIN_PRECOMPUTED_NORMALS`). One array layer per tile slot,
    /// sized like the heightmap. `Rgba8Unorm` — the vertex shader
    /// decodes `(rgb * 2.0 - 1.0)` into a unit vector. A tile slot is
    /// exposed to rendering only after its required normal map has
    /// uploaded successfully.
    pub terrain_normal: Texture,
    /// Capacity (max array slots) reserved at allocation time.
    pub tile_capacity: u32,
    /// Per-tile heightmap resolution (vertices per edge).
    pub heightmap_resolution: u32,
    /// Per-tile splatmap resolution.
    pub splatmap_resolution: u32,
    /// Layer texture resolution (per layer slot).
    pub layer_resolution: u32,
    /// Heightmap format the layout was allocated for.
    pub heightmap_format: HeightmapFormat,
    /// Number of mip levels reserved on the heightmap texture.
    /// `1` means GPU mip streaming is disabled; higher values let
    /// the upload system write coarser mips for distant tiles.
    pub heightmap_mip_count: u32,
}

/// Allocation parameters for [`allocate_terrain_textures`].
#[derive(Debug, Clone, Copy)]
pub struct TerrainGpuAllocation {
    /// Maximum number of tiles that can be resident at once. Each
    /// occupies one slot in each of `heightmap` and `splatmap`.
    pub tile_capacity: u32,
    pub heightmap_resolution: u32,
    pub splatmap_resolution: u32,
    /// Per-layer texture resolution. Per spec layers are pre-baked at
    /// import time so this is typically 1024 or 2048.
    pub layer_resolution: u32,
    /// Max layer count (= number of slots in the albedo/normal texture
    /// arrays). Capped at [`crate::data::TerrainData::MAX_LAYERS`]
    /// by the caller.
    pub layer_capacity: u32,
    pub heightmap_format: HeightmapFormat,
    /// Number of mip levels reserved on the heightmap texture
    /// (`1..=heightmap_mip_levels_for(heightmap_resolution)`).
    /// `1` disables GPU mip streaming. Higher values let the
    /// streaming system upload coarser mips for distant tiles and
    /// refine to mip 0 as the camera approaches. The splatmap /
    /// layer textures are intentionally single-mip — fragment
    /// derivative-based mip selection isn't useful for splatmaps
    /// (each layer is sampled at a per-pixel rate) and the spec
    /// reserves it for the heightmap only.
    pub heightmap_mip_levels: u32,
}

/// Number of natural mip levels available for a `resolution`-edge
/// heightmap, i.e. `floor(log2(resolution)) + 1`. Used by the
/// allocator to cap the requested mip count to something physically
/// representable. Returns `1` for `resolution <= 1` (a 1x1 texture
/// has exactly one mip).
pub fn heightmap_mip_levels_for(resolution: u32) -> u32 {
    if resolution <= 1 {
        return 1;
    }
    // `(31 - leading_zeros)` is `floor(log2)`; plus one for the level-0
    // mip itself. `+1` because we want the count, not the highest level
    // index.
    (31 - resolution.leading_zeros()) + 1
}

/// Allocate the texture arrays a terrain needs. Returns `Err` if any
/// dimension is out of wgpu's per-platform limits (the caller should
/// reduce tile_capacity or resolution).
pub fn allocate_terrain_textures(
    gpu: &GpuDevice,
    alloc: TerrainGpuAllocation,
) -> Result<TerrainGpuTextures, UploadError> {
    if alloc.tile_capacity == 0 {
        return Err(UploadError::ZeroCapacity);
    }
    if alloc.layer_capacity == 0 {
        return Err(UploadError::ZeroCapacity);
    }
    let max_layers = gpu.limits().max_texture_array_layers;
    if alloc.tile_capacity > max_layers {
        return Err(UploadError::TooManyArrayLayers {
            requested: alloc.tile_capacity,
            max: max_layers,
        });
    }
    if alloc.layer_capacity > max_layers {
        return Err(UploadError::TooManyArrayLayers {
            requested: alloc.layer_capacity,
            max: max_layers,
        });
    }

    // Clamp the requested mip count to the natural log2 ceiling and
    // a minimum of 1 — a heightmap can never have zero mips, and
    // requesting more than `floor(log2(res)) + 1` would let wgpu
    // allocate empty mip levels we'd never upload.
    let natural_mips = heightmap_mip_levels_for(alloc.heightmap_resolution);
    let heightmap_mip_count = alloc.heightmap_mip_levels.max(1).min(natural_mips);

    let heightmap = gpu.create_texture(&TextureDescriptor {
        label: Some("acacia.terrain.heightmap"),
        size: Extent3d {
            width: alloc.heightmap_resolution,
            height: alloc.heightmap_resolution,
            depth_or_array_layers: alloc.tile_capacity,
        },
        mip_level_count: heightmap_mip_count,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: heightmap_texture_format(alloc.heightmap_format),
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    })?;

    // Splatmap layout reserves 4 array layers per tile so a single
    // terrain can carry the spec's maximum of 16 material layers
    // (4 splatmap chunks * 4 RGBA channels). Tile T's chunks live
    // in array layers `T * SPLATMAP_CHUNKS_PER_TILE ..
    // T * SPLATMAP_CHUNKS_PER_TILE + 3`. The shader currently
    // samples chunk 0 only; the upload system already writes every
    // chunk so the data is GPU-resident and ready for the shader-
    // side extension.
    let splatmap = gpu.create_texture(&TextureDescriptor {
        label: Some("acacia.terrain.splatmap"),
        size: Extent3d {
            width: alloc.splatmap_resolution,
            height: alloc.splatmap_resolution,
            depth_or_array_layers: alloc.tile_capacity * SPLATMAP_CHUNKS_PER_TILE,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    })?;

    // FORMAT COUPLING: these texture formats are pinned by
    // `crate::pipeline::terrain_texture_bind_group_layout` which declares
    // every group-2 entry as `TextureSampleType::Float { filterable: true }`
    // with `TextureViewDimension::D2Array`. All four formats below are
    // float-castable and filterable — changing any of them requires a
    // matching change to the BGL or wgpu will reject the bind group at
    // runtime with a cryptic message.
    let layer_albedo = gpu.create_texture(&TextureDescriptor {
        label: Some("acacia.terrain.layer_albedo"),
        size: Extent3d {
            width: alloc.layer_resolution,
            height: alloc.layer_resolution,
            depth_or_array_layers: alloc.layer_capacity,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8UnormSrgb,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    })?;

    let layer_normal = gpu.create_texture(&TextureDescriptor {
        label: Some("acacia.terrain.layer_normal"),
        size: Extent3d {
            width: alloc.layer_resolution,
            height: alloc.layer_resolution,
            depth_or_array_layers: alloc.layer_capacity,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    })?;

    // Precomputed per-tile world-space normal map (spec §5 / §11
    // `TERRAIN_PRECOMPUTED_NORMALS`). Same per-tile array-layer layout
    // as the heightmap so the vertex shader's existing `tile_slot_map`
    // doubles as the normal-map slot lookup. `Rgba8Unorm` (filterable
    // float) so it satisfies the BGL binding 9 entry that the shader
    // declares as `texture_2d_array<f32>`. Single mip — vertex-stage
    // sampling never picks a level past 0 (we call
    // `textureSampleLevel(..., 0.0)`) and the normal-derivative
    // information that mips would carry is meaningless after the
    // unit-vector decode step.
    // `COPY_SRC` is included so the seed/upload assertions in this
    // crate's tests can `copy_texture_to_buffer` and verify each
    // array layer holds the expected packed-normal bytes. The runtime
    // never copies out of this texture (the vertex shader samples it
    // directly), and `COPY_SRC` carries no per-frame cost — wgpu only
    // uses it to widen the set of legal layout transitions.
    let terrain_normal = gpu.create_texture(&TextureDescriptor {
        label: Some("acacia.terrain.terrain_normal"),
        size: Extent3d {
            width: alloc.heightmap_resolution,
            height: alloc.heightmap_resolution,
            depth_or_array_layers: alloc.tile_capacity,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::COPY_SRC,
        view_formats: &[],
    })?;

    Ok(TerrainGpuTextures {
        heightmap,
        splatmap,
        layer_albedo,
        layer_normal,
        terrain_normal,
        tile_capacity: alloc.tile_capacity,
        heightmap_resolution: alloc.heightmap_resolution,
        splatmap_resolution: alloc.splatmap_resolution,
        layer_resolution: alloc.layer_resolution,
        heightmap_format: alloc.heightmap_format,
        heightmap_mip_count,
    })
}

/// Upload a single tile's heightmap blob into the texture array slot.
///
/// `bytes` must be exactly `resolution * resolution * bytes_per_texel`
/// bytes — the caller (typically the upload system, which pulls from a
/// decoded [`crate::data::TerrainTileData`]) is responsible for that.
///
/// Convenience wrapper for [`upload_tile_heightmap_mip`] with `mip_level = 0`.
pub fn upload_tile_heightmap(
    gpu: &GpuDevice,
    textures: &TerrainGpuTextures,
    slot: u32,
    bytes: &[u8],
) -> Result<(), UploadError> {
    upload_tile_heightmap_mip(gpu, textures, slot, 0, bytes)
}

/// Upload a single mip level of a tile's heightmap.
///
/// `mip_level` must be `< textures.heightmap_mip_count`. `bytes` must
/// be `mip_resolution(base_res, mip_level) ^ 2 * bytes_per_texel`
/// bytes. The streaming system calls this to upload mip 0 of close
/// tiles and a higher mip of distant tiles.
///
/// Errors:
/// - [`UploadError::SlotOutOfRange`] when `slot >= tile_capacity`
///   or `mip_level >= heightmap_mip_count`.
/// - [`UploadError::ByteCountMismatch`] when `bytes` does not match
///   the mip's expected length.
pub fn upload_tile_heightmap_mip(
    gpu: &GpuDevice,
    textures: &TerrainGpuTextures,
    slot: u32,
    mip_level: u32,
    bytes: &[u8],
) -> Result<(), UploadError> {
    if slot >= textures.tile_capacity {
        return Err(UploadError::SlotOutOfRange {
            slot,
            capacity: textures.tile_capacity,
        });
    }
    if mip_level >= textures.heightmap_mip_count {
        // Reuse SlotOutOfRange — it is the catch-all for "axis index
        // past the allocated capacity" and avoids growing the error
        // enum every time we add a new dimension to the allocation.
        return Err(UploadError::SlotOutOfRange {
            slot: mip_level,
            capacity: textures.heightmap_mip_count,
        });
    }
    let bpt = textures.heightmap_format.bytes_per_texel();
    let mip_res = crate::tile_loader::mip_resolution(textures.heightmap_resolution, mip_level);
    let expected = (mip_res as usize)
        .saturating_mul(mip_res as usize)
        .saturating_mul(bpt);
    if bytes.len() != expected {
        return Err(UploadError::ByteCountMismatch {
            label: "heightmap",
            expected,
            actual: bytes.len(),
        });
    }
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &textures.heightmap,
            mip_level,
            origin: acacia_gpu::api::Origin3d {
                x: 0,
                y: 0,
                z: slot,
            },
            aspect: acacia_gpu::api::TextureAspect::All,
        },
        bytes,
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(mip_res * bpt as u32),
            rows_per_image: Some(mip_res),
        },
        Extent3d {
            width: mip_res,
            height: mip_res,
            depth_or_array_layers: 1,
        },
    )?;
    Ok(())
}

/// Upload only the rectangular sub-region `rect` of a tile's
/// heightmap, slicing it out of the row-major `full_bytes` buffer.
///
/// `full_bytes` must be the entire tile heightmap (exactly
/// `resolution * resolution * bytes_per_texel` bytes); the helper
/// extracts the `rect`-bounded rows and uploads a partial
/// `write_texture` covering only those texels. Used by the
/// authoring path so painting a small brush stroke does not
/// re-upload an entire 1025×1025 tile.
///
/// `rect` is clipped against the tile resolution; if the clipped
/// rect is empty the upload short-circuits and returns `Ok(())`
/// with no GPU work.
pub fn upload_tile_heightmap_rect(
    gpu: &GpuDevice,
    textures: &TerrainGpuTextures,
    slot: u32,
    rect: TexelRect,
    full_bytes: &[u8],
) -> Result<(), UploadError> {
    if slot >= textures.tile_capacity {
        return Err(UploadError::SlotOutOfRange {
            slot,
            capacity: textures.tile_capacity,
        });
    }
    let res = textures.heightmap_resolution;
    let bpt = textures.heightmap_format.bytes_per_texel();
    let expected = (res as usize)
        .saturating_mul(res as usize)
        .saturating_mul(bpt);
    if full_bytes.len() != expected {
        return Err(UploadError::ByteCountMismatch {
            label: "heightmap",
            expected,
            actual: full_bytes.len(),
        });
    }
    let clipped = rect.clip_to(res);
    if clipped.is_empty() {
        return Ok(());
    }
    let packed = pack_rect_rows(full_bytes, res, bpt as u32, clipped);
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &textures.heightmap,
            mip_level: 0,
            origin: acacia_gpu::api::Origin3d {
                x: clipped.x,
                y: clipped.y,
                z: slot,
            },
            aspect: acacia_gpu::api::TextureAspect::All,
        },
        &packed,
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(clipped.width * bpt as u32),
            rows_per_image: Some(clipped.height),
        },
        Extent3d {
            width: clipped.width,
            height: clipped.height,
            depth_or_array_layers: 1,
        },
    )?;
    Ok(())
}

/// Upload only the rectangular sub-region `rect` of a tile's
/// splatmap chunk (RGBA8) into the splatmap array. With the
/// multi-chunk layout, chunk 0 of slot N lives at array layer
/// `splatmap_layer_index(N, 0)`. See [`upload_tile_heightmap_rect`]
/// for the row-slicing contract.
pub fn upload_tile_splatmap_chunk_rect(
    gpu: &GpuDevice,
    textures: &TerrainGpuTextures,
    slot: u32,
    chunk_index: u32,
    rect: TexelRect,
    full_bytes: &[u8],
) -> Result<(), UploadError> {
    if slot >= textures.tile_capacity {
        return Err(UploadError::SlotOutOfRange {
            slot,
            capacity: textures.tile_capacity,
        });
    }
    if chunk_index >= SPLATMAP_CHUNKS_PER_TILE {
        return Err(UploadError::SlotOutOfRange {
            slot: chunk_index,
            capacity: SPLATMAP_CHUNKS_PER_TILE,
        });
    }
    let res = textures.splatmap_resolution;
    let expected = (res as usize)
        .saturating_mul(res as usize)
        .saturating_mul(4);
    if full_bytes.len() != expected {
        return Err(UploadError::ByteCountMismatch {
            label: "splatmap",
            expected,
            actual: full_bytes.len(),
        });
    }
    let clipped = rect.clip_to(res);
    if clipped.is_empty() {
        return Ok(());
    }
    let packed = pack_rect_rows(full_bytes, res, 4, clipped);
    let layer = splatmap_layer_index(slot, chunk_index);
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &textures.splatmap,
            mip_level: 0,
            origin: acacia_gpu::api::Origin3d {
                x: clipped.x,
                y: clipped.y,
                z: layer,
            },
            aspect: acacia_gpu::api::TextureAspect::All,
        },
        &packed,
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(clipped.width * 4),
            rows_per_image: Some(clipped.height),
        },
        Extent3d {
            width: clipped.width,
            height: clipped.height,
            depth_or_array_layers: 1,
        },
    )?;
    Ok(())
}

/// Extract the `rect`-bounded rows from a row-major
/// `full_resolution × full_resolution` texel buffer and pack them
/// contiguously (`rect.width * bytes_per_texel` per row). Used by
/// the rect-bounded upload helpers to produce a `write_texture`
/// payload that exactly matches the partial-region extent.
fn pack_rect_rows(
    full_bytes: &[u8],
    full_resolution: u32,
    bytes_per_texel: u32,
    rect: TexelRect,
) -> Vec<u8> {
    let src_row_bytes = (full_resolution as usize) * (bytes_per_texel as usize);
    let dst_row_bytes = (rect.width as usize) * (bytes_per_texel as usize);
    let mut packed = Vec::with_capacity(dst_row_bytes * (rect.height as usize));
    for y in rect.y..rect.y_end() {
        let row_start =
            (y as usize) * src_row_bytes + (rect.x as usize) * (bytes_per_texel as usize);
        let row_end = row_start + dst_row_bytes;
        packed.extend_from_slice(&full_bytes[row_start..row_end]);
    }
    packed
}

/// Upload a single tile's splatmap chunk (RGBA8) into the splatmap
/// array. With the multi-chunk layout (4 chunks per tile), chunk 0
/// of tile slot N lives at array layer `splatmap_layer_index(N, 0)`.
pub fn upload_tile_splatmap_chunk(
    gpu: &GpuDevice,
    textures: &TerrainGpuTextures,
    slot: u32,
    chunk_index: u32,
    bytes: &[u8],
) -> Result<(), UploadError> {
    if slot >= textures.tile_capacity {
        return Err(UploadError::SlotOutOfRange {
            slot,
            capacity: textures.tile_capacity,
        });
    }
    if chunk_index >= SPLATMAP_CHUNKS_PER_TILE {
        return Err(UploadError::SlotOutOfRange {
            slot: chunk_index,
            capacity: SPLATMAP_CHUNKS_PER_TILE,
        });
    }
    let res = textures.splatmap_resolution;
    let expected = (res as usize)
        .saturating_mul(res as usize)
        .saturating_mul(4);
    if bytes.len() != expected {
        return Err(UploadError::ByteCountMismatch {
            label: "splatmap",
            expected,
            actual: bytes.len(),
        });
    }
    let layer = splatmap_layer_index(slot, chunk_index);
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &textures.splatmap,
            mip_level: 0,
            origin: acacia_gpu::api::Origin3d {
                x: 0,
                y: 0,
                z: layer,
            },
            aspect: acacia_gpu::api::TextureAspect::All,
        },
        bytes,
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(res * 4),
            rows_per_image: Some(res),
        },
        Extent3d {
            width: res,
            height: res,
            depth_or_array_layers: 1,
        },
    )?;
    Ok(())
}

mod textures;

use textures::heightmap_texture_format;
pub use textures::upload_tile_normal_map;

/// Errors surfaced by the GPU upload helpers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UploadError {
    #[error("GPU operation failed: {0}")]
    Gpu(String),
    #[error("allocation requested zero capacity")]
    ZeroCapacity,
    #[error("array layers {requested} exceeds device max {max}")]
    TooManyArrayLayers { requested: u32, max: u32 },
    #[error("slot {slot} out of range (capacity {capacity})")]
    SlotOutOfRange { slot: u32, capacity: u32 },
    #[error("{label} byte count {actual} does not match expected {expected}")]
    ByteCountMismatch {
        label: &'static str,
        expected: usize,
        actual: usize,
    },
}

impl From<acacia_gpu::GpuError> for UploadError {
    fn from(error: acacia_gpu::GpuError) -> Self {
        Self::Gpu(error.to_string())
    }
}

/// Convenience accessor — the texture view dimension consumers should
/// bind the array textures with. Lives here so render-pass code that
/// does not depend on `pipeline.rs` does not have to repeat the
/// constant.
pub const ARRAY_TEXTURE_VIEW_DIM: TextureViewDimension = TextureViewDimension::D2Array;

#[cfg(test)]
#[path = "upload/tests.rs"]
mod tests;
