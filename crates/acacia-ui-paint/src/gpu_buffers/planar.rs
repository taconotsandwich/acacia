use acacia_gpu::{GpuDevice, GpuError, api};

use super::{ImageTextureEntry, UiGpuBuffers};
use crate::dynamic_source::{UiDynamicFrame, UiDynamicPlanarFrame, UiDynamicSourceId};
use crate::instance::UiImageSource;
use crate::pipeline::UiPipelineRes;

pub(crate) struct PlanarImage {
    chroma: [api::Texture; 2],
    color: api::Buffer,
    uniform: Option<[f32; 40]>,
}

impl UiGpuBuffers {
    pub fn is_planar_source(&self, source: &UiImageSource) -> bool {
        self.sources.get(source).is_some_and(|entry| entry.planar.is_some())
    }

    /// The transform from quad coordinate to plane coordinate that `source`'s
    /// last admitted planar frame is drawn through.
    pub(crate) fn planar_sample_transform(&self, source: &UiImageSource) -> Option<[f32; 6]> {
        let uniform = self.sources.get(source)?.planar.as_ref()?.uniform?;
        uniform[32..38].try_into().ok()
    }

    pub(super) fn submit_planar_frame(
        &mut self,
        gpu: &GpuDevice,
        pipeline: &UiPipelineRes,
        id: UiDynamicSourceId,
        frame: &UiDynamicFrame<'_>,
        planes: UiDynamicPlanarFrame<'_>,
    ) -> Result<(), GpuError> {
        let key = UiImageSource::Dynamic(id);
        let width = frame.width;
        let height = frame.height;
        let needs_texture = self.sources.get(&key).is_none_or(|entry| {
            entry.planar.is_none() || entry.texture.width() != width || entry.texture.height() != height
        });
        if needs_texture {
            self.sources
                .insert(key.clone(), create_entry(gpu, pipeline, width, height)?);
        }
        let entry = self.sources.get_mut(&key).expect("a planar entry was allocated");
        let planar = entry.planar.as_mut().expect("the entry holds planes");
        if entry.revision != Some(frame.revision) {
            for (texture, bytes, stride) in [
                (&entry.texture, planes.y, planes.y_stride),
                (&planar.chroma[0], planes.u, planes.uv_stride),
                (&planar.chroma[1], planes.v, planes.uv_stride),
            ] {
                gpu.write_texture(
                    api::TexelCopyTextureInfo {
                        texture,
                        mip_level: 0,
                        origin: acacia_rhi::Origin3d::default(),
                        aspect: acacia_rhi::TextureAspect::All,
                    },
                    bytes,
                    acacia_rhi::BufferDataLayout {
                        offset: 0,
                        bytes_per_row: Some(stride as u32),
                        rows_per_image: Some(texture.height()),
                    },
                    acacia_rhi::Extent3d {
                        width: texture.width(),
                        height: texture.height(),
                        depth_or_array_layers: 1,
                    },
                )?;
            }
        }
        let uniform = color_uniform(planes);
        if planar.uniform.as_ref() != Some(&uniform) {
            gpu.write_buffer(&planar.color, 0, bytemuck::cast_slice(&uniform))?;
            planar.uniform = Some(uniform);
        }
        entry.revision = Some(frame.revision);
        Ok(())
    }
}

fn create_entry(
    gpu: &GpuDevice,
    pipeline: &UiPipelineRes,
    width: u32,
    height: u32,
) -> Result<ImageTextureEntry, GpuError> {
    let texture = plane_texture(gpu, width, height)?;
    let chroma = [
        plane_texture(gpu, width.div_ceil(2), height.div_ceil(2))?,
        plane_texture(gpu, width.div_ceil(2), height.div_ceil(2))?,
    ];
    let view = texture.create_view(&acacia_rhi::TextureViewDescriptor::default());
    let cb = chroma[0].create_view(&acacia_rhi::TextureViewDescriptor::default());
    let cr = chroma[1].create_view(&acacia_rhi::TextureViewDescriptor::default());
    // Rewritten whenever a frame arrives with another conversion, so it lives
    // where the CPU writes it in place.
    let color = gpu.create_buffer(
        &acacia_rhi::BufferDescriptor::labeled(
            "ui_planar_color",
            160,
            acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
        )
        .with_memory(acacia_rhi::MemoryIntent::CpuWriteOften),
    )?;
    let group = |sampler| {
        gpu.create_bind_group(&api::BindGroupDescriptor {
            label: Some("ui_planar_image"),
            layout: &pipeline.planar.layout,
            entries: &[
                api::BindGroupEntry {
                    binding: 0,
                    resource: api::BindingResource::TextureView(&view),
                },
                api::BindGroupEntry {
                    binding: 1,
                    resource: api::BindingResource::TextureView(&cb),
                },
                api::BindGroupEntry {
                    binding: 2,
                    resource: api::BindingResource::TextureView(&cr),
                },
                api::BindGroupEntry {
                    binding: 3,
                    resource: api::BindingResource::Sampler(sampler),
                },
                api::BindGroupEntry {
                    binding: 4,
                    resource: color.as_entire_binding(),
                },
            ],
        })
    };
    let bind_groups = [group(&pipeline.sampler)?, group(&pipeline.sampler_pixelated)?];
    Ok(ImageTextureEntry {
        texture,
        view,
        bind_groups,
        revision: None,
        planar: Some(PlanarImage {
            chroma,
            color,
            uniform: None,
        }),
        sampled: None,
    })
}

fn plane_texture(gpu: &GpuDevice, width: u32, height: u32) -> Result<api::Texture, GpuError> {
    gpu.create_texture(
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::R8Unorm,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label("ui_dynamic_plane"),
    )
}

pub(super) fn color_uniform(planes: UiDynamicPlanarFrame<'_>) -> [f32; 40] {
    let mut uniform = [0.0; 40];
    uniform[..16].copy_from_slice(&planes.yuv_conversion_matrix);
    for column in 0..3 {
        uniform[16 + 4 * column..19 + 4 * column]
            .copy_from_slice(&planes.gamut_conversion_matrix[3 * column..3 + 3 * column]);
    }
    uniform[28..32].copy_from_slice(&planes.src_transfer_function);
    uniform[32..38].copy_from_slice(&planes.sample_transform);
    uniform
}
