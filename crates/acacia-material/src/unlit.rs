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

use crate::material::{
    AlphaMode, Material, MaterialGpuSignature, MaterialPipelineKind, TextureSampler,
    PBR_TEXTURE_SLOT_COUNT,
};

/// Flat-color or textured material with no lighting response.
#[derive(Debug, Clone)]
pub struct UnlitMaterial {
    pub base_color: [f32; 4],
    pub albedo_texture: Option<Handle<Image>>,
    pub albedo_runtime_texture: Option<GpuHandle<RuntimeTexture>>,
    pub alpha_mode: AlphaMode,
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    /// UV rotation in radians about the UV-space origin (0,0). Matches glTF
    /// `KHR_texture_transform` rotation; composed in KHR order (scale, then
    /// rotate, then translate) with `tiling`/`offset`. Default 0.0 is identity.
    pub uv_rotation: f32,
    pub double_sided: bool,
    /// Authored GPU sampler for the base-color texture.
    pub base_color_sampler: TextureSampler,
}

impl acacia_core::Resource for UnlitMaterial {}
impl Asset for UnlitMaterial {}

impl Material for UnlitMaterial {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn pipeline_kind(&self) -> MaterialPipelineKind {
        MaterialPipelineKind::Unlit
    }
    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }
    fn double_sided(&self) -> bool {
        self.double_sided
    }
    fn base_texture(&self) -> Option<&Handle<Image>> {
        self.albedo_texture.as_ref()
    }
    fn base_runtime_texture(&self) -> Option<GpuHandle<RuntimeTexture>> {
        self.albedo_runtime_texture
    }
    fn set_base_runtime_texture(&mut self, texture: Option<GpuHandle<RuntimeTexture>>) {
        self.albedo_runtime_texture = texture;
    }
    fn texture_samplers(&self) -> [TextureSampler; PBR_TEXTURE_SLOT_COUNT] {
        let mut samplers = [TextureSampler::default(); PBR_TEXTURE_SLOT_COUNT];
        samplers[0] = self.base_color_sampler;
        samplers
    }
    fn gpu_signature(&self, texture_ready: bool, texture_version: u64) -> MaterialGpuSignature {
        MaterialGpuSignature::new(
            MaterialPipelineKind::Unlit,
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
                self.tiling[0],
                self.tiling[1],
                self.offset[0],
                self.offset[1],
                self.uv_rotation,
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

impl Default for UnlitMaterial {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            albedo_texture: None,
            albedo_runtime_texture: None,
            alpha_mode: AlphaMode::Opaque,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            uv_rotation: 0.0,
            double_sided: false,
            base_color_sampler: TextureSampler::default(),
        }
    }
}

/// GPU-side uniform data for an unlit material.
/// Must match the `MaterialUniforms` struct in `unlit.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UnlitMaterialUniforms {
    pub base_color: [f32; 4],
    pub tiling: [f32; 2],
    pub offset: [f32; 2],
    pub alpha_cutoff: f32,
    pub has_texture: u32,
    /// UV rotation in radians (glTF `KHR_texture_transform` convention). Occupies
    /// the first former `_padding` slot, so a default 0.0 keeps the bytes
    /// identical and the struct stays 48 bytes.
    pub uv_rotation: f32,
    pub _padding: f32,
}

impl UnlitMaterial {
    /// Build the GPU uniforms from this material's CPU-side data.
    pub fn to_uniforms(&self) -> UnlitMaterialUniforms {
        let alpha_cutoff = match self.alpha_mode {
            AlphaMode::Cutoff(c) => c,
            _ => 0.0,
        };
        UnlitMaterialUniforms {
            base_color: self.base_color,
            tiling: self.tiling,
            offset: self.offset,
            alpha_cutoff,
            has_texture: if self.albedo_texture.is_some() || self.albedo_runtime_texture.is_some() {
                1
            } else {
                0
            },
            uv_rotation: self.uv_rotation,
            _padding: 0.0,
        }
    }

    /// Build uniforms from raw parameters (used by engine when no full material is available).
    pub fn uniforms_from_color(base_color: [f32; 4]) -> UnlitMaterialUniforms {
        UnlitMaterialUniforms {
            base_color,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_cutoff: 0.0,
            has_texture: 0,
            uv_rotation: 0.0,
            _padding: 0.0,
        }
    }

