use std::any::Any;
use std::collections::BTreeSet;

use acacia_core::Asset;
use acacia_ecs::Resource;
use acacia_gpu::{
    BindGroupEntry, BindGroupHandle, BindGroupLayoutHandle, BindGroupStore, BufferHandle,
    BufferStore, GpuDevice, Handle as GpuHandle, RuntimeTexture, SamplerCache, SamplerHandle,
    TextureHandle, TextureStore,
};
use acacia_image::Image;
use acacia_loader::Handle;
use acacia_render::RenderTargetSettings;
use acacia_shader::{preprocess, InMemorySourceProvider};

use crate::material::{AlphaMode, Material, MaterialGpuSignature, MaterialPipelineKind};

/// Blinn-Phong material with diffuse and specular response to lights.
#[derive(Debug, Clone)]
pub struct LitMaterial {
    pub base_color: [f32; 4],
    pub albedo_texture: Option<Handle<Image>>,
    pub albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub shininess: f32,
    pub alpha_mode: AlphaMode,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
}

impl acacia_core::Resource for LitMaterial {}
impl Asset for LitMaterial {}

impl Material for LitMaterial {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn pipeline_kind(&self) -> MaterialPipelineKind {
        MaterialPipelineKind::Lit
    }
    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }
    fn base_texture(&self) -> Option<&Handle<Image>> {
        self.albedo_texture.as_ref()
    }
    fn base_runtime_texture(&self) -> Option<GpuHandle<RuntimeTexture>> {
        self.albedo_runtime_texture
    }
    fn gpu_signature(&self, texture_ready: bool, texture_version: u64) -> MaterialGpuSignature {
        MaterialGpuSignature::new(
            MaterialPipelineKind::Lit,
            self.alpha_mode,
            self.albedo_texture.as_ref().map(Handle::id),
            self.albedo_runtime_texture.map(|texture| texture.to_bits()),
            texture_ready,
            texture_version,
            &[
                self.base_color[0],
                self.base_color[1],
                self.base_color[2],
                self.base_color[3],
                self.shininess,
                self.tiling[0],
                self.tiling[1],
                self.offset[0],
                self.offset[1],
            ],
        )
    }
    fn create_gpu_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        texture: TextureHandle,
        sampler: SamplerHandle,
        texture_ready: bool,
    ) -> Option<(BufferHandle, BindGroupHandle)> {
        let mut uniforms = self.to_uniforms();
        uniforms.has_texture = u32::from(texture_ready);
        Some(Self::create_bind_group_raw(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture,
            sampler,
        ))
    }
}

impl Default for LitMaterial {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            albedo_texture: None,
            albedo_runtime_texture: None,
            shininess: 32.0,
            alpha_mode: AlphaMode::Opaque,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
        }
    }
}

/// GPU-side uniform data for a lit material.
/// Must match the `LitMaterialUniforms` struct in `lit/forward.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LitMaterialUniforms {
    pub base_color: [f32; 4],
    pub shininess: f32,
    pub alpha_cutoff: f32,
    pub has_texture: u32,
    pub _padding: f32,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
}

