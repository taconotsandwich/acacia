use super::*;
use acacia_shader::{ShaderError, ShaderLibrary};

#[derive(Clone, Copy)]
pub struct ShadowSamplingPaths {
    pub cascade_array: bool,
    pub point_cube_array: bool,
    pub spot_array: bool,
}

/// GPU resources for the shadow depth pass and the shadow uniform consumed by
/// the deferred lighting pass.
pub struct ShadowDepthPipelineRes {
    pub(super) prepared_frame: Option<super::output::ShadowFrameSetup>,
    /// Single view-projection depth pipeline. Renders one shadow tile per draw
    /// into the 2D `shadow_atlas` (used for the fallback path's cascades and for
    /// every local point/spot tile).
    pub pipeline: acacia_gpu::api::RenderPipeline,
    pub light_vp_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub model_bg_layout: BindGroupLayoutHandle,
    pub shadow_uniform_buffer: BufferHandle,
    /// Multiview cascade depth pipeline, built with
    /// `multiview_mask = (1 << cascade_count) - 1`. `Some` whenever
    /// `config.cascade_count >= 1`; `ShadowFeature` only *uses* it when the
    /// device supports at least that many multiview views. Rebuilt with the rest
    /// of this resource when the shadow config (and thus `cascade_count`) changes.
    pub cascade_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    /// Bind group layout for the cascade view-projection uniform array (group 0
    /// of `cascade_pipeline`).
    pub cascade_vp_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// Uniform buffer holding `[mat4x4; MAX_CASCADES]` of cascade VPs.
    pub cascade_vp_buffer: BufferHandle,
    /// Cascade count `cascade_pipeline` was built for (its multiview mask).
    pub cascade_count: u32,
    /// Per-layer resolution of the cascade depth array.
    pub cascade_resolution: u32,
    /// Multiview point-cube depth pipeline, built with
    /// `multiview_mask = (1 << 6) - 1` (six cube faces per pass). `Some`
    /// whenever the device supports multiview at least six views; used to render
    /// each point light's six faces into its window of the `shadow_point_cubes`
    /// depth cube-array.
    pub point_cube_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    /// Bind group layout for the per-light cube-face view-projection uniform
    /// (group 0 of `point_cube_pipeline`).
    pub point_cube_vp_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// Uniform buffer holding, per point light, six face VPs padded to the
    /// device's uniform-offset alignment (`point_cube_vp_stride` bytes each).
    pub point_cube_vp_buffer: BufferHandle,
    /// Per-light stride (bytes) within `point_cube_vp_buffer`.
    pub point_cube_vp_stride: u64,
    /// Per-face resolution of the point-cube depth array.
    pub point_cube_resolution: u32,
    /// Multiview spot depth pipeline, built with
    /// `multiview_mask = (1 << SPOT_MULTIVIEW_VIEWS) - 1`. `Some` whenever the
    /// device supports at least that many multiview views; used to render a window
    /// of spot lights into contiguous layers of the `shadow_spot_array` depth
    /// `Texture2dArray`.
    pub spot_pipeline: Option<acacia_gpu::api::RenderPipeline>,
    /// Bind group layout for the per-window spot view-projection uniform (group 0
    /// of `spot_pipeline`).
    pub spot_vp_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// Uniform buffer holding, per spot multiview window, `SPOT_MULTIVIEW_VIEWS`
    /// VPs padded to the device's uniform-offset alignment (`spot_vp_stride`
    /// bytes each).
    pub spot_vp_buffer: BufferHandle,
    /// Per-window stride (bytes) within `spot_vp_buffer`.
    pub spot_vp_stride: u64,
    /// Per-layer resolution of the spot depth array.
    pub spot_array_resolution: u32,
    shadow_uniform_snapshot: UploadSnapshot,
    cascade_vp_snapshot: UploadSnapshot,
    point_cube_vp_snapshots: Vec<UploadSnapshot>,
    spot_vp_snapshots: Vec<UploadSnapshot>,
}

impl Resource for ShadowDepthPipelineRes {}

