//! Placement and residency for the four coefficient layers of baked lightmaps.

use acacia_gpu::{GpuDevice, GpuError, api};
use bytemuck::{Pod, Zeroable};

use crate::LightmapData;

#[repr(C, align(16))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Pod, Zeroable)]
pub struct GpuLightmap {
    /// Origin xy and dimensions zw, in texels, shared by all four coefficients.
    pub rect: [u32; 4],
    /// First coefficient layer, atlas width, atlas height and array layer count.
    pub layers: [u32; 4],
}

pub struct LightmapAtlasLayout {
    extent: acacia_rhi::Extent3d,
    rows: Vec<GpuLightmap>,
}

impl LightmapAtlasLayout {
    pub fn pack(data: &[&LightmapData], max_dimension: u32, max_layers: u32) -> Result<Self, GpuError> {
        let fail = |message: &str| GpuError::Command(message.into());
        if max_dimension < 256 || max_layers < 3 {
            return Err(fail("the device cannot hold the canonical lookup block"));
        }
        if data.is_empty() {
            return Ok(Self {
                extent: acacia_rhi::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 3,
                },
                rows: Vec::new(),
            });
        }
        if max_layers < 4 {
            return Err(fail("lightmaps need four coefficient layers"));
        }
        let mut remaining = Vec::with_capacity(data.len());
        for (index, map) in data.iter().enumerate() {
            let [width, height] = map.size();
            if width > max_dimension
                || height > max_dimension
                || map.rgba16_float().iter().any(|bits| bits & 0x7c00 == 0x7c00)
            {
                return Err(fail("lightmap dimensions or coefficients are invalid"));
            }
            let coverage_channels = width as usize * height as usize * 4;
            if map.rgba16_float()[..coverage_channels]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|texel| {
                    let coverage = f32::from(half::f16::from_bits(texel[3]));
                    !(0.0..=1.0).contains(&coverage)
                })
            {
                return Err(fail("lightmap coverage is outside zero to one"));
            }
            remaining.push(crunch::Item::new(
                index,
                width as usize,
                height as usize,
                crunch::Rotation::None,
            ));
        }
        let mut rows = vec![GpuLightmap::zeroed(); data.len()];
        let mut width = 256;
        let mut height = 256;
        let mut layers = 0u32;
        while !remaining.is_empty() {
            if layers.checked_add(4).is_none_or(|count| count > max_layers) {
                return Err(fail("lightmap coefficient pages exceed the device array-layer limit"));
            }
            // The first four-layer page shares its top strip with the three
            // fixed lookup blocks. Later pages contain only coefficients.
            let strip = if layers == 0 { 256 } else { 0 };
            let packed = match crunch::pack(
                crunch::Rect::new(0, strip, max_dimension as usize, max_dimension as usize - strip),
                remaining.iter().cloned(),
            ) {
                Ok(all) => all,
                Err(partial) => partial,
            };
            if packed.is_empty() && layers != 0 {
                return Err(fail("lightmap page packing made no progress"));
            }
            for item in &packed {
                let rect = item.rect;
                width = width.max(rect.right() as u32);
                height = height.max(rect.bottom() as u32);
                rows[item.data] = GpuLightmap {
                    rect: [rect.x as u32, rect.y as u32, rect.w as u32, rect.h as u32],
                    layers: [layers, 0, 0, 0],
                };
            }
            remaining.retain(|item| !packed.iter().any(|placed| placed.data == item.data));
            layers += 4;
        }
        for row in &mut rows {
            row.layers[1..].copy_from_slice(&[width, height, layers]);
        }
        Ok(Self {
            extent: acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: layers.max(4),
            },
            rows,
        })
    }

    pub fn rows(&self) -> &[GpuLightmap] {
        &self.rows
    }

    pub fn extent(&self) -> acacia_rhi::Extent3d {
        self.extent
    }

    /// Create an unpublished replacement of the same canonical lookup owner.
    /// The old lookup remains fully usable on any allocation, write or submit error.
    pub fn upload(
        &self,
        gpu: &GpuDevice,
        data: &[&LightmapData],
        previous: &crate::LightingLookup,
    ) -> Result<crate::LightingLookup, GpuError> {
        if data.len() != self.rows.len() {
            return Err(GpuError::Command("lightmap placement/input count changed".into()));
        }
        let revision = previous
            .revision()
            .checked_add(1)
            .ok_or_else(|| GpuError::Command("lookup revision overflow".into()))?;
        let texture = gpu.create_texture(
            &acacia_rhi::TextureDescriptor::new(
                self.extent,
                acacia_rhi::TextureDimension::D2,
                acacia_rhi::TextureFormat::Rgba16Float,
                acacia_rhi::TextureUsages::TEXTURE_BINDING
                    | acacia_rhi::TextureUsages::STORAGE_BINDING
                    | acacia_rhi::TextureUsages::COPY_DST
                    | acacia_rhi::TextureUsages::COPY_SRC,
            )
            .with_label("lighting_lookup"),
        )?;
        // Define every texel as zero first, like the canonical lookup's
        // padding. Bilinear taps at a lightmap's or lookup block's edge read
        // the next texel with zero weight, and a native backend leaves new
        // texture memory undefined: a NaN there survives the zero weight.
        let zeros = vec![0u8; lookup_row_bytes(self.extent.width) as usize * self.extent.height as usize];
        for layer in 0..self.extent.depth_or_array_layers {
            gpu.write_texture(
                api::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: acacia_rhi::Origin3d { x: 0, y: 0, z: layer },
                    aspect: acacia_rhi::TextureAspect::All,
                },
                &zeros,
                acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(lookup_row_bytes(self.extent.width)),
                    rows_per_image: Some(self.extent.height),
                },
                acacia_rhi::Extent3d {
                    width: self.extent.width,
                    height: self.extent.height,
                    depth_or_array_layers: 1,
                },
            )?;
        }
        for (map, placement) in data.iter().zip(&self.rows) {
            let [x, y, width, height] = placement.rect;
            if map.size() != [width, height] {
                return Err(GpuError::Command("lightmap placement dimensions changed".into()));
            }
            let channels = width as usize * height as usize * 4;
            for coefficient in 0..4 {
                let start = coefficient * channels;
                gpu.write_texture(
                    api::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: 0,
                        origin: acacia_rhi::Origin3d {
                            x,
                            y,
                            z: placement.layers[0] + coefficient as u32,
                        },
                        aspect: acacia_rhi::TextureAspect::All,
                    },
                    bytemuck::cast_slice(&map.rgba16_float()[start..start + channels]),
                    acacia_rhi::BufferDataLayout {
                        offset: 0,
                        bytes_per_row: Some(lookup_row_bytes(width)),
                        rows_per_image: Some(height),
                    },
                    acacia_rhi::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                )?;
            }
        }
        let mut encoder = gpu.create_command_encoder(&Default::default());
        encoder.copy_texture_to_texture(
            api::TexelCopyTextureInfo {
                texture: &previous.texture,
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            api::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            acacia_rhi::Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: 3,
            },
        );
        gpu.submit(encoder.finish())?;
        let view = texture.create_view(&acacia_rhi::TextureViewDescriptor {
            label: Some("lighting_lookup".into()),
            dimension: Some(acacia_rhi::TextureViewDimension::D2Array),
            array_layer_count: Some(self.extent.depth_or_array_layers),
            ..Default::default()
        });
        Ok(crate::LightingLookup {
            texture,
            view,
            sampler: previous.sampler.clone(),
            extent: self.extent,
            revision,
        })
    }
}

/// Bytes in one texel of the lighting lookup: four 16-bit float channels
/// (`Rgba16Float`).
const LOOKUP_TEXEL_BYTES: u32 = 8;

/// Bytes in one row of `width` lookup texels, as a texture upload reads them.
fn lookup_row_bytes(width: u32) -> u32 {
    width * LOOKUP_TEXEL_BYTES
}

#[cfg(test)]
#[path = "tests/lightmap_atlas.rs"]
mod tests;
