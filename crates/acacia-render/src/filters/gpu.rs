//! Shared GPU pipelines and streamed uniform storage for
//! [`separable_blur`](super::SEPARABLE_BLUR_SHADER),
//! [`color_matrix`](super::COLOR_MATRIX_SHADER), and
//! [`shadow`](super::SHADOW_SHADER).

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

use acacia_core::FilterMode;
use acacia_ecs::{Resource, World};
use acacia_gpu::api::{
    BindGroupLayout, FragmentState, PipelineCompilationOptions, PipelineLayout, PipelineLayoutDescriptor,
    RenderPipeline, RenderPipelineDescriptor, Sampler, ShaderModule, ShaderModuleDescriptor, TexelCopyTextureInfo,
    Texture, TextureView, VertexState,
};
use acacia_gpu::{GpuDevice, GpuDeviceId, StreamedBuffer, StreamedBuffers};
use acacia_rhi::{
    AddressMode, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendState, BufferBindingType,
    BufferDataLayout, BufferUsages, ColorTargetState, ColorWrites, Extent3d, MultisampleState, Origin3d,
    PrimitiveState, SamplerDescriptor, ShaderStages, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::{ShaderVariantCache, VariantKey};

use super::types::{COLOR_MATRIX_SHADER, SEPARABLE_BLUR_SHADER, SHADOW_SHADER};

/// Error creating, resolving, or recording shared GPU image-filter passes.
#[derive(Debug, thiserror::Error)]
pub enum FilterGpuError {
    #[error("missing baked filter shader `{shader}`: {source}")]
    MissingShader {
        shader: &'static str,
        #[source]
        source: acacia_shader::ShaderError,
    },
    #[error("create filter shader module `{shader}`: {source}")]
    CreateShaderModule {
        shader: &'static str,
        #[source]
        source: acacia_gpu::GpuError,
    },
    #[error("create default filter mask texture: {source}")]
    CreateDefaultMask {
        #[source]
        source: acacia_gpu::GpuError,
    },
    #[error("upload default filter mask texture: {source}")]
    UploadDefaultMask {
        #[source]
        source: acacia_gpu::GpuError,
    },
    #[error("create filter linear sampler: {source}")]
    CreateLinearSampler {
        #[source]
        source: acacia_gpu::GpuError,
    },
    #[error("create filter bind group layout `{label}`: {source}")]
    CreateBindGroupLayout {
        label: &'static str,
        #[source]
        source: acacia_gpu::GpuError,
    },
    #[error("create filter pipeline layout `{label}`: {source}")]
    CreatePipelineLayout {
        label: &'static str,
        #[source]
        source: acacia_gpu::GpuError,
    },
    #[error("create filter pipeline {label}_{format:?}_msaa{samples}: {source}")]
    CreatePipeline {
        label: &'static str,
        format: TextureFormat,
        samples: u32,
        #[source]
        source: acacia_gpu::GpuError,
    },
    #[error("upload filter uniforms: {source}")]
    UploadUniforms {
        #[source]
        source: acacia_gpu::GpuError,
    },
    #[error("create {label} bind group: {source}")]
    CreateBindGroup {
        label: &'static str,
        #[source]
        source: acacia_gpu::GpuError,
    },
}

/// Which shared filter kernel a cached pipeline executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterKind {
    SeparableBlur,
    ColorMatrix,
    Shadow,
}

impl FilterKind {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::SeparableBlur => "acacia_filter_separable_blur",
            Self::ColorMatrix => "acacia_filter_color_matrix",
            Self::Shadow => "acacia_filter_shadow",
        }
    }
}

/// Triple-buffered uniform slot preserving zero uploads on unchanged frames.
#[derive(Clone)]
pub struct FilterUniformSlot {
    buffer: StreamedBuffer,
}

impl FilterUniformSlot {
    #[must_use]
    pub fn new(label: &'static str) -> Self {
        Self {
            buffer: StreamedBuffer::new(label, BufferUsages::UNIFORM),
        }
    }

