//! The linearly transformed cosine table rect and disc lights are shaded with,
//! fitted by `just ltc-table` (see `acacia-dev`'s `ltc` module for its
//! layout): two 64 x 64 RGBA16F layers, bound as one `D2Array` view with a
//! clamped linear sampler.

use acacia_gpu::api::{
    AddressMode, Extent3d, FilterMode, Origin3d, Sampler, SamplerDescriptor, TexelCopyBufferLayout,
    TexelCopyTextureInfo, Texture, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureView, TextureViewDescriptor, TextureViewDimension,
};
use acacia_gpu::{GpuDevice, GpuError};

const TABLE: &[u8] = include_bytes!("../../data/ltc_ggx.bin");
const SIZE: u32 = 64;
const LAYERS: u32 = 2;
const TEXEL_BYTES: u32 = 8;
const _: () = assert!(TABLE.len() == (SIZE * SIZE * LAYERS * TEXEL_BYTES) as usize);

pub(super) struct LtcTable {
    _texture: Texture,
    pub(super) view: TextureView,
    pub(super) sampler: Sampler,
}

impl LtcTable {
    pub(super) fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        let size = Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: LAYERS,
        };
        let texture = gpu.create_texture(&TextureDescriptor {
            label: Some("lighting_ltc_table"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        })?;
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            TABLE,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * TEXEL_BYTES),
                rows_per_image: Some(SIZE),
            },
            size,
        )?;
        Ok(Self {
            view: texture.create_view(&TextureViewDescriptor {
                label: Some("lighting_ltc_table_view"),
                dimension: Some(TextureViewDimension::D2Array),
                ..Default::default()
            }),
            _texture: texture,
            sampler: gpu.create_sampler(&SamplerDescriptor {
                label: Some("lighting_ltc_sampler"),
                address_mode_u: AddressMode::ClampToEdge,
                address_mode_v: AddressMode::ClampToEdge,
                address_mode_w: AddressMode::ClampToEdge,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            })?,
        })
    }
}
