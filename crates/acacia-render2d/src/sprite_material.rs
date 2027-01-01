//! GPU shader, pipeline, uniform, texture, and `@group(2)` bind-group cache
//! for custom 2D sprite materials (`MaterialPassTag::SPRITE`).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use acacia_core::{AssetId, FilterMode, Resource, TextureColorSpace, TextureWrapMode};
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferBinding,
    FragmentState, PipelineCompilationOptions, PipelineLayout, PipelineLayoutDescriptor, RenderPipeline,
    RenderPipelineDescriptor, Sampler, ShaderModule, ShaderModuleDescriptor, Texture, TextureView, VertexState,
};
use acacia_gpu::{GpuDevice, GpuDeviceId, GpuError};
use acacia_loader::{AssetServer, Handle};
use acacia_render::material::{
    MaterialBlendMode, MaterialInstance, MaterialPass, MaterialPassTag, MaterialShader, TextureSampler,
};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent, BlendFactor, BlendOperation,
    BlendState, BufferBindingType, BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites, DepthBiasState,
    DepthStencilState, MultisampleState, PrimitiveState, PrimitiveTopology, SamplerBindingType, StencilState,
    TextureFormat, TextureSampleType, TextureViewDimension,
};
use acacia_shader::{LitSpriteCoverage, Shader, ShaderVariantCache, VariantKey};

use crate::instance;
use crate::pipeline::{SPRITE_NORMAL_FORMAT, SpriteQuadVertex, sprite_stencil_depth_state};
use crate::render_resources::SpriteRenderResources;
use crate::sprite_mask::SpriteMaskInteraction;

const MAX_CACHED_SHADERS: usize = 64;

/// Depth or stencil attachment contract for a custom sprite material pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SpriteMaterialDepthStencil {
    None,
    DepthTest(TextureFormat),
    Stencil {
        format: TextureFormat,
        mask_interaction: SpriteMaskInteraction,
    },
}

/// Target key for caching compiled custom sprite material pipelines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SpriteMaterialPipelineKey {
    pub color_format: TextureFormat,
    pub depth_stencil: SpriteMaterialDepthStencil,
    pub sample_count: u32,
    pub lit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ShaderCacheKey {
    descriptor_digest: [u8; 32],
    wgsl_key: VariantKey,
}

struct CachedShader {
    module: ShaderModule,
    /// The entry points of the module that draw into the lit targets.
    lit_entries: HashSet<String>,
    group2_layout: BindGroupLayout,
    pipeline_layout: PipelineLayout,
    passes: Vec<MaterialPass>,
    pipelines: HashMap<SpriteMaterialPipelineKey, Vec<RenderPipeline>>,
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
struct PreparedSpriteMaterial {
    shader_key: ShaderCacheKey,
    group2_bg: BindGroup,
}

struct DeviceResources {
    device_id: GpuDeviceId,
    view_bgl: BindGroupLayout,
    atlas_bgl: BindGroupLayout,
    _default_white_texture: Texture,
    default_white_view: TextureView,
}

#[derive(Default)]
struct SpriteMaterialGpuState {
    device: Option<DeviceResources>,
    samplers: HashMap<[u8; 5], Sampler>,
    textures: HashMap<(AssetId, TextureColorSpace), CachedMaterialTexture>,
    shaders: HashMap<ShaderCacheKey, CachedShader>,
    instances: HashMap<AssetId, CachedInstanceGroup>,
    prepared: HashMap<AssetId, PreparedSpriteMaterial>,
    reported_failures: HashMap<AssetId, String>,
    reported_pipeline_failures: HashSet<(ShaderCacheKey, SpriteMaterialPipelineKey)>,
}

/// GPU cache for custom 2D sprite materials referenced by [`crate::SpriteRenderer::material`].
#[derive(Clone, Default)]
pub(crate) struct SpriteMaterialGpuCache {
    inner: Arc<Mutex<SpriteMaterialGpuState>>,
}

impl Resource for SpriteMaterialGpuCache {}

impl SpriteMaterialGpuCache {
    pub(crate) fn is_empty(&self) -> bool {
        let state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        state.prepared.is_empty() && state.instances.is_empty() && state.textures.is_empty()
    }

