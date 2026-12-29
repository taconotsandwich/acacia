use std::collections::{BTreeSet, HashMap};

use acacia_core::Resource;
use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::engine::RhiRenderGraph;
use acacia_shader::{ShaderVariantCache, VariantKey};

use super::targets::VFX_DEPTH_TARGET;

pub(super) const VFX_OUTPUT_DEPTH_TARGET: &str = "vfx_output_depth";

struct VfxOutputDepthGpu {
    bind_group_layout: acacia_gpu::api::BindGroupLayout,
    source_uv: acacia_gpu::StreamedBuffer,
    copy_shader: OutputDepthShader,
    clear_shader: OutputDepthShader,
    pipelines: std::sync::Mutex<HashMap<(acacia_rhi::TextureFormat, bool), acacia_gpu::api::RenderPipeline>>,
}

struct OutputDepthShader {
    layout: acacia_gpu::api::PipelineLayout,
    shader: acacia_gpu::api::ShaderModule,
}

impl OutputDepthShader {
    fn new(
        gpu: &GpuDevice,
        package: &acacia_gpu::ShaderArtifactPackage,
        layouts: &[Option<&acacia_gpu::api::BindGroupLayout>],
    ) -> Result<Self, GpuError> {
        use acacia_gpu::api::{PipelineLayoutDescriptor, ShaderModuleDescriptor};
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.particles.output_depth"),
            bind_group_layouts: layouts,
            immediate_size: 0,
        })?;
        let shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.particles.output_depth"),
            package,
        })?;
        Ok(Self { layout, shader })
    }
}

impl Resource for VfxOutputDepthGpu {}

impl VfxOutputDepthGpu {
    fn new(
        gpu: &GpuDevice,
        copy: &acacia_gpu::ShaderArtifactPackage,
        clear: &acacia_gpu::ShaderArtifactPackage,
    ) -> Result<Self, GpuError> {
        use acacia_rhi::{
            BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages,
            ShaderStages, TextureSampleType, TextureViewDimension,
        };
        let bind_group_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Depth,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ])
            .with_label("acacia.particles.output_depth"),
        )?;
        let copy_shader = OutputDepthShader::new(gpu, copy, &[Some(&bind_group_layout)])?;
        let clear_shader = OutputDepthShader::new(gpu, clear, &[])?;
        Ok(Self {
            bind_group_layout,
            source_uv: acacia_gpu::StreamedBuffer::new("acacia.particles.output_depth_uv", BufferUsages::UNIFORM),
            copy_shader,
            clear_shader,
            pipelines: Default::default(),
        })
    }

    fn pipeline(
        &self,
        gpu: &GpuDevice,
        format: acacia_rhi::TextureFormat,
        copy_scene: bool,
    ) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
        use acacia_gpu::api::{FragmentState, RenderPipelineDescriptor, VertexState};
        use acacia_rhi::DepthStencilState;
        let mut pipelines = self.pipelines.lock().expect("particle output depth cache poisoned");
        let key = (format, copy_scene);
        if let Some(pipeline) = pipelines.get(&key) {
            return Ok(pipeline.clone());
        }
        let shader = if copy_scene {
            &self.copy_shader
        } else {
            &self.clear_shader
        };
        let pipeline = gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("acacia.particles.output_depth"),
            layout: Some(&shader.layout),
            vertex: VertexState {
                module: &shader.shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &shader.shader,
                entry_point: Some("fs_main"),
                targets: &[],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(DepthStencilState {
                format,
                depth_write_enabled: Some(true),
                depth_compare: Some(acacia_core::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })?;
        pipelines.insert(key, pipeline.clone());
        Ok(pipeline)
    }
}

pub(super) fn add_vfx_output_depth(
    graph: &mut RhiRenderGraph,
    format: acacia_rhi::TextureFormat,
    extent: acacia_rhi::Extent3d,
) {
    let copy_scene = graph.has_resource(VFX_DEPTH_TARGET);
    let native = graph.native_output_rect();
    let source_uv = graph.output_upscale().source_uv;
    graph.add_pass("vfx_output_depth", |builder| {
        // Sampling reads the graph's single-sample depth companion. The graph
        // resolves a multisampled scene depth before this pass when necessary.
        let depth_id = copy_scene.then(|| builder.read(VFX_DEPTH_TARGET));
        builder.write_depth_region(VFX_OUTPUT_DEPTH_TARGET, format, extent);
        builder.set_execute_with_world(move |context, world, resources| {
            use acacia_gpu::api::{BindGroupDescriptor, BindGroupEntry, BindingResource};
            use acacia_rhi::{TextureAspect, TextureViewDescriptor};
            let Some(gpu_resources) = world.get_resource::<VfxOutputDepthGpu>() else {
                return;
            };
            let Ok(pipeline) = gpu_resources.pipeline(resources.gpu, format, copy_scene) else {
                return;
            };
            let group =
                if let Some(id) = depth_id {
                    let Some(handle) = resources.allocations.texture_handle(id) else {
                        return;
                    };
                    let Ok(texture) = resources.textures.texture(handle) else {
                        return;
                    };
                    let source = texture.create_view(&TextureViewDescriptor {
                        aspect: TextureAspect::DepthOnly,
                        ..Default::default()
                    });
                    let Ok(uv_buffer) = gpu_resources.source_uv.write(
                        resources.gpu,
                        bytemuck::bytes_of(&source_uv),
                        |buffer, bytes| context.write_buffer(buffer, 0, bytes),
                    ) else {
                        return;
                    };
                    let Ok(group) = resources.gpu.create_bind_group(&BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("acacia.particles.output_depth"),
                        layout: &gpu_resources.bind_group_layout,
                        entries: &[
                            BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(&source),
                            },
                            BindGroupEntry {
                                binding: 1,
                                resource: uv_buffer.as_entire_binding(),
                            },
                        ],
                    }) else {
                        return;
                    };
                    Some(group)
                } else {
                    None
                };
            let pass = context.pass();
            pass.set_pipeline(&pipeline);
            if let Some(group) = &group {
                pass.set_bind_group(0, group, &[]);
            }
            pass.set_viewport(
                native.0 as f32,
                native.1 as f32,
                native.2 as f32,
                native.3 as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(native.0, native.1, native.2, native.3);
            pass.draw(0..3, 0..1);
        });
    });
}

pub(super) fn prepare_vfx_output_depth_gpu(world: &mut World) {
    if world.get_resource::<VfxOutputDepthGpu>().is_some() {
        return;
    }
    let (copy, clear) = {
        let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
            return;
        };
        let Ok(copy) = shaders
            .library()
            .package(&VariantKey::new("vfx_output_depth", BTreeSet::new()))
            .cloned()
        else {
            return;
        };
        let Ok(clear) = shaders
            .library()
            .package(&VariantKey::new(
                "vfx_output_depth",
                BTreeSet::from(["CLEAR_OUTPUT_DEPTH".into()]),
            ))
            .cloned()
        else {
            return;
        };
        (copy, clear)
    };
    let result = {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        VfxOutputDepthGpu::new(&gpu, &copy, &clear)
    };
    match result {
        Ok(resources) => world.insert_resource(resources),
        Err(error) => tracing::warn!(%error, "failed to initialize particle output depth"),
    }
}
