//! GPU resource preparation and draw recording for custom UI materials (`UIEffect::Shader`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use acacia_core::{AssetId, FilterMode, Resource, TextureColorSpace, TextureWrapMode};
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferBinding,
    FragmentState, PipelineCompilationOptions, PipelineLayout, PipelineLayoutDescriptor, RenderPipeline,
    RenderPipelineDescriptor, Sampler, ShaderModule, ShaderModuleDescriptor, TexelCopyTextureInfo, Texture,
    TextureView, VertexState,
};
use acacia_gpu::{GpuDevice, GpuDeviceId, GpuError, StreamedBuffers};
use acacia_loader::AssetServer;
use acacia_render::context::RenderPassContext;
use acacia_render::material::{
    MaterialBlendMode, MaterialPass, MaterialPassPhase, MaterialPropertyKind, MaterialShader, TextureSampler,
};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent, BlendFactor, BlendOperation,
    BlendState, BufferBindingType, BufferDataLayout, BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites,
    Extent3d, MultisampleState, Origin3d, PrimitiveState, SamplerBindingType, SamplerDescriptor, ShaderStages,
    TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::{Shader, ShaderVariantCache, VariantKey};
use acacia_value::Value;

use crate::batch::UIDrawList;
use crate::layer::{UILayerId, UILayerPlan, UILayerStep, UIMaterialRef, UIShaderEffect, ui_layer_plan};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct AcaciaUIUniforms {
    pub element_rect: [f32; 4],
    pub clip_rect: [f32; 4],
    pub surface_rect: [f32; 4],
    pub surface_uv: [f32; 4],
    pub params: [f32; 4],
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ShaderCacheKey {
    descriptor_digest: [u8; 32],
    wgsl_key: VariantKey,
}

#[derive(Clone)]
struct CachedShader {
    module: ShaderModule,
    group1_layout: BindGroupLayout,
    pipeline_layout: PipelineLayout,
    passes: Vec<MaterialPass>,
    pipelines: HashMap<TextureFormat, Vec<RenderPipeline>>,
}

struct CachedMaterialTexture {
    source: Weak<acacia_image::Texture>,
    _texture: Texture,
    view: TextureView,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InstanceSignature {
    shader_key: ShaderCacheKey,
    uniform_bytes: Vec<u8>,
    textures: Vec<(u32, AssetId, usize)>,
    samplers: Vec<(u32, [u8; 5])>,
}

struct CachedInstanceGroup {
    signature: InstanceSignature,
    _buffer: Option<Buffer>,
    bind_group: BindGroup,
}

#[derive(Clone)]
struct PreparedMaterialPass {
    shader_key: ShaderCacheKey,
    group1_bg: BindGroup,
}

struct DeviceResources {
    device_id: GpuDeviceId,
    group0_layout: BindGroupLayout,
    coverage_sampler: Sampler,
    _default_white_texture: Texture,
    default_white_view: TextureView,
    group0_uniforms: StreamedBuffers,
}

#[derive(Default)]
struct UIMaterialGpuState {
    device: Option<DeviceResources>,
    samplers: HashMap<[u8; 5], Sampler>,
    textures: HashMap<(AssetId, TextureColorSpace), CachedMaterialTexture>,
    shaders: HashMap<ShaderCacheKey, CachedShader>,
    instances: HashMap<(UILayerId, usize), CachedInstanceGroup>,
    prepared: HashMap<(UILayerId, usize), PreparedMaterialPass>,
    reported_failures: HashMap<(UILayerId, usize), String>,
}

/// GPU cache for custom UI materials referenced via [`UIEffect::Shader`].
#[derive(Clone, Default)]
pub struct UIMaterialGpuCache {
    inner: Arc<Mutex<UIMaterialGpuState>>,
}

impl Resource for UIMaterialGpuCache {}

/// Prepares GPU shader modules, pipelines, uniform buffers, and `@group(1)` bindings for
/// active `UIEffectPass::Shader` stages.
pub fn prepare_ui_materials(
    cache: &UIMaterialGpuCache,
    gpu: &GpuDevice,
    assets: Option<&AssetServer>,
    shaders: Option<&ShaderVariantCache>,
    plans: &[UILayerPlan],
) {
    let mut state = cache.inner.lock().unwrap_or_else(PoisonError::into_inner);
    if let Err(error) = state.ensure_device(gpu) {
        tracing::warn!(%error, "failed to initialize UI material GPU state");
        return;
    }
    state.prepared.clear();
    let mut active = HashSet::new();
    for plan in plans {
        for (stage, pass) in plan.passes.iter().enumerate() {
            let crate::layer::UIEffectPass::Shader(spec) = pass else {
                continue;
            };
            let key = (plan.layer, stage);
            active.insert(key);
            let (Some(assets), Some(shaders)) = (assets, shaders) else {
                continue;
            };
            match state.prepare_pass(gpu, assets, shaders, key, spec) {
                Ok(()) => {
                    state.reported_failures.remove(&key);
                }
                Err(error) => {
                    if state.reported_failures.get(&key).map(String::as_str) != Some(error.as_str()) {
                        tracing::warn!(layer = ?plan.layer, stage, %error, "UI material pass skipped");
                        state.reported_failures.insert(key, error);
                    }
                }
            }
        }
    }
    state.instances.retain(|key, _| active.contains(key));
    state.reported_failures.retain(|key, _| active.contains(key));
}

/// Error returned when recording a UI shader material pass.
#[derive(Debug)]
pub enum UIMaterialPassError {
    CreatePipeline { label: String, source: GpuError },
    UploadUniform(GpuError),
    CreateBindGroup(GpuError),
}

impl std::fmt::Display for UIMaterialPassError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CreatePipeline { label, source } => write!(f, "create UI material pipeline '{label}': {source}"),
            Self::UploadUniform(source) => write!(f, "upload UI material uniform: {source}"),
            Self::CreateBindGroup(source) => write!(f, "create UI material group(0) bind group: {source}"),
        }
    }
}

