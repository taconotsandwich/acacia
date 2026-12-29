//! Camera bindings used only by the transparent vertex stage.
use acacia_core::FilterMode;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, Sampler,
    TexelCopyTextureInfo, Texture, TextureView,
};
use acacia_gpu::{BindGroupStore, GpuBindGroupLayoutId, GpuBufferId, GpuDevice, GpuError};
use acacia_render::{PassBuilder, RenderResources, VirtualResourceId};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDataLayout, Extent3d,
    Origin3d, SamplerBindingType, SamplerDescriptor, ShaderStages, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureViewDescriptor, TextureViewDimension,
};

const VOLUMES: [&str; 3] = [
    "atmosphere_aerial_luminance",
    "atmosphere_aerial_transmittance",
    "volumetric_volume",
];

#[derive(Clone, Copy)]
pub(crate) struct VertexMediaInputs([Option<VirtualResourceId>; 3]);

pub(crate) struct VertexMedia {
    pub(crate) layout: GpuBindGroupLayoutId,
    fallback: [Texture; 3],
    sampler: Sampler,
}

pub(crate) fn entries() -> Vec<BindGroupLayoutEntry> {
    let mut entries = vec![BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT | ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }];
    for binding in 4..7 {
        entries.push(BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::VERTEX,
            ty: BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::D3,
                multisampled: false,
            },
            count: None,
        });
    }
    entries.push(BindGroupLayoutEntry {
        binding: 7,
        visibility: ShaderStages::VERTEX,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    });
    entries
}

impl VertexMedia {
    pub(crate) fn new(gpu: &GpuDevice, groups: &mut BindGroupStore) -> Result<Self, GpuError> {
        let layout = groups.create_layout(
            gpu,
            &BindGroupLayoutDescriptor::new(entries().to_vec()).with_label("camera vertex media"),
        );
        let volume = |texel: &[u8; 4]| {
            let size = Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            };
            let texture = gpu.create_texture(
                &TextureDescriptor::new(
                    size,
                    TextureDimension::D3,
                    TextureFormat::Rgba8Unorm,
                    TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                )
                .with_label("identity media"),
            )?;
            gpu.write_texture(
                TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: Origin3d::default(),
                    aspect: TextureAspect::All,
                },
                texel,
                BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                size,
            )?;
            Ok::<_, GpuError>(texture)
        };
        Ok(Self {
            layout,
            fallback: [
                volume(&[0, 0, 0, 0])?,
                volume(&[255, 255, 255, 255])?,
                volume(&[0, 0, 0, 255])?,
            ],
            sampler: gpu.create_sampler(&SamplerDescriptor {
                label: Some("vertex media".into()),
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            })?,
        })
    }

    pub(crate) fn read(builder: &mut PassBuilder<'_>) -> VertexMediaInputs {
        VertexMediaInputs(VOLUMES.map(|name| builder.has_resource(name).then(|| builder.read(name))))
    }

    pub(crate) fn views(
        &self,
        inputs: &VertexMediaInputs,
        res: &RenderResources<'_>,
    ) -> Result<[TextureView; 3], GpuError> {
        let view = |index: usize| {
            let texture = match inputs.0[index].and_then(|id| res.allocations.texture_handle(id)) {
                Some(handle) => res.textures.texture(handle)?,
                None => &self.fallback[index],
            };
            Ok::<_, GpuError>(texture.create_view(&TextureViewDescriptor::default()))
        };
        Ok([view(0)?, view(1)?, view(2)?])
    }

    pub(crate) fn bind(
        &self,
        camera: GpuBufferId,
        inputs: &VertexMediaInputs,
        res: &RenderResources<'_>,
    ) -> Result<BindGroup, GpuError> {
        let views = self.views(inputs, res)?;
        self.bind_views(
            res.gpu,
            res.buffers.get(camera)?,
            res.bind_groups.get_layout(self.layout)?,
            Some(&views),
            &[],
        )
    }

    pub(crate) fn bind_identity(
        &self,
        gpu: &GpuDevice,
        camera: &Buffer,
        groups: &BindGroupStore,
    ) -> Result<BindGroup, GpuError> {
        self.bind_views(gpu, camera, groups.get_layout(self.layout)?, None, &[])
    }

    pub(crate) fn bind_views(
        &self,
        gpu: &GpuDevice,
        camera: &Buffer,
        layout: &BindGroupLayout,
        views: Option<&[TextureView; 3]>,
        extra: &[BindGroupEntry<'_>],
    ) -> Result<BindGroup, GpuError> {
        let identity;
        let views = match views {
            Some(views) => views,
            None => {
                identity = self
                    .fallback
                    .each_ref()
                    .map(|texture| texture.create_view(&TextureViewDescriptor::default()));
                &identity
            }
        };
        let mut entries = vec![
            BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 7,
                resource: BindingResource::Sampler(&self.sampler),
            },
        ];
        entries.extend(views.iter().enumerate().map(|(index, view)| BindGroupEntry {
            binding: index as u32 + 4,
            resource: BindingResource::TextureView(view),
        }));
        entries.extend_from_slice(extra);
        gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("camera vertex media"),
            layout,
            entries: &entries,
        })
    }
}