impl ShadowDepthPipelineRes {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        buffers: &mut BufferStore,
        bind_groups: &BindGroupStore,
        model_bg_layout: BindGroupLayoutHandle,
        config: &ShadowConfig,
    ) -> Result<Self, ShaderError> {
        let light_vp_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("shadow_light_vp"),
                entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::VERTEX,
                    ty: acacia_gpu::api::BindingType::Buffer {
                        ty: acacia_gpu::api::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            })?;

        let model_layout = bind_groups.get_layout(model_bg_layout).unwrap();

        let pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("shadow_depth_pipeline"),
                bind_group_layouts: &[Some(&light_vp_bg_layout), Some(model_layout)],
                immediate_size: 0,
            })?;

        let shader_package = crate::shader_package::fixed(shaders, "shadow_depth")?;
        let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("shadow_depth_shader"),
            package: &shader_package,
        })?;

        let vertex_layout = SurfaceVertex::position_only_layout();

        let pipeline = gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
            label: Some("shadow_depth"),
            layout: Some(&pipeline_layout),
            vertex: acacia_gpu::api::VertexState {
                module: &shader_module,
                entry_point: Some("vs_main"),
                buffers: std::slice::from_ref(&vertex_layout),
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: acacia_gpu::api::PrimitiveState {
                topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                front_face: acacia_gpu::api::FrontFace::Ccw,
                cull_mode: Some(acacia_gpu::api::Face::Front),
                ..Default::default()
            },
            depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                format: acacia_gpu::api::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(acacia_gpu::api::CompareFunction::Less),
                stencil: acacia_gpu::api::StencilState::default(),
                bias: acacia_gpu::api::DepthBiasState {
                    constant: (config.depth_bias * 1000.0).round() as i32,
                    slope_scale: config.slope_bias,
                    clamp: 0.0,
                },
            }),
            multisample: acacia_gpu::api::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })?;

        let shadow_uniform_buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "shadow_uniforms",
                size: std::mem::size_of::<ShadowBuffer>() as u64,
                usage: acacia_gpu::api::BufferUsages::UNIFORM
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            },
        );

        // --- Multiview cascade pipeline (one draw broadcast across cascade
        // array layers, indexed by `@builtin(view_index)`). ---
        let cascade_vp_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("shadow_cascade_vp_array"),
                entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::VERTEX,
                    ty: acacia_gpu::api::BindingType::Buffer {
                        ty: acacia_gpu::api::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            })?;

        // Uniform array of cascade view-projections: [mat4x4<f32>; MAX_CASCADES].
        let cascade_vp_buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "shadow_cascade_vp_array",
                size: (std::mem::size_of::<[[f32; 4]; 4]>() * MAX_CASCADES) as u64,
                usage: acacia_gpu::api::BufferUsages::UNIFORM
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            },
        );

        let cascade_count = config.cascade_count.clamp(1, MAX_CASCADES as u32);
        let cascade_resolution = cascade_array_resolution(config, cascade_count);

        // Plain MULTIVIEW is a wgpu device feature the iOS Simulator (and some
        // other GPUs) do not enable. When it is absent, the multiview shader
        // module + pipeline fail validation, so we skip building them and leave
        // these `None`; the draw path falls back to the 2D-atlas tiling route
        // (`use_cascade_array`/`use_point_cube_array`/`use_spot_array` are all
        // driven by the same required view-count check).
        let cascade_pipeline = if supports_multiview_views(gpu, cascade_count) {
            let cascade_pipeline_layout =
                gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                    label: Some("shadow_cascade_multiview_pipeline"),
                    bind_group_layouts: &[Some(&cascade_vp_bg_layout), Some(model_layout)],
                    immediate_size: 0,
                })?;

            let cascade_package = crate::shader_package::fixed(shaders, "shadow_depth_multiview")?;
            let cascade_shader_module =
                gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                    label: Some("shadow_depth_multiview_shader"),
                    package: &cascade_package,
                })?;

            // Plain MULTIVIEW (no SELECTIVE_MULTIVIEW) requires the full
            // contiguous mask `(1 << cascade_count) - 1`; the pass enabling
            // multiview must request the identical mask.
            let multiview_mask = std::num::NonZeroU32::new((1u32 << cascade_count) - 1);

            Some(
                gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
                    label: Some("shadow_depth_multiview"),
                    layout: Some(&cascade_pipeline_layout),
                    vertex: acacia_gpu::api::VertexState {
                        module: &cascade_shader_module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: None,
                    primitive: acacia_gpu::api::PrimitiveState {
                        topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                        front_face: acacia_gpu::api::FrontFace::Ccw,
                        cull_mode: Some(acacia_gpu::api::Face::Front),
                        ..Default::default()
                    },
                    depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                        format: acacia_gpu::api::TextureFormat::Depth32Float,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(acacia_gpu::api::CompareFunction::Less),
                        stencil: acacia_gpu::api::StencilState::default(),
                        bias: acacia_gpu::api::DepthBiasState {
                            constant: (config.depth_bias * 1000.0).round() as i32,
                            slope_scale: config.slope_bias,
                            clamp: 0.0,
                        },
                    }),
                    multisample: acacia_gpu::api::MultisampleState::default(),
                    multiview_mask,
                    cache: None,
                })?,
            )
        } else {
            None
        };

        // --- Multiview point-cube pipeline (one draw broadcast across the six
        // cube faces of a point light, indexed by `@builtin(view_index)`). ---
        let point_cube_vp_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("shadow_point_cube_vp"),
                entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::VERTEX,
                    ty: acacia_gpu::api::BindingType::Buffer {
                        ty: acacia_gpu::api::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            })?;

        let point_cube_vp_stride = point_cube_vp_stride(gpu);
        let point_cube_vp_buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "shadow_point_cube_vp",
                size: point_cube_vp_stride * MAX_POINT_SHADOWS as u64,
                usage: acacia_gpu::api::BufferUsages::UNIFORM
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            },
        );
        let point_cube_resolution = point_cube_resolution(config);

        let point_cube_pipeline = if supports_multiview_views(gpu, POINT_SHADOW_FACE_COUNT) {
            let point_cube_pipeline_layout =
                gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                    label: Some("shadow_point_cube_multiview_pipeline"),
                    bind_group_layouts: &[Some(&point_cube_vp_bg_layout), Some(model_layout)],
                    immediate_size: 0,
                })?;

            let cube_package =
                crate::shader_package::fixed(shaders, "shadow_depth_cube_multiview")?;
            let cube_shader_module =
                gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                    label: Some("shadow_depth_cube_multiview_shader"),
                    package: &cube_package,
                })?;

            // Six views (cube faces); plain MULTIVIEW requires the full mask.
            let multiview_mask = std::num::NonZeroU32::new((1u32 << POINT_SHADOW_FACE_COUNT) - 1);

            Some(
                gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
                    label: Some("shadow_depth_cube_multiview"),
                    layout: Some(&point_cube_pipeline_layout),
                    vertex: acacia_gpu::api::VertexState {
                        module: &cube_shader_module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: None,
                    primitive: acacia_gpu::api::PrimitiveState {
                        topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                        front_face: acacia_gpu::api::FrontFace::Ccw,
                        cull_mode: Some(acacia_gpu::api::Face::Front),
                        ..Default::default()
                    },
                    depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                        format: acacia_gpu::api::TextureFormat::Depth32Float,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(acacia_gpu::api::CompareFunction::Less),
                        stencil: acacia_gpu::api::StencilState::default(),
                        bias: acacia_gpu::api::DepthBiasState {
                            constant: (config.depth_bias * 1000.0).round() as i32,
                            slope_scale: config.slope_bias,
                            clamp: 0.0,
                        },
                    }),
                    multisample: acacia_gpu::api::MultisampleState::default(),
                    multiview_mask,
                    cache: None,
                })?,
            )
        } else {
            None
        };

        // --- Multiview spot pipeline (one draw broadcast across a window of spot
        // layers, indexed by `@builtin(view_index)`). ---
        let spot_vp_bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("shadow_spot_vp"),
                entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::VERTEX,
                    ty: acacia_gpu::api::BindingType::Buffer {
                        ty: acacia_gpu::api::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            })?;

        let spot_vp_stride = spot_vp_stride(gpu);
        let spot_vp_buffer = buffers.create(
            gpu,
            &acacia_gpu::BufferDescriptor {
                label: "shadow_spot_vp",
                size: spot_vp_stride * SPOT_MULTIVIEW_WINDOWS as u64,
                usage: acacia_gpu::api::BufferUsages::UNIFORM
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            },
        );
        let spot_array_resolution = spot_array_resolution(config);

        let spot_pipeline = if supports_multiview_views(gpu, SPOT_MULTIVIEW_VIEWS) {
            let spot_pipeline_layout =
                gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                    label: Some("shadow_spot_multiview_pipeline"),
                    bind_group_layouts: &[Some(&spot_vp_bg_layout), Some(model_layout)],
                    immediate_size: 0,
                })?;

            let spot_package =
                crate::shader_package::fixed(shaders, "shadow_depth_spot_multiview")?;
            let spot_shader_module =
                gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                    label: Some("shadow_depth_spot_multiview_shader"),
                    package: &spot_package,
                })?;

            // `SPOT_MULTIVIEW_VIEWS` views per window; plain MULTIVIEW requires the
            // full contiguous mask.
            let multiview_mask = std::num::NonZeroU32::new((1u32 << SPOT_MULTIVIEW_VIEWS) - 1);

            Some(
                gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
                    label: Some("shadow_depth_spot_multiview"),
                    layout: Some(&spot_pipeline_layout),
                    vertex: acacia_gpu::api::VertexState {
                        module: &spot_shader_module,
                        entry_point: Some("vs_main"),
                        buffers: std::slice::from_ref(&vertex_layout),
                        compilation_options: Default::default(),
                    },
                    fragment: None,
                    primitive: acacia_gpu::api::PrimitiveState {
                        topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                        front_face: acacia_gpu::api::FrontFace::Ccw,
                        cull_mode: Some(acacia_gpu::api::Face::Front),
                        ..Default::default()
                    },
                    depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                        format: acacia_gpu::api::TextureFormat::Depth32Float,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(acacia_gpu::api::CompareFunction::Less),
                        stencil: acacia_gpu::api::StencilState::default(),
                        bias: acacia_gpu::api::DepthBiasState {
                            constant: (config.depth_bias * 1000.0).round() as i32,
                            slope_scale: config.slope_bias,
                            clamp: 0.0,
                        },
                    }),
                    multisample: acacia_gpu::api::MultisampleState::default(),
                    multiview_mask,
                    cache: None,
                })?,
            )
        } else {
            None
        };

        Ok(Self {
            prepared_frame: None,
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
            shadow_uniform_snapshot: UploadSnapshot::default(),
            cascade_vp_snapshot: UploadSnapshot::default(),
            point_cube_vp_snapshots: (0..MAX_POINT_SHADOWS)
                .map(|_| UploadSnapshot::default())
                .collect(),
            spot_vp_snapshots: (0..SPOT_MULTIVIEW_WINDOWS)
                .map(|_| UploadSnapshot::default())
                .collect(),
        })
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
        &mut self,
        uploads: &mut FrameUploadBatch,
        buffers: &BufferStore,
        state: &ShadowState,
        config: &ShadowConfig,
        paths: ShadowSamplingPaths,
    ) {
        let ShadowSamplingPaths {
            cascade_array: use_cascade_array,
            point_cube_array: use_point_cube_array,
            spot_array: use_spot_array,
        } = paths;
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

        self.shadow_uniform_snapshot
            .queue_if_changed(
                uploads,
                buffers,
                self.shadow_uniform_buffer,
                0,
                bytemuck::bytes_of(&buf),
            )
            .expect("failed to upload shadow uniforms");

        // The multiview cascade pass reads its per-cascade view-projection from
        // a dedicated uniform array (group 0). Keep it in sync with the cascades.
        if use_cascade_array {
            self.cascade_vp_snapshot
                .queue_if_changed(
                    uploads,
                    buffers,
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
        &mut self,
        uploads: &mut FrameUploadBatch,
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
        self.point_cube_vp_snapshots[cube_index as usize]
            .queue_if_changed(
                uploads,
                buffers,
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
        &mut self,
        uploads: &mut FrameUploadBatch,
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
        self.spot_vp_snapshots[window_index as usize]
            .queue_if_changed(
                uploads,
                buffers,
                self.spot_vp_buffer,
                offset,
                bytemuck::cast_slice(&window_vps),
            )
            .expect("failed to upload spot view-projection window");
    }
}
