use std::collections::BTreeSet;

use acacia_core::{CompareFunction, FilterMode};
use acacia_ecs::{Resource, World};
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferBinding,
    FragmentState, PipelineCompilationOptions, PipelineLayout, PipelineLayoutDescriptor, RenderPass, RenderPipeline,
    RenderPipelineDescriptor, Sampler, ShaderModuleDescriptor, TexelCopyTextureInfo, Texture, TextureView, VertexState,
};
use acacia_gpu::{GpuDevice, GpuDeviceId, GpuError};
use acacia_rhi::{
    AddressMode, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendState, BufferBindingType,
    BufferDataLayout, BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites, DepthBiasState, DepthStencilState,
    Extent3d, MemoryIntent, MultisampleState, Origin3d, PrimitiveState, PrimitiveTopology, SamplerBindingType,
    SamplerDescriptor, ShaderStages, StencilState, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::{PipelineBatch, ShaderError, ShaderLibrary, ShaderVariantCache, TargetPipelines, VariantKey};
use acacia_text::GlyphAtlas;
use bytemuck::{bytes_of, cast_slice};

use crate::{
    AcaciaRenderer, CameraRenderers, CameraViewportPixels, CurrentRenderCamera, CurrentRenderView,
    FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, PipelineSlot, RenderTargetSettings,
};

use super::feature::WORLD_TEXT_FEATURE_ID;
use super::prepare::{
    WorldTextDrawEntry, WorldTextDrawList, WorldTextGpuInstance, projected_text_is_stable, world_text_matrix,
};

/// Shader registry name for `shaders/render/world_text.wgsl`.
pub const WORLD_TEXT_SHADER: &str = "world_text";

const VIEW_MATRIX_SIZE: u64 = 64;

fn align_to(value: u64, alignment: u64) -> u64 {
    if alignment <= 1 {
        value
    } else {
        value.div_ceil(alignment) * alignment
    }
}

#[derive(Clone)]
struct FormatPipelines {
    no_depth: RenderPipeline,
    with_depth: RenderPipeline,
}

impl FormatPipelines {
    fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        layout: &PipelineLayout,
        format: TextureFormat,
        depth_format: TextureFormat,
    ) -> Result<Self, ShaderError> {
        let defines: BTreeSet<String> = if format.is_srgb() {
            BTreeSet::new()
        } else {
            ["TARGET_NEEDS_SRGB_ENCODE".to_string()].into_iter().collect()
        };
        let package = shaders.package(&VariantKey::new(WORLD_TEXT_SHADER, defines))?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("world_text_shader"),
            package,
        })?;
        let make =
            |label: &'static str, depth_stencil: Option<DepthStencilState>| -> Result<RenderPipeline, GpuError> {
                gpu.create_render_pipeline(&RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(layout),
                    vertex: VertexState {
                        module: &module,
                        entry_point: Some("vs_main"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(FragmentState {
                        module: &module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(ColorTargetState {
                            format,
                            blend: Some(BlendState::ALPHA_BLENDING),
                            write_mask: ColorWrites::ALL,
                        })],
                        compilation_options: PipelineCompilationOptions::default(),
                    }),
                    primitive: PrimitiveState {
                        topology: PrimitiveTopology::TriangleList,
                        ..Default::default()
                    },
                    depth_stencil,
                    multisample: MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let mut batch = PipelineBatch::default();
        let no_depth = batch.take(make("world_text_pipeline", None));
        let with_depth = batch.take(make(
            "world_text_depth_pipeline",
            Some(DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::Always),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
        ));
        batch.finish()?;
        Ok(Self {
            no_depth: no_depth.expect("a finished batch built the pipeline without depth"),
            with_depth: with_depth.expect("a finished batch built the pipeline with depth"),
        })
    }
}

/// GPU pipelines, streamed buffers, and glyph atlas texture for world-space [`super::TextRenderer`].
pub struct WorldTextGpu {
    device_id: GpuDeviceId,
    depth_format: TextureFormat,
    view_matrix_stride: u32,
    view_bg_layout: BindGroupLayout,
    atlas_bg_layout: BindGroupLayout,
    pipeline_layout: PipelineLayout,
    samplers: [Sampler; 2],
    pipelines: TargetPipelines<TextureFormat, FormatPipelines>,
    view_buffer: Buffer,
    view_capacity: usize,
    instance_buffer: Buffer,
    instance_capacity: usize,
    view_bind_group: BindGroup,
    atlas_texture: Texture,
    atlas_size: (u32, u32),
    atlas_bind_groups: [BindGroup; 2],
    uploaded_atlas_revision: u64,
}