impl LitMaterial {
    /// Build the GPU uniforms from this material's CPU-side data.
    pub fn to_uniforms(&self) -> LitMaterialUniforms {
        let alpha_cutoff = match self.alpha_mode {
            AlphaMode::Cutoff(c) => c,
            _ => 0.0,
        };
        LitMaterialUniforms {
            base_color: self.base_color,
            shininess: self.shininess,
            alpha_cutoff,
            has_texture: if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
                1
            } else {
                0
            },
            _padding: 0.0,
            tiling: self.tiling,
            offset: self.offset,
        }
    }

    /// Build uniforms from raw parameters (used by engine when no full material is available).
    pub fn uniforms_from_params(
        base_color: [f32; 4],
        shininess: f32,
        alpha_cutoff: f32,
    ) -> LitMaterialUniforms {
        LitMaterialUniforms {
            base_color,
            shininess,
            alpha_cutoff,
            has_texture: 0,
            _padding: 0.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
        }
    }

    /// Create the bind group layout for lit material (group 3):
    /// binding 0 = uniform buffer, binding 1 = texture, binding 2 = sampler.
    pub fn bind_group_layout(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
    ) -> BindGroupLayoutHandle {
        bind_groups.create_layout(
            gpu,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("lit_material"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            },
        )
    }

    /// Create a bind group for this material's uniforms, texture, and sampler.
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group(
        &self,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        texture_handle: TextureHandle,
        sampler_handle: SamplerHandle,
    ) -> (BufferHandle, BindGroupHandle) {
        let uniforms = self.to_uniforms();
        Self::create_bind_group_raw(
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
            layout,
            &uniforms,
            texture_handle,
            sampler_handle,
        )
    }

    /// Create a bind group from raw uniforms (no full LitMaterial needed).
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group_raw(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        uniforms: &LitMaterialUniforms,
        texture_handle: TextureHandle,
        sampler_handle: SamplerHandle,
    ) -> (BufferHandle, BindGroupHandle) {
        let data = bytemuck::bytes_of(uniforms);
        let buffer = buffers.create_init(gpu, "lit_material", data, wgpu::BufferUsages::UNIFORM);
        let bind_group = bind_groups
            .create_group(
                gpu,
                layout,
                &[
                    BindGroupEntry::Buffer {
                        binding: 0,
                        handle: buffer,
                    },
                    BindGroupEntry::TextureView {
                        binding: 1,
                        handle: texture_handle,
                    },
                    BindGroupEntry::Sampler {
                        binding: 2,
                        handle: sampler_handle,
                    },
                ],
                buffers,
                textures,
                samplers,
            )
            .expect("failed to create lit material bind group");
        (buffer, bind_group)
    }

    /// Preprocess the lit forward shader from `shaders/lit/forward.wgsl`.
    pub fn shader_source() -> String {
        Self::shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the lit forward shader with custom variant defines.
    pub fn shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        let mut provider = InMemorySourceProvider::new();
        provider.insert(
            "shaders/common/constants.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl")),
        );
        provider.insert(
            "shaders/common/math.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/math.wgsl")),
        );
        provider.insert(
            "shaders/common/uniforms.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/uniforms.wgsl")),
        );
        provider.insert(
            "shaders/common/vertex.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/vertex.wgsl")),
        );
        provider.insert(
            "shaders/common/instance.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/instance.wgsl")),
        );
        provider.insert(
            "shaders/common/noise.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/noise.wgsl")),
        );
        provider.insert(
            "shaders/common/lod_dither.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/common/lod_dither.wgsl")),
        );
        provider.insert(
            "shaders/light/types.wgsl",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/light/types.wgsl")),
        );
        let root_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/lit/forward.wgsl"));
        let output = preprocess("shaders/lit/forward.wgsl", root_source, defines, &provider)
            .expect("lit shader preprocessing failed");
        output.wgsl
    }
}

