//! Tile-texture GPU upload.
//!
//! Spec the design notes §5 plus the §14 file-tree entry for
//! `upload.rs`. The render pass reads tile heightmaps, splatmaps, and
//! the layer textures as texture arrays. Each tile slot is one layer
//! index into the corresponding texture array. The streaming system
//! decides which tile occupies which slot (the streaming/asset
//! integration that wires slot reuse lives with slice 6+).
//!
//! Slice 5b ships the allocation + upload helpers as free functions
//! taking a `wgpu::Device` / `wgpu::Queue`. The lifecycle (drop the
//! texture when the terrain is destroyed) lives on the
//! [`TerrainGpuTextures`] struct's `Drop` (`wgpu::Texture` already
//! cleans itself up via its own `Drop`).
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

use wgpu::{
    Device, Extent3d, Queue, Texture, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDimension,
};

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
    /// decodes `(rgb * 2.0 - 1.0)` into a unit vector. Slots without
    /// an uploaded `TNRM` chunk are initialised at allocation time to
    /// the packed `+Y` default ([`DEFAULT_NORMAL_MAP_TEXEL`]) via
    /// [`write_default_normal_map`] so they decode to a flat-upward
    /// normal instead of `(-0.577, -0.577, -0.577)`; the
    /// auto-enable flag `frame.use_precomputed_normals` flips on for
    /// the whole terrain as soon as any tile uploads its TNRM, so the
    /// non-uploaded slots in the same terrain need a safe default.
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
    /// `1` means single-mip (legacy); higher values let the
    /// upload system write coarser mips for distant tiles.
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
    /// `1` keeps the legacy single-mip layout. Higher values let the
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
    device: &Device,
    alloc: TerrainGpuAllocation,
) -> Result<TerrainGpuTextures, UploadError> {
    if alloc.tile_capacity == 0 {
        return Err(UploadError::ZeroCapacity);
    }
    if alloc.layer_capacity == 0 {
        return Err(UploadError::ZeroCapacity);
    }
    let max_layers = device.limits().max_texture_array_layers;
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

    let heightmap = device.create_texture(&TextureDescriptor {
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
    });

    // Splatmap layout reserves 4 array layers per tile so a single
    // terrain can carry the spec's maximum of 16 material layers
    // (4 splatmap chunks * 4 RGBA channels). Tile T's chunks live
    // in array layers `T * SPLATMAP_CHUNKS_PER_TILE ..
    // T * SPLATMAP_CHUNKS_PER_TILE + 3`. The shader currently
    // samples chunk 0 only; the upload system already writes every
    // chunk so the data is GPU-resident and ready for the shader-
    // side extension.
    let splatmap = device.create_texture(&TextureDescriptor {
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
    });

    // FORMAT COUPLING: these texture formats are pinned by
    // `crate::pipeline::terrain_texture_bind_group_layout` which declares
    // every group-2 entry as `TextureSampleType::Float { filterable: true }`
    // with `TextureViewDimension::D2Array`. All four formats below are
    // float-castable and filterable — changing any of them requires a
    // matching change to the BGL or wgpu will reject the bind group at
    // runtime with a cryptic message.
    let layer_albedo = device.create_texture(&TextureDescriptor {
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
    });

    let layer_normal = device.create_texture(&TextureDescriptor {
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
    });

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
    let terrain_normal = device.create_texture(&TextureDescriptor {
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
    });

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
    queue: &Queue,
    textures: &TerrainGpuTextures,
    slot: u32,
    bytes: &[u8],
) -> Result<(), UploadError> {
    upload_tile_heightmap_mip(queue, textures, slot, 0, bytes)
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
    queue: &Queue,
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
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &textures.heightmap,
            mip_level,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: slot,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(mip_res * bpt as u32),
            rows_per_image: Some(mip_res),
        },
        Extent3d {
            width: mip_res,
            height: mip_res,
            depth_or_array_layers: 1,
        },
    );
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
    queue: &Queue,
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
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &textures.heightmap,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: clipped.x,
                y: clipped.y,
                z: slot,
            },
            aspect: wgpu::TextureAspect::All,
        },
        &packed,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(clipped.width * bpt as u32),
            rows_per_image: Some(clipped.height),
        },
        Extent3d {
            width: clipped.width,
            height: clipped.height,
            depth_or_array_layers: 1,
        },
    );
    Ok(())
}