    pub(crate) fn prepare(
        &self,
        gpu: &GpuDevice,
        resources: &SpriteRenderResources,
        assets: Option<&AssetServer>,
        shaders: Option<&ShaderVariantCache>,
        active_materials: &HashMap<AssetId, Handle<MaterialInstance>>,
    ) {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if active_materials.is_empty() {
            state.prepared.clear();
            state.instances.clear();
            state.reported_failures.clear();
            state.textures.retain(|_, entry| entry.source.strong_count() > 0);
            if state.shaders.len() > MAX_CACHED_SHADERS {
                state.shaders.clear();
                state.reported_pipeline_failures.clear();
            }
            return;
        }
        if let Err(error) = state.ensure_device(gpu, resources) {
            tracing::warn!(%error, "failed to initialize sprite material GPU state");
            return;
        }
        state.prepared.clear();
        let (Some(assets), Some(shaders)) = (assets, shaders) else {
            return;
        };
        for (&material_id, handle) in active_materials {
            match state.prepare_instance(gpu, assets, shaders, material_id, handle) {
                Ok(()) => {
                    state.reported_failures.remove(&material_id);
                }
                Err(error) => {
                    if state.reported_failures.get(&material_id).map(String::as_str) != Some(error.as_str()) {
                        tracing::warn!(%material_id, %error, "custom sprite material skipped");
                        state.reported_failures.insert(material_id, error);
                    }
                }
            }
        }
        state.instances.retain(|id, _| active_materials.contains_key(id));
        state
            .reported_failures
            .retain(|id, _| active_materials.contains_key(id));
        state.textures.retain(|_, entry| entry.source.strong_count() > 0);
        if state.shaders.len() > MAX_CACHED_SHADERS {
            let active_shaders: HashSet<ShaderCacheKey> = state
                .instances
                .values()
                .map(|cached| cached.signature.shader_key.clone())
                .collect();
            state.shaders.retain(|key, _| active_shaders.contains(key));
            state
                .reported_pipeline_failures
                .retain(|(shader_key, _)| active_shaders.contains(shader_key));
        }
    }

    pub(crate) fn resolve_draw(
        &self,
        gpu: &GpuDevice,
        material_id: AssetId,
        key: SpriteMaterialPipelineKey,
    ) -> Option<(Vec<RenderPipeline>, BindGroup)> {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let prepared = state.prepared.get(&material_id)?.clone();
        if state.device.as_ref().is_none_or(|dev| dev.device_id != gpu.id()) {
            return None;
        }
        match state.ensure_pipelines(gpu, &prepared.shader_key, key) {
            Ok(pipelines) if !pipelines.is_empty() => Some((pipelines, prepared.group2_bg)),
            Ok(_) => None,
            Err(error) => {
                if state
                    .reported_pipeline_failures
                    .insert((prepared.shader_key.clone(), key))
                {
                    tracing::warn!(%material_id, ?key, %error, "failed to create custom sprite material pipeline");
                }
                None
            }
        }
    }
}

impl SpriteMaterialGpuState {
    fn ensure_device(&mut self, gpu: &GpuDevice, resources: &SpriteRenderResources) -> Result<(), GpuError> {
        if self.device.as_ref().is_some_and(|dev| {
            dev.device_id == gpu.id() && dev.view_bgl == resources.view_bgl && dev.atlas_bgl == resources.atlas_bgl
        }) {
            return Ok(());
        }
        self.samplers.clear();
        self.textures.clear();
        self.shaders.clear();
        self.instances.clear();
        self.prepared.clear();
        self.reported_failures.clear();
        self.reported_pipeline_failures.clear();
        let (default_white_texture, default_white_view) = acacia_render::texture_upload::create_rgba8_texture(
            gpu,
            "sprite_material_default_white",
            1,
            1,
            TextureColorSpace::Linear,
        )?;
        acacia_render::texture_upload::write_rgba8_texture(gpu, &default_white_texture, 1, 1, &[255, 255, 255, 255])?;
        self.device = Some(DeviceResources {
            device_id: gpu.id(),
            view_bgl: resources.view_bgl.clone(),
            atlas_bgl: resources.atlas_bgl.clone(),
            _default_white_texture: default_white_texture,
            default_white_view,
        });
        Ok(())
    }