impl std::error::Error for UIMaterialPassError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CreatePipeline { source, .. } | Self::UploadUniform(source) | Self::CreateBindGroup(source) => {
                Some(source)
            }
        }
    }
}

/// Records one [`UIEffectPass::Shader`] draw pass onto `ctx`.
#[allow(clippy::too_many_arguments)]
pub fn draw_ui_material_pass(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    cache: &UIMaterialGpuCache,
    draw_list: &UIDrawList,
    plans: &[UILayerPlan],
    plan: &UILayerPlan,
    stage: usize,
    target_format: TextureFormat,
    coverage_view: &TextureView,
    spec: &UIShaderEffect,
) -> Result<(), UIMaterialPassError> {
    if plan.content.0 == 0 || plan.content.1 == 0 {
        return Ok(());
    }
    let key = (plan.layer, stage);
    let (pipelines, group0_layout, coverage_sampler, group1_bg, uniform_buf_slot) = {
        let mut state = cache.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(prepared) = state.prepared.get(&key).cloned() else {
            return Ok(());
        };
        let Some(device) = state.device.as_ref() else {
            return Ok(());
        };
        if device.device_id != gpu.id() {
            return Ok(());
        }
        let group0_layout = device.group0_layout.clone();
        let coverage_sampler = device.coverage_sampler.clone();
        let uniform_slot = device.group0_uniforms.get(plan.uniform_base + stage + 1);
        let pipelines = state.ensure_pipelines(gpu, &group0_layout, &prepared.shader_key, target_format)?;
        (
            pipelines,
            group0_layout,
            coverage_sampler,
            prepared.group1_bg,
            uniform_slot,
        )
    };
    if pipelines.is_empty() {
        return Ok(());
    }
    let (clip_rect, has_clip) = match draw_list.clips.rect(plan.boundary_clip) {
        Some(rect) => (rect, 1.0),
        None => ([0.0; 4], 0.0),
    };
    let has_coverage = !draw_list.layers.batches(plan.layer).is_empty()
        || draw_list
            .layers
            .steps(plan.layer)
            .iter()
            .any(|step| matches!(step, UILayerStep::Composite(child) if ui_layer_plan(plans, *child).is_some()));
    let uniforms = AcaciaUIUniforms {
        element_rect: spec.element_rect,
        clip_rect,
        surface_rect: plan.bounds,
        surface_uv: [
            0.0,
            0.0,
            plan.content.0 as f32 / plan.surface.0.max(1) as f32,
            plan.content.1 as f32 / plan.surface.1.max(1) as f32,
        ],
        params: [
            spec.opacity.max(0.0),
            if has_coverage { 1.0 } else { 0.0 },
            if !target_format.is_srgb() { 1.0 } else { 0.0 },
            has_clip,
        ],
    };
    let bytes = bytemuck::bytes_of(&uniforms);
    let uniform_buffer = uniform_buf_slot
        .write(gpu, bytes, |buffer, slice| ctx.write_buffer(buffer, 0, slice))
        .map_err(UIMaterialPassError::UploadUniform)?;
    let group0_bg = gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("ui_material_group0_bg"),
            layout: &group0_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &uniform_buffer,
                        offset: 0,
                        size: (bytes.len() as u64 > 0).then_some(bytes.len() as u64),
                    }),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(coverage_view),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&coverage_sampler),
                },
            ],
        })
        .map_err(UIMaterialPassError::CreateBindGroup)?;
    let pass = ctx.pass();
    pass.set_viewport(0.0, 0.0, plan.content.0 as f32, plan.content.1 as f32, 0.0, 1.0);
    pass.set_scissor_rect(0, 0, plan.content.0, plan.content.1);
    for pipeline in &pipelines {
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group0_bg, &[]);
        pass.set_bind_group(1, &group1_bg, &[]);
        pass.draw(0..6, 0..1);
    }
    Ok(())
}