/// ECS resource holding forward lit render pipeline variants.
///
/// Each (alpha_mode, forward-plus) combination compiles in two variants today:
/// a baseline variant and an `LOD_CROSSFADE`-enabled variant. Per-draw
/// selection between the two lands in commit 2.6; for now both pipelines are
/// built so the shader-variant cache path is exercised.
pub struct LitPipelineRes {
    pub opaque_pipeline: wgpu::RenderPipeline,
    pub cutoff_pipeline: wgpu::RenderPipeline,
    pub blend_pipeline: wgpu::RenderPipeline,
    pub forward_plus_opaque_pipeline: wgpu::RenderPipeline,
    pub forward_plus_cutoff_pipeline: wgpu::RenderPipeline,
    pub forward_plus_blend_pipeline: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_crossfade: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::cutoff_pipeline`].
    pub cutoff_pipeline_crossfade: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::blend_pipeline`].
    pub blend_pipeline_crossfade: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_plus_opaque_pipeline`].
    pub forward_plus_opaque_pipeline_crossfade: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_plus_cutoff_pipeline`].
    pub forward_plus_cutoff_pipeline_crossfade: wgpu::RenderPipeline,
    /// Crossfade-enabled variant of [`Self::forward_plus_blend_pipeline`].
    pub forward_plus_blend_pipeline_crossfade: wgpu::RenderPipeline,
    pub forward_plus_bg_layout: wgpu::BindGroupLayout,
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub light_bg_layout: BindGroupLayoutHandle,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub material_bg_layout: BindGroupLayoutHandle,
    pub instance_bg_layout: BindGroupLayoutHandle,
    /// Empty bind group bound on the GPU-driven lit path at the layout slots the
    /// GPU-driven lit shader does not read (group 2 model, group 5 forward-plus).
    /// Bound only to satisfy wgpu's "all layout slots bound" rule.
    pub empty_bg: wgpu::BindGroup,
    /// Raw group-4 layout (instances + visible_indices) for the GPU-driven lit
    /// pipeline, kept so the draw loop can build the inline group-4 bind group
    /// from graph-resolved buffers at execute time. Identical in shape to the
    /// unlit path's `gpu_driven_instance_bgl`.
    pub gpu_driven_instance_bgl: wgpu::BindGroupLayout,
    /// GPU-driven + BINDLESS lit pipeline (slice 5). Compiled from the lit
    /// shader with `GPU_DRIVEN_INSTANCING` + `BINDLESS`; samples each instance's
    /// albedo + per-material params (base_color / tiling / offset / alpha_cutoff
    /// / shininess / has_texture) from a dedicated group-6 bindless array, and
    /// runs Blinn-Phong over the group-1 light buffer EXACTLY as the legacy
    /// (NON-Forward+) lit fragment does. Selected by the `OpaqueUnlitFeature`
    /// lit sub-pass GPU-driven branch when a `LitGpuDrivenState` +
    /// `BindlessTextures` are present. `None` when the adapter lacks the bindless
    /// features, so the lit GPU-driven path is simply never taken there (the
    /// producer also gates on it). Group 5 is the empty layout (Forward+ is never
    /// combined with this path); group 6 is the bindless array.
    pub bindless_pipeline: Option<wgpu::RenderPipeline>,
    /// Group-6 layout the lit bindless pipeline was built with (capacity
    /// `DEFAULT_BINDLESS_CAPACITY`). A `BindlessTextures` of the same capacity is
    /// layout-compatible. `None` mirrors `bindless_pipeline`.
    pub bindless_textures_bgl: Option<wgpu::BindGroupLayout>,
}

impl Resource for LitPipelineRes {}