impl Resource for WorldTextGpu {}

impl WorldTextGpu {
    fn create_view_buffer(gpu: &GpuDevice, capacity: usize, stride: u32) -> Result<Buffer, GpuError> {
        let size = (capacity.max(1) as u64) * (stride as u64);
        gpu.create_buffer(&BufferDescriptor {
            label: Some("world_text_view_buffer".into()),
            size,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
    }

    fn create_instance_buffer(gpu: &GpuDevice, capacity: usize) -> Result<Buffer, GpuError> {
        let size = (capacity.max(1) * std::mem::size_of::<WorldTextGpuInstance>()) as u64;
        gpu.create_buffer(&BufferDescriptor {
            label: Some("world_text_instance_buffer".into()),
            size,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            memory: MemoryIntent::GpuOnly,
        })
    }

    fn create_view_bind_group(
        gpu: &GpuDevice,
        layout: &BindGroupLayout,
        view_buffer: &Buffer,
        instance_buffer: &Buffer,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("world_text_view_bg"),
            layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: view_buffer,
                        offset: 0,
                        size: Some(VIEW_MATRIX_SIZE),
                    }),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: instance_buffer.as_entire_binding(),
                },
            ],
        })
    }

    fn create_atlas_texture(gpu: &GpuDevice, width: u32, height: u32) -> Result<(Texture, TextureView), GpuError> {
        let texture = gpu.create_texture(&TextureDescriptor {
            label: Some("world_text_glyph_atlas".into()),
            size: Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::R8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: Vec::new(),
            memory: MemoryIntent::GpuOnly,
        })?;
        let view = texture.create_view(&TextureViewDescriptor::default());
        Ok((texture, view))
    }

    fn create_atlas_bind_group(
        gpu: &GpuDevice,
        layout: &BindGroupLayout,
        view: &TextureView,
        sampler: &Sampler,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("world_text_atlas_bg"),
            layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    fn create_atlas_bind_groups(
        gpu: &GpuDevice,
        layout: &BindGroupLayout,
        view: &TextureView,
        samplers: &[Sampler; 2],
    ) -> Result<[BindGroup; 2], GpuError> {
        Ok([
            Self::create_atlas_bind_group(gpu, layout, view, &samplers[0])?,
            Self::create_atlas_bind_group(gpu, layout, view, &samplers[1])?,
        ])
    }

    fn new(gpu: &GpuDevice, depth_format: TextureFormat) -> Result<Self, GpuError> {
        let alignment = gpu.limits().min_uniform_buffer_offset_alignment.max(1) as u64;
        let view_matrix_stride = align_to(VIEW_MATRIX_SIZE, alignment) as u32;
        let view_bg_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("world_text_view_bgl".into()),
            entries: vec![
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: Some(VIEW_MATRIX_SIZE),
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::VERTEX,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        })?;
        let atlas_bg_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("world_text_atlas_bgl".into()),
            entries: vec![
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("world_text_pipeline_layout"),
            bind_group_layouts: &[Some(&view_bg_layout), Some(&atlas_bg_layout)],
            immediate_size: 0,
        })?;
        let make_sampler = |label: &'static str, filter: FilterMode| {
            gpu.create_sampler(&SamplerDescriptor {
                label: Some(label.into()),
                address_mode_u: AddressMode::ClampToEdge,
                address_mode_v: AddressMode::ClampToEdge,
                address_mode_w: AddressMode::ClampToEdge,
                mag_filter: filter,
                min_filter: filter,
                mipmap_filter: filter,
                ..Default::default()
            })
        };
        let samplers = [
            make_sampler("world_text_atlas_linear_sampler", FilterMode::Linear)?,
            make_sampler("world_text_atlas_nearest_sampler", FilterMode::Nearest)?,
        ];
        let view_capacity = 8;
        let instance_capacity = 64;
        let view_buffer = Self::create_view_buffer(gpu, view_capacity, view_matrix_stride)?;
        let instance_buffer = Self::create_instance_buffer(gpu, instance_capacity)?;
        let view_bind_group = Self::create_view_bind_group(gpu, &view_bg_layout, &view_buffer, &instance_buffer)?;
        let (atlas_texture, atlas_view) = Self::create_atlas_texture(gpu, 1, 1)?;
        let atlas_bind_groups = Self::create_atlas_bind_groups(gpu, &atlas_bg_layout, &atlas_view, &samplers)?;
        Ok(Self {
            device_id: gpu.id(),
            depth_format,
            view_matrix_stride,
            view_bg_layout,
            atlas_bg_layout,
            pipeline_layout,
            samplers,
            pipelines: TargetPipelines::default(),
            view_buffer,
            view_capacity,
            instance_buffer,
            instance_capacity,
            view_bind_group,
            atlas_texture,
            atlas_size: (1, 1),
            atlas_bind_groups,
            uploaded_atlas_revision: u64::MAX,
        })
    }

    fn ensure_format(&mut self, gpu: &GpuDevice, shaders: &ShaderLibrary, format: TextureFormat) {
        self.pipelines.get_or_build(
            format,
            || FormatPipelines::new(gpu, shaders, &self.pipeline_layout, format, self.depth_format),
            |error| tracing::warn!(%error, ?format, "world text pipeline creation failed"),
        );
    }

    fn upload_frame(
        &mut self,
        gpu: &GpuDevice,
        draw_list: &WorldTextDrawList,
        atlas: &GlyphAtlas,
    ) -> Result<(), GpuError> {
        let mut rebuild_view_bg = false;
        let needed_views = draw_list.view_slot_count().max(1);
        if needed_views > self.view_capacity {
            let new_cap = needed_views.next_power_of_two();
            self.view_buffer = Self::create_view_buffer(gpu, new_cap, self.view_matrix_stride)?;
            self.view_capacity = new_cap;
            rebuild_view_bg = true;
        }
        let needed_instances = draw_list.instances.len().max(1);
        if needed_instances > self.instance_capacity {
            let new_cap = needed_instances.next_power_of_two();
            self.instance_buffer = Self::create_instance_buffer(gpu, new_cap)?;
            self.instance_capacity = new_cap;
            rebuild_view_bg = true;
        }
        if rebuild_view_bg {
            self.view_bind_group =
                Self::create_view_bind_group(gpu, &self.view_bg_layout, &self.view_buffer, &self.instance_buffer)?;
        }
        if !draw_list.instances.is_empty() {
            gpu.write_buffer(&self.instance_buffer, 0, cast_slice(&draw_list.instances))?;
        }
        let atlas_dims = (atlas.width().max(1), atlas.height().max(1));
        let atlas_rev = atlas.data_revision();
        if self.uploaded_atlas_revision != atlas_rev || self.atlas_size != atlas_dims {
            if self.atlas_size != atlas_dims {
                let (texture, view) = Self::create_atlas_texture(gpu, atlas_dims.0, atlas_dims.1)?;
                self.atlas_bind_groups =
                    Self::create_atlas_bind_groups(gpu, &self.atlas_bg_layout, &view, &self.samplers)?;
                self.atlas_texture = texture;
                self.atlas_size = atlas_dims;
            }
            if !atlas.data().is_empty() {
                gpu.write_texture(
                    TexelCopyTextureInfo {
                        texture: &self.atlas_texture,
                        mip_level: 0,
                        origin: Origin3d::default(),
                        aspect: TextureAspect::All,
                    },
                    atlas.data(),
                    BufferDataLayout {
                        offset: 0,
                        bytes_per_row: Some(atlas_dims.0),
                        rows_per_image: Some(atlas_dims.1),
                    },
                    Extent3d {
                        width: atlas_dims.0,
                        height: atlas_dims.1,
                        depth_or_array_layers: 1,
                    },
                )?;
            }
            self.uploaded_atlas_revision = atlas_rev;
        }
        Ok(())
    }

    fn pipeline(&self, format: TextureFormat, depth_attachment: bool) -> Option<&RenderPipeline> {
        let pair = self.pipelines.get(&format)?;
        Some(if depth_attachment {
            &pair.with_depth
        } else {
            &pair.no_depth
        })
    }

    fn view_offset(&self, slot: usize) -> u32 {
        (slot as u32) * self.view_matrix_stride
    }
}

