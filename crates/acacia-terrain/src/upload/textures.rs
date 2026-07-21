use super::*;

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
    gpu: &GpuDevice,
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
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &textures.terrain_normal,
            mip_level: 0,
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
            bytes_per_row: Some(res * crate::tile_loader::NORMAL_MAP_BYTES_PER_TEXEL as u32),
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

pub(super) fn heightmap_texture_format(format: HeightmapFormat) -> TextureFormat {
    match format {
        HeightmapFormat::R16Unorm => TextureFormat::R16Unorm,
        HeightmapFormat::R32Float => TextureFormat::R32Float,
    }
}
