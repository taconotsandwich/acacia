//! Shared persistent history textures, build-state snapshots, and compute
//! resolve/copy helpers for temporal post-processing effects (SSAO, SSR).

use std::sync::{Mutex, MutexGuard};

use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, ComputePass, ComputePipeline,
    ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor, Texture,
    TextureView,
};
use acacia_gpu::{GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, Extent3d, ShaderStages,
    StorageTextureAccess, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureViewDimension,
};
use glam::Mat4;

/// Snapshot of temporal state taken at graph-build time.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TemporalBuildState {
    /// A valid prior-frame history exists at `(width, height)`.
    pub has_history: bool,
    /// Full-resolution dimensions the persistent textures were last allocated
    /// for (0 when never allocated).
    pub width: u32,
    pub height: u32,
}

pub(crate) struct TemporalHistoryInner<T> {
    pub history: Option<Texture>,
    pub prev_depth: Option<Texture>,
    pub prev_view_proj: Mat4,
    pub has_history: bool,
    pub width: u32,
    pub height: u32,
    pub extra: T,
}

impl<T: Default> TemporalHistoryInner<T> {
    fn new() -> Self {
        Self {
            history: None,
            prev_depth: None,
            prev_view_proj: Mat4::IDENTITY,
            has_history: false,
            width: 0,
            height: 0,
            extra: T::default(),
        }
    }
}

/// Mutex-guarded persistent history texture pair + previous view-projection matrix
/// owned inside a camera view's `ViewState`.
pub(crate) struct TemporalHistoryState<T = ()> {
    inner: Mutex<TemporalHistoryInner<T>>,
    poison_label: &'static str,
}

impl<T: Default> TemporalHistoryState<T> {
    pub(crate) fn new(poison_label: &'static str) -> Self {
        Self {
            inner: Mutex::new(TemporalHistoryInner::new()),
            poison_label,
        }
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, TemporalHistoryInner<T>> {
        self.inner.lock().expect(self.poison_label)
    }

    pub(crate) fn build_state(&self) -> TemporalBuildState {
        let inner = self.lock();
        TemporalBuildState {
            has_history: inner.has_history,
            width: inner.width,
            height: inner.height,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ensure_size(
        &self,
        gpu: &GpuDevice,
        full_width: u32,
        full_height: u32,
        history_label: &str,
        history_format: TextureFormat,
        history_scale: f32,
        depth_label: &str,
    ) -> Result<(Texture, Texture), GpuError> {
        let mut inner = self.lock();
        let size_changed = inner.width != full_width || inner.height != full_height;
        if size_changed || inner.history.is_none() || inner.prev_depth.is_none() {
            let hist_width = if history_scale == 1.0 {
                full_width
            } else {
                ((full_width as f32 * history_scale) as u32).max(1)
            };
            let hist_height = if history_scale == 1.0 {
                full_height
            } else {
                ((full_height as f32 * history_scale) as u32).max(1)
            };
            inner.history = Some(create_persistent_texture(
                gpu,
                history_label,
                hist_width,
                hist_height,
                history_format,
            )?);
            inner.prev_depth = Some(create_persistent_texture(
                gpu,
                depth_label,
                full_width,
                full_height,
                TextureFormat::R32Float,
            )?);
            inner.width = full_width;
            inner.height = full_height;
            inner.has_history = false;
        }
        Ok((
            inner.history.as_ref().expect("history allocated").clone(),
            inner.prev_depth.as_ref().expect("history allocated").clone(),
        ))
    }

    pub(crate) fn record_history(&self, view_proj: Mat4) {
        let mut inner = self.lock();
        inner.prev_view_proj = view_proj;
        inner.has_history = true;
    }

    pub(crate) fn previous_depth_texture(&self) -> Option<Texture> {
        self.lock().prev_depth.clone()
    }

    pub(crate) fn prev_view_proj(&self) -> Mat4 {
        self.lock().prev_view_proj
    }

    pub(crate) fn history_texture(&self) -> Option<Texture> {
        self.lock().history.clone()
    }

    #[cfg(test)]
    pub(crate) fn seed_history(&self, width: u32, height: u32) {
        let mut inner = self.lock();
        inner.width = width;
        inner.height = height;
        inner.has_history = true;
    }
}

pub(crate) fn create_persistent_texture(
    gpu: &GpuDevice,
    label: &str,
    width: u32,
    height: u32,
    format: TextureFormat,
) -> Result<Texture, GpuError> {
    gpu.create_texture(
        &TextureDescriptor::new(
            Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            format,
            TextureUsages::TEXTURE_BINDING
                | TextureUsages::STORAGE_BINDING
                | TextureUsages::COPY_DST
                | TextureUsages::COPY_SRC,
        )
        .with_label(label),
    )
}

pub(crate) fn compute_sampled_tex_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) fn compute_storage_tex_entry(binding: u32, format: TextureFormat) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::StorageTexture {
            access: StorageTextureAccess::WriteOnly,
            format,
            view_dimension: TextureViewDimension::D2,
        },
        count: None,
    }
}

pub(crate) fn compute_uniform_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(crate) fn create_compute_pipeline(
    gpu: &GpuDevice,
    label: &str,
    layout: BindGroupLayout,
    package: &ShaderArtifactPackage,
) -> Result<(BindGroupLayout, ComputePipeline), GpuError> {
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(&format!("{label}_layout")),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    })?;
    let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(&format!("{label}_shader")),
        package,
    })?;
    let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some(&format!("{label}_pipeline")),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_main"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;
    Ok((layout, pipeline))
}

pub(crate) fn create_temporal_resolve_pipeline(
    gpu: &GpuDevice,
    label: &str,
    output_format: TextureFormat,
    package: &ShaderArtifactPackage,
) -> Result<(BindGroupLayout, ComputePipeline), GpuError> {
    let layout = gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            compute_sampled_tex_entry(0),
            compute_sampled_tex_entry(1),
            compute_sampled_tex_entry(2),
            compute_sampled_tex_entry(3),
            compute_storage_tex_entry(4, output_format),
            compute_uniform_entry(5),
        ])
        .with_label(format!("{label}_bgl")),
    )?;
    create_compute_pipeline(gpu, label, layout, package)
}

pub(crate) fn create_history_copy_pipeline(
    gpu: &GpuDevice,
    label: &str,
    output_format: TextureFormat,
    package: &ShaderArtifactPackage,
) -> Result<(BindGroupLayout, ComputePipeline), GpuError> {
    let layout = gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            compute_sampled_tex_entry(0),
            compute_storage_tex_entry(1, output_format),
        ])
        .with_label(format!("{label}_bgl")),
    )?;
    create_compute_pipeline(gpu, label, layout, package)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_history_copy(
    gpu: &GpuDevice,
    pass: &mut ComputePass<'_>,
    bind_group_label: &str,
    layout: &BindGroupLayout,
    pipeline: &ComputePipeline,
    src: &TextureView,
    dst: &TextureView,
    width: u32,
    height: u32,
) -> Result<(), GpuError> {
    let bind_group = gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some(bind_group_label),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(src),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(dst),
            },
        ],
    })?;
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
    Ok(())
}
