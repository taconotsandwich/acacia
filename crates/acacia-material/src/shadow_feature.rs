use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D, Resource, World};
use acacia_gpu::{BindGroupLayoutHandle, BindGroupStore, BufferHandle, BufferStore, GpuDevice};
use acacia_render::camera::Camera3D;
use acacia_render::context::RenderResources;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::light::{DirectionalLight, PointLight, SpotLight};
use acacia_render::shadow::{
    compute_cascade_splits, compute_cascade_view_proj, compute_point_cube_face_view_proj,
    compute_point_light_view_proj, compute_shadow_atlas_layout, compute_spot_light_view_proj,
    shadow_tile_uv_rect, shadow_tile_viewport, CascadeData, LocalShadowData, LocalShadowKind,
    MultiviewSupport, ShadowBuffer, ShadowConfig, ShadowState, MAX_CASCADES,
    MAX_LOCAL_SHADOW_SLOTS, MAX_POINT_SHADOWS, MAX_SPOT_SHADOWS, POINT_CUBE_ARRAY_LAYERS,
    POINT_SHADOW_FACE_COUNT, SPOT_MULTIVIEW_VIEWS, SPOT_MULTIVIEW_WINDOWS,
};
use acacia_render::{dispatch_indirect_draws, IndirectDrawBuffer, WgpuPassDispatcher};
use glam::{Mat4, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::draw::DrawLists;
use crate::light_buffer::{GpuLight, LightBuffer, MAX_LIGHTS};
use crate::material::MaterialPassMask;

/// Per-layer resolution (square) of the directional cascade depth array used by
/// the multiview path. Matches the atlas tile size a single cascade would get
/// in the fallback path, so shadow detail is identical between the two paths.
pub fn cascade_array_resolution(config: &ShadowConfig, cascade_count: u32) -> u32 {
    let layout = compute_shadow_atlas_layout(config.atlas_size.max(1), cascade_count.max(1));
    layout.tile_size.max(1)
}

/// Per-face resolution (square) of the point-light depth cube-array used by the
/// multiview path. Matches the atlas tile size a point face would get in the
/// fallback path (the atlas packs `MAX_LOCAL_SHADOW_SLOTS` tiles), so the cube
/// faces carry the same detail as the fallback tiles.
pub fn point_cube_resolution(config: &ShadowConfig) -> u32 {
    let layout =
        compute_shadow_atlas_layout(config.atlas_size.max(1), MAX_LOCAL_SHADOW_SLOTS as u32);
    layout.tile_size.max(1)
}

/// Per-light stride (in bytes) of the cube-face view-projection uniform buffer.
///
/// Each point light's six face VPs (`6 * 64` bytes) are bound as a non-dynamic
/// uniform sub-range; the binding offset must be a multiple of the device's
/// `min_uniform_buffer_offset_alignment`, so the per-light block is padded up to
/// that alignment.
fn point_cube_vp_stride(gpu: &GpuDevice) -> u64 {
    let block = (POINT_SHADOW_FACE_COUNT as u64) * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
    let align = gpu.min_uniform_buffer_offset_alignment().max(1) as u64;
    block.div_ceil(align) * align
}

/// Per-layer resolution (square) of the spot-light depth 2D-array used by the
/// multiview path. Matches the atlas tile size a spot would get in the fallback
/// path (the atlas packs `MAX_LOCAL_SHADOW_SLOTS` tiles), so the array layer
/// carries the same detail as the fallback tile.
pub fn spot_array_resolution(config: &ShadowConfig) -> u32 {
    let layout =
        compute_shadow_atlas_layout(config.atlas_size.max(1), MAX_LOCAL_SHADOW_SLOTS as u32);
    layout.tile_size.max(1)
}

/// Per-window stride (in bytes) of the spot view-projection uniform buffer.
///
/// Each multiview spot pass binds one window's `SPOT_MULTIVIEW_VIEWS` VPs
/// (`SPOT_MULTIVIEW_VIEWS * 64` bytes) as a non-dynamic uniform sub-range; the
/// binding offset must be a multiple of the device's
/// `min_uniform_buffer_offset_alignment`, so the per-window block is padded up to
/// that alignment.
fn spot_vp_stride(gpu: &GpuDevice) -> u64 {
    let block = (SPOT_MULTIVIEW_VIEWS as u64) * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
    let align = gpu.min_uniform_buffer_offset_alignment().max(1) as u64;
    block.div_ceil(align) * align
}

/// GPU resources for the shadow depth pass and the shadow uniform consumed by
/// the deferred lighting pass.
pub struct ShadowDepthPipelineRes {
    /// Single view-projection depth pipeline. Renders one shadow tile per draw
    /// into the 2D `shadow_atlas` (used for the fallback path's cascades and for
    /// every local point/spot tile).
    pub pipeline: wgpu::RenderPipeline,
    pub light_vp_bg_layout: wgpu::BindGroupLayout,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub shadow_uniform_buffer: BufferHandle,
    /// Multiview cascade depth pipeline, built with
    /// `multiview_mask = (1 << cascade_count) - 1`. `Some` whenever
    /// `config.cascade_count >= 1`; `ShadowFeature` only *uses* it when the
    /// device supports multiview. Rebuilt with the rest of this resource when
    /// the shadow config (and thus `cascade_count`) changes.
    pub cascade_pipeline: Option<wgpu::RenderPipeline>,
    /// Bind group layout for the cascade view-projection uniform array (group 0
    /// of `cascade_pipeline`).
    pub cascade_vp_bg_layout: wgpu::BindGroupLayout,
    /// Uniform buffer holding `[mat4x4; MAX_CASCADES]` of cascade VPs.
    pub cascade_vp_buffer: BufferHandle,
    /// Cascade count `cascade_pipeline` was built for (its multiview mask).
    pub cascade_count: u32,
    /// Per-layer resolution of the cascade depth array.
    pub cascade_resolution: u32,
    /// Multiview point-cube depth pipeline, built with
    /// `multiview_mask = (1 << 6) - 1` (six cube faces per pass). `Some` whenever
    /// the device supports multiview; used to render each point light's six faces
    /// into its window of the `shadow_point_cubes` depth cube-array.
    pub point_cube_pipeline: Option<wgpu::RenderPipeline>,
    /// Bind group layout for the per-light cube-face view-projection uniform
    /// (group 0 of `point_cube_pipeline`).
    pub point_cube_vp_bg_layout: wgpu::BindGroupLayout,
    /// Uniform buffer holding, per point light, six face VPs padded to the
    /// device's uniform-offset alignment (`point_cube_vp_stride` bytes each).
    pub point_cube_vp_buffer: BufferHandle,
    /// Per-light stride (bytes) within `point_cube_vp_buffer`.
    pub point_cube_vp_stride: u64,
    /// Per-face resolution of the point-cube depth array.
    pub point_cube_resolution: u32,
    /// Multiview spot depth pipeline, built with
    /// `multiview_mask = (1 << SPOT_MULTIVIEW_VIEWS) - 1`. `Some` whenever the
    /// device supports multiview; used to render a window of spot lights into
    /// contiguous layers of the `shadow_spot_array` depth `Texture2dArray`.
    pub spot_pipeline: Option<wgpu::RenderPipeline>,
    /// Bind group layout for the per-window spot view-projection uniform (group 0
    /// of `spot_pipeline`).
    pub spot_vp_bg_layout: wgpu::BindGroupLayout,
    /// Uniform buffer holding, per spot multiview window, `SPOT_MULTIVIEW_VIEWS`
    /// VPs padded to the device's uniform-offset alignment (`spot_vp_stride`
    /// bytes each).
    pub spot_vp_buffer: BufferHandle,
    /// Per-window stride (bytes) within `spot_vp_buffer`.
    pub spot_vp_stride: u64,
    /// Per-layer resolution of the spot depth array.
    pub spot_array_resolution: u32,
}

impl Resource for ShadowDepthPipelineRes {}

impl ShadowDepthPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &BindGroupStore,
        model_bg_layout: BindGroupLayoutHandle,
        config: &ShadowConfig,
    ) -> Self {
        let light_vp_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("shadow_light_vp"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }],
                });

        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();

        let pipeline_layout =
            gpu.device()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("shadow_depth_pipeline"),
                    bind_group_layouts: &[&light_vp_bg_layout, model_layout],
                    immediate_size: 0,
                });

        let shader_source =
            include_str!(concat!(env!("OUT_DIR"), "/shaders/light/shadow_depth.wgsl"));
        let shader_module = gpu
            .device()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("shadow_depth_shader"),
                source: wgpu::ShaderSource::Wgsl(shader_source.into()),
            });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: 48,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            }],
        };

        let pipeline = gpu
            .device()
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("shadow_depth"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader_module,
                    entry_point: Some("vs_main"),
                    buffers: std::slice::from_ref(&vertex_layout),
                    compilation_options: Default::default(),
                },
                fragment: None,
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: Some(wgpu::Face::Front),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: (config.depth_bias * 1000.0).round() as i32,
                        slope_scale: config.slope_bias,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });

        let shadow_uniform_buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "shadow_uniforms",
                size: std::mem::size_of::<ShadowBuffer>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );

        // --- Multiview cascade pipeline (one draw broadcast across cascade
        // array layers, indexed by `@builtin(view_index)`). ---
        let cascade_vp_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("shadow_cascade_vp_array"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }],
                });

        // Uniform array of cascade view-projections: [mat4x4<f32>; MAX_CASCADES].
        let cascade_vp_buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "shadow_cascade_vp_array",
                size: (std::mem::size_of::<[[f32; 4]; 4]>() * MAX_CASCADES) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );

        let cascade_count = config.cascade_count.clamp(1, MAX_CASCADES as u32);
        let cascade_resolution = cascade_array_resolution(config, cascade_count);

        // Plain MULTIVIEW is a wgpu device feature the iOS Simulator (and some
        // other GPUs) do not enable. When it is absent, the multiview shader
        // module + pipeline fail validation, so we skip building them and leave
        // these `None`; the draw path falls back to the 2D-atlas tiling route
        // (`use_cascade_array`/`use_point_cube_array`/`use_spot_array` are all
        // driven by the same `supports_multiview()` check).
        let cascade_pipeline = if gpu.supports_multiview() {
            let cascade_pipeline_layout =
                gpu.device()
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("shadow_cascade_multiview_pipeline"),
                        bind_group_layouts: &[&cascade_vp_bg_layout, model_layout],
                        immediate_size: 0,
                    });

            let cascade_shader_source = include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/light/shadow_depth_multiview.wgsl"
            ));
            let cascade_shader_module =
                gpu.device()
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("shadow_depth_multiview_shader"),
                        source: wgpu::ShaderSource::Wgsl(cascade_shader_source.into()),
                    });

            // Plain MULTIVIEW (no SELECTIVE_MULTIVIEW) requires the full
            // contiguous mask `(1 << cascade_count) - 1`; the pass enabling
            // multiview must request the identical mask.
            let multiview_mask = std::num::NonZeroU32::new((1u32 << cascade_count) - 1);

            Some(
                gpu.device()
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("shadow_depth_multiview"),
                        layout: Some(&cascade_pipeline_layout),
                        vertex: wgpu::VertexState {
                            module: &cascade_shader_module,
                            entry_point: Some("vs_main"),
                            buffers: std::slice::from_ref(&vertex_layout),
                            compilation_options: Default::default(),
                        },
                        fragment: None,
                        primitive: wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::TriangleList,
                            front_face: wgpu::FrontFace::Ccw,
                            cull_mode: Some(wgpu::Face::Front),
                            ..Default::default()
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: wgpu::TextureFormat::Depth32Float,
                            depth_write_enabled: true,
                            depth_compare: wgpu::CompareFunction::Less,
                            stencil: wgpu::StencilState::default(),
                            bias: wgpu::DepthBiasState {
                                constant: (config.depth_bias * 1000.0).round() as i32,
                                slope_scale: config.slope_bias,
                                clamp: 0.0,
                            },
                        }),
                        multisample: wgpu::MultisampleState::default(),
                        multiview_mask,
                        cache: None,
                    }),
            )
        } else {
            None
        };

        // --- Multiview point-cube pipeline (one draw broadcast across the six
        // cube faces of a point light, indexed by `@builtin(view_index)`). ---
        let point_cube_vp_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("shadow_point_cube_vp"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }],
                });

        let point_cube_vp_stride = point_cube_vp_stride(gpu);
        let point_cube_vp_buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "shadow_point_cube_vp",
                size: point_cube_vp_stride * MAX_POINT_SHADOWS as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );
        let point_cube_resolution = point_cube_resolution(config);

        let point_cube_pipeline = if gpu.supports_multiview() {
            let point_cube_pipeline_layout =
                gpu.device()
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("shadow_point_cube_multiview_pipeline"),
                        bind_group_layouts: &[&point_cube_vp_bg_layout, model_layout],
                        immediate_size: 0,
                    });

            let cube_shader_source = include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/light/shadow_depth_cube_multiview.wgsl"
            ));
            let cube_shader_module =
                gpu.device()
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("shadow_depth_cube_multiview_shader"),
                        source: wgpu::ShaderSource::Wgsl(cube_shader_source.into()),
                    });

            // Six views (cube faces); plain MULTIVIEW requires the full mask.
            let multiview_mask = std::num::NonZeroU32::new((1u32 << POINT_SHADOW_FACE_COUNT) - 1);

            Some(
                gpu.device()
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("shadow_depth_cube_multiview"),
                        layout: Some(&point_cube_pipeline_layout),
                        vertex: wgpu::VertexState {
                            module: &cube_shader_module,
                            entry_point: Some("vs_main"),
                            buffers: std::slice::from_ref(&vertex_layout),
                            compilation_options: Default::default(),
                        },
                        fragment: None,
                        primitive: wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::TriangleList,
                            front_face: wgpu::FrontFace::Ccw,
                            cull_mode: Some(wgpu::Face::Front),
                            ..Default::default()
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: wgpu::TextureFormat::Depth32Float,
                            depth_write_enabled: true,
                            depth_compare: wgpu::CompareFunction::Less,
                            stencil: wgpu::StencilState::default(),
                            bias: wgpu::DepthBiasState {
                                constant: (config.depth_bias * 1000.0).round() as i32,
                                slope_scale: config.slope_bias,
                                clamp: 0.0,
                            },
                        }),
                        multisample: wgpu::MultisampleState::default(),
                        multiview_mask,
                        cache: None,
                    }),
            )
        } else {
            None
        };

        // --- Multiview spot pipeline (one draw broadcast across a window of spot
        // layers, indexed by `@builtin(view_index)`). ---
        let spot_vp_bg_layout =
            gpu.device()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("shadow_spot_vp"),
                    entries: &[wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }],
                });

        let spot_vp_stride = spot_vp_stride(gpu);
        let spot_vp_buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "shadow_spot_vp",
                size: spot_vp_stride * SPOT_MULTIVIEW_WINDOWS as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );
        let spot_array_resolution = spot_array_resolution(config);

        let spot_pipeline = if gpu.supports_multiview() {
            let spot_pipeline_layout =
                gpu.device()
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("shadow_spot_multiview_pipeline"),
                        bind_group_layouts: &[&spot_vp_bg_layout, model_layout],
                        immediate_size: 0,
                    });

            let spot_shader_source = include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/light/shadow_depth_spot_multiview.wgsl"
            ));
            let spot_shader_module =
                gpu.device()
                    .create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("shadow_depth_spot_multiview_shader"),
                        source: wgpu::ShaderSource::Wgsl(spot_shader_source.into()),
                    });

            // `SPOT_MULTIVIEW_VIEWS` views per window; plain MULTIVIEW requires the
            // full contiguous mask.
            let multiview_mask = std::num::NonZeroU32::new((1u32 << SPOT_MULTIVIEW_VIEWS) - 1);

            Some(
                gpu.device()
                    .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("shadow_depth_spot_multiview"),
                        layout: Some(&spot_pipeline_layout),
                        vertex: wgpu::VertexState {
                            module: &spot_shader_module,
                            entry_point: Some("vs_main"),
                            buffers: std::slice::from_ref(&vertex_layout),
                            compilation_options: Default::default(),
                        },
                        fragment: None,
                        primitive: wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::TriangleList,
                            front_face: wgpu::FrontFace::Ccw,
                            cull_mode: Some(wgpu::Face::Front),
                            ..Default::default()
                        },
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: wgpu::TextureFormat::Depth32Float,
                            depth_write_enabled: true,
                            depth_compare: wgpu::CompareFunction::Less,
                            stencil: wgpu::StencilState::default(),
                            bias: wgpu::DepthBiasState {
                                constant: (config.depth_bias * 1000.0).round() as i32,
                                slope_scale: config.slope_bias,
                                clamp: 0.0,
                            },
                        }),
                        multisample: wgpu::MultisampleState::default(),
                        multiview_mask,
                        cache: None,
                    }),
            )
        } else {
            None
        };

        Self {
            pipeline,
            light_vp_bg_layout,
            model_bg_layout,
            shadow_uniform_buffer,
            cascade_pipeline,
            cascade_vp_bg_layout,
            cascade_vp_buffer,
            cascade_count,
            cascade_resolution,
            point_cube_pipeline,
            point_cube_vp_bg_layout,
            point_cube_vp_buffer,
            point_cube_vp_stride,
            point_cube_resolution,
            spot_pipeline,
            spot_vp_bg_layout,
            spot_vp_buffer,
            spot_vp_stride,
            spot_array_resolution,
        }
    }

    /// Upload the `ShadowBuffer` uniforms to the GPU.
    ///
    /// `use_cascade_array` selects the directional cascade sampling path in the
    /// lit shader: `true` reads cascades from the `shadow_cascades`
    /// `texture_depth_2d_array` (multiview path), `false` reads them from tiles
    /// of the 2D `shadow_atlas` (fallback path). It must match the path that
    /// `ShadowFeature::build` chose for this frame. When `true`, the cascade
    /// view-projection array uniform is uploaded as well.
    ///
    /// `use_point_cube_array` likewise selects the point-light sampling path:
    /// `true` samples the `shadow_point_cubes` `texture_depth_cube_array`
    /// (multiview path), `false` tiles point faces into the 2D `shadow_atlas`
    /// (fallback path). It must match `ShadowFeature::build`'s choice.
    ///
    /// `use_spot_array` likewise selects the spot-light sampling path: `true`
    /// samples the `shadow_spot_array` `texture_depth_2d_array` at the spot's
    /// layer (multiview path), `false` tiles spots into the 2D `shadow_atlas`
    /// (fallback path). It must match `ShadowFeature::build`'s choice. On the
    /// array path each spot's layer is encoded in `local_uv_rects[slot].x` (the
    /// `LocalShadowData::uv_rect` carries it from `prepare_shadows`).
    pub fn upload_shadow_uniforms(
        &self,
        gpu: &GpuDevice,
        buffers: &BufferStore,
        state: &ShadowState,
        config: &ShadowConfig,
        use_cascade_array: bool,
        use_point_cube_array: bool,
        use_spot_array: bool,
    ) {
        let mut buf = ShadowBuffer {
            light_vp: [[[0.0; 4]; 4]; MAX_CASCADES],
            cascade_uv_rects: [[0.0; 4]; MAX_CASCADES],
            split_depths: [0.0; MAX_CASCADES],
            cascade_count: state.cascades.len().min(MAX_CASCADES) as u32,
            local_shadow_count: state.local_shadows.len().min(MAX_LOCAL_SHADOW_SLOTS) as u32,
            bias: config.depth_bias,
            normal_bias: config.normal_bias,
            filter_radius: config.filter_radius,
            use_cascade_array: use_cascade_array as u32,
            use_point_cube_array: use_point_cube_array as u32,
            use_spot_array: use_spot_array as u32,
            local_light_vp: [[[0.0; 4]; 4]; MAX_LOCAL_SHADOW_SLOTS],
            local_uv_rects: [[0.0; 4]; MAX_LOCAL_SHADOW_SLOTS],
        };

        let mut cascade_vps = [[[0.0f32; 4]; 4]; MAX_CASCADES];
        for (i, cascade) in state.cascades.iter().enumerate().take(MAX_CASCADES) {
            buf.light_vp[i] = cascade.view_proj.to_cols_array_2d();
            buf.cascade_uv_rects[i] = cascade.uv_rect;
            buf.split_depths[i] = cascade.split_depth;
            cascade_vps[i] = cascade.view_proj.to_cols_array_2d();
        }

        for (i, local_shadow) in state
            .local_shadows
            .iter()
            .enumerate()
            .take(MAX_LOCAL_SHADOW_SLOTS)
        {
            buf.local_light_vp[i] = local_shadow.view_proj.to_cols_array_2d();
            buf.local_uv_rects[i] = local_shadow.uv_rect;
        }

        buffers
            .write(gpu, self.shadow_uniform_buffer, 0, bytemuck::bytes_of(&buf))
            .expect("failed to upload shadow uniforms");

        // The multiview cascade pass reads its per-cascade view-projection from
        // a dedicated uniform array (group 0). Keep it in sync with the cascades.
        if use_cascade_array {
            buffers
                .write(
                    gpu,
                    self.cascade_vp_buffer,
                    0,
                    bytemuck::cast_slice(&cascade_vps),
                )
                .expect("failed to upload cascade view-projection array");
        }
    }

    /// Upload one point light's six cube-face view-projections into its padded
    /// sub-range of `point_cube_vp_buffer`. `cube_index` is the light's index in
    /// `[0, MAX_POINT_SHADOWS)`. Uses the cube-convention face VPs so the stored
    /// depth aligns with hardware cube sampling in the lit shader.
    pub fn upload_point_cube_view_projections(
        &self,
        gpu: &GpuDevice,
        buffers: &BufferStore,
        cube_index: u32,
        position: Vec3,
        range: f32,
    ) {
        if cube_index >= MAX_POINT_SHADOWS {
            return;
        }
        let mut face_vps = [[[0.0f32; 4]; 4]; POINT_SHADOW_FACE_COUNT as usize];
        for (face, slot) in face_vps.iter_mut().enumerate() {
            *slot =
                compute_point_cube_face_view_proj(position, face as u32, range).to_cols_array_2d();
        }
        let offset = cube_index as u64 * self.point_cube_vp_stride;
        buffers
            .write(
                gpu,
                self.point_cube_vp_buffer,
                offset,
                bytemuck::cast_slice(&face_vps),
            )
            .expect("failed to upload point-cube view-projection array");
    }

    /// Upload one spot multiview window's `SPOT_MULTIVIEW_VIEWS` view-projections
    /// into its padded sub-range of `spot_vp_buffer`. `window_index` is the
    /// window in `[0, SPOT_MULTIVIEW_WINDOWS)`; `vps` holds the present spots in
    /// window-local order (`view_index` 0..`vps.len()`, at most
    /// `SPOT_MULTIVIEW_VIEWS`). Unused trailing views (when the window is not
    /// full) are filled with the first present VP so the broadcast draw writes a
    /// valid -- but never sampled -- layer for them.
    pub fn upload_spot_view_projections(
        &self,
        gpu: &GpuDevice,
        buffers: &BufferStore,
        window_index: u32,
        vps: &[Mat4],
    ) {
        if window_index >= SPOT_MULTIVIEW_WINDOWS || vps.is_empty() {
            return;
        }
        let fill = vps[0];
        let mut window_vps = [fill.to_cols_array_2d(); SPOT_MULTIVIEW_VIEWS as usize];
        for (slot, vp) in window_vps.iter_mut().zip(vps.iter()).take(vps.len()) {
            *slot = vp.to_cols_array_2d();
        }
        let offset = window_index as u64 * self.spot_vp_stride;
        buffers
            .write(
                gpu,
                self.spot_vp_buffer,
                offset,
                bytemuck::cast_slice(&window_vps),
            )
            .expect("failed to upload spot view-projection window");
    }
}