const WORLD_TEXT_HOST_FEATURES: &[&str] = &[
    WORLD_TEXT_FEATURE_ID,
    "acacia::sprites",
    "acacia::ui_world_space",
    #[cfg(feature = "immediate")]
    crate::immediate::IMMEDIATE_OVERLAY_FEATURE_ID,
];

fn world_text_target_formats(world: &World, ldr_format: TextureFormat) -> Vec<TextureFormat> {
    let mut formats = Vec::new();
    let push = |formats: &mut Vec<TextureFormat>, format: TextureFormat| {
        if !formats.contains(&format) {
            formats.push(format);
        }
    };
    let frame_format = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|camera| camera.target_texture)
        .and_then(|bits| {
            let handle: acacia_rhi::Handle<acacia_gpu::RuntimeRenderTextureEntry> =
                acacia_rhi::Handle::from_bits(bits)?;
            world
                .get_resource::<acacia_gpu::RuntimeRenderTextureRegistry>()?
                .get(handle)
                .map(|target| acacia_gpu::engine::texture_format_to_rhi(target.format))
        })
        .or_else(|| world.get_resource::<FrameTarget>().map(|target| target.format));
    if let Some(format) = frame_format {
        push(&mut formats, format);
    }
    let live = world.get_resource::<AcaciaRenderer>();
    let renderers = world.get_resource::<CameraRenderers>();
    let pipelines = live.as_deref().into_iter().chain(
        renderers
            .as_deref()
            .into_iter()
            .flat_map(|renderers| renderers.renderers()),
    );
    for feature in pipelines.flat_map(|pipeline| pipeline.feature_info()) {
        if !WORLD_TEXT_HOST_FEATURES.contains(&feature.id) {
            continue;
        }
        for slot in &feature.produces {
            let PipelineSlot::Color(target) = slot else {
                continue;
            };
            if target == FRAME_TARGET_GRAPH_OUTPUT {
                if let Some(format) = frame_format {
                    push(&mut formats, format);
                }
            } else {
                push(&mut formats, ldr_format);
            }
        }
    }
    push(&mut formats, ldr_format);
    formats
}

