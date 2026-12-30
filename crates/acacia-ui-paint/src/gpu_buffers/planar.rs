use super::{ImageTextureEntry, SampledTexture, UIGpuBuffers, ensure_exchange_device};
use crate::dynamic_source::{
    UIDynamicFrame, UIDynamicNv12Frame, UIDynamicPlanarFrame, UIDynamicSourceError, UIDynamicSourceId,
};
use crate::instance::UIImageSource;
use crate::pipeline::UIPipelineRes;
use acacia_gpu::{GpuDevice, GpuError, api};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum YuvSourceKind {
    Planar,
    Nv12,
}

pub(crate) struct YuvImage {
    pub(crate) kind: YuvSourceKind,
    chroma: Option<[api::Texture; 2]>,
    color: api::Buffer,
    uniform: Option<[f32; 40]>,
}

impl UIGpuBuffers {
    pub(crate) fn yuv_source_kind(&self, source: &UIImageSource) -> Option<YuvSourceKind> {
        self.sources
            .get(source)
            .and_then(|entry| entry.yuv.as_ref().map(|yuv| yuv.kind))
    }

    /// The transform from quad coordinate to plane coordinate that `source`'s
    /// last admitted YUV frame is drawn through.
    pub(crate) fn planar_sample_transform(&self, source: &UIImageSource) -> Option<[f32; 6]> {
        extract_sample_transform(self.sources.get(source)?.yuv.as_ref()?.uniform)
    }