/// Compute the 8 corners of a frustum sub-slice between `near_split` and
/// `far_split` in world space, given the inverse view-projection matrix.
fn frustum_corners_world(inv_view_proj: Mat4, near_ndc: f32, far_ndc: f32) -> [Vec3; 8] {
    let ndc_corners = [
        Vec4::new(-1.0, -1.0, near_ndc, 1.0),
        Vec4::new(1.0, -1.0, near_ndc, 1.0),
        Vec4::new(-1.0, 1.0, near_ndc, 1.0),
        Vec4::new(1.0, 1.0, near_ndc, 1.0),
        Vec4::new(-1.0, -1.0, far_ndc, 1.0),
        Vec4::new(1.0, -1.0, far_ndc, 1.0),
        Vec4::new(-1.0, 1.0, far_ndc, 1.0),
        Vec4::new(1.0, 1.0, far_ndc, 1.0),
    ];

    let mut world_corners = [Vec3::ZERO; 8];
    for (i, ndc) in ndc_corners.iter().enumerate() {
        let world = inv_view_proj * *ndc;
        world_corners[i] = world.truncate() / world.w;
    }
    world_corners
}

/// Convert a linear depth to an NDC depth value for a perspective projection.
/// Uses the wgpu/Vulkan convention where NDC z is in [0, 1].
fn linear_depth_to_ndc(depth: f32, near: f32, far: f32) -> f32 {
    // For perspective_rh with depth [0,1]: z_ndc = far * (1 - near/depth) / (far - near)
    far * (1.0 - near / depth) / (far - near)
}