    pub(super) fn slot_buffer(&self) -> &StreamedBuffer {
        &self.buffer
    }
}

/// Per-frame pool of [`FilterUniformSlot`]s indexed by pass ordinal.
#[derive(Clone)]
pub struct FilterUniforms {
    buffers: StreamedBuffers,
}

impl FilterUniforms {
    #[must_use]
    pub fn new(label: &'static str) -> Self {
        Self {
            buffers: StreamedBuffers::new(label, BufferUsages::UNIFORM),
        }
    }

    #[must_use]
    pub fn slot(&self, index: usize) -> FilterUniformSlot {
        FilterUniformSlot {
            buffer: self.buffers.get(index),
        }
    }
}

type FilterPipelineKey = (FilterKind, TextureFormat, u32, Option<BlendState>);

struct FilterGpuInner {
    device_id: GpuDeviceId,
    _default_mask_texture: Texture,
    default_mask_view: TextureView,
    linear_sampler: Sampler,
    two_tex_layout: BindGroupLayout,
    two_tex_pipeline_layout: PipelineLayout,
    shadow_layout: BindGroupLayout,
    shadow_pipeline_layout: PipelineLayout,
    blur_shader: ShaderModule,
    color_matrix_shader: ShaderModule,
    shadow_shader: ShaderModule,
    fast_pipelines: [OnceLock<(TextureFormat, u32, RenderPipeline)>; 3],
    pipelines: RwLock<HashMap<FilterPipelineKey, RenderPipeline>>,
}

/// GPU shader modules, layouts, default resources, and pipeline cache for
/// the shared filter passes. Stored as an ECS [`Resource`].
#[derive(Clone)]
pub struct FilterGpu {
    inner: Arc<FilterGpuInner>,
}

impl Resource for FilterGpu {}

/// Lazily initialized handle to [`FilterGpu`] for standalone features.
#[derive(Clone, Default)]
pub struct FilterGpuCell {
    inner: Arc<Mutex<Option<FilterGpu>>>,
}

impl FilterGpuCell {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl FilterGpu {
    /// Builds shared filter GPU state when the workspace shader library includes
    /// the three shared filter shaders.
    pub fn new(gpu: &GpuDevice, shaders: &ShaderVariantCache) -> Result<Self, FilterGpuError> {
        let blur_shader = load_shader_module(gpu, shaders, SEPARABLE_BLUR_SHADER)?;
        let color_matrix_shader = load_shader_module(gpu, shaders, COLOR_MATRIX_SHADER)?;
        let shadow_shader = load_shader_module(gpu, shaders, SHADOW_SHADER)?;
        let (default_mask_texture, default_mask_view) = create_default_mask(gpu)?;
        let linear_sampler = gpu
            .create_sampler(&SamplerDescriptor {
                label: Some("acacia_filter_linear_sampler".into()),
                address_mode_u: AddressMode::ClampToEdge,
                address_mode_v: AddressMode::ClampToEdge,
                address_mode_w: AddressMode::ClampToEdge,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                mipmap_filter: FilterMode::Nearest,
                ..Default::default()
            })
            .map_err(|source| FilterGpuError::CreateLinearSampler { source })?;

        let two_tex_layout = create_filter_bgl(gpu, "acacia_filter_two_tex_bgl", false)?;
        let two_tex_pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("acacia_filter_two_tex_pl"),
                bind_group_layouts: &[Some(&two_tex_layout)],
                immediate_size: 0,
            })
            .map_err(|source| FilterGpuError::CreatePipelineLayout {
                label: "two-texture",
                source,
            })?;