    pub(super) fn submit_planar_frame(
        &mut self,
        gpu: &GpuDevice,
        pipeline: &UIPipelineRes,
        id: UIDynamicSourceId,
        frame: &UIDynamicFrame<'_>,
        planes: UIDynamicPlanarFrame<'_>,
    ) -> Result<(), GpuError> {
        let key = UIImageSource::Dynamic(id);
        let width = frame.width;
        let height = frame.height;
        let needs_texture = self.sources.get(&key).is_none_or(|entry| {
            planar_entry_needs_recreate(
                entry.yuv.as_ref().map(|yuv| yuv.kind),
                [entry.texture.width(), entry.texture.height()],
                width,
                height,
            )
        });
        if needs_texture {
            self.dynamic_slot_bgs.evict(&key);
            self.sources
                .insert(key.clone(), create_entry(gpu, pipeline, width, height)?);
        }
        let entry = self.sources.get_mut(&key).expect("a planar entry was allocated");
        let yuv = entry.yuv.as_mut().expect("the entry holds planes");
        let chroma = yuv.chroma.as_ref().expect("planar YUV holds chroma textures");
        if entry.revision != Some(frame.revision) {
            for (texture, bytes, stride) in [
                (&entry.texture, planes.y, planes.y_stride),
                (&chroma[0], planes.u, planes.uv_stride),
                (&chroma[1], planes.v, planes.uv_stride),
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
        if yuv.uniform.as_ref() != Some(&uniform) {
            gpu.write_buffer(&yuv.color, 0, bytemuck::cast_slice(&uniform))?;
            yuv.uniform = Some(uniform);
        }
        entry.revision = Some(frame.revision);
        Ok(())
    }

    pub(super) fn submit_nv12_frame(
        &mut self,
        gpu: &GpuDevice,
        pipeline: &UIPipelineRes,
        id: UIDynamicSourceId,
        revision: u64,
        nv12: UIDynamicNv12Frame<'_>,
    ) -> Result<(), UIDynamicSourceError> {
        let frame = nv12.frame;
        ensure_exchange_device(gpu, frame)?;
        let acacia_gpu::ExchangeView::TwoPlane { luma, chroma } = &frame.view else {
            return Err(UIDynamicSourceError::UnsupportedFormat(frame.format));
        };
        let uniform = color_uniform_parts(
            nv12.yuv_conversion_matrix,
            nv12.gamut_conversion_matrix,
            nv12.src_transfer_function,
            nv12.sample_transform,
        );
        let key = UIImageSource::Dynamic(id);
        let can_keep_entry = self.sources.get(&key).is_some_and(|entry| {
            nv12_entry_is_reusable(entry.yuv.as_ref().map(|yuv| yuv.kind), entry.sampled.is_some())
        });
        if can_keep_entry {
            let entry = self.sources.get_mut(&key).expect("checked Nv12 entry");
            let yuv = entry.yuv.as_mut().expect("checked Nv12 YUV state");
            let (write_uniform, rebind) =
                nv12_update_action(entry.revision == Some(revision), yuv.uniform.as_ref() == Some(&uniform));
            if !write_uniform && !rebind {
                nv12.consumer.mark_lent(frame.generation);
                return Ok(());
            }
            if write_uniform {
                gpu.write_buffer(&yuv.color, 0, bytemuck::cast_slice(&uniform))
                    .map_err(UIDynamicSourceError::Gpu)?;
                yuv.uniform = Some(uniform);
            }
            if rebind {
                let single_nv12 = frame.texture.format() == acacia_rhi::TextureFormat::Nv12;
                if !single_nv12
                    || entry.texture.width() != frame.width
                    || entry.texture.height() != frame.height
                    || entry.texture.format() != frame.texture.format()
                {
                    self.dynamic_slot_bgs.evict(&key);
                }
                entry.bind_groups = if single_nv12 {
                    self.dynamic_slot_bgs
                        .get_or_insert_with(&key, &frame.texture, || {
                            nv12_bind_groups(gpu, pipeline, luma, chroma, &yuv.color)
                        })
                        .map_err(UIDynamicSourceError::Gpu)?
                } else {
                    nv12_bind_groups(gpu, pipeline, luma, chroma, &yuv.color).map_err(UIDynamicSourceError::Gpu)?
                };
                entry.texture = frame.texture.clone();
                entry.view = luma.clone();
                entry.revision = Some(revision);
                entry.sampled = Some(SampledTexture::lend(nv12.consumer, frame.generation));
            } else {
                nv12.consumer.mark_lent(frame.generation);
            }
            return Ok(());
        }

        self.dynamic_slot_bgs.evict(&key);
        let color = create_color_uniform_buffer(gpu, "ui_nv12_color").map_err(UIDynamicSourceError::Gpu)?;
        gpu.write_buffer(&color, 0, bytemuck::cast_slice(&uniform))
            .map_err(UIDynamicSourceError::Gpu)?;
        let bind_groups = if frame.texture.format() == acacia_rhi::TextureFormat::Nv12 {
            self.dynamic_slot_bgs
                .get_or_insert_with(&key, &frame.texture, || {
                    nv12_bind_groups(gpu, pipeline, luma, chroma, &color)
                })
                .map_err(UIDynamicSourceError::Gpu)?
        } else {
            nv12_bind_groups(gpu, pipeline, luma, chroma, &color).map_err(UIDynamicSourceError::Gpu)?
        };
        let sampled = SampledTexture::lend(nv12.consumer, frame.generation);
        self.sources.insert(
            key,
            ImageTextureEntry {
                texture: frame.texture.clone(),
                view: luma.clone(),
                bind_groups,
                revision: Some(revision),
                yuv: Some(YuvImage {
                    kind: YuvSourceKind::Nv12,
                    chroma: None,
                    color,
                    uniform: Some(uniform),
                }),
                sampled: Some(sampled),
            },
        );
        Ok(())
    }
}

pub(super) fn extract_sample_transform(uniform: Option<[f32; 40]>) -> Option<[f32; 6]> {
    let uniform = uniform?;
    uniform[32..38].try_into().ok()
}

pub(super) fn planar_entry_needs_recreate(
    kind: Option<YuvSourceKind>,
    texture_size: [u32; 2],
    width: u32,
    height: u32,
) -> bool {
    kind != Some(YuvSourceKind::Planar) || texture_size != [width, height]
}

pub(super) fn nv12_entry_is_reusable(kind: Option<YuvSourceKind>, has_sampled: bool) -> bool {
    kind == Some(YuvSourceKind::Nv12) && has_sampled
}

pub(super) fn nv12_update_action(same_revision: bool, same_uniform: bool) -> (bool, bool) {
    (!same_uniform, !same_revision)
}

pub(super) fn color_uniform_buffer_descriptor(label: &'static str) -> acacia_rhi::BufferDescriptor {
    acacia_rhi::BufferDescriptor::labeled(
        label,
        160,
        acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
    )
    .with_memory(acacia_rhi::MemoryIntent::CpuWriteOften)
}

fn create_color_uniform_buffer(gpu: &GpuDevice, label: &'static str) -> Result<api::Buffer, GpuError> {
    gpu.create_buffer(&color_uniform_buffer_descriptor(label))
}

fn nv12_bind_groups(
    gpu: &GpuDevice,
    pipeline: &UIPipelineRes,
    luma: &api::TextureView,
    chroma: &api::TextureView,
    color: &api::Buffer,
) -> Result<[api::BindGroup; 2], GpuError> {
    let group = |sampler| {
        gpu.create_bind_group(&api::BindGroupDescriptor {
            label: Some("ui_nv12_image"),
            layout: &pipeline.nv12.layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                api::BindGroupEntry {
                    binding: 0,
                    resource: api::BindingResource::TextureView(luma),
                },
                api::BindGroupEntry {
                    binding: 1,
                    resource: api::BindingResource::TextureView(chroma),
                },
                api::BindGroupEntry {
                    binding: 2,
                    resource: api::BindingResource::Sampler(sampler),
                },
                api::BindGroupEntry {
                    binding: 3,
                    resource: color.as_entire_binding(),
                },
            ],
        })
    };
    Ok([group(&pipeline.sampler)?, group(&pipeline.sampler_pixelated)?])
}

fn create_entry(
    gpu: &GpuDevice,
    pipeline: &UIPipelineRes,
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
    let color = create_color_uniform_buffer(gpu, "ui_planar_color")?;
    let group = |sampler| {
        gpu.create_bind_group(&api::BindGroupDescriptor {
            label: Some("ui_planar_image"),
            layout: &pipeline.planar.layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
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
        yuv: Some(YuvImage {
            kind: YuvSourceKind::Planar,
            chroma: Some(chroma),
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

pub(super) fn color_uniform(planes: UIDynamicPlanarFrame<'_>) -> [f32; 40] {
    color_uniform_parts(
        planes.yuv_conversion_matrix,
        planes.gamut_conversion_matrix,
        planes.src_transfer_function,
        planes.sample_transform,
    )
}

pub(super) fn color_uniform_parts(
    yuv_conversion_matrix: [f32; 16],
    gamut_conversion_matrix: [f32; 9],
    src_transfer_function: [f32; 4],
    sample_transform: [f32; 6],
) -> [f32; 40] {
    let mut uniform = [0.0; 40];
    uniform[..16].copy_from_slice(&yuv_conversion_matrix);
    for column in 0..3 {
        uniform[16 + 4 * column..19 + 4 * column].copy_from_slice(&gamut_conversion_matrix[3 * column..3 + 3 * column]);
    }
    uniform[28..32].copy_from_slice(&src_transfer_function);
    uniform[32..38].copy_from_slice(&sample_transform);
    uniform
}