/// Asks for the [`WorldTextGpu`] pipelines of the active target formats and uploads
/// world-space text instances and the shared [`GlyphAtlas`] texture before rendering.
pub fn world_text_gpu_upload_system(world: &mut World) {
    let has_draws = world
        .get_resource::<WorldTextDrawList>()
        .is_some_and(|list| list.has_draws());
    if !has_draws {
        return;
    }
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let formats = world_text_target_formats(world, settings.ldr_format);
    let device_id = match world.get_resource::<GpuDevice>() {
        Some(gpu) => gpu.id(),
        None => return,
    };
    let needs_init = world
        .get_resource::<WorldTextGpu>()
        .is_none_or(|state| state.device_id != device_id || state.depth_format != settings.depth_format);
    if needs_init {
        let created = {
            let Some(gpu) = world.get_resource::<GpuDevice>() else {
                return;
            };
            WorldTextGpu::new(&gpu, settings.depth_format)
        };
        match created {
            Ok(state) => world.insert_resource(state),
            Err(error) => {
                tracing::warn!(%error, "world text GPU initialization failed");
                return;
            }
        }
    }
    let resources = world.resources();
    let (Some(gpu), Some(shaders), Some(mut draw_list), Some(atlas), Some(mut state)) = (
        resources.borrow::<GpuDevice>(),
        resources.borrow::<ShaderVariantCache>(),
        resources.borrow_mut::<WorldTextDrawList>(),
        resources.borrow::<GlyphAtlas>(),
        resources.borrow_mut::<WorldTextGpu>(),
    ) else {
        return;
    };
    draw_list.refresh_uvs(&atlas);
    let library = shaders.library();
    for format in formats {
        state.ensure_format(&gpu, library, format);
    }
    if let Err(error) = state.upload_frame(&gpu, &draw_list, &atlas) {
        tracing::warn!(%error, "world text GPU upload failed");
    }
}