impl UIMaterialGpuState {
    fn ensure_device(&mut self, gpu: &GpuDevice) -> Result<(), GpuError> {
        if self.device.as_ref().is_some_and(|d| d.device_id == gpu.id()) {
            return Ok(());
        }
        self.samplers.clear();
        self.textures.clear();
        self.shaders.clear();
        self.instances.clear();
        self.prepared.clear();
        self.reported_failures.clear();
        let group0_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX.union(ShaderStages::FRAGMENT),
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: Some(std::mem::size_of::<AcaciaUIUniforms>() as u64),
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ])
            .with_label("ui_material_group0_bgl"),
        )?;
        let coverage_sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("ui_material_coverage_sampler".into()),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        let default_white_texture = gpu.create_texture(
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
            .with_label("ui_material_default_white"),
        )?;
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: &default_white_texture,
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
        )?;
        let default_white_view = default_white_texture.create_view(&TextureViewDescriptor::default());
        self.device = Some(DeviceResources {
            device_id: gpu.id(),
            group0_layout,
            coverage_sampler,
            _default_white_texture: default_white_texture,
            default_white_view,
            group0_uniforms: StreamedBuffers::new("ui_material_group0_uniforms", BufferUsages::UNIFORM),
        });
        Ok(())
    }

    fn prepare_pass(
        &mut self,
        gpu: &GpuDevice,
        assets: &AssetServer,
        shaders: &ShaderVariantCache,
        key: (UILayerId, usize),
        spec: &UIShaderEffect,
    ) -> Result<(), String> {
        let loaded = match &spec.material {
            UIMaterialRef::Key(raw) => super::load_by_key(assets, raw),
            UIMaterialRef::Asset(id) => super::load_by_id(assets, *id),
        }
        .ok_or_else(|| "UI material asset is not loaded yet".to_string())?;
        if let Some(instance) = &loaded.instance
            && instance.shader_descriptor_digest != loaded.shader.descriptor_digest
        {
            return Err("material instance was baked against a different shader descriptor".to_string());
        }
        let shader_key = self.ensure_shader(gpu, assets, shaders, &loaded.shader)?;
        let uniform_bytes = pack_material_uniforms(&loaded.shader, loaded.instance.as_deref(), &spec.properties)?;
        let resolved_textures = self.resolve_textures(gpu, assets, &loaded, &spec.properties)?;
        let mut resolved_samplers = Vec::with_capacity(loaded.shader.samplers.len());
        for sampler in &loaded.shader.samplers {
            let skey = sampler_key(sampler.state);
            self.ensure_sampler(gpu, skey, sampler.state)?;
            resolved_samplers.push((sampler.binding, skey));
        }

        let texture_sig: Vec<(u32, AssetId, usize)> = resolved_textures
            .iter()
            .map(|&(binding, asset_id, color_space)| {
                let ptr = self
                    .textures
                    .get(&(asset_id, color_space))
                    .and_then(|entry| entry.source.upgrade())
                    .map_or(0, |arc| Arc::as_ptr(&arc) as usize);
                (binding, asset_id, ptr)
            })
            .collect();
        let signature = InstanceSignature {
            shader_key: shader_key.clone(),
            uniform_bytes,
            textures: texture_sig,
            samplers: resolved_samplers,
        };
        if let Some(existing) = self.instances.get(&key)
            && existing.signature == signature
        {
            self.prepared.insert(
                key,
                PreparedMaterialPass {
                    shader_key,
                    group1_bg: existing.bind_group.clone(),
                },
            );
            return Ok(());
        }

        let uniform_buffer = if signature.uniform_bytes.is_empty() {
            None
        } else {
            let buffer = gpu
                .create_buffer(&BufferDescriptor::labeled(
                    "ui_material_group1_uniforms",
                    signature.uniform_bytes.len() as u64,
                    BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                ))
                .map_err(|error| format!("create UI material uniform buffer: {error}"))?;
            gpu.write_buffer(&buffer, 0, &signature.uniform_bytes)
                .map_err(|error| format!("write UI material uniform buffer: {error}"))?;
            Some(buffer)
        };

        let group1_layout = self.shaders.get(&shader_key).expect("ensured").group1_layout.clone();
        let default_view = &self.device.as_ref().expect("ensured").default_white_view;
        let bind_group = {
            let mut entries = Vec::with_capacity(1 + resolved_textures.len() + signature.samplers.len());
            if let Some(buffer) = &uniform_buffer {
                entries.push(BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer,
                        offset: 0,
                        size: (signature.uniform_bytes.len() as u64 > 0)
                            .then_some(signature.uniform_bytes.len() as u64),
                    }),
                });
            }
            for &(binding, asset_id, color_space) in &resolved_textures {
                let view = self
                    .textures
                    .get(&(asset_id, color_space))
                    .map_or(default_view, |entry| &entry.view);
                entries.push(BindGroupEntry {
                    binding,
                    resource: BindingResource::TextureView(view),
                });
            }
            for &(binding, skey) in &signature.samplers {
                let sampler = &self.samplers[&skey];
                entries.push(BindGroupEntry {
                    binding,
                    resource: BindingResource::Sampler(sampler),
                });
            }
            entries.sort_by_key(|entry| entry.binding);
            gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("ui_material_group1_bg"),
                layout: &group1_layout,
                entries: &entries,
            })
            .map_err(|error| format!("create UI material group(1) bind group: {error}"))?
        };
        self.instances.insert(
            key,
            CachedInstanceGroup {
                signature,
                _buffer: uniform_buffer,
                bind_group: bind_group.clone(),
            },
        );
        self.prepared.insert(
            key,
            PreparedMaterialPass {
                shader_key,
                group1_bg: bind_group,
            },
        );
        Ok(())
    }

    fn ensure_shader(
        &mut self,
        gpu: &GpuDevice,
        assets: &AssetServer,
        shaders: &ShaderVariantCache,
        shader: &MaterialShader,
    ) -> Result<ShaderCacheKey, String> {
        let ui_passes: Vec<MaterialPass> = shader
            .passes
            .iter()
            .filter(|pass| pass.phase == MaterialPassPhase::UI)
            .cloned()
            .collect();
        if ui_passes.is_empty() {
            return Err("material shader has no MaterialPassPhase::UI pass".to_string());
        }
        let shader_asset = assets
            .load::<Shader>(shader.shader.id())
            .get()
            .ok_or_else(|| "material WGSL shader asset is not loaded yet".to_string())?;
        let key = ShaderCacheKey {
            descriptor_digest: shader.descriptor_digest,
            wgsl_key: shader_asset.key().clone(),
        };
        if self.shaders.contains_key(&key) {
            return Ok(key);
        }
        let package = shaders
            .library()
            .package(&key.wgsl_key)
            .map_err(|error| format!("missing UI material shader variant '{}': {error}", key.wgsl_key.shader))?;
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some(&key.wgsl_key.shader),
                package,
            })
            .map_err(|error| format!("create UI material shader module: {error}"))?;
        let group1_layout = create_group1_layout(gpu, shader)?;
        let group0_layout = &self.device.as_ref().expect("ensured").group0_layout;
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("ui_material_pipeline_layout"),
                bind_group_layouts: &[Some(group0_layout), Some(&group1_layout)],
                immediate_size: 0,
            })
            .map_err(|error| format!("create UI material pipeline layout: {error}"))?;
        self.shaders.insert(
            key.clone(),
            CachedShader {
                module,
                group1_layout,
                pipeline_layout,
                passes: ui_passes,
                pipelines: HashMap::new(),
            },
        );
        Ok(key)
    }

    fn ensure_sampler(&mut self, gpu: &GpuDevice, key: [u8; 5], state: TextureSampler) -> Result<(), String> {
        if self.samplers.contains_key(&key) {
            return Ok(());
        }
        let sampler = gpu
            .create_sampler(&state.descriptor())
            .map_err(|error| format!("create UI material sampler: {error}"))?;
        self.samplers.insert(key, sampler);
        Ok(())
    }

    fn resolve_textures(
        &mut self,
        gpu: &GpuDevice,
        assets: &AssetServer,
        loaded: &super::LoadedUIMaterial,
        overrides: &[(String, Value)],
    ) -> Result<Vec<(u32, AssetId, TextureColorSpace)>, String> {
        let mut out = Vec::new();
        for prop in &loaded.shader.properties {
            let Some(tex_binding) = prop.texture else {
                continue;
            };
            let asset_id = overrides
                .iter()
                .find(|(name, _)| *name == prop.name)
                .and_then(|(_, val)| match val {
                    Value::Asset(id) => Some(*id),
                    Value::String(key) => super::resolve_texture_key(assets, key),
                    _ => None,
                })
                .or_else(|| {
                    loaded.instance.as_ref().and_then(|inst| {
                        inst.textures
                            .iter()
                            .find(|t| t.binding == tex_binding.binding)
                            .map(|t| t.texture.id())
                    })
                })
                .or(match prop.default {
                    Value::Asset(id) => Some(id),
                    _ => None,
                })
                .unwrap_or(AssetId::NIL);
            if asset_id != AssetId::NIL
                && let Some(tex) = assets.load::<acacia_image::Texture>(asset_id).get()
                && tex.is_data_complete()
            {
                let key = (asset_id, tex_binding.color_space);
                let up_to_date = self
                    .textures
                    .get(&key)
                    .and_then(|entry| entry.source.upgrade())
                    .is_some_and(|prev| Arc::ptr_eq(&prev, &tex));
                if !up_to_date && let Some(cached) = upload_material_texture(gpu, &tex, tex_binding.color_space)? {
                    self.textures.insert(key, cached);
                }
            }
            out.push((tex_binding.binding, asset_id, tex_binding.color_space));
        }
        Ok(out)
    }

    fn ensure_pipelines(
        &mut self,
        gpu: &GpuDevice,
        _group0_layout: &BindGroupLayout,
        key: &ShaderCacheKey,
        format: TextureFormat,
    ) -> Result<Vec<RenderPipeline>, UIMaterialPassError> {
        let Some(shader) = self.shaders.get_mut(key) else {
            return Ok(Vec::new());
        };
        if let Some(existing) = shader.pipelines.get(&format) {
            return Ok(existing.clone());
        }
        let mut created = Vec::with_capacity(shader.passes.len());
        for pass in &shader.passes {
            let label = format!("ui_material_{}_{format:?}", pass.name);
            let color_targets = [Some(ColorTargetState {
                format,
                blend: blend_state(pass.blend),
                write_mask: ColorWrites::ALL,
            })];
            let pipeline = gpu
                .create_render_pipeline(&RenderPipelineDescriptor {
                    label: Some(&label),
                    layout: Some(&shader.pipeline_layout),
                    vertex: VertexState {
                        module: &shader.module,
                        entry_point: Some(&pass.vertex_entry),
                        compilation_options: PipelineCompilationOptions::default(),
                        buffers: &[],
                    },
                    primitive: PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: MultisampleState::default(),
                    fragment: pass.fragment_entry.as_deref().map(|entry| FragmentState {
                        module: &shader.module,
                        entry_point: Some(entry),
                        compilation_options: PipelineCompilationOptions::default(),
                        targets: &color_targets,
                    }),
                    multiview_mask: None,
                    cache: None,
                })
                .map_err(|source| UIMaterialPassError::CreatePipeline { label, source })?;
            created.push(pipeline);
        }
        shader.pipelines.insert(format, created.clone());
        Ok(created)
    }
}