        let shadow_layout = create_filter_bgl(gpu, "acacia_filter_shadow_bgl", true)?;
        let shadow_pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("acacia_filter_shadow_pl"),
                bind_group_layouts: &[Some(&shadow_layout)],
                immediate_size: 0,
            })
            .map_err(|source| FilterGpuError::CreatePipelineLayout {
                label: "shadow",
                source,
            })?;

        Ok(Self {
            inner: Arc::new(FilterGpuInner {
                device_id: gpu.id(),
                _default_mask_texture: default_mask_texture,
                default_mask_view,
                linear_sampler,
                two_tex_layout,
                two_tex_pipeline_layout,
                shadow_layout,
                shadow_pipeline_layout,
                blur_shader,
                color_matrix_shader,
                shadow_shader,
                fast_pipelines: std::array::from_fn(|_| OnceLock::new()),
                pipelines: RwLock::new(HashMap::new()),
            }),
        })
    }

    #[must_use]
    pub fn device_id(&self) -> GpuDeviceId {
        self.inner.device_id
    }

    pub(super) fn default_mask_view(&self) -> &TextureView {
        &self.inner.default_mask_view
    }

    pub(super) fn linear_sampler(&self) -> &Sampler {
        &self.inner.linear_sampler
    }

    pub(super) fn two_tex_layout(&self) -> &BindGroupLayout {
        &self.inner.two_tex_layout
    }

    pub(super) fn shadow_layout(&self) -> &BindGroupLayout {
        &self.inner.shadow_layout
    }

    /// Resolves [`FilterGpu`] from `world` or lazily populates `cell`.
    pub fn resolve(
        world: Option<&World>,
        cell: &FilterGpuCell,
        gpu: &GpuDevice,
        shaders: &ShaderVariantCache,
    ) -> Result<Self, FilterGpuError> {
        if let Some(world) = world
            && let Some(shared) = world.get_resource::<Self>()
            && shared.device_id() == gpu.id()
        {
            return Ok((*shared).clone());
        }
        let mut guard = cell.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = guard.as_ref()
            && existing.device_id() == gpu.id()
        {
            return Ok(existing.clone());
        }
        let built = Self::new(gpu, shaders)?;
        *guard = Some(built.clone());
        Ok(built)
    }

    /// Pre-warms pipelines for all three shared filters for `(format, sample_count)`.
    pub fn warm(&self, gpu: &GpuDevice, format: TextureFormat, sample_count: u32) -> Result<(), FilterGpuError> {
        for kind in [FilterKind::SeparableBlur, FilterKind::ColorMatrix, FilterKind::Shadow] {
            let _ = self.pipeline(gpu, kind, format, sample_count)?;
        }
        Ok(())
    }

    /// Returns a cached pipeline for `(kind, format, sample_count)`, creating it on first use.
    pub fn pipeline(
        &self,
        gpu: &GpuDevice,
        kind: FilterKind,
        format: TextureFormat,
        sample_count: u32,
    ) -> Result<RenderPipeline, FilterGpuError> {
        self.pipeline_with_blend(gpu, kind, format, sample_count, None)
    }

    /// Returns a cached pipeline for `(kind, format, sample_count, blend)`, creating it on first use.
    pub fn pipeline_with_blend(
        &self,
        gpu: &GpuDevice,
        kind: FilterKind,
        format: TextureFormat,
        sample_count: u32,
        blend: Option<BlendState>,
    ) -> Result<RenderPipeline, FilterGpuError> {
        let samples = sample_count.max(1);
        let fast = &self.inner.fast_pipelines[kind as usize];
        if blend.is_none()
            && let Some((cached_format, cached_samples, pipeline)) = fast.get()
            && *cached_format == format
            && *cached_samples == samples
        {
            return Ok(pipeline.clone());
        }
        let key = (kind, format, samples, blend);
        {
            let cache = self.inner.pipelines.read().unwrap_or_else(PoisonError::into_inner);
            if let Some(pipeline) = cache.get(&key) {
                return Ok(pipeline.clone());
            }
        }
        let (layout, module) = match kind {
            FilterKind::SeparableBlur => (&self.inner.two_tex_pipeline_layout, &self.inner.blur_shader),
            FilterKind::ColorMatrix => (&self.inner.two_tex_pipeline_layout, &self.inner.color_matrix_shader),
            FilterKind::Shadow => (&self.inner.shadow_pipeline_layout, &self.inner.shadow_shader),
        };
        let label = format!("{}_{format:?}_msaa{samples}", kind.label());
        let pipeline = gpu
            .create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(&label),
                layout: Some(layout),
                vertex: VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: PrimitiveState::default(),
                depth_stencil: None,
                multisample: MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                fragment: Some(FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend,
                        write_mask: ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
            .map_err(|source| FilterGpuError::CreatePipeline {
                label: kind.label(),
                format,
                samples,
                source,
            })?;
        let mut cache = self.inner.pipelines.write().unwrap_or_else(PoisonError::into_inner);
        let pipeline = cache.entry(key).or_insert(pipeline).clone();
        if blend.is_none() {
            let _ = fast.set((format, samples, pipeline.clone()));
        }
        Ok(pipeline)
    }
}