/// Record one world-space [`super::TextRenderer`] entry onto an active render pass.
pub fn draw_world_text_entry(
    pass: &mut RenderPass<'_>,
    world: &World,
    entry: &WorldTextDrawEntry,
    format: TextureFormat,
    viewport: CameraViewportPixels,
    depth_attachment: bool,
) {
    let Some(current_view) = world.get_resource::<CurrentRenderView>() else {
        return;
    };
    draw_world_text_entry_in_view(pass, world, &current_view, entry, format, viewport, depth_attachment);
}

/// Record one world-space [`super::TextRenderer`] entry onto an active render
/// pass using `current_view`.
pub fn draw_world_text_entry_in_view(
    pass: &mut RenderPass<'_>,
    world: &World,
    current_view: &CurrentRenderView,
    entry: &WorldTextDrawEntry,
    format: TextureFormat,
    viewport: CameraViewportPixels,
    depth_attachment: bool,
) {
    if entry.instance_count == 0 || viewport.width == 0 || viewport.height == 0 {
        return;
    }
    let Some(state) = world.get_resource::<WorldTextGpu>() else {
        return;
    };
    let Some(pipeline) = state.pipeline(format, depth_attachment) else {
        return;
    };
    let Some(mut matrix) = world_text_matrix(entry, world, current_view) else {
        return;
    };
    if !projected_text_is_stable(entry, matrix, current_view) {
        return;
    }
    let is_pixel = entry.raster_mode == acacia_text::GlyphRasterMode::Pixel;
    if is_pixel {
        matrix = super::pixel_grid::snap_world_text_matrix(matrix, viewport);
    }
    if entry.view_slot >= state.view_capacity {
        return;
    }
    let offset = state.view_offset(entry.view_slot);
    let cols = matrix.to_cols_array();
    pass.write_buffer_before(&state.view_buffer, offset as u64, bytes_of(&cols));
    pass.set_viewport(
        viewport.x as f32,
        viewport.y as f32,
        viewport.width as f32,
        viewport.height as f32,
        0.0,
        1.0,
    );
    pass.set_scissor_rect(viewport.x, viewport.y, viewport.width, viewport.height);
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &state.view_bind_group, &[offset]);
    pass.set_bind_group(1, &state.atlas_bind_groups[usize::from(is_pixel)], &[]);
    let start = entry.instance_start.saturating_mul(6);
    let end = start.saturating_add(entry.instance_count.saturating_mul(6));
    pass.draw(start..end, 0..1);
}

/// Record one screen-anchored gizmo label onto an active overlay render pass
/// using the shared [`WorldTextGpu`] atlas and pipeline.
#[cfg(feature = "immediate")]
pub(crate) fn draw_gizmo_label_in_view(
    pass: &mut RenderPass<'_>,
    world: &World,
    entry: &super::prepare::GizmoLabelDrawEntry,
    view_projection: glam::Mat4,
    format: TextureFormat,
    viewport: CameraViewportPixels,
) {
    if entry.instance_count == 0 || viewport.width == 0 || viewport.height == 0 {
        return;
    }
    let Some(state) = world.get_resource::<WorldTextGpu>() else {
        return;
    };
    let Some(pipeline) = state.pipeline(format, false) else {
        return;
    };
    let Some(matrix) = super::prepare::gizmo_label_matrix(entry.position, entry.layout_size, view_projection, viewport)
    else {
        return;
    };
    if entry.view_slot >= state.view_capacity {
        return;
    }
    let offset = state.view_offset(entry.view_slot);
    let cols = matrix.to_cols_array();
    pass.write_buffer_before(&state.view_buffer, offset as u64, bytes_of(&cols));
    pass.set_viewport(
        viewport.x as f32,
        viewport.y as f32,
        viewport.width as f32,
        viewport.height as f32,
        0.0,
        1.0,
    );
    pass.set_scissor_rect(viewport.x, viewport.y, viewport.width, viewport.height);
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &state.view_bind_group, &[offset]);
    let is_pixel = entry.raster_mode == acacia_text::GlyphRasterMode::Pixel;
    pass.set_bind_group(1, &state.atlas_bind_groups[usize::from(is_pixel)], &[]);
    let start = entry.instance_start.saturating_mul(6);
    let end = start.saturating_add(entry.instance_count.saturating_mul(6));
    pass.draw(start..end, 0..1);
}
