use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, ComputePass, ComputePipeline,
    ComputePipelineDescriptor, PipelineLayoutDescriptor, TexelCopyTextureInfo, TextureView,
};
use acacia_gpu::{GpuBufferId, GpuDevice, GpuError, GpuTextureId};
use acacia_render::{RenderResources, VirtualResourceId};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BufferDataLayout, Extent3d, Origin3d, ShaderStages, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureViewDescriptor,
};
use acacia_shader::{ShaderError, ShaderLibrary};

use super::super::inputs::uniform;
use super::super::temporal::TemporalPass;
use super::{resource, resource_view, sampled, shader_module, storage};

#[derive(Clone, Copy)]
pub(in crate::cloud_render) struct ResolveIds {
    pub raw: [VirtualResourceId; 4],
    pub previous: Option<[VirtualResourceId; 4]>,
    pub fields: [VirtualResourceId; 4],
    pub depth: VirtualResourceId,
}

pub(in crate::cloud_render) struct TemporalGpu {
    layout: BindGroupLayout,
    pipeline: ComputePipeline,
    empty: [TextureView; 2],
}

impl TemporalGpu {
    pub fn new(gpu: &GpuDevice, library: &ShaderLibrary, inputs: &BindGroupLayout) -> Result<Self, ShaderError> {
        let mut entries = vec![uniform(0), uniform(1)];
        for binding in 2..6 {
            entries.push(storage(
                binding,
                if binding < 4 {
                    TextureFormat::Rgba16Float
                } else {
                    TextureFormat::Rgba32Float
                },
            ));
        }
        for binding in 6..14 {
            entries.push(sampled(
                binding,
                TextureSampleType::Float { filterable: false },
                ShaderStages::COMPUTE,
            ));
        }
        entries.push(sampled(14, TextureSampleType::Depth, ShaderStages::COMPUTE));
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(entries.to_vec()).with_label("cloud reconstruction"),
        )?;
        let module = shader_module(gpu, library, "cloud_resolve")?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("cloud reconstruction"),
            bind_group_layouts: &[Some(&layout), Some(inputs)],
            immediate_size: 0,
        })?;
        let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("cloud reconstruction"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        })?;
        Ok(Self {
            layout,
            pipeline,
            empty: [
                empty(gpu, TextureFormat::Rgba16Float, 8)?,
                empty(gpu, TextureFormat::Rgba32Float, 16)?,
            ],
        })
    }

    pub fn previous_views(
        &self,
        resources: &RenderResources<'_>,
        previous: Option<[VirtualResourceId; 4]>,
    ) -> Result<[TextureView; 4], GpuError> {
        if let Some(prev) = previous {
            Ok([
                resource_view(resources, prev[0], false)?,
                resource_view(resources, prev[1], false)?,
                resource_view(resources, prev[2], false)?,
                resource_view(resources, prev[3], false)?,
            ])
        } else {
            Ok([
                self.empty[0].clone(),
                self.empty[0].clone(),
                self.empty[1].clone(),
                self.empty[1].clone(),
            ])
        }
    }

    pub fn resolve(
        &self,
        pass: &mut ComputePass<'_>,
        resources: &RenderResources<'_>,
        camera: GpuBufferId,
        inputs: &BindGroup,
        temporal: &TemporalPass,
        ids: ResolveIds,
    ) -> Result<[GpuTextureId; 4], GpuError> {
        let previous = self.previous_views(resources, ids.previous)?;
        let outputs = ids
            .fields
            .map(|id| resource_view(resources, id, false))
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        let current = ids
            .raw
            .map(|id| resource_view(resources, id, false))
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        let depth = resource_view(resources, ids.depth, true)?;
        let mut entries = vec![
            BindGroupEntry {
                binding: 0,
                resource: resources.buffers.get(camera)?.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: temporal.buffer.as_entire_binding(),
            },
        ];
        for (index, view) in outputs.iter().enumerate() {
            entries.push(BindGroupEntry {
                binding: index as u32 + 2,
                resource: BindingResource::TextureView(view),
            });
        }
        for (index, view) in current.iter().chain(previous.iter()).enumerate() {
            entries.push(BindGroupEntry {
                binding: index as u32 + 6,
                resource: BindingResource::TextureView(view),
            });
        }
        entries.push(BindGroupEntry {
            binding: 14,
            resource: BindingResource::TextureView(&depth),
        });
        let group = resources.gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("cloud reconstruction"),
            layout: &self.layout,
            entries: &entries,
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
        })?;
        let fields = [
            resource(resources, ids.fields[0])?,
            resource(resources, ids.fields[1])?,
            resource(resources, ids.fields[2])?,
            resource(resources, ids.fields[3])?,
        ];
        let size = resources.textures.texture(fields[0])?.size();
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.set_bind_group(1, inputs, &[]);
        pass.dispatch_workgroups(size.width.div_ceil(8), size.height.div_ceil(8), 1);
        Ok(fields)
    }
}

fn empty(gpu: &GpuDevice, format: TextureFormat, bytes: usize) -> Result<TextureView, GpuError> {
    let size = Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let texture = gpu.create_texture(
        &TextureDescriptor::new(
            size,
            TextureDimension::D2,
            format,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("cloud unavailable history"),
    )?;
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &vec![0; bytes],
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(bytes as u32),
            rows_per_image: Some(1),
        },
        size,
    )?;
    Ok(texture.create_view(&TextureViewDescriptor::default()))
}