/// System that runs in `Phase::PreRender` after camera uniforms are uploaded.
/// Computes cascade data from the active camera and primary directional light.
#[allow(clippy::too_many_arguments)]
pub fn prepare_shadows(
    cameras: Query<'_, (&Camera3D, &GlobalTransform3D), Active>,
    directional_lights: Query<'_, (&DirectionalLight, &GlobalTransform3D), Active>,
    point_lights: Query<'_, (&PointLight, &GlobalTransform3D), Active>,
    spot_lights: Query<'_, (&SpotLight, &GlobalTransform3D), Active>,
    config: Option<Res<ShadowConfig>>,
    state: Option<ResMut<ShadowState>>,
    shadow_pipeline: Option<Res<ShadowDepthPipelineRes>>,
    gpu: Option<Res<GpuDevice>>,
    buffers: Option<Res<BufferStore>>,
    light_buffer: Option<ResMut<LightBuffer>>,
) {
    let (Some(config), Some(mut state), Some(shadow_pipeline), Some(gpu), Some(buffers)) =
        (config, state, shadow_pipeline, gpu, buffers)
    else {
        return;
    };

    state.cascades.clear();
    state.local_shadows.clear();

    let active_camera = cameras
        .iter()
        .filter(|(c, _)| c.enabled)
        .max_by_key(|(c, _)| c.priority);
    let csm_light = directional_lights.iter().find(|(l, _)| l.enabled);
    let atlas_size = config.atlas_size.max(1);

    let cascade_count = if active_camera.is_some() && csm_light.is_some() {
        config
            .cascade_count
            .clamp(1, MAX_CASCADES as u32)
            .min(atlas_size)
    } else {
        0
    };

    // Cascades render via the multiview cascade-array path when the device
    // supports multiview and there is at least one cascade; otherwise they tile
    // the 2D atlas alongside the locals. `ShadowFeature::build` makes the same
    // choice from `MultiviewSupport` (seeded from this same device capability),
    // so the depth render path and the lit sampling path always agree.
    let use_cascade_array = gpu.supports_multiview() && cascade_count > 0;

    // Point lights render their six faces into the `shadow_point_cubes` depth
    // cube-array (one multiview pass per light) when the device supports
    // multiview; otherwise the faces tile the 2D atlas (fallback). Same gate as
    // the cascades so `ShadowFeature::build`'s build-time choice always agrees.
    let use_point_cube_array = gpu.supports_multiview();

    // Spot lights render into per-spot layers of the `shadow_spot_array` depth
    // array, batched into windowed multiview passes of `SPOT_MULTIVIEW_VIEWS`
    // views; otherwise each spot tiles the 2D atlas (fallback). Same gate as the
    // cascades so `ShadowFeature::build`'s build-time choice always agrees.
    // `SPOT_MULTIVIEW_VIEWS` (8) must not exceed the device's multiview cap; it is
    // 8 on the targeted Metal adapter.
    let use_spot_array = gpu.supports_multiview();

    let mut planned_local_slots = 0u32;
    for (light, _) in point_lights.iter() {
        if light.enabled
            && planned_local_slots + POINT_SHADOW_FACE_COUNT <= MAX_LOCAL_SHADOW_SLOTS as u32
        {
            planned_local_slots += POINT_SHADOW_FACE_COUNT;
        }
    }
    for (light, _) in spot_lights.iter() {
        if light.enabled && planned_local_slots < MAX_LOCAL_SHADOW_SLOTS as u32 {
            planned_local_slots += 1;
        }
    }

    // In the multiview path the cascades leave the atlas entirely, so the atlas
    // packs only the locals and they tile from index 0 (no cascade offset). In
    // the fallback path the atlas packs cascades followed by locals.
    let atlas_tile_offset = if use_cascade_array { 0 } else { cascade_count };
    let layout = compute_shadow_atlas_layout(atlas_size, atlas_tile_offset + planned_local_slots);
    let cascade_resolution = cascade_array_resolution(&config, cascade_count.max(1));

    if let (Some((camera, cam_transform)), Some((_, light_transform))) = (active_camera, csm_light)
    {
        let light_dir = (light_transform.rotation * Vec3::Z).normalize();
        state.light_direction = light_dir;

        let near = camera.near();
        let far = camera.far().min(config.max_distance).max(near + 0.001);
        let splits = compute_cascade_splits(near, far, cascade_count, config.cascade_split_lambda);

        let view = camera.view_matrix(cam_transform);
        let proj = camera.projection_matrix();
        let view_proj = proj * view;
        let inv_view_proj = view_proj.inverse();

        for i in 0..cascade_count as usize {
            let split_near = splits[i];
            let split_far = splits[i + 1];

            let near_ndc = linear_depth_to_ndc(split_near, near, far);
            let far_ndc = linear_depth_to_ndc(split_far, near, far);
            let corners = frustum_corners_world(inv_view_proj, near_ndc, far_ndc);

            let vp = compute_cascade_view_proj(light_dir, &corners);

            // Multiview: each cascade owns a full array layer, so its viewport is
            // the whole layer and its uv_rect is the full [0,1] square. Fallback:
            // each cascade is an atlas tile.
            let (viewport, uv_rect) = if use_cascade_array {
                (
                    [0, 0, cascade_resolution, cascade_resolution],
                    [0.0, 0.0, 1.0, 1.0],
                )
            } else {
                let tile_index = i as u32;
                (
                    shadow_tile_viewport(layout, tile_index),
                    shadow_tile_uv_rect(layout, tile_index),
                )
            };

            state.cascades.push(CascadeData {
                view_proj: vp,
                split_depth: split_far,
                viewport,
                uv_rect,
            });
        }
    }

    let mut gpu_lights = Vec::with_capacity(MAX_LIGHTS);
    let mut assigned_directional_shadow = false;

    for (light, transform) in directional_lights.iter() {
        if !light.enabled {
            continue;
        }
        if gpu_lights.len() >= MAX_LIGHTS {
            break;
        }

        let direction = transform.rotation * Vec3::Z;
        let mut gpu_light = GpuLight {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [direction.x, direction.y, direction.z, 0.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        }
        .without_shadow();

        if !assigned_directional_shadow && cascade_count > 0 {
            gpu_light = gpu_light.with_shadow_slot(0, cascade_count);
            assigned_directional_shadow = true;
        }

        gpu_lights.push(gpu_light);
    }

    let mut next_local_shadow_slot = 0u32;
    let mut next_point_cube_index = 0u32;
    let mut next_spot_array_index = 0u32;
    // Spot VPs accumulated per multiview window for upload (array path only).
    let mut spot_window_vps: Vec<Vec<Mat4>> = vec![Vec::new(); SPOT_MULTIVIEW_WINDOWS as usize];
    for (light, transform) in point_lights.iter() {
        if !light.enabled {
            continue;
        }
        if gpu_lights.len() >= MAX_LIGHTS {
            break;
        }

        let light_index = gpu_lights.len() as u32;
        let position = transform.position;
        let mut gpu_light = GpuLight {
            position_range: [position.x, position.y, position.z, light.range],
            direction_type: [0.0, 0.0, 0.0, 1.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        }
        .without_shadow();

        // The cube path budgets `MAX_POINT_SHADOWS` lights (six layers each); the
        // atlas path budgets `MAX_LOCAL_SHADOW_SLOTS` face tiles. Each point light
        // still consumes six consecutive local slots in both paths so the
        // shader's `slot_start / 6` recovers the cube array index.
        let fits = if use_point_cube_array {
            next_point_cube_index < MAX_POINT_SHADOWS
        } else {
            next_local_shadow_slot + POINT_SHADOW_FACE_COUNT <= MAX_LOCAL_SHADOW_SLOTS as u32
        };

        if fits {
            let slot_start = next_local_shadow_slot;
            let cube_index = next_point_cube_index;
            for face_index in 0..POINT_SHADOW_FACE_COUNT {
                let local_slot = slot_start + face_index;
                let tile_index = atlas_tile_offset + local_slot;
                // Cube path: the face occupies a full cube-array layer, so its
                // viewport spans the layer and the uv_rect is the full square
                // (the lit shader samples by direction, not uv). Fallback path:
                // each face is an atlas tile.
                let (viewport, uv_rect) = if use_point_cube_array {
                    (
                        [
                            0,
                            0,
                            shadow_pipeline.point_cube_resolution,
                            shadow_pipeline.point_cube_resolution,
                        ],
                        [0.0, 0.0, 1.0, 1.0],
                    )
                } else {
                    (
                        shadow_tile_viewport(layout, tile_index),
                        shadow_tile_uv_rect(layout, tile_index),
                    )
                };
                state.local_shadows.push(LocalShadowData {
                    view_proj: compute_point_light_view_proj(position, face_index, light.range),
                    viewport,
                    uv_rect,
                    light_index,
                    face_index,
                    kind: LocalShadowKind::PointFace,
                    point_cube_index: cube_index,
                    spot_array_index: 0,
                });
            }
            next_local_shadow_slot += POINT_SHADOW_FACE_COUNT;
            gpu_light = gpu_light.with_shadow_slot(slot_start, POINT_SHADOW_FACE_COUNT);

            if use_point_cube_array {
                // Upload this light's six cube-convention face VPs into its
                // padded sub-range of the point-cube VP uniform buffer.
                shadow_pipeline.upload_point_cube_view_projections(
                    &gpu,
                    &buffers,
                    cube_index,
                    position,
                    light.range,
                );
                next_point_cube_index += 1;
            }
        }

        gpu_lights.push(gpu_light);
    }

    for (light, transform) in spot_lights.iter() {
        if !light.enabled {
            continue;
        }
        if gpu_lights.len() >= MAX_LIGHTS {
            break;
        }

        let light_index = gpu_lights.len() as u32;
        let position = transform.position;
        let direction = transform.rotation * Vec3::Z;
        let mut gpu_light = GpuLight {
            position_range: [position.x, position.y, position.z, light.range],
            direction_type: [direction.x, direction.y, direction.z, 2.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [light.inner_angle.cos(), light.outer_angle.cos(), 0.0, 0.0],
        }
        .without_shadow();

        // The array path budgets `MAX_SPOT_SHADOWS` spot layers; the atlas path
        // budgets `MAX_LOCAL_SHADOW_SLOTS` tiles (shared with point faces). Each
        // spot still consumes one local slot in both paths so the lit shader reads
        // its VP from `local_light_vp[slot]`.
        let fits = if use_spot_array {
            next_spot_array_index < MAX_SPOT_SHADOWS
                && next_local_shadow_slot < MAX_LOCAL_SHADOW_SLOTS as u32
        } else {
            next_local_shadow_slot < MAX_LOCAL_SHADOW_SLOTS as u32
        };

        if fits {
            let slot_start = next_local_shadow_slot;
            let tile_index = atlas_tile_offset + slot_start;
            let spot_vp =
                compute_spot_light_view_proj(position, direction, light.outer_angle, light.range);
            let spot_layer = next_spot_array_index;
            // Array path: the spot owns a full array layer, so its viewport spans
            // the layer and the lit shader samples by layer. The layer index is
            // carried in `uv_rect.x` (encoded as a float) -- `uv_rect` is otherwise
            // unused on the array path. Fallback path: the spot is an atlas tile.
            let (viewport, uv_rect) = if use_spot_array {
                (
                    [
                        0,
                        0,
                        shadow_pipeline.spot_array_resolution,
                        shadow_pipeline.spot_array_resolution,
                    ],
                    [spot_layer as f32, 0.0, 0.0, 0.0],
                )
            } else {
                (
                    shadow_tile_viewport(layout, tile_index),
                    shadow_tile_uv_rect(layout, tile_index),
                )
            };
            state.local_shadows.push(LocalShadowData {
                view_proj: spot_vp,
                viewport,
                uv_rect,
                light_index,
                face_index: 0,
                kind: LocalShadowKind::Spot,
                point_cube_index: 0,
                spot_array_index: spot_layer,
            });
            next_local_shadow_slot += 1;
            gpu_light = gpu_light.with_shadow_slot(slot_start, 1);

            if use_spot_array {
                // Accumulate this spot's VP into its multiview window (window-local
                // order matches the layer's position within the window).
                let window = (spot_layer / SPOT_MULTIVIEW_VIEWS) as usize;
                spot_window_vps[window].push(spot_vp);
                next_spot_array_index += 1;
            }
        }

        gpu_lights.push(gpu_light);
    }

    if use_spot_array {
        // Upload each non-empty spot window's view-projections. A window is
        // rendered in one multiview pass broadcasting casters across its layers.
        for (window_index, vps) in spot_window_vps.iter().enumerate() {
            if vps.is_empty() {
                continue;
            }
            shadow_pipeline.upload_spot_view_projections(&gpu, &buffers, window_index as u32, vps);
        }
    }

    if let Some(mut light_buffer) = light_buffer {
        light_buffer.upload_lights(&gpu, &buffers, &gpu_lights);
    }

    shadow_pipeline.upload_shadow_uniforms(
        &gpu,
        &buffers,
        &state,
        &config,
        use_cascade_array,
        use_point_cube_array,
        use_spot_array,
    );
}

/// Shadow map depth passes for directional cascades and local lights.
///
/// This feature produces the `shadow_atlas` depth resource. It runs before
/// the deferred lighting pass so that shadow data is available.
///
/// Directional lights use cascades. Point lights use six atlas tiles and spot
/// lights use one atlas tile. The actual depth rendering into the atlas is
/// performed per shadow tile.
pub struct ShadowFeature;

impl RenderFeature for ShadowFeature {
    fn id(&self) -> &'static str {
        "acacia::shadow_csm"
    }

    fn name(&self) -> &str {
        "Shadow Maps"
    }

    fn description(&self) -> &str {
        "Shadow map depth passes for directional, point, and spot lights"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Depth("shadow_atlas".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let config = world
            .get_resource::<ShadowConfig>()
            .cloned()
            .unwrap_or_default();
        let atlas_size = config.atlas_size.max(1);

        // Cascades render via the multiview cascade-array path when the device
        // supports multiview (build-time flag seeded from the device) and the
        // config asks for at least one cascade. `prepare_shadows` makes the same
        // choice from the same device capability, so the depth render path and
        // the lit sampling path agree.
        let multiview_support = world
            .get_resource::<MultiviewSupport>()
            .copied()
            .unwrap_or_default()
            .0;
        let cascade_count = config.cascade_count.clamp(1, MAX_CASCADES as u32);
        let use_multiview = multiview_support && config.cascade_count >= 1;
        let cascade_resolution = cascade_array_resolution(&config, cascade_count);

        // Point lights render their cube faces into the `shadow_point_cubes`
        // cube-array on the multiview path (same gate as the cascades). The atlas
        // pass then skips point faces; only spot tiles remain local on the atlas.
        let use_point_cube_array = multiview_support;
        let point_cube_resolution = point_cube_resolution(&config);
        // Distinct point-light cube indices present this frame (read from the
        // per-frame state populated by `prepare_shadows` in PreRender). One
        // windowed multiview pass is emitted per cube index.
        let point_cube_indices: Vec<u32> = if use_point_cube_array {
            let mut indices: Vec<u32> = world
                .get_resource::<ShadowState>()
                .map(|state| {
                    state
                        .local_shadows
                        .iter()
                        .filter(|s| s.kind == LocalShadowKind::PointFace)
                        .map(|s| s.point_cube_index)
                        .collect()
                })
                .unwrap_or_default();
            indices.sort_unstable();
            indices.dedup();
            indices
        } else {
            Vec::new()
        };

        // Spot lights render into per-spot layers of the `shadow_spot_array` depth
        // array on the multiview path (same gate as the cascades). The atlas pass
        // then skips spot tiles; only the fallback path keeps them on the atlas.
        let use_spot_array = multiview_support;
        let spot_array_resolution = spot_array_resolution(&config);
        // Distinct spot multiview windows present this frame (each spot layer maps
        // to window `layer / SPOT_MULTIVIEW_VIEWS`). One windowed multiview pass is
        // emitted per window that holds at least one shadowed spot.
        let spot_windows: Vec<u32> = if use_spot_array {
            let mut windows: Vec<u32> = world
                .get_resource::<ShadowState>()
                .map(|state| {
                    state
                        .local_shadows
                        .iter()
                        .filter(|s| s.kind == LocalShadowKind::Spot)
                        .map(|s| s.spot_array_index / SPOT_MULTIVIEW_VIEWS)
                        .collect()
                })
                .unwrap_or_default();
            windows.sort_unstable();
            windows.dedup();
            windows
        } else {
            Vec::new()
        };

        // Multiview cascade pass: one draw broadcast across all cascade layers of
        // the `shadow_cascades` depth array, each layer receiving its cascade's
        // view-projection via `@builtin(view_index)`.
        if use_multiview {
            graph.add_pass("shadow_cascades", move |b| {
                b.write_depth_array(
                    "shadow_cascades",
                    wgpu::TextureFormat::Depth32Float,
                    cascade_resolution,
                    cascade_count,
                );
                b.set_multiview(cascade_count);
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(shadow_state) = world.get_resource::<ShadowState>() else {
                        return;
                    };
                    let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>()
                    else {
                        return;
                    };
                    let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                        return;
                    };
                    let Some(cascade_pipeline) = shadow_pipeline.cascade_pipeline.as_ref() else {
                        return;
                    };
                    if shadow_state.cascades.is_empty() || draw_lists_empty(draw_lists) {
                        return;
                    }

                    let indirect_args = indirect_args_buffer(world, res);
                    let Ok(cascade_vp_buf) = res.buffers.get(shadow_pipeline.cascade_vp_buffer)
                    else {
                        return;
                    };
                    let cascade_vp_bg =
                        res.gpu
                            .device()
                            .create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("shadow_cascade_vp_array"),
                                layout: &shadow_pipeline.cascade_vp_bg_layout,
                                entries: &[wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: cascade_vp_buf.as_entire_binding(),
                                }],
                            });

                    let pass = ctx.wgpu_pass();
                    pass.set_pipeline(cascade_pipeline);
                    // The whole array layer is the cascade; viewport spans it.
                    let res_f = cascade_resolution as f32;
                    pass.set_viewport(0.0, 0.0, res_f, res_f, 0.0, 1.0);
                    pass.set_scissor_rect(0, 0, cascade_resolution, cascade_resolution);
                    pass.set_bind_group(0, &cascade_vp_bg, &[]);
                    // One draw per caster, broadcast across all cascade layers.
                    draw_shadow_casters(pass, draw_lists, res, indirect_args);
                });
            });
        }

        // Multiview point-cube passes: one per shadowed point light, each
        // broadcasting its casters across the light's six cube faces (a window of
        // the shared `shadow_point_cubes` depth cube-array). `@builtin(view_index)`
        // selects the face; the six face VPs come from the light's sub-range of
        // the point-cube VP uniform. All passes target windows of the same array,
        // declared at its full `POINT_CUBE_ARRAY_LAYERS` layer count so they share
        // one physical texture.
        for &cube_index in &point_cube_indices {
            let base_layer = cube_index * POINT_SHADOW_FACE_COUNT;
            let pass_name = format!("shadow_point_cube_{cube_index}");
            graph.add_pass(&pass_name, move |b| {
                b.write_depth_array_window(
                    "shadow_point_cubes",
                    wgpu::TextureFormat::Depth32Float,
                    point_cube_resolution,
                    POINT_CUBE_ARRAY_LAYERS,
                    base_layer,
                    POINT_SHADOW_FACE_COUNT,
                );
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>()
                    else {
                        return;
                    };
                    let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                        return;
                    };
                    let Some(cube_pipeline) = shadow_pipeline.point_cube_pipeline.as_ref() else {
                        return;
                    };
                    if draw_lists_empty(draw_lists) {
                        return;
                    }

                    let indirect_args = indirect_args_buffer(world, res);
                    let Ok(cube_vp_buf) = res.buffers.get(shadow_pipeline.point_cube_vp_buffer)
                    else {
                        return;
                    };

                    // Bind this light's six-face sub-range. The offset is a
                    // multiple of the uniform-offset alignment (the stride is
                    // padded to it); the bound size is exactly the six matrices.
                    let stride = shadow_pipeline.point_cube_vp_stride;
                    let vp_bytes = (POINT_SHADOW_FACE_COUNT as u64)
                        * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
                    let cube_vp_bg =
                        res.gpu
                            .device()
                            .create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("shadow_point_cube_vp"),
                                layout: &shadow_pipeline.point_cube_vp_bg_layout,
                                entries: &[wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                        buffer: cube_vp_buf,
                                        offset: cube_index as u64 * stride,
                                        size: std::num::NonZeroU64::new(vp_bytes),
                                    }),
                                }],
                            });

                    let pass = ctx.wgpu_pass();
                    pass.set_pipeline(cube_pipeline);
                    let res_f = point_cube_resolution as f32;
                    pass.set_viewport(0.0, 0.0, res_f, res_f, 0.0, 1.0);
                    pass.set_scissor_rect(0, 0, point_cube_resolution, point_cube_resolution);
                    pass.set_bind_group(0, &cube_vp_bg, &[]);
                    // One draw per caster, broadcast across the light's six faces.
                    draw_shadow_casters(pass, draw_lists, res, indirect_args);
                });
            });
        }

        // Multiview spot passes: one per present spot window, each broadcasting its
        // casters across the window's `SPOT_MULTIVIEW_VIEWS` spot layers (a window
        // of the shared `shadow_spot_array` depth array). `@builtin(view_index)`
        // selects the spot; the window's spot VPs come from its sub-range of the
        // spot VP uniform. All passes target windows of the same array, declared at
        // its full `MAX_SPOT_SHADOWS` layer count so they share one physical
        // texture.
        for &window_index in &spot_windows {
            let base_layer = window_index * SPOT_MULTIVIEW_VIEWS;
            let pass_name = format!("shadow_spot_window_{window_index}");
            graph.add_pass(&pass_name, move |b| {
                b.write_depth_array_window(
                    "shadow_spot_array",
                    wgpu::TextureFormat::Depth32Float,
                    spot_array_resolution,
                    MAX_SPOT_SHADOWS,
                    base_layer,
                    SPOT_MULTIVIEW_VIEWS,
                );
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>()
                    else {
                        return;
                    };
                    let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                        return;
                    };
                    let Some(spot_pipeline) = shadow_pipeline.spot_pipeline.as_ref() else {
                        return;
                    };
                    if draw_lists_empty(draw_lists) {
                        return;
                    }

                    let indirect_args = indirect_args_buffer(world, res);
                    let Ok(spot_vp_buf) = res.buffers.get(shadow_pipeline.spot_vp_buffer) else {
                        return;
                    };

                    // Bind this window's `SPOT_MULTIVIEW_VIEWS`-VP sub-range. The
                    // offset is a multiple of the uniform-offset alignment (the
                    // stride is padded to it); the bound size is exactly the window
                    // of matrices.
                    let stride = shadow_pipeline.spot_vp_stride;
                    let vp_bytes =
                        (SPOT_MULTIVIEW_VIEWS as u64) * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
                    let spot_vp_bg =
                        res.gpu
                            .device()
                            .create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("shadow_spot_vp"),
                                layout: &shadow_pipeline.spot_vp_bg_layout,
                                entries: &[wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                        buffer: spot_vp_buf,
                                        offset: window_index as u64 * stride,
                                        size: std::num::NonZeroU64::new(vp_bytes),
                                    }),
                                }],
                            });

                    let pass = ctx.wgpu_pass();
                    pass.set_pipeline(spot_pipeline);
                    let res_f = spot_array_resolution as f32;
                    pass.set_viewport(0.0, 0.0, res_f, res_f, 0.0, 1.0);
                    pass.set_scissor_rect(0, 0, spot_array_resolution, spot_array_resolution);
                    pass.set_bind_group(0, &spot_vp_bg, &[]);
                    // One draw per caster, broadcast across the window's spot layers.
                    draw_shadow_casters(pass, draw_lists, res, indirect_args);
                });
            });
        }

        // 2D atlas pass: always produced (the lit pipeline binds `shadow_atlas`).
        // In the multiview path it carries only local (point/spot) tiles; in the
        // fallback path it also carries the directional cascade tiles.
        graph.add_pass("shadow_csm", move |b| {
            b.write_depth_region(
                "shadow_atlas",
                wgpu::TextureFormat::Depth32Float,
                wgpu::Extent3d {
                    width: atlas_size,
                    height: atlas_size,
                    depth_or_array_layers: 1,
                },
            );
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(shadow_state) = world.get_resource::<ShadowState>() else {
                    return;
                };
                let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>() else {
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    return;
                };
                let indirect_args = indirect_args_buffer(world, res);

                // Cascades only tile the atlas in the fallback (non-multiview)
                // path; otherwise they live in the `shadow_cascades` array.
                let cascade_tiles: &[CascadeData] = if use_multiview {
                    &[]
                } else {
                    &shadow_state.cascades
                };

                // On the cube path, point faces render into `shadow_point_cubes`,
                // and on the spot-array path spots render into `shadow_spot_array`,
                // so the atlas pass skips each kind whose multiview path is active.
                // Only the fallback kinds remain tiled on the atlas.
                let local_tiles =
                    shadow_state
                        .local_shadows
                        .iter()
                        .filter(|shadow| match shadow.kind {
                            LocalShadowKind::PointFace => !use_point_cube_array,
                            LocalShadowKind::Spot => !use_spot_array,
                        });

                if (cascade_tiles.is_empty() && local_tiles.clone().next().is_none())
                    || draw_lists_empty(draw_lists)
                {
                    return;
                }

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&shadow_pipeline.pipeline);

                let shadow_views = cascade_tiles
                    .iter()
                    .map(|cascade| (cascade.view_proj, cascade.viewport))
                    .chain(local_tiles.map(|shadow| (shadow.view_proj, shadow.viewport)));

                for (vp, viewport) in shadow_views {
                    let [x, y, w, h] = viewport;

                    pass.set_viewport(x as f32, y as f32, w as f32, h as f32, 0.0, 1.0);
                    pass.set_scissor_rect(x, y, w, h);

                    let vp_data = vp.to_cols_array_2d();
                    let vp_bytes = bytemuck::bytes_of(&vp_data);
                    let vp_buffer =
                        res.gpu
                            .device()
                            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("shadow_cascade_vp"),
                                contents: vp_bytes,
                                usage: wgpu::BufferUsages::UNIFORM,
                            });

                    let light_vp_bg =
                        res.gpu
                            .device()
                            .create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("shadow_light_vp"),
                                layout: &shadow_pipeline.light_vp_bg_layout,
                                entries: &[wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: vp_buffer.as_entire_binding(),
                                }],
                            });

                    pass.set_bind_group(0, &light_vp_bg, &[]);
                    draw_shadow_casters(pass, draw_lists, res, indirect_args);
                }
            });
        });
    }
}