impl LitPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
        camera_bg_layout: BindGroupLayoutHandle,
        light_bg_layout: BindGroupLayoutHandle,
        model_bg_layout: BindGroupLayoutHandle,
        instance_bg_layout: BindGroupLayoutHandle,
        target_settings: &RenderTargetSettings,
    ) -> Self {
        let hdr_format = target_settings.hdr_format;
        let depth_format = target_settings.depth_format;
        let sample_count = target_settings.sample_count;
        let material_bg_layout = LitMaterial::bind_group_layout(gpu, bind_groups);

        let shader_source = LitMaterial::shader_source();
        let shader_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("lit_shader"),
                source: wgpu::ShaderSource::Wgsl(shader_source.into()),
            });
        let mut forward_plus_defines = BTreeSet::new();
        forward_plus_defines.insert("FORWARD_PLUS".to_string());
        let forward_plus_shader_source =
            LitMaterial::shader_source_with_defines(&forward_plus_defines);
        let forward_plus_shader_module =
            gpu.device()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("lit_forward_plus_shader"),
                    source: wgpu::ShaderSource::Wgsl(forward_plus_shader_source.into()),
                });

        let mut crossfade_defines = BTreeSet::new();
        crossfade_defines.insert("LOD_CROSSFADE".to_string());
        let crossfade_shader_source = LitMaterial::shader_source_with_defines(&crossfade_defines);
        let crossfade_shader_module =
            gpu.device()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("lit_shader_crossfade"),
                    source: wgpu::ShaderSource::Wgsl(crossfade_shader_source.into()),
                });

        let mut forward_plus_crossfade_defines = BTreeSet::new();
        forward_plus_crossfade_defines.insert("FORWARD_PLUS".to_string());
        forward_plus_crossfade_defines.insert("LOD_CROSSFADE".to_string());
        let forward_plus_crossfade_shader_source =
            LitMaterial::shader_source_with_defines(&forward_plus_crossfade_defines);
        let forward_plus_crossfade_shader_module =
            gpu.device()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("lit_forward_plus_shader_crossfade"),
                    source: wgpu::ShaderSource::Wgsl(forward_plus_crossfade_shader_source.into()),
                });

        let camera_layout = bind_groups.get_layout(camera_bg_layout).unwrap();
        let light_layout = bind_groups.get_layout(light_bg_layout).unwrap();
        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();
        let material_layout = bind_groups.get_layout(material_bg_layout).unwrap();
        let instance_layout = bind_groups.get_layout(instance_bg_layout).unwrap();
        let forward_plus_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("forward_plus_lighting"),
                    entries: &[
                        forward_plus_storage_entry(0),
                        forward_plus_storage_entry(1),
                        forward_plus_storage_entry(2),
                    ],
                });

        // The instance buffer lives at @group(4); forward-plus storage layouts
        // are at @group(5) in the WGSL so they don't collide with the shared
        // instance buffer binding used by every PBR/Lit/Stylized/Unlit shader.
        let pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("lit_pipeline"),
                    bind_group_layouts: &[
                        camera_layout,
                        light_layout,
                        model_layout,
                        material_layout,
                        instance_layout,
                    ],
                    immediate_size: 0,
                });
        let forward_plus_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("lit_forward_plus_pipeline"),
                    bind_group_layouts: &[
                        camera_layout,
                        light_layout,
                        model_layout,
                        material_layout,
                        instance_layout,
                        &forward_plus_bg_layout,
                    ],
                    immediate_size: 0,
                });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: 48,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 24,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 3,
                },
            ],
        };

        let make_pipeline = |label: &str,
                             module: &wgpu::ShaderModule,
                             layout: &wgpu::PipelineLayout,
                             blend: Option<wgpu::BlendState>,
                             depth_write: bool|
         -> wgpu::RenderPipeline {
            gpu.device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(layout),
                    vertex: wgpu::VertexState {
                        module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: hdr_format,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: Some(wgpu::Face::Back),
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: depth_format,
                        depth_write_enabled: depth_write,
                        depth_compare: wgpu::CompareFunction::Less,
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: sample_count,
                        ..Default::default()
                    },
                    multiview_mask: None,
                    cache: None,
                })
        };

        let opaque_pipeline =
            make_pipeline("lit_opaque", &shader_module, &pipeline_layout, None, true);
        let cutoff_pipeline =
            make_pipeline("lit_cutoff", &shader_module, &pipeline_layout, None, true);
        let blend_pipeline = make_pipeline(
            "lit_blend",
            &shader_module,
            &pipeline_layout,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        let forward_plus_opaque_pipeline = make_pipeline(
            "lit_forward_plus_opaque",
            &forward_plus_shader_module,
            &forward_plus_pipeline_layout,
            None,
            true,
        );
        let forward_plus_cutoff_pipeline = make_pipeline(
            "lit_forward_plus_cutoff",
            &forward_plus_shader_module,
            &forward_plus_pipeline_layout,
            None,
            true,
        );
        let forward_plus_blend_pipeline = make_pipeline(
            "lit_forward_plus_blend",
            &forward_plus_shader_module,
            &forward_plus_pipeline_layout,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );

        let opaque_pipeline_crossfade = make_pipeline(
            "lit_opaque_crossfade",
            &crossfade_shader_module,
            &pipeline_layout,
            None,
            true,
        );
        let cutoff_pipeline_crossfade = make_pipeline(
            "lit_cutoff_crossfade",
            &crossfade_shader_module,
            &pipeline_layout,
            None,
            true,
        );
        let blend_pipeline_crossfade = make_pipeline(
            "lit_blend_crossfade",
            &crossfade_shader_module,
            &pipeline_layout,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );
        let forward_plus_opaque_pipeline_crossfade = make_pipeline(
            "lit_forward_plus_opaque_crossfade",
            &forward_plus_crossfade_shader_module,
            &forward_plus_pipeline_layout,
            None,
            true,
        );
        let forward_plus_cutoff_pipeline_crossfade = make_pipeline(
            "lit_forward_plus_cutoff_crossfade",
            &forward_plus_crossfade_shader_module,
            &forward_plus_pipeline_layout,
            None,
            true,
        );
        let forward_plus_blend_pipeline_crossfade = make_pipeline(
            "lit_forward_plus_blend_crossfade",
            &forward_plus_crossfade_shader_module,
            &forward_plus_pipeline_layout,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
        );

        // --- GPU-driven + BINDLESS lit pipeline (slice 5) ---
        // The empty layout fills the GPU-driven lit pipeline's group-2 (model)
        // and group-5 (forward-plus) slots, which the GPU_DRIVEN_INSTANCING +
        // BINDLESS shader does not read. Groups 0/1/3/4/6 keep their indices.
        let empty_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("lit_empty"),
                    entries: &[],
                });
        let empty_bg = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lit_empty"),
            layout: &empty_layout,
            entries: &[],
        });

        // Two-binding group-4 (instances + visible_indices) for the GPU-driven
        // vertex shader, identical in shape to the unlit path's layout.
        let gpu_driven_instance_bgl =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("lit_instance_buffer_gpu_driven"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::VERTEX,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });

        // Built only when the adapter advertises the bindless features (mirrors
        // the unlit path). Absent them, the lit GPU-driven path is never taken.
        let bindless_features = wgpu::Features::TEXTURE_BINDING_ARRAY
            | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
            | wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY;
        let (bindless_pipeline, bindless_textures_bgl) = if gpu
            .features()
            .contains(bindless_features)
        {
            let mut bindless_defines = BTreeSet::new();
            bindless_defines.insert("GPU_DRIVEN_INSTANCING".to_string());
            bindless_defines.insert("BINDLESS".to_string());
            let bindless_shader_source = LitMaterial::shader_source_with_defines(&bindless_defines);
            let bindless_shader_module =
                gpu.device()
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("lit_shader_bindless"),
                        source: wgpu::ShaderSource::Wgsl(bindless_shader_source.into()),
                    });

            // Group-6 layout: the bindless albedo array + sampler + per-slot
            // params. Built with the SAME descriptor
            // `BindlessTextures::with_capacity` uses (capacity
            // DEFAULT_BINDLESS_CAPACITY), so a registry of that capacity
            // produces a layout-compatible bind group.
            let bindless_textures_bgl =
                gpu.device()
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("lit_bindless_textures"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Texture {
                                    sample_type: wgpu::TextureSampleType::Float {
                                        filterable: true,
                                    },
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                    multisampled: false,
                                },
                                count: Some(
                                    std::num::NonZeroU32::new(
                                        crate::bindless::DEFAULT_BINDLESS_CAPACITY,
                                    )
                                    .expect("capacity >= 1"),
                                ),
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 2,
                                visibility: wgpu::ShaderStages::FRAGMENT,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                        ],
                    });

            // Pipeline layout slots: 0 camera, 1 light, 2 empty (model
            // unused), 3 material (dummy; bindless reads params from group 6),
            // 4 instances+visible, 5 empty (Forward+ unused on this path), 6
            // bindless array. `max_bind_groups >= 7` so slot 6 is available.
            let bindless_pipeline_layout =
                gpu.device()
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("lit_pipeline_bindless"),
                        bind_group_layouts: &[
                            camera_layout,
                            light_layout,
                            &empty_layout,
                            material_layout,
                            &gpu_driven_instance_bgl,
                            &empty_layout,
                            &bindless_textures_bgl,
                        ],
                        immediate_size: 0,
                    });

            let pipeline = gpu
                .device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("lit_bindless"),
                    layout: Some(&bindless_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &bindless_shader_module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &bindless_shader_module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: hdr_format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: Some(wgpu::Face::Back),
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: depth_format,
                        depth_write_enabled: true,
                        depth_compare: wgpu::CompareFunction::Less,
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: sample_count,
                        ..Default::default()
                    },
                    multiview_mask: None,
                    cache: None,
                });

            (Some(pipeline), Some(bindless_textures_bgl))
        } else {
            (None, None)
        };

        Self {
            opaque_pipeline,
            cutoff_pipeline,
            blend_pipeline,
            forward_plus_opaque_pipeline,
            forward_plus_cutoff_pipeline,
            forward_plus_blend_pipeline,
            opaque_pipeline_crossfade,
            cutoff_pipeline_crossfade,
            blend_pipeline_crossfade,
            forward_plus_opaque_pipeline_crossfade,
            forward_plus_cutoff_pipeline_crossfade,
            forward_plus_blend_pipeline_crossfade,
            forward_plus_bg_layout,
            camera_bg_layout,
            light_bg_layout,
            model_bg_layout,
            material_bg_layout,
            instance_bg_layout,
            empty_bg,
            gpu_driven_instance_bgl,
            bindless_pipeline,
            bindless_textures_bgl,
        }
    }

    pub fn pipeline_for(&self, alpha_mode: AlphaMode) -> &wgpu::RenderPipeline {
        self.pipeline_for_mode(alpha_mode, false)
    }

    pub fn pipeline_for_mode(
        &self,
        alpha_mode: AlphaMode,
        forward_plus: bool,
    ) -> &wgpu::RenderPipeline {
        self.pipeline_for_mode_with_crossfade(alpha_mode, forward_plus, false)
    }

    /// Pick the pipeline matching the given `alpha_mode`, `forward_plus`, and
    /// `crossfade` flags. Pass `crossfade = true` to select the
    /// `LOD_CROSSFADE`-enabled variant. The per-draw plumbing for the flag
    /// lands in commit 2.6; today the public callers should pass `false`.
    pub fn pipeline_for_mode_with_crossfade(
        &self,
        alpha_mode: AlphaMode,
        forward_plus: bool,
        crossfade: bool,
    ) -> &wgpu::RenderPipeline {
        match (alpha_mode, forward_plus, crossfade) {
            (AlphaMode::Opaque, true, true) => &self.forward_plus_opaque_pipeline_crossfade,
            (AlphaMode::Cutoff(_), true, true) => &self.forward_plus_cutoff_pipeline_crossfade,
            (AlphaMode::Blend, true, true) => &self.forward_plus_blend_pipeline_crossfade,
            (AlphaMode::Opaque, true, false) => &self.forward_plus_opaque_pipeline,
            (AlphaMode::Cutoff(_), true, false) => &self.forward_plus_cutoff_pipeline,
            (AlphaMode::Blend, true, false) => &self.forward_plus_blend_pipeline,
            (AlphaMode::Opaque, false, true) => &self.opaque_pipeline_crossfade,
            (AlphaMode::Cutoff(_), false, true) => &self.cutoff_pipeline_crossfade,
            (AlphaMode::Blend, false, true) => &self.blend_pipeline_crossfade,
            (AlphaMode::Opaque, false, false) => &self.opaque_pipeline,
            (AlphaMode::Cutoff(_), false, false) => &self.cutoff_pipeline,
            (AlphaMode::Blend, false, false) => &self.blend_pipeline,
        }
    }
}