fn create_group1_layout(gpu: &GpuDevice, shader: &MaterialShader) -> Result<BindGroupLayout, String> {
    let mut entries = Vec::with_capacity(shader.properties.len() + shader.samplers.len() + 1);
    if shader.uniform_size > 0 {
        entries.push(BindGroupLayoutEntry {
            binding: 0,
            visibility: shader.uniform_visibility,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: (u64::from(shader.uniform_size) > 0).then_some(u64::from(shader.uniform_size)),
            },
            count: None,
        });
    }
    for prop in &shader.properties {
        if let Some(texture) = prop.texture {
            entries.push(BindGroupLayoutEntry {
                binding: texture.binding,
                visibility: texture.visibility,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            });
        }
    }
    for sampler in &shader.samplers {
        entries.push(BindGroupLayoutEntry {
            binding: sampler.binding,
            visibility: sampler.visibility,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
            count: None,
        });
    }
    entries.sort_by_key(|entry| entry.binding);
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries).with_label("ui_material_group1_bgl"))
        .map_err(|error| format!("create UI material group(1) layout: {error}"))
}

fn pack_material_uniforms(
    shader: &MaterialShader,
    instance: Option<&acacia_render::material::MaterialInstance>,
    overrides: &[(String, Value)],
) -> Result<Vec<u8>, String> {
    let size = shader.uniform_size as usize;
    if size == 0 {
        return Ok(Vec::new());
    }
    let word_len = size.div_ceil(4);
    let mut words = vec![0u32; word_len];
    if let Some(instance) = instance
        && instance.uniform_words.len() == word_len
    {
        words.copy_from_slice(&instance.uniform_words);
    } else {
        for prop in &shader.properties {
            write_uniform_word_property(&mut words, prop, &prop.default)?;
        }
    }
    for (name, value) in overrides {
        if let Some(prop) = shader.properties.iter().find(|p| p.name == *name)
            && prop.kind != MaterialPropertyKind::Texture
        {
            write_uniform_word_property(&mut words, prop, value)?;
        }
    }
    let mut bytes = bytemuck::cast_slice(&words).to_vec();
    bytes.truncate(size);
    Ok(bytes)
}