/// Whether the draw lists contain no geometry across all opaque sources.
fn draw_lists_empty(draw_lists: &DrawLists) -> bool {
    draw_lists.gbuffer.is_empty()
        && draw_lists.unlit.is_empty()
        && draw_lists.lit.is_empty()
        && draw_lists.stylized.is_empty()
}

/// Resolve the GPU-driven indirect draw buffer, if any is bound this frame.
fn indirect_args_buffer<'a>(
    world: &World,
    res: &'a RenderResources<'_>,
) -> Option<&'a wgpu::Buffer> {
    if !res.gpu.supports_multi_draw_indirect() {
        return None;
    }

    world
        .get_resource::<IndirectDrawBuffer>()
        .and_then(|indirect| indirect.gpu_buffer())
        .and_then(|handle| res.buffers.get(handle).ok())
}

/// Draw every shadow-casting command once. The caller sets the pipeline,
/// viewport, and group-0 view-projection binding; this binds the per-draw model
/// (group 1) and issues the indexed draw. In a multiview pass the single draw is
/// broadcast across all cascade layers.
fn draw_shadow_casters(
    pass: &mut wgpu::RenderPass<'_>,
    draw_lists: &DrawLists,
    res: &RenderResources<'_>,
    indirect_args: Option<&wgpu::Buffer>,
) {
    for cmd in draw_lists
        .gbuffer
        .iter()
        .chain(draw_lists.unlit.iter())
        .chain(draw_lists.lit.iter())
        .chain(draw_lists.stylized.iter())
    {
        if !cmd.casts_shadows || !cmd.material_passes.contains(MaterialPassMask::SHADOW) {
            continue;
        }
        let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
            continue;
        };
        pass.set_bind_group(1, model_bg, &[]);

        let vertex_buffer = cmd.vertex_buffer();
        let Ok(vb) = res.buffers.get(vertex_buffer) else {
            continue;
        };
        pass.set_vertex_buffer(0, vb.slice(..));

        let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
            continue;
        };
        pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);

        if let (Some(indirect_buffer), Some(offset)) = (indirect_args, cmd.indirect_args_offset) {
            let mut dispatcher = WgpuPassDispatcher::new(pass, indirect_buffer);
            dispatch_indirect_draws(
                &mut dispatcher,
                res.gpu.supports_multi_draw_indirect(),
                offset,
                1,
            );
        } else {
            pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_feature_id() {
        let feature = ShadowFeature;
        assert_eq!(feature.id(), "acacia::shadow_csm");
    }

    #[test]
    fn shadow_feature_produces_depth() {
        let feature = ShadowFeature;
        let produces = feature.produces();
        assert_eq!(produces.len(), 1);
        assert_eq!(produces[0], PipelineSlot::Depth("shadow_atlas".into()));
    }

    #[test]
    fn shadow_feature_requires_nothing() {
        let feature = ShadowFeature;
        assert!(feature.requires().is_empty());
    }

    #[test]
    fn shadow_feature_builds_pass() {
        let feature = ShadowFeature;
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();
        feature.build(&mut graph, &world);
        assert_eq!(graph.pass_count(), 1);
        assert_eq!(graph.resource_count(), 1);
    }

    #[test]
    fn shadow_feature_is_active_by_default() {
        let feature = ShadowFeature;
        assert!(feature.is_active());
    }

    #[test]
    fn frustum_corners_at_identity_are_finite() {
        let inv_vp = Mat4::IDENTITY;
        let corners = frustum_corners_world(inv_vp, 0.0, 1.0);
        for corner in &corners {
            assert!(corner.x.is_finite());
            assert!(corner.y.is_finite());
            assert!(corner.z.is_finite());
        }
    }

    #[test]
    fn linear_depth_to_ndc_boundaries() {
        let near = 0.1;
        let far = 100.0;
        let ndc_near = linear_depth_to_ndc(near, near, far);
        let ndc_far = linear_depth_to_ndc(far, near, far);
        assert!(
            (ndc_near - 0.0).abs() < 1e-5,
            "near NDC should be ~0: {ndc_near}"
        );
        assert!(
            (ndc_far - 1.0).abs() < 1e-5,
            "far NDC should be ~1: {ndc_far}"
        );
    }
}