    fn prepare_instance(
        &mut self,
        gpu: &GpuDevice,
        assets: &AssetServer,
        shaders: &ShaderVariantCache,
        material_id: AssetId,
        handle: &Handle<MaterialInstance>,
    ) -> Result<(), String> {
        let instance = handle
            .get()
            .or_else(|| assets.load::<MaterialInstance>(material_id).get())
            .ok_or_else(|| "sprite material instance asset is not loaded yet".to_string())?;
        let shader_id = acacia_render::engine::material_instance_shader(&instance).id();
        let shader = assets
            .load::<MaterialShader>(shader_id)
            .get()
            .ok_or_else(|| "sprite material shader asset is not loaded yet".to_string())?;
        if acacia_render::engine::material_instance_shader_descriptor_digest(&instance) != shader.descriptor_digest {
            return Err("material instance was baked against a different shader descriptor".to_string());
        }

        let shader_key = self.ensure_shader(gpu, assets, shaders, &shader)?;
        let uniform_bytes = acacia_render::engine::pack_material_instance_uniforms(&shader, &instance);
        let resolved_textures = self.resolve_textures(gpu, assets, &shader, &instance)?;
        let mut resolved_samplers = Vec::with_capacity(shader.samplers.len());
        for sampler in &shader.samplers {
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
        if let Some(existing) = self.instances.get(&material_id)
            && existing.signature == signature
        {
            self.prepared.insert(
                material_id,
                PreparedSpriteMaterial {
                    shader_key,
                    group2_bg: existing.bind_group.clone(),
                },
            );
            return Ok(());
        }

        let uniform_buffer = if signature.uniform_bytes.is_empty() {
            None
        } else {
            let buffer = gpu
                .create_buffer(&BufferDescriptor::labeled(
                    "sprite_material_group2_uniforms",
                    signature.uniform_bytes.len() as u64,
                    BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                ))
                .map_err(|error| format!("create sprite material uniform buffer: {error}"))?;
            gpu.write_buffer(&buffer, 0, &signature.uniform_bytes)
                .map_err(|error| format!("write sprite material uniform buffer: {error}"))?;
            Some(buffer)
        };

        let group2_layout = self.shaders.get(&shader_key).expect("ensured").group2_layout.clone();
        let default_view = &self.device.as_ref().expect("ensured").default_white_view;
        let bind_group = {
            let mut entries = Vec::with_capacity(1 + resolved_textures.len() + signature.samplers.len());
            if let Some(buffer) = &uniform_buffer {
                entries.push(BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer,
                        offset: 0,
                        size: Some(signature.uniform_bytes.len() as u64),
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
                label: Some("sprite_material_group2_bg"),
                layout: &group2_layout,
                entries: &entries,
                lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            })
            .map_err(|error| format!("create sprite material group(2) bind group: {error}"))?
        };
        self.instances.insert(
            material_id,
            CachedInstanceGroup {
                signature,
                _buffer: uniform_buffer,
                bind_group: bind_group.clone(),
            },
        );
        self.prepared.insert(
            material_id,
            PreparedSpriteMaterial {
                shader_key,
                group2_bg: bind_group,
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
        let sprite_passes: Vec<MaterialPass> = shader
            .render
            .explicit_passes()
            .unwrap_or(&[])
            .iter()
            .filter(|pass| pass.tag == MaterialPassTag::SPRITE)
            .cloned()
            .collect();
        if sprite_passes.is_empty() {
            return Err("material shader has no pass tagged 'sprite'".to_string());
        }
        let shader_asset = assets
            .load::<Shader>(shader.shader.id())
            .get()
            .ok_or_else(|| "material WGSL shader asset is not loaded yet".to_string())?;
        let key = ShaderCacheKey {
            descriptor_digest: shader.descriptor_digest,
            wgsl_key: acacia_shader::engine::shader_key(&shader_asset).clone(),
        };
        if self.shaders.contains_key(&key) {
            return Ok(key);
        }
        let package = shaders.library().package(&key.wgsl_key).map_err(|error| {
            format!(
                "missing sprite material shader variant '{}': {error}",
                key.wgsl_key.shader
            )
        })?;
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some(&key.wgsl_key.shader),
                package,
            })
            .map_err(|error| format!("create sprite material shader module: {error}"))?;
        let lit_entries = sprite_passes
            .iter()
            .filter_map(lit_fragment_entry)
            .filter(|lit| package.entries().iter().any(|entry| entry.name == *lit))
            .collect();
        let group2_layout = create_group2_layout(gpu, shader)?;
        let device = self.device.as_ref().expect("ensured");
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("sprite_material_pipeline_layout"),
                bind_group_layouts: &[Some(&device.view_bgl), Some(&device.atlas_bgl), Some(&group2_layout)],
                immediate_size: 0,
            })
            .map_err(|error| format!("create sprite material pipeline layout: {error}"))?;
        self.shaders.insert(
            key.clone(),
            CachedShader {
                module,
                lit_entries,
                group2_layout,
                pipeline_layout,
                passes: sprite_passes,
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
            .create_sampler(&acacia_render::engine::texture_sampler_descriptor(&state))
            .map_err(|error| format!("create sprite material sampler: {error}"))?;
        self.samplers.insert(key, sampler);
        Ok(())
    }

    fn resolve_textures(
        &mut self,
        gpu: &GpuDevice,
        assets: &AssetServer,
        shader: &MaterialShader,
        instance: &MaterialInstance,
    ) -> Result<Vec<(u32, AssetId, TextureColorSpace)>, String> {
        let instance_textures = acacia_render::engine::material_instance_textures(instance);
        let mut out = Vec::new();
        for prop in &shader.properties {
            let Some(tex_binding) = prop.texture else {
                continue;
            };
            let asset_id = instance_textures
                .iter()
                .find(|tex| tex.binding == tex_binding.binding)
                .map(|tex| tex.texture.id())
                .or_else(|| acacia_render::engine::material_property_default_asset(prop))
                .unwrap_or(AssetId::NIL);
            if asset_id != AssetId::NIL
                && let Some(tex) = assets.load::<acacia_image::Texture>(asset_id).get()
                && acacia_image::engine::texture_is_data_complete(&tex)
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
        shader_key: &ShaderCacheKey,
        key: SpriteMaterialPipelineKey,
    ) -> Result<Vec<RenderPipeline>, GpuError> {
        let Some(shader) = self.shaders.get_mut(shader_key) else {
            return Ok(Vec::new());
        };
        if let Some(existing) = shader.pipelines.get(&key) {
            return Ok(existing.clone());
        }
        let vertex_layouts = [
            acacia_render::unit_quad_vertex_buffer_layout(std::mem::size_of::<SpriteQuadVertex>() as u64),
            instance::vertex_buffer_layout(),
        ];
        let mut created = Vec::with_capacity(shader.passes.len());
        for pass in &shader.passes {
            let label = format!("sprite_material_{}_{:?}", pass.name, key.color_format);
            let color_target = ColorTargetState {
                format: key.color_format,
                blend: blend_state(pass.blend),
                write_mask: ColorWrites::ALL,
            };
            // A shader with varyings of its own does not carry the sort
            // layer to its fragments, so it has no lit entry point and
            // keeps the normal and the layer beneath it.
            let lit_entry = lit_fragment_entry(pass).filter(|entry| key.lit && shader.lit_entries.contains(entry));
            let lit_targets = [
                Some(color_target),
                Some(ColorTargetState {
                    format: SPRITE_NORMAL_FORMAT,
                    blend: None,
                    write_mask: if lit_entry.is_some() {
                        ColorWrites::ALL
                    } else {
                        ColorWrites::empty()
                    },
                }),
            ];
            let unlit_targets = [Some(color_target)];
            let targets: &[Option<ColorTargetState>] = if key.lit { &lit_targets } else { &unlit_targets };
            let depth_stencil = match key.depth_stencil {
                SpriteMaterialDepthStencil::None => None,
                SpriteMaterialDepthStencil::DepthTest(format) => Some(DepthStencilState {
                    format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(pass.depth_compare),
                    stencil: StencilState::default(),
                    bias: DepthBiasState::default(),
                }),
                SpriteMaterialDepthStencil::Stencil {
                    format,
                    mask_interaction,
                } => sprite_stencil_depth_state(Some(format), mask_interaction),
            };
            match gpu.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(&label),
                layout: Some(&shader.pipeline_layout),
                vertex: VertexState {
                    module: &shader.module,
                    entry_point: Some(&pass.vertex_entry),
                    compilation_options: PipelineCompilationOptions::default(),
                    buffers: &vertex_layouts,
                },
                primitive: PrimitiveState {
                    topology: PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    front_face: pass.front_face,
                    ..PrimitiveState::default()
                },
                depth_stencil,
                multisample: MultisampleState {
                    count: key.sample_count,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: lit_entry
                    .as_deref()
                    .or(pass.fragment_entry.as_deref())
                    .map(|entry| FragmentState {
                        module: &shader.module,
                        entry_point: Some(entry),
                        compilation_options: PipelineCompilationOptions::default(),
                        targets,
                    }),
                multiview_mask: None,
                cache: None,
            }) {
                Ok(pipeline) => created.push(pipeline),
                Err(GpuError::PipelineNotReady) => return Ok(Vec::new()),
                Err(error) => return Err(error),
            }
        }
        shader.pipelines.insert(key, created.clone());
        Ok(created)
    }
}

/// The entry point that draws `pass` into the lit targets, for a shader that
/// has it.
fn lit_fragment_entry(pass: &MaterialPass) -> Option<String> {
    let coverage = match pass.blend {
        MaterialBlendMode::Opaque => LitSpriteCoverage::Every,
        MaterialBlendMode::Alpha | MaterialBlendMode::Additive => LitSpriteCoverage::Alpha,
        MaterialBlendMode::Premultiplied => LitSpriteCoverage::Premultiplied,
    };
    Some(coverage.entry_point(pass.fragment_entry.as_deref()?))
}

fn create_group2_layout(gpu: &GpuDevice, shader: &MaterialShader) -> Result<BindGroupLayout, String> {
    let mut entries = Vec::with_capacity(shader.properties.len() + shader.samplers.len() + 1);
    if shader.uniform_size > 0 {
        entries.push(BindGroupLayoutEntry {
            binding: 0,
            visibility: shader.uniform_visibility,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: Some(u64::from(shader.uniform_size)),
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
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries).with_label("sprite_material_group2_bgl"))
        .map_err(|error| format!("create sprite material group(2) layout: {error}"))
}

fn upload_material_texture(
    gpu: &GpuDevice,
    image: &Arc<acacia_image::Texture>,
    color_space: TextureColorSpace,
) -> Result<Option<CachedMaterialTexture>, String> {
    let Some((texture, view)) =
        acacia_render::texture_upload::upload_owned_image_texture(gpu, "sprite_material_texture", image, color_space)
            .map_err(|error| format!("upload sprite material texture: {error}"))?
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