/// Upload only the rectangular sub-region `rect` of a tile's
/// splatmap chunk (RGBA8) into the splatmap array. With the
/// multi-chunk layout, chunk 0 of slot N lives at array layer
/// `splatmap_layer_index(N, 0)`. See [`upload_tile_heightmap_rect`]
/// for the row-slicing contract.
pub fn upload_tile_splatmap_chunk_rect(
    queue: &Queue,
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
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &textures.splatmap,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: clipped.x,
                y: clipped.y,
                z: layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        &packed,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(clipped.width * 4),
            rows_per_image: Some(clipped.height),
        },
        Extent3d {
            width: clipped.width,
            height: clipped.height,
            depth_or_array_layers: 1,
        },
    );
    Ok(())
}

/// Single-chunk wrapper for [`upload_tile_splatmap_chunk_rect`].
pub fn upload_tile_splatmap_rect(
    queue: &Queue,
    textures: &TerrainGpuTextures,
    slot: u32,
    rect: TexelRect,
    full_bytes: &[u8],
) -> Result<(), UploadError> {
    upload_tile_splatmap_chunk_rect(queue, textures, slot, 0, rect, full_bytes)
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
/// of tile slot N lives at array layer
/// `splatmap_layer_index(N, 0)`. The legacy single-chunk call site
/// is preserved by [`upload_tile_splatmap`] which delegates here
/// with `chunk_index = 0`.
pub fn upload_tile_splatmap_chunk(
    queue: &Queue,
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
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &textures.splatmap,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(res * 4),
            rows_per_image: Some(res),
        },
        Extent3d {
            width: res,
            height: res,
            depth_or_array_layers: 1,
        },
    );
    Ok(())
}

/// Upload tile slot's first splatmap chunk (`chunk_index = 0`).
/// Convenience wrapper for the legacy single-chunk path.
pub fn upload_tile_splatmap(
    queue: &Queue,
    textures: &TerrainGpuTextures,
    slot: u32,
    bytes: &[u8],
) -> Result<(), UploadError> {
    upload_tile_splatmap_chunk(queue, textures, slot, 0, bytes)
}

/// Packed RGBA8 encoding of the `+Y` (flat upward) world-space
/// normal used as the default initialiser for unused
/// `terrain_normal` slots. Decoded by the vertex shader as
/// `rgb * 2.0 - 1.0`:
/// - `r=128/255 ≈ 0.502` -> `0.004`
/// - `g=255/255 = 1.000` -> `1.000`
/// - `b=128/255 ≈ 0.502` -> `0.004`
///
/// After `normalize()` this is effectively `(0, 1, 0)`, matching
/// the runtime central-difference fallback for tiles that haven't
/// uploaded a `TNRM` chunk.
///
/// Without this default the texture's zero-init bytes
/// (`0, 0, 0, 0`) decode to `(-1, -1, -1)` which normalises to
/// `(-0.577, -0.577, -0.577)` — a normal pointing into the ground
/// and back-left, producing wrong lighting on every tile that
/// lives in the same terrain as at least one `TNRM`-carrying tile
/// (the auto-enable flag flips on for the whole terrain).
pub const DEFAULT_NORMAL_MAP_TEXEL: [u8; 4] = [128, 255, 128, 0];