fn forward_plus_storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

// Compile-time size assertion (must match WGSL layout: 48 bytes)
const _: () = assert!(std::mem::size_of::<LitMaterialUniforms>() == 48);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_white_lit() {
        let mat = LitMaterial::default();
        assert_eq!(mat.base_color, [1.0, 1.0, 1.0, 1.0]);
        assert!(mat.albedo_texture.is_none());
        assert_eq!(mat.shininess, 32.0);
        assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
        assert_eq!(mat.tiling, [1.0, 1.0]);
        assert_eq!(mat.offset, [0.0, 0.0]);
    }

    #[test]
    fn uniforms_layout_size() {
        assert_eq!(std::mem::size_of::<LitMaterialUniforms>(), 48);
        assert_eq!(std::mem::align_of::<LitMaterialUniforms>(), 4);
    }

    #[test]
    fn uniforms_from_default() {
        let mat = LitMaterial::default();
        let u = mat.to_uniforms();
        assert_eq!(u.base_color, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(u.shininess, 32.0);
        assert_eq!(u.alpha_cutoff, 0.0);
        assert_eq!(u.has_texture, 0);
        assert_eq!(u.tiling, [1.0, 1.0]);
        assert_eq!(u.offset, [0.0, 0.0]);
    }

    #[test]
    fn uniforms_with_cutoff() {
        let mat = LitMaterial {
            alpha_mode: AlphaMode::Cutoff(0.5),
            ..Default::default()
        };
        let u = mat.to_uniforms();
        assert_eq!(u.alpha_cutoff, 0.5);
    }

    #[test]
    fn uniforms_from_params_helper() {
        let u = LitMaterial::uniforms_from_params([1.0, 0.0, 0.0, 1.0], 64.0, 0.0);
        assert_eq!(u.base_color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(u.shininess, 64.0);
        assert_eq!(u.has_texture, 0);
    }

    #[test]
    fn shader_preprocesses_successfully() {
        let source = LitMaterial::shader_source();
        assert!(source.contains("LitMaterialUniforms"));
        assert!(source.contains("fn vs_main"));
        assert!(source.contains("fn fs_main"));
        assert!(source.contains("blinn_phong_directional"));
        assert!(source.contains("light_buffer"));
    }

    #[test]
    fn forward_plus_shader_variant_preprocesses_successfully() {
        let mut defines = BTreeSet::new();
        defines.insert("FORWARD_PLUS".to_string());
        let source = LitMaterial::shader_source_with_defines(&defines);
        assert!(source.contains("ForwardPlusCluster"));
        assert!(source.contains("forward_plus_light_indices"));
        assert!(source.contains("forward_plus_cluster_index"));
    }

    #[test]
    fn bindless_shader_variant_preprocesses_with_group6_bindings() {
        let mut defines = BTreeSet::new();
        defines.insert("GPU_DRIVEN_INSTANCING".to_string());
        defines.insert("BINDLESS".to_string());
        let source = LitMaterial::shader_source_with_defines(&defines);
        // Group-6 bindless array + sampler + params storage are declared.
        assert!(source.contains("@group(6) @binding(0) var bindless_textures"));
        assert!(source.contains("@group(6) @binding(1) var bindless_sampler"));
        assert!(source.contains("@group(6) @binding(2) var<storage, read> material_params"));
        // The BINDLESS fragment reads per-instance shininess from its params slot.
        assert!(source.contains("p.shininess"));
        // The GPU-driven vertex path carries the per-instance material index.
        assert!(source.contains("material_index"));
    }

    /// The lit shader variants used by the pipeline (baseline, FORWARD_PLUS,
    /// LOD_CROSSFADE, and the slice-5 GPU_DRIVEN_INSTANCING + BINDLESS) must each
    /// parse and validate as WGSL. This guards the bindless variant's group-6
    /// bindings + the shared (shininess-parameterised) Blinn-Phong helpers
    /// against a malformed module before any GPU pipeline build.
    #[test]
    fn lit_shader_variants_are_valid_wgsl() {
        use wgpu::naga;
        let variant = |defines: &[&str]| -> (String, String) {
            let set: BTreeSet<String> = defines.iter().map(|s| s.to_string()).collect();
            (
                defines.join("+"),
                LitMaterial::shader_source_with_defines(&set),
            )
        };
        let variants = [
            variant(&[]),
            variant(&["FORWARD_PLUS"]),
            variant(&["LOD_CROSSFADE"]),
            variant(&["GPU_DRIVEN_INSTANCING", "BINDLESS"]),
        ];
        for (label, src) in &variants {
            let module = naga::front::wgsl::parse_str(src)
                .unwrap_or_else(|e| panic!("lit variant [{label}] failed to parse: {e:?}\n{src}"));
            let mut validator = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            );
            validator
                .validate(&module)
                .unwrap_or_else(|e| panic!("lit variant [{label}] failed to validate: {e:?}"));
        }
    }
}