fn write_uniform_word_property(
    words: &mut [u32],
    prop: &acacia_render::material::MaterialProperty,
    value: &Value,
) -> Result<(), String> {
    if prop.kind == MaterialPropertyKind::Texture {
        return Ok(());
    }
    if !prop.offset.is_multiple_of(4) {
        return Ok(());
    }
    let word_offset = (prop.offset / 4) as usize;
    let Ok((packed, count)) = prop.kind.pack_uniform_words(value) else {
        return Ok(());
    };
    if word_offset + count <= words.len() {
        words[word_offset..word_offset + count].copy_from_slice(&packed[..count]);
    }
    Ok(())
}

fn upload_material_texture(
    gpu: &GpuDevice,
    image: &Arc<acacia_image::Texture>,
    color_space: TextureColorSpace,
) -> Result<Option<CachedMaterialTexture>, String> {
    let Some((texture, view)) =
        acacia_render::texture_upload::upload_owned_image_texture(gpu, "ui_material_texture", image, color_space)
            .map_err(|error| format!("upload UI material texture: {error}"))?
    else {
        return Ok(None);
    };
    Ok(Some(CachedMaterialTexture {
        source: Arc::downgrade(image),
        _texture: texture,
        view,
    }))
}

fn blend_state(value: MaterialBlendMode) -> Option<BlendState> {
    match value {
        MaterialBlendMode::Opaque => None,
        MaterialBlendMode::Alpha => Some(BlendState::ALPHA_BLENDING),
        MaterialBlendMode::Premultiplied => Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        MaterialBlendMode::Additive => Some(BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::SrcAlpha,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
        }),
    }
}

fn sampler_key(state: TextureSampler) -> [u8; 5] {
    let wrap = |w: TextureWrapMode| match w {
        TextureWrapMode::Repeat => 0,
        TextureWrapMode::Clamp => 1,
        TextureWrapMode::Mirror => 2,
    };
    let filter = |f: FilterMode| match f {
        FilterMode::Nearest => 0,
        FilterMode::Linear => 1,
    };
    [
        wrap(state.wrap_u),
        wrap(state.wrap_v),
        filter(state.mag),
        filter(state.min),
        filter(state.mip),
    ]
}