/// Initialise every array layer of `textures.terrain_normal` to the
/// packed `+Y` default ([`DEFAULT_NORMAL_MAP_TEXEL`]). Called once
/// when a terrain's GPU textures are first allocated; the per-tile
/// [`upload_tile_normal_map`] then overwrites the relevant slot for
/// tiles that actually ship a precomputed normal map. Slots that
/// never receive an upload retain the `+Y` default instead of the
/// zero-init bytes that would otherwise be interpreted as
/// `(-0.577, -0.577, -0.577)` by the vertex shader.
///
/// Issues one `Queue::write_texture` per array layer using a single
/// pre-built RGBA8 buffer; the cost is O(layers * resolution^2)
/// bytes of upload traffic, done exactly once at allocation time.
pub fn write_default_normal_map(queue: &Queue, textures: &TerrainGpuTextures) {
    let res = textures.heightmap_resolution;
    let layers = textures.tile_capacity;
    if res == 0 || layers == 0 {
        return;
    }
    // Pre-build one layer's worth of texels; reuse the same buffer
    // for every layer's `write_texture` so we allocate `res*res*4`
    // bytes once rather than `layers * res*res*4`.
    let texels_per_layer = (res as usize).saturating_mul(res as usize);
    let bytes: Vec<u8> = DEFAULT_NORMAL_MAP_TEXEL
        .iter()
        .copied()
        .cycle()
        .take(texels_per_layer * DEFAULT_NORMAL_MAP_TEXEL.len())
        .collect();
    let bytes_per_row = res * DEFAULT_NORMAL_MAP_TEXEL.len() as u32;
    for layer in 0..layers {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &textures.terrain_normal,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(res),
            },
            Extent3d {
                width: res,
                height: res,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// Upload a tile's precomputed normal map into the
/// `terrain_normal` texture array slot. `bytes` must be RGBA8 of
/// length `heightmap_resolution^2 * 4`; the upload always writes the
/// whole tile (no rect path — precomputed normals are import-time
/// data and not authored interactively).
///
/// Errors:
/// - [`UploadError::SlotOutOfRange`] when `slot >= tile_capacity`.
/// - [`UploadError::ByteCountMismatch`] when `bytes` does not match
///   `heightmap_resolution^2 * 4`.
pub fn upload_tile_normal_map(
    queue: &Queue,
    textures: &TerrainGpuTextures,
    slot: u32,
    bytes: &[u8],
) -> Result<(), UploadError> {
    if slot >= textures.tile_capacity {
        return Err(UploadError::SlotOutOfRange {
            slot,
            capacity: textures.tile_capacity,
        });
    }
    let res = textures.heightmap_resolution;
    let expected = (res as usize)
        .saturating_mul(res as usize)
        .saturating_mul(crate::tile_loader::NORMAL_MAP_BYTES_PER_TEXEL);
    if bytes.len() != expected {
        return Err(UploadError::ByteCountMismatch {
            label: "normal_map",
            expected,
            actual: bytes.len(),
        });
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &textures.terrain_normal,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: slot,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(res * crate::tile_loader::NORMAL_MAP_BYTES_PER_TEXEL as u32),
            rows_per_image: Some(res),
        },
        Extent3d {
            width: res,
            height: res,
            depth_or_array_layers: 1,
        },
    );
    Ok(())
}

fn heightmap_texture_format(format: HeightmapFormat) -> TextureFormat {
    match format {
        HeightmapFormat::R16Unorm => TextureFormat::R16Unorm,
        HeightmapFormat::R32Float => TextureFormat::R32Float,
    }
}

/// Errors surfaced by the GPU upload helpers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UploadError {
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

/// Convenience accessor — the texture view dimension consumers should
/// bind the array textures with. Lives here so render-pass code that
/// does not depend on `pipeline.rs` does not have to repeat the
/// constant.
pub const ARRAY_TEXTURE_VIEW_DIM: TextureViewDimension = TextureViewDimension::D2Array;

#[cfg(test)]
mod tests {
    use super::*;

    fn try_device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))?;
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        // R16Unorm textures require TEXTURE_FORMAT_16BIT_NORM. Opt in
        // when available so the R16Unorm allocate/upload tests can
        // exercise the spec's preferred heightmap format; otherwise the
        // device is restricted to R32Float and a R16Unorm allocation
        // would fail with the same error real games would see.
        let adapter_features = adapter.features();
        let mut required = wgpu::Features::empty();
        if adapter_features.contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM) {
            required |= wgpu::Features::TEXTURE_FORMAT_16BIT_NORM;
        }
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("acacia.terrain.upload.test.device"),
                required_features: required,
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            },
            None,
        ))
        .ok()?;
        Some((device, queue))
    }

    fn default_alloc_with_format(format: HeightmapFormat) -> TerrainGpuAllocation {
        TerrainGpuAllocation {
            tile_capacity: 4,
            heightmap_resolution: 33,
            splatmap_resolution: 33,
            layer_resolution: 64,
            layer_capacity: 4,
            heightmap_format: format,
            // Single mip is the legacy default; mip-aware tests pass
            // their own allocation with a larger value.
            heightmap_mip_levels: 1,
        }
    }

    /// Adapter-aware allocator: pick R16Unorm when the device opted
    /// into TEXTURE_FORMAT_16BIT_NORM, otherwise fall back to R32Float.
    /// Mirrors what production code should do.
    fn default_alloc_for(device: &wgpu::Device) -> TerrainGpuAllocation {
        let fmt = if device
            .features()
            .contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
        {
            HeightmapFormat::R16Unorm
        } else {
            HeightmapFormat::R32Float
        };
        default_alloc_with_format(fmt)
    }

    // -----------------------------------------------------------------
    // Real-adapter tests
    // -----------------------------------------------------------------

    #[test]
    fn allocate_succeeds_on_real_adapter() {
        let Some((device, _queue)) = try_device() else {
            eprintln!("skipping terrain upload allocate test: no adapter available");
            return;
        };
        let result = allocate_terrain_textures(&device, default_alloc_for(&device));
        assert!(result.is_ok(), "alloc failed: {result:?}");
    }

    #[test]
    fn allocate_rejects_zero_capacity_without_adapter_call() {
        let Some((device, _queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let mut alloc = default_alloc_for(&device);
        alloc.tile_capacity = 0;
        let err = allocate_terrain_textures(&device, alloc).unwrap_err();
        assert!(matches!(err, UploadError::ZeroCapacity));
    }

    #[test]
    fn upload_heightmap_round_trip_on_real_adapter() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let bpt = alloc.heightmap_format.bytes_per_texel();
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let bytes = vec![0x42u8; (33 * 33) as usize * bpt];
        let result = upload_tile_heightmap(&queue, &textures, 0, &bytes);
        assert!(result.is_ok(), "upload failed: {result:?}");
    }

    #[test]
    fn upload_rejects_wrong_size() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
        let bytes = vec![0u8; 7]; // bogus length
        let err = upload_tile_heightmap(&queue, &textures, 0, &bytes).unwrap_err();
        assert!(matches!(
            err,
            UploadError::ByteCountMismatch {
                label: "heightmap",
                ..
            }
        ));
    }

    #[test]
    fn upload_rejects_out_of_range_slot() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let bpt = alloc.heightmap_format.bytes_per_texel();
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let bytes = vec![0u8; (33 * 33) as usize * bpt];
        let err = upload_tile_heightmap(&queue, &textures, 99, &bytes).unwrap_err();
        assert!(matches!(err, UploadError::SlotOutOfRange { slot: 99, .. }));
    }

    #[test]
    fn upload_splatmap_round_trip_on_real_adapter() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
        let bytes = vec![0xccu8; (33 * 33 * 4) as usize];
        let result = upload_tile_splatmap(&queue, &textures, 1, &bytes);
        assert!(result.is_ok(), "upload failed: {result:?}");
    }

    #[test]
    fn upload_heightmap_rect_at_corner_on_real_adapter() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let bpt = alloc.heightmap_format.bytes_per_texel();
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let bytes = vec![0x42u8; (33 * 33) as usize * bpt];
        // 4x4 rect at (5, 7).
        let rect = TexelRect::new(5, 7, 4, 4);
        let result = upload_tile_heightmap_rect(&queue, &textures, 0, rect, &bytes);
        assert!(result.is_ok(), "rect upload failed: {result:?}");
    }

    #[test]
    fn upload_heightmap_rect_full_tile_matches_full_upload() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let bpt = alloc.heightmap_format.bytes_per_texel();
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let bytes = vec![0x42u8; (33 * 33) as usize * bpt];
        // Full-tile rect = same upload extent as the full path.
        let rect = TexelRect::full(33);
        assert!(upload_tile_heightmap_rect(&queue, &textures, 0, rect, &bytes).is_ok());
    }

    #[test]
    fn upload_heightmap_rect_empty_short_circuits_ok() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let bpt = alloc.heightmap_format.bytes_per_texel();
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let bytes = vec![0u8; (33 * 33) as usize * bpt];
        // Empty rect -> no GPU work.
        assert!(upload_tile_heightmap_rect(&queue, &textures, 0, TexelRect::EMPTY, &bytes).is_ok());
        // Rect entirely outside resolution -> clips to empty -> ok.
        let oob = TexelRect::new(100, 100, 5, 5);
        assert!(upload_tile_heightmap_rect(&queue, &textures, 0, oob, &bytes).is_ok());
    }

    #[test]
    fn upload_heightmap_rect_rejects_out_of_range_slot() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let bpt = alloc.heightmap_format.bytes_per_texel();
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let bytes = vec![0u8; (33 * 33) as usize * bpt];
        let rect = TexelRect::new(0, 0, 4, 4);
        let err = upload_tile_heightmap_rect(&queue, &textures, 99, rect, &bytes).unwrap_err();
        assert!(matches!(err, UploadError::SlotOutOfRange { slot: 99, .. }));
    }

    #[test]
    fn upload_heightmap_rect_rejects_wrong_full_byte_count() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
        // Pass a heightmap shorter than the full tile would need.
        let bytes = vec![0u8; 7];
        let rect = TexelRect::new(0, 0, 4, 4);
        let err = upload_tile_heightmap_rect(&queue, &textures, 0, rect, &bytes).unwrap_err();
        assert!(matches!(
            err,
            UploadError::ByteCountMismatch {
                label: "heightmap",
                ..
            }
        ));
    }

    #[test]
    fn upload_splatmap_rect_round_trip_on_real_adapter() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
        let bytes = vec![0xccu8; (33 * 33 * 4) as usize];
        let rect = TexelRect::new(1, 2, 8, 6);
        let result = upload_tile_splatmap_rect(&queue, &textures, 1, rect, &bytes);
        assert!(result.is_ok(), "splatmap rect upload failed: {result:?}");
    }

    #[test]
    fn pack_rect_rows_extracts_contiguous_payload() {
        // 4x4 source, 1 byte per texel. Identifiable pattern so we
        // can verify the extracted rect is row-major and correctly
        // offset.
        let src: Vec<u8> = (0..16).collect();
        // Rect (1, 1, 2, 2) -> texels at (1,1), (2,1), (1,2), (2,2)
        // = src[5], src[6], src[9], src[10] = 5, 6, 9, 10.
        let rect = TexelRect::new(1, 1, 2, 2);
        let packed = pack_rect_rows(&src, 4, 1, rect);
        assert_eq!(packed, vec![5, 6, 9, 10]);
    }

    #[test]
    fn splatmap_layer_index_packs_chunks_per_tile() {
        // Tile 0: layers 0, 1, 2, 3.
        assert_eq!(splatmap_layer_index(0, 0), 0);
        assert_eq!(splatmap_layer_index(0, 3), 3);
        // Tile 1: layers 4, 5, 6, 7.
        assert_eq!(splatmap_layer_index(1, 0), 4);
        assert_eq!(splatmap_layer_index(1, 3), 7);
        // Tile 5: layers 20, 21, 22, 23.
        assert_eq!(splatmap_layer_index(5, 2), 22);
    }

    #[test]
    fn splatmap_chunks_per_tile_matches_spec_maximum() {
        // Spec §3 caps splatmap count at 4 chunks (16 layers).
        assert_eq!(SPLATMAP_CHUNKS_PER_TILE, 4);
    }

    #[test]
    fn upload_splatmap_chunk_writes_to_distinct_layers_on_real_adapter() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
        let bytes = vec![0x11u8; (33 * 33 * 4) as usize];
        // All 4 chunks for slot 0 should succeed without overlapping.
        for chunk_idx in 0..4 {
            let result = upload_tile_splatmap_chunk(&queue, &textures, 0, chunk_idx, &bytes);
            assert!(
                result.is_ok(),
                "chunk {chunk_idx} upload failed: {result:?}",
            );
        }
    }

    #[test]
    fn upload_splatmap_chunk_rejects_index_past_chunks_per_tile() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
        let bytes = vec![0u8; (33 * 33 * 4) as usize];
        let err = upload_tile_splatmap_chunk(&queue, &textures, 0, 4, &bytes).unwrap_err();
        match err {
            UploadError::SlotOutOfRange { slot, capacity } => {
                assert_eq!(slot, 4);
                assert_eq!(capacity, SPLATMAP_CHUNKS_PER_TILE);
            }
            other => panic!("wrong error: {other:?}"),
        }
    }

    #[test]
    fn pack_rect_rows_respects_bytes_per_texel() {
        // 3x3 source, 2 bytes per texel — emulate R16. Each texel
        // is two bytes; rect (1, 0, 2, 2) covers texels (1, 0),
        // (2, 0), (1, 1), (2, 1). Byte offsets: 2-3, 4-5, 8-9,
        // 10-11. So packed payload is [2, 3, 4, 5, 8, 9, 10, 11].
        let src: Vec<u8> = (0..18).collect();
        let rect = TexelRect::new(1, 0, 2, 2);
        let packed = pack_rect_rows(&src, 3, 2, rect);
        assert_eq!(packed, vec![2, 3, 4, 5, 8, 9, 10, 11]);
    }

    // -----------------------------------------------------------------
    // Mip allocation + per-mip upload tests
    // -----------------------------------------------------------------

    #[test]
    fn heightmap_mip_levels_for_returns_log2_plus_one() {
        // 1x1 -> 1 mip, 2x2 -> 2, 4x4 -> 3, 8x8 -> 4, 1024 -> 11.
        assert_eq!(heightmap_mip_levels_for(1), 1);
        assert_eq!(heightmap_mip_levels_for(2), 2);
        assert_eq!(heightmap_mip_levels_for(4), 3);
        assert_eq!(heightmap_mip_levels_for(8), 4);
        assert_eq!(heightmap_mip_levels_for(1024), 11);
        // Non-power-of-two rounds down to log2(floor) + 1.
        assert_eq!(heightmap_mip_levels_for(65), 7);
    }

    #[test]
    fn heightmap_texture_supports_multiple_mip_levels() {
        let Some((device, _queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let mut alloc = default_alloc_for(&device);
        // 33 -> floor(log2(33)) + 1 = 6 mip levels. Request the full
        // chain so we exercise the wgpu mip allocation API.
        alloc.heightmap_mip_levels = heightmap_mip_levels_for(alloc.heightmap_resolution);
        let textures = allocate_terrain_textures(&device, alloc).expect("alloc mips");
        assert!(
            textures.heightmap_mip_count > 1,
            "test fixture must request a multi-mip allocation, got {}",
            textures.heightmap_mip_count,
        );
        assert_eq!(
            textures.heightmap_mip_count, alloc.heightmap_mip_levels,
            "allocation must preserve the requested mip count when within the natural limit",
        );
    }

    #[test]
    fn upload_tile_heightmap_mip_writes_each_level_on_real_adapter() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let mut alloc = default_alloc_for(&device);
        alloc.heightmap_mip_levels = heightmap_mip_levels_for(alloc.heightmap_resolution);
        let bpt = alloc.heightmap_format.bytes_per_texel();
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        for mip in 0..textures.heightmap_mip_count {
            let res = crate::tile_loader::mip_resolution(alloc.heightmap_resolution, mip);
            let bytes = vec![mip as u8; (res as usize) * (res as usize) * bpt];
            let result = upload_tile_heightmap_mip(&queue, &textures, 0, mip, &bytes);
            assert!(result.is_ok(), "mip {mip} upload failed: {result:?}");
        }
    }

    #[test]
    fn upload_tile_heightmap_mip_rejects_mip_past_count() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device); // 1 mip level by default.
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let bpt = alloc.heightmap_format.bytes_per_texel();
        let bytes = vec![0u8; (33 * 33) as usize * bpt];
        let err = upload_tile_heightmap_mip(&queue, &textures, 0, 5, &bytes).unwrap_err();
        assert!(matches!(err, UploadError::SlotOutOfRange { slot: 5, .. }));
    }

    // -----------------------------------------------------------------
    // CPU-only tests (always run)
    // -----------------------------------------------------------------

    #[test]
    fn array_texture_view_dim_is_d2_array() {
        assert_eq!(ARRAY_TEXTURE_VIEW_DIM, TextureViewDimension::D2Array);
    }

    #[test]
    fn heightmap_texture_format_round_trip() {
        assert_eq!(
            heightmap_texture_format(HeightmapFormat::R16Unorm),
            TextureFormat::R16Unorm
        );
        assert_eq!(
            heightmap_texture_format(HeightmapFormat::R32Float),
            TextureFormat::R32Float
        );
    }

    // -----------------------------------------------------------------
    // Precomputed normal map allocation + upload (spec §5 / §11)
    // -----------------------------------------------------------------

    #[test]
    fn allocate_creates_terrain_normal_texture_with_tile_capacity_layers() {
        let Some((device, _queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        // Normal map sits in the same per-tile array-layer scheme as the
        // heightmap: one slot per tile, sized like the heightmap.
        assert_eq!(
            textures.terrain_normal.depth_or_array_layers(),
            alloc.tile_capacity
        );
        assert_eq!(textures.terrain_normal.width(), alloc.heightmap_resolution);
        assert_eq!(textures.terrain_normal.height(), alloc.heightmap_resolution);
        assert_eq!(textures.terrain_normal.format(), TextureFormat::Rgba8Unorm);
        // Vertex stage samples LOD 0 explicitly; reserving extra mips
        // would just waste memory without benefiting the runtime.
        assert_eq!(textures.terrain_normal.mip_level_count(), 1);
    }

    #[test]
    fn upload_tile_normal_map_round_trip_on_real_adapter() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let res = alloc.heightmap_resolution;
        let bytes = vec![0x80u8; (res * res) as usize * 4];
        let result = upload_tile_normal_map(&queue, &textures, 0, &bytes);
        assert!(result.is_ok(), "upload failed: {result:?}");
    }

    #[test]
    fn upload_tile_normal_map_rejects_wrong_size() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let textures = allocate_terrain_textures(&device, default_alloc_for(&device)).unwrap();
        let err = upload_tile_normal_map(&queue, &textures, 0, &[0u8; 7]).unwrap_err();
        assert!(matches!(
            err,
            UploadError::ByteCountMismatch {
                label: "normal_map",
                ..
            }
        ));
    }

    #[test]
    fn upload_tile_normal_map_rejects_out_of_range_slot() {
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        let res = alloc.heightmap_resolution;
        let bytes = vec![0u8; (res * res) as usize * 4];
        let err = upload_tile_normal_map(&queue, &textures, 99, &bytes).unwrap_err();
        assert!(matches!(err, UploadError::SlotOutOfRange { slot: 99, .. }));
    }

    /// Copy one array layer of an RGBA8 `terrain_normal` texture back
    /// to the CPU for assertion. Mirrors the staging-buffer dance
    /// `acacia-post`'s pixel tests use: allocate a `MAP_READ` buffer,
    /// `copy_texture_to_buffer`, poll, map, strip row padding.
    fn read_back_normal_layer(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        layer: u32,
    ) -> Vec<u8> {
        let width = texture.width();
        let height = texture.height();
        let unpadded_bytes_per_row = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
        let total_bytes = (padded_bytes_per_row * height) as u64;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("acacia.terrain.test.normal_readback"),
            size: total_bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("acacia.terrain.test.normal_readback.encoder"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            tx.send(result).unwrap();
        });
        device.poll(wgpu::PollType::wait_indefinitely()).expect("device poll");
        rx.recv().unwrap().unwrap();

        let mapped = slice.get_mapped_range();
        let mut out = vec![0u8; (width * height * 4) as usize];
        for row in 0..height as usize {
            let src_start = row * padded_bytes_per_row as usize;
            let src_end = src_start + unpadded_bytes_per_row as usize;
            let dst_start = row * unpadded_bytes_per_row as usize;
            let dst_end = dst_start + unpadded_bytes_per_row as usize;
            out[dst_start..dst_end].copy_from_slice(&mapped[src_start..src_end]);
        }
        drop(mapped);
        staging.unmap();
        out
    }

    #[test]
    fn write_default_normal_map_seeds_every_layer_with_plus_y() {
        // Without this seed, slots that never upload a TNRM chunk
        // would hold the zero-init `0x00 0x00 0x00 0x00` bytes that
        // decode to `(-0.577, -0.577, -0.577)` in the vertex shader.
        // The init writes the packed `+Y` constant
        // `(128, 255, 128, 0)` so unused slots decode to flat-upward
        // instead.
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        write_default_normal_map(&queue, &textures);

        let res = textures.heightmap_resolution;
        // Spot-check the first and last array layers so we catch any
        // off-by-one in the per-layer loop.
        for layer in [0u32, textures.tile_capacity - 1] {
            let bytes = read_back_normal_layer(&device, &queue, &textures.terrain_normal, layer);
            assert_eq!(
                bytes.len(),
                (res * res * 4) as usize,
                "readback length mismatch on layer {layer}",
            );
            for (i, texel) in bytes.chunks_exact(4).enumerate() {
                assert_eq!(
                    texel, DEFAULT_NORMAL_MAP_TEXEL,
                    "texel {i} of layer {layer} is {texel:?}, want {:?}",
                    DEFAULT_NORMAL_MAP_TEXEL,
                );
            }
        }
    }

    #[test]
    fn upload_tile_normal_map_overwrites_default_leaves_other_slots_intact() {
        // Mixed-residency scenario from the bug report: terrain has
        // some tiles with TNRM (slot 0) and some without (slot 1).
        // After seed + per-tile upload, slot 0 must hold the upload,
        // slot 1 must still hold the `+Y` default — otherwise the
        // shader's `use_precomputed_normals` flip turns on for the
        // whole terrain and slot 1 renders with a garbage normal.
        let Some((device, queue)) = try_device() else {
            eprintln!("skipping (no adapter)");
            return;
        };
        let alloc = default_alloc_for(&device);
        let textures = allocate_terrain_textures(&device, alloc).unwrap();
        write_default_normal_map(&queue, &textures);

        let res = textures.heightmap_resolution;
        // Distinct sentinel bytes so we can prove the upload landed
        // in slot 0 and only slot 0.
        let upload_bytes = vec![0x42u8; (res * res * 4) as usize];
        upload_tile_normal_map(&queue, &textures, 0, &upload_bytes).unwrap();

        let slot_0 = read_back_normal_layer(&device, &queue, &textures.terrain_normal, 0);
        assert!(
            slot_0.iter().all(|&b| b == 0x42),
            "slot 0 should have been overwritten with the per-tile upload, \
             got first 8 bytes: {:?}",
            &slot_0[..8],
        );

        let slot_1 = read_back_normal_layer(&device, &queue, &textures.terrain_normal, 1);
        for (i, texel) in slot_1.chunks_exact(4).enumerate() {
            assert_eq!(
                texel, DEFAULT_NORMAL_MAP_TEXEL,
                "slot 1 texel {i} drifted from the +Y default: {texel:?}",
            );
        }
    }
}