    /// Create the bind group layout for unlit material (group 3):
    /// binding 0 = uniform buffer, binding 1 = texture, binding 2 = sampler.
    pub fn bind_group_layout(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
    ) -> BindGroupLayoutHandle {
        bind_groups.create_layout(
            gpu,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("unlit_material"),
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
    ///
    /// `texture_handle` is the albedo texture or a white fallback.
    /// `sampler_handle` is the sampler to use for the texture.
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

    /// Create a bind group from raw uniforms (no full UnlitMaterial needed).
    #[allow(clippy::too_many_arguments)]
    pub fn create_bind_group_raw(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
        layout: BindGroupLayoutHandle,
        uniforms: &UnlitMaterialUniforms,
        texture_handle: TextureHandle,
        sampler_handle: SamplerHandle,
    ) -> (BufferHandle, BindGroupHandle) {
        let data = bytemuck::bytes_of(uniforms);
        let buffer = buffers.create_init(gpu, "unlit_material", data, wgpu::BufferUsages::UNIFORM);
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
            .expect("failed to create unlit material bind group");
        (buffer, bind_group)
    }

    fn shader_source() -> String {
        Self::shader_source_with_defines(&BTreeSet::new())
    }

    /// Preprocess the unlit forward shader with custom variant defines (e.g.
    /// `GPU_DRIVEN_INSTANCING` for the GPU-driven instanced draw path).
    pub fn shader_source_with_defines(defines: &BTreeSet<String>) -> String {
        let mut provider = InMemorySourceProvider::new();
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
        let root_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/unlit/unlit.wgsl"));
        let output = preprocess("shaders/unlit/unlit.wgsl", root_source, defines, &provider)
            .expect("unlit shader preprocessing failed");
        output.wgsl
    }
}

/// Create a 1x1 white RGBA8 texture for use as a fallback when no albedo texture is set.
pub fn create_white_fallback_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
) -> TextureHandle {
    let desc = acacia_gpu::TextureDescriptor {
        label: "white_fallback",
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
    };
    let handle = textures.create(gpu, &desc);
    textures
        .write(
            gpu,
            handle,
            &[255u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        )
        .expect("failed to write white fallback texture");
    handle
}

/// ECS resource holding the unlit render pipeline variants and their bind group layouts.
pub struct UnlitPipelineRes {
    pub opaque_pipeline: wgpu::RenderPipeline,
    pub cutoff_pipeline: wgpu::RenderPipeline,
    pub blend_pipeline: wgpu::RenderPipeline,
    /// Double-sided (cull-disabled) variant of [`Self::opaque_pipeline`].
    pub opaque_pipeline_double_sided: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::cutoff_pipeline`].
    pub cutoff_pipeline_double_sided: wgpu::RenderPipeline,
    /// Double-sided variant of [`Self::blend_pipeline`].
    pub blend_pipeline_double_sided: wgpu::RenderPipeline,
    pub camera_bg_layout: BindGroupLayoutHandle,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub material_bg_layout: BindGroupLayoutHandle,
    pub instance_bg_layout: BindGroupLayoutHandle,
    pub empty_bg: wgpu::BindGroup,
    /// Opaque pipeline compiled with the `GPU_DRIVEN_INSTANCING` define and a
    /// two-binding group-4 layout (instances + visible_indices). Selected by
    /// the `OpaqueUnlitFeature` GPU-driven branch for the homogeneous instanced
    /// draw; the default pipelines above are unaffected.
    pub gpu_driven_pipeline: wgpu::RenderPipeline,
    /// Raw group-4 layout for the GPU-driven pipeline, kept so the draw loop can
    /// build the inline bind group (binding 0 = instance_data, binding 1 =
    /// visible_instances) from graph-resolved buffers at execute time.
    pub gpu_driven_instance_bgl: wgpu::BindGroupLayout,
    /// GPU-driven pipeline compiled with both `GPU_DRIVEN_INSTANCING` and
    /// `BINDLESS` (spec task #15). Identical to `gpu_driven_pipeline` except it
    /// adds a group-5 `binding_array<texture_2d<f32>>` + sampler and samples each
    /// instance's albedo by its per-instance `material_id`. Selected by the
    /// `OpaqueUnlitFeature` bindless branch when a `BindlessTextures` registry +
    /// `BindlessDraw { enabled: true }` opt-in are present; the other pipelines
    /// are unaffected. `None` when the adapter lacks the bindless features, so
    /// the bindless path is simply never taken there.
    pub bindless_pipeline: Option<wgpu::RenderPipeline>,
    /// Group-5 layout the bindless pipeline was built with (capacity
    /// `DEFAULT_BINDLESS_CAPACITY`). Bind groups from a `BindlessTextures` of the
    /// same capacity are layout-compatible with it. `None` mirrors
    /// `bindless_pipeline`.
    pub bindless_textures_bgl: Option<wgpu::BindGroupLayout>,
}

impl Resource for UnlitPipelineRes {}

impl UnlitPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        bind_groups: &mut BindGroupStore,
        camera_bg_layout: BindGroupLayoutHandle,
        model_bg_layout: BindGroupLayoutHandle,
        instance_bg_layout: BindGroupLayoutHandle,
        target_settings: &RenderTargetSettings,
    ) -> Self {
        let hdr_format = target_settings.hdr_format;
        let depth_format = target_settings.depth_format;
        let sample_count = target_settings.sample_count;
        let material_bg_layout = UnlitMaterial::bind_group_layout(gpu, bind_groups);

        let shader_source = UnlitMaterial::shader_source();
        let shader_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("unlit_shader"),
                source: wgpu::ShaderSource::Wgsl(shader_source.into()),
            });

        let camera_layout = bind_groups.get_layout(camera_bg_layout).unwrap();
        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();
        let material_layout = bind_groups.get_layout(material_bg_layout).unwrap();
        let instance_layout = bind_groups.get_layout(instance_bg_layout).unwrap();

        let empty_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("empty"),
                    entries: &[],
                });

        let empty_bg = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("empty"),
            layout: &empty_layout,
            entries: &[],
        });

        let pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("unlit_pipeline"),
                    bind_group_layouts: &[
                        camera_layout,
                        &empty_layout,
                        model_layout,
                        material_layout,
                        instance_layout,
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
                             blend: Option<wgpu::BlendState>,
                             depth_write: bool,
                             cull_mode: Option<wgpu::Face>|
         -> wgpu::RenderPipeline {
            gpu.device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader_module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader_module,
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
                        cull_mode,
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

        let cull_back = Some(wgpu::Face::Back);
        let opaque_pipeline = make_pipeline("unlit_opaque", None, true, cull_back);
        let cutoff_pipeline = make_pipeline("unlit_cutoff", None, true, cull_back);
        let blend_pipeline = make_pipeline(
            "unlit_blend",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            cull_back,
        );
        let opaque_pipeline_double_sided =
            make_pipeline("unlit_opaque_double_sided", None, true, None);
        let cutoff_pipeline_double_sided =
            make_pipeline("unlit_cutoff_double_sided", None, true, None);
        let blend_pipeline_double_sided = make_pipeline(
            "unlit_blend_double_sided",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            false,
            None,
        );

        // GPU-driven instanced variant. Compiled from the same shader with the
        // GPU_DRIVEN_INSTANCING define, using a two-binding group-4 layout
        // (instances + visible_indices). The group-2 model uniform layout is
        // still listed so groups 0/1/3 keep their indices; the draw loop simply
        // never binds group 2 on this path. This costs one extra pipeline at
        // init and changes no behavior unless the GPU-driven branch selects it.
        let mut gpu_driven_defines = BTreeSet::new();
        gpu_driven_defines.insert("GPU_DRIVEN_INSTANCING".to_string());
        let gpu_driven_shader_source =
            UnlitMaterial::shader_source_with_defines(&gpu_driven_defines);
        let gpu_driven_shader_module =
            gpu.device()
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("unlit_shader_gpu_driven"),
                    source: wgpu::ShaderSource::Wgsl(gpu_driven_shader_source.into()),
                });

        let gpu_driven_instance_bgl =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("instance_buffer_gpu_driven"),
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

        // The GPU_DRIVEN_INSTANCING shader omits the group-2 model uniform, so
        // group 2 here is the empty layout (not model_layout). Groups 0/1/3/4
        // keep their indices so camera/material/instance bindings line up.
        let gpu_driven_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("unlit_pipeline_gpu_driven"),
                    bind_group_layouts: &[
                        camera_layout,
                        &empty_layout,
                        &empty_layout,
                        material_layout,
                        &gpu_driven_instance_bgl,
                    ],
                    immediate_size: 0,
                });

        let gpu_driven_pipeline =
            gpu.device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("unlit_gpu_driven"),
                    layout: Some(&gpu_driven_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &gpu_driven_shader_module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &gpu_driven_shader_module,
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

        // Bindless multi-material GPU-driven variant (#15). Compiled with
        // GPU_DRIVEN_INSTANCING + BINDLESS, adding a dedicated group-5
        // `binding_array<texture_2d<f32>>` + sampler that each instance indexes
        // by its `material_id`. Built only when the adapter advertises the
        // bindless features, so on adapters lacking them this is `None` and the
        // gated bindless draw branch is simply never taken (transparent
        // fallback). Costs one extra pipeline at init and changes no behavior
        // unless the bindless opt-in selects it.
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
            let bindless_shader_source =
                UnlitMaterial::shader_source_with_defines(&bindless_defines);
            let bindless_shader_module =
                gpu.device()
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("unlit_shader_bindless"),
                        source: wgpu::ShaderSource::Wgsl(bindless_shader_source.into()),
                    });

            // Group-5 layout: the bindless albedo array + its sampler. Built
            // with the SAME descriptor `BindlessTextures::with_capacity`
            // uses (capacity DEFAULT_BINDLESS_CAPACITY), so a registry of
            // that capacity produces a layout-compatible bind group.
            let bindless_textures_bgl =
                gpu.device()
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("bindless_textures"),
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
                            // Per-material params storage buffer (binding 2),
                            // matching `BindlessTextures`'s group-5 layout. The
                            // bindless fragment reads each instance's own
                            // base_color/tiling/offset/alpha_cutoff/has_texture
                            // here, replacing the shared group-3 uniform.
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

            // Groups 0-4 are exactly the gpu_driven layout; group 5 is the
            // bindless array. The non-bindless pipelines' layouts are
            // untouched.
            let bindless_pipeline_layout =
                gpu.device()
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("unlit_pipeline_bindless"),
                        bind_group_layouts: &[
                            camera_layout,
                            &empty_layout,
                            &empty_layout,
                            material_layout,
                            &gpu_driven_instance_bgl,
                            &bindless_textures_bgl,
                        ],
                        immediate_size: 0,
                    });

            let pipeline = gpu
                .device()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("unlit_bindless"),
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
            opaque_pipeline_double_sided,
            cutoff_pipeline_double_sided,
            blend_pipeline_double_sided,
            camera_bg_layout,
            model_bg_layout,
            material_bg_layout,
            instance_bg_layout,
            empty_bg,
            gpu_driven_pipeline,
            gpu_driven_instance_bgl,
            bindless_pipeline,
            bindless_textures_bgl,
        }
    }

    /// Select the pipeline matching the given alpha mode. `double_sided`
    /// selects the cull-disabled variant so back faces are rasterized.
    pub fn pipeline_for(&self, alpha_mode: AlphaMode, double_sided: bool) -> &wgpu::RenderPipeline {
        match (alpha_mode, double_sided) {
            (AlphaMode::Opaque, false) => &self.opaque_pipeline,
            (AlphaMode::Cutoff(_), false) => &self.cutoff_pipeline,
            (AlphaMode::Blend, false) => &self.blend_pipeline,
            (AlphaMode::Opaque, true) => &self.opaque_pipeline_double_sided,
            (AlphaMode::Cutoff(_), true) => &self.cutoff_pipeline_double_sided,
            (AlphaMode::Blend, true) => &self.blend_pipeline_double_sided,
        }
    }
}

/// ECS resource holding fullscreen pass pipelines (tonemap + composite).
pub struct FullscreenPipelineRes {
    pub tonemap_pipeline: wgpu::RenderPipeline,
    pub tonemap_pipeline_bgra_srgb: wgpu::RenderPipeline,
    pub tonemap_pipeline_rgba_unorm: wgpu::RenderPipeline,
    pub tonemap_pipeline_bgra_unorm: wgpu::RenderPipeline,
    pub tonemap_bg_layout: wgpu::BindGroupLayout,
    pub composite_pipeline: wgpu::RenderPipeline,
    pub composite_pipeline_bgra_srgb: wgpu::RenderPipeline,
    pub composite_pipeline_rgba_unorm: wgpu::RenderPipeline,
    pub composite_pipeline_bgra_unorm: wgpu::RenderPipeline,
    pub composite_pipeline_rgba16_float: wgpu::RenderPipeline,
    pub composite_bg_layout: wgpu::BindGroupLayout,
    pub sampler: wgpu::Sampler,
}

impl Resource for FullscreenPipelineRes {}

impl FullscreenPipelineRes {
    pub fn new(gpu: &GpuDevice) -> Self {
        let sampler = gpu.device().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fullscreen_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let tonemap_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("tonemap"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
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
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });

        let tonemap_shader = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("tonemap_shader"),
                source: wgpu::ShaderSource::Wgsl(Self::tonemap_shader_source().into()),
            });

        let tonemap_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("tonemap_pipeline"),
                    bind_group_layouts: &[&tonemap_bg_layout],
                    immediate_size: 0,
                });

        let tonemap_pipeline = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        let tonemap_pipeline_bgra_srgb = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            wgpu::TextureFormat::Bgra8UnormSrgb,
        );
        let tonemap_pipeline_rgba_unorm = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let tonemap_pipeline_bgra_unorm = Self::create_tonemap_pipeline(
            gpu,
            &tonemap_pipeline_layout,
            &tonemap_shader,
            wgpu::TextureFormat::Bgra8Unorm,
        );

        let composite_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("composite"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                    ],
                });

        let composite_shader = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("composite_shader"),
                source: wgpu::ShaderSource::Wgsl(Self::composite_shader_source().into()),
            });

        let composite_pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("composite_pipeline"),
                    bind_group_layouts: &[&composite_bg_layout],
                    immediate_size: 0,
                });

        let composite_pipeline = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        let composite_pipeline_bgra_srgb = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            wgpu::TextureFormat::Bgra8UnormSrgb,
        );
        let composite_pipeline_rgba_unorm = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let composite_pipeline_bgra_unorm = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            wgpu::TextureFormat::Bgra8Unorm,
        );
        let composite_pipeline_rgba16_float = Self::create_composite_pipeline(
            gpu,
            &composite_pipeline_layout,
            &composite_shader,
            wgpu::TextureFormat::Rgba16Float,
        );

        Self {
            tonemap_pipeline,
            tonemap_pipeline_bgra_srgb,
            tonemap_pipeline_rgba_unorm,
            tonemap_pipeline_bgra_unorm,
            tonemap_bg_layout,
            composite_pipeline,
            composite_pipeline_bgra_srgb,
            composite_pipeline_rgba_unorm,
            composite_pipeline_bgra_unorm,
            composite_pipeline_rgba16_float,
            composite_bg_layout,
            sampler,
        }
    }

    fn create_tonemap_pipeline(
        gpu: &GpuDevice,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        gpu.device()
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("tonemap_pipeline"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
    }

    fn create_composite_pipeline(
        gpu: &GpuDevice,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        gpu.device()
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("composite_pipeline"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
    }

    pub fn composite_pipeline_for(
        &self,
        format: wgpu::TextureFormat,
    ) -> Option<&wgpu::RenderPipeline> {
        match format {
            wgpu::TextureFormat::Rgba8UnormSrgb => Some(&self.composite_pipeline),
            wgpu::TextureFormat::Bgra8UnormSrgb => Some(&self.composite_pipeline_bgra_srgb),
            wgpu::TextureFormat::Rgba8Unorm => Some(&self.composite_pipeline_rgba_unorm),
            wgpu::TextureFormat::Bgra8Unorm => Some(&self.composite_pipeline_bgra_unorm),
            wgpu::TextureFormat::Rgba16Float => Some(&self.composite_pipeline_rgba16_float),
            _ => None,
        }
    }

    pub fn tonemap_pipeline_for(
        &self,
        format: wgpu::TextureFormat,
    ) -> Option<&wgpu::RenderPipeline> {
        match format {
            wgpu::TextureFormat::Rgba8UnormSrgb => Some(&self.tonemap_pipeline),
            wgpu::TextureFormat::Bgra8UnormSrgb => Some(&self.tonemap_pipeline_bgra_srgb),
            wgpu::TextureFormat::Rgba8Unorm => Some(&self.tonemap_pipeline_rgba_unorm),
            wgpu::TextureFormat::Bgra8Unorm => Some(&self.tonemap_pipeline_bgra_unorm),
            _ => None,
        }
    }

    fn tonemap_shader_source() -> &'static str {
        concat!(
            "struct FullscreenOutput {\n",
            "    @builtin(position) position: vec4<f32>,\n",
            "    @location(0) uv: vec2<f32>,\n",
            "};\n\n",
            "@vertex\n",
            "fn vs_main(@builtin(vertex_index) vertex_index: u32) -> FullscreenOutput {\n",
            "    var out: FullscreenOutput;\n",
            "    let x = f32(i32(vertex_index & 1u) * 4 - 1);\n",
            "    let y = f32(i32(vertex_index & 2u) * 2 - 1);\n",
            "    out.position = vec4<f32>(x, y, 0.0, 1.0);\n",
            "    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);\n",
            "    return out;\n",
            "}\n\n",
            "@group(0) @binding(0) var hdr_texture: texture_2d<f32>;\n",
            "@group(0) @binding(1) var hdr_sampler: sampler;\n\n",
            "struct TonemapParams {\n",
            "    exposure: f32,\n",
            "    contrast: f32,\n",
            "    _padding: vec2<f32>,\n",
            "};\n\n",
            "@group(0) @binding(2) var<uniform> params: TonemapParams;\n\n",
            "fn saturate3(v: vec3<f32>) -> vec3<f32> {\n",
            "    return clamp(v, vec3<f32>(0.0), vec3<f32>(1.0));\n",
            "}\n\n",
            "fn aces_filmic(x: vec3<f32>) -> vec3<f32> {\n",
            "    let a = 2.51;\n",
            "    let b = 0.03;\n",
            "    let c = 2.43;\n",
            "    let d = 0.59;\n",
            "    let e = 0.14;\n",
            "    return saturate3((x * (a * x + b)) / (x * (c * x + d) + e));\n",
            "}\n\n",
            "fn linear_to_srgb(color: vec3<f32>) -> vec3<f32> {\n",
            "    return pow(color, vec3<f32>(1.0 / 2.2));\n",
            "}\n\n",
            "@fragment\n",
            "fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {\n",
            "    let hdr = textureSample(hdr_texture, hdr_sampler, in.uv).rgb * params.exposure;\n",
            "    let contrasted = max((hdr - vec3<f32>(0.5)) * params.contrast + vec3<f32>(0.5), vec3<f32>(0.0));\n",
            "    let mapped = aces_filmic(contrasted);\n",
            // The LDR target is an `*Srgb` format, so the hardware applies the
            // linear->sRGB encode on store. Emitting sRGB here too gamma-encodes
            // twice, washing every dark color toward white. Output linear.
            "    return vec4<f32>(mapped, 1.0);\n",
            "}\n",
        )
    }

    fn composite_shader_source() -> &'static str {
        include_str!(concat!(env!("OUT_DIR"), "/shaders/post/composite.wgsl"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_white_opaque() {
        let mat = UnlitMaterial::default();
        assert_eq!(mat.base_color, [1.0, 1.0, 1.0, 1.0]);
        assert!(mat.albedo_texture.is_none());
        assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
        assert_eq!(mat.tiling, [1.0, 1.0]);
        assert_eq!(mat.offset, [0.0, 0.0]);
    }

    #[test]
    fn uniforms_layout_size() {
        assert_eq!(std::mem::size_of::<UnlitMaterialUniforms>(), 48);
        assert_eq!(std::mem::align_of::<UnlitMaterialUniforms>(), 4);
    }

    #[test]
    fn uniforms_from_default() {
        let mat = UnlitMaterial::default();
        let u = mat.to_uniforms();
        assert_eq!(u.base_color, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(u.tiling, [1.0, 1.0]);
        assert_eq!(u.offset, [0.0, 0.0]);
        assert_eq!(u.alpha_cutoff, 0.0);
        assert_eq!(u.has_texture, 0);
    }

    #[test]
    fn uniforms_with_cutoff() {
        let mat = UnlitMaterial {
            alpha_mode: AlphaMode::Cutoff(0.5),
            ..Default::default()
        };
        let u = mat.to_uniforms();
        assert_eq!(u.alpha_cutoff, 0.5);
    }

    #[test]
    fn uniforms_from_color_helper() {
        let u = UnlitMaterial::uniforms_from_color([1.0, 0.0, 0.0, 1.0]);
        assert_eq!(u.base_color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(u.has_texture, 0);
        assert_eq!(u.tiling, [1.0, 1.0]);
    }

    #[test]
    fn shader_preprocesses_successfully() {
        let source = UnlitMaterial::shader_source();
        assert!(source.contains("MaterialUniforms"));
        assert!(source.contains("fn vs_main"));
        assert!(source.contains("fn fs_main"));
        assert!(source.contains("albedo_texture"));
    }
}