/// Inserts or refreshes [`FilterGpu`] in `world` when [`GpuDevice`] and
/// [`ShaderVariantCache`] provide the shared filter shaders.
pub fn prepare_filter_gpu(world: &mut World) {
    let built = {
        let (Some(gpu), Some(shaders)) = (
            world.get_resource::<GpuDevice>(),
            world.get_resource::<ShaderVariantCache>(),
        ) else {
            return;
        };
        if world
            .get_resource::<FilterGpu>()
            .is_some_and(|filters| filters.device_id() == gpu.id())
        {
            return;
        }
        let library = shaders.library();
        let has_all = [SEPARABLE_BLUR_SHADER, COLOR_MATRIX_SHADER, SHADOW_SHADER]
            .iter()
            .all(|name| library.package(&VariantKey::new(*name, BTreeSet::new())).is_ok());
        if !has_all {
            return;
        }
        FilterGpu::new(&gpu, &shaders)
    };
    match built {
        Ok(filters) => world.insert_resource(filters),
        Err(error) => tracing::warn!("shared filter pipeline preparation skipped: {error}"),
    }
}

fn load_shader_module(
    gpu: &GpuDevice,
    shaders: &ShaderVariantCache,
    name: &'static str,
) -> Result<ShaderModule, FilterGpuError> {
    let library = shaders.library();
    let package = library
        .package(&VariantKey::new(name, BTreeSet::new()))
        .map_err(|source| FilterGpuError::MissingShader { shader: name, source })?;
    gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(name),
        package,
    })
    .map_err(|source| FilterGpuError::CreateShaderModule { shader: name, source })
}

fn create_default_mask(gpu: &GpuDevice) -> Result<(Texture, TextureView), FilterGpuError> {
    let texture = gpu
        .create_texture(
            &TextureDescriptor::new(
                Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8Unorm,
                TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            )
            .with_label("acacia_filter_default_mask"),
        )
        .map_err(|source| FilterGpuError::CreateDefaultMask { source })?;
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &[255, 255, 255, 255],
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    )
    .map_err(|source| FilterGpuError::UploadDefaultMask { source })?;
    let view = texture.create_view(&TextureViewDescriptor::default());
    Ok((texture, view))
}

fn create_filter_bgl(
    gpu: &GpuDevice,
    label: &'static str,
    with_shadow_tex: bool,
) -> Result<BindGroupLayout, FilterGpuError> {
    let tex_entry = |binding| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let (sampler_binding, uniform_binding) = if with_shadow_tex { (3, 4) } else { (2, 3) };
    let mut entries = vec![tex_entry(0), tex_entry(1)];
    if with_shadow_tex {
        entries.push(tex_entry(2));
    }
    entries.push(BindGroupLayoutEntry {
        binding: sampler_binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
        count: None,
    });
    entries.push(BindGroupLayoutEntry {
        binding: uniform_binding,
        visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    });
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries.to_vec()).with_label(label))
        .map_err(|source| FilterGpuError::CreateBindGroupLayout { label, source })
}
