use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, Resource};
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, CachedBindGroupEntry, GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuDevice,
    GpuRenderPipelineId, GpuShaderModuleId, PipelineCache, SamplerCache, ShaderModuleStore, TextureStore,
};
use acacia_render::RenderTargetSettings;
use acacia_render3d::MaterialId;
use acacia_shader::ShaderVariantCache;

use crate::draw::{DefaultMaterialBindGroups, MaterialBindGroupStore};
use crate::retarget::PipelineTarget;
use acacia_render::material::MaterialPassTag;

use crate::LitPipelineRes;

use super::pipeline::{create_material_layout, create_surface_pipeline, surface_passes};
use super::{AuthoredMaterialAsset, AuthoredMaterialStore};

mod surface;
pub use surface::AuthoredSurfaceDraw;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthoredMaterialPipelines {
    pub opaque: Arc<[GpuRenderPipelineId]>,
    pub transparent: Arc<[GpuRenderPipelineId]>,
}

impl AuthoredMaterialPipelines {
    fn all_valid(&self, pipelines: &PipelineCache) -> bool {
        self.opaque
            .iter()
            .chain(self.transparent.iter())
            .all(|pipeline| pipelines.get_render(*pipeline).is_ok())
    }
}

#[derive(Clone, Debug)]
pub struct AuthoredMaterialGpu {
    pub bind_group: GpuBindGroupId,
    /// The explicit passes' pipelines; empty for a surface material.
    pub pipelines: AuthoredMaterialPipelines,
    /// How a surface material enters the engine's passes this frame; `None`
    /// for explicit passes, and for a surface whose program is not ready.
    pub surface: Option<AuthoredSurfaceDraw>,
}

#[derive(Clone)]
struct ShaderGpuEntry {
    descriptor_digest: [u8; 32],
    /// The targets the pipelines are built for.
    target: PipelineTarget,
    layout: GpuBindGroupLayoutId,
    /// The explicit passes' module. Surface programs belong to the engine's
    /// pass resources, so a surface shader has none.
    module: Option<GpuShaderModuleId>,
    pipelines: AuthoredMaterialPipelines,
    custom_tags: Arc<[MaterialPassTag]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TextureSignature {
    ready: bool,
    texture: u64,
    sampler: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InstanceGpuSignature {
    shader_descriptor_digest: [u8; 32],
    value_digest: [u8; 32],
    textures: Vec<TextureSignature>,
}

struct InstanceGpuEntry {
    shader_id: AssetId,
    signature: InstanceGpuSignature,
    buffer: Option<GpuBufferId>,
    material: AuthoredMaterialGpu,
}

pub struct AuthoredMaterialGpuStore {
    shaders: HashMap<AssetId, ShaderGpuEntry>,
    materials: HashMap<MaterialId, InstanceGpuEntry>,
    reported_failures: HashMap<MaterialId, String>,
}

impl Resource for AuthoredMaterialGpuStore {}

impl AuthoredMaterialGpuStore {
    pub fn new() -> Self {
        Self {
            shaders: HashMap::new(),
            materials: HashMap::new(),
            reported_failures: HashMap::new(),
        }
    }

    pub fn get(&self, material: MaterialId) -> Option<AuthoredMaterialGpu> {
        self.materials.get(&material).map(|entry| entry.material.clone())
    }

    pub(crate) fn custom_tags(&self, material: MaterialId) -> Arc<[MaterialPassTag]> {
        self.materials
            .get(&material)
            .and_then(|entry| self.shaders.get(&entry.shader_id))
            .map(|shader| shader.custom_tags.clone())
            .unwrap_or_else(|| Arc::from([]))
    }

    pub(crate) fn shader_gpu_info(&self, material: MaterialId) -> Option<(GpuBindGroupLayoutId, GpuShaderModuleId)> {
        let entry = self.materials.get(&material)?;
        let shader = self.shaders.get(&entry.shader_id)?;
        Some((shader.layout, shader.module?))
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare(
        &mut self,
        material_id: MaterialId,
        asset: &AuthoredMaterialAsset,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &mut TextureStore,
        material_textures: &mut MaterialBindGroupStore,
        samplers: &mut SamplerCache,
        shader_cache: &mut ShaderVariantCache,
        shader_modules: &mut ShaderModuleStore,
        pipelines: &mut PipelineCache,
        fixed_layouts: [GpuBindGroupLayoutId; 3],
        target: RenderTargetSettings,
        white_texture: acacia_gpu::GpuTextureId,
    ) -> Result<(), String> {
        if acacia_render::engine::material_instance_shader_descriptor_digest(&asset.instance)
            != asset.shader.descriptor_digest
        {
            return Err("material instance was baked against a different shader descriptor".into());
        }
        let shader_id = asset.shader_id();
        let shader_gpu = self.ensure_shader(
            shader_id,
            asset,
            gpu,
            buffers,
            bind_groups,
            shader_cache,
            shader_modules,
            pipelines,
            fixed_layouts,
            target,
        )?;

        let resolved = resolve_textures(asset, gpu, textures, material_textures, samplers, white_texture)?;
        let signature = InstanceGpuSignature {
            shader_descriptor_digest: acacia_render::engine::material_instance_shader_descriptor_digest(
                &asset.instance,
            ),
            value_digest: acacia_render::engine::material_instance_value_digest(&asset.instance),
            textures: resolved
                .iter()
                .map(|binding| TextureSignature {
                    ready: binding.ready,
                    texture: binding.texture.value(),
                    sampler: binding.sampler.value(),
                })
                .collect(),
        };
        if self
            .materials
            .get(&material_id)
            .is_some_and(|entry| entry.signature == signature)
        {
            return Ok(());
        }

        self.destroy_material(material_id, buffers, bind_groups);
        let uniform_words = asset
            .shader
            .linear_uniform_words(acacia_render::engine::material_instance_uniform_words(&asset.instance));
        let uniform_bytes = bytemuck::cast_slice(uniform_words.as_slice());
        if uniform_bytes.len() != asset.shader.uniform_size as usize {
            return Err(format!(
                "material uniform payload is {} bytes, shader requires {}",
                uniform_bytes.len(),
                asset.shader.uniform_size
            ));
        }
        let buffer = create_authored_uniform_buffer(gpu, buffers, uniform_bytes);
        let bind_group = match create_authored_bind_group(
            asset,
            shader_gpu.layout,
            buffer,
            &resolved,
            gpu,
            buffers,
            bind_groups,
            textures,
            samplers,
        ) {
            Ok(bind_group) => bind_group,
            Err(error) => {
                if let Some(buffer) = buffer {
                    let _ = buffers.destroy(buffer);
                }
                return Err(error);
            }
        };
        self.materials.insert(
            material_id,
            InstanceGpuEntry {
                shader_id,
                signature,
                buffer,
                material: AuthoredMaterialGpu {
                    bind_group,
                    pipelines: shader_gpu.pipelines,
                    surface: None,
                },
            },
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn ensure_shader(
        &mut self,
        shader_id: AssetId,
        asset: &AuthoredMaterialAsset,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        shader_cache: &mut ShaderVariantCache,
        shader_modules: &mut ShaderModuleStore,
        pipelines: &mut PipelineCache,
        fixed_layouts: [GpuBindGroupLayoutId; 3],
        target: RenderTargetSettings,
    ) -> Result<ShaderGpuEntry, String> {
        if let Some(entry) = self.shaders.get(&shader_id).cloned() {
            if entry.descriptor_digest == asset.shader.descriptor_digest
                && entry.target == PipelineTarget::of(&target)
                && entry.module.is_none_or(|module| shader_modules.get(module).is_ok())
                && entry.pipelines.all_valid(pipelines)
            {
                return Ok(entry);
            }
            self.invalidate_shader_entry(shader_id, buffers, pipelines, bind_groups);
        }

        if asset.shader.render.system_uniforms().is_some() {
            let entry = ShaderGpuEntry {
                descriptor_digest: asset.shader.descriptor_digest,
                target: PipelineTarget::of(&target),
                layout: create_material_layout(gpu, bind_groups, &asset.shader),
                module: None,
                pipelines: AuthoredMaterialPipelines::default(),
                custom_tags: Arc::from([]),
            };
            self.shaders.insert(shader_id, entry.clone());
            return Ok(entry);
        }
        let module = shader_cache
            .get_or_create(
                acacia_shader::engine::shader_key(&asset.shader_asset),
                gpu,
                shader_modules,
            )
            .map_err(|error| error.to_string())?;
        let layout = create_material_layout(gpu, bind_groups, &asset.shader);
        let mut opaque = Vec::new();
        let mut transparent = Vec::new();
        for pass in surface_passes(&asset.shader) {
            let pipeline = match create_surface_pipeline(
                gpu,
                shader_modules,
                bind_groups,
                pipelines,
                module,
                fixed_layouts,
                layout,
                target,
                pass,
            ) {
                Ok(pipeline) => pipeline,
                Err(error) => {
                    pipelines.invalidate_layout(&[layout]);
                    let _ = bind_groups.destroy_layout(layout);
                    return Err(error.to_string());
                }
            };
            if pass.tag == MaterialPassTag::OPAQUE {
                opaque.push(pipeline);
            } else {
                transparent.push(pipeline);
            }
        }
        let mut custom_tags: Vec<MaterialPassTag> = Vec::new();
        for pass in asset.shader.render.explicit_passes().into_iter().flatten() {
            if pass.tag != MaterialPassTag::OPAQUE
                && pass.tag != MaterialPassTag::TRANSPARENT
                && !custom_tags.contains(&pass.tag)
            {
                custom_tags.push(pass.tag.clone());
            }
        }
        if opaque.is_empty() && transparent.is_empty() && custom_tags.is_empty() {
            let _ = bind_groups.destroy_layout(layout);
            return Err("material shader has no passes".to_string());
        }
        let entry = ShaderGpuEntry {
            descriptor_digest: asset.shader.descriptor_digest,
            target: PipelineTarget::of(&target),
            layout,
            module: Some(module),
            pipelines: AuthoredMaterialPipelines {
                opaque: opaque.into(),
                transparent: transparent.into(),
            },
            custom_tags: custom_tags.into(),
        };
        self.shaders.insert(shader_id, entry.clone());
        Ok(entry)
    }

    fn invalidate_shader_entry(
        &mut self,
        shader_id: AssetId,
        buffers: &mut BufferStore,
        pipelines: &mut PipelineCache,
        bind_groups: &mut BindGroupStore,
    ) {
        let Some(entry) = self.shaders.remove(&shader_id) else {
            return;
        };
        let stale_materials = self
            .materials
            .iter()
            .filter_map(|(id, material)| (material.shader_id == shader_id).then_some(*id))
            .collect::<Vec<_>>();
        for material in stale_materials {
            self.destroy_material(material, buffers, bind_groups);
        }
        pipelines.invalidate_layout(&[entry.layout]);
        let _ = bind_groups.destroy_layout(entry.layout);
    }

    fn destroy_material(
        &mut self,
        material_id: MaterialId,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
    ) {
        let Some(entry) = self.materials.remove(&material_id) else {
            return;
        };
        if let Some(buffer) = entry.buffer {
            let _ = buffers.destroy(buffer);
        }
        let _ = bind_groups.destroy_group(entry.material.bind_group);
    }

    fn cleanup_stale(
        &mut self,
        live_materials: &HashSet<MaterialId>,
        live_shaders: &HashSet<AssetId>,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        pipelines: &mut PipelineCache,
    ) {
        let stale_materials = self
            .materials
            .keys()
            .copied()
            .filter(|id| !live_materials.contains(id))
            .collect::<Vec<_>>();
        for id in stale_materials {
            self.destroy_material(id, buffers, bind_groups);
            self.reported_failures.remove(&id);
        }
        let stale_shaders = self
            .shaders
            .keys()
            .copied()
            .filter(|id| !live_shaders.contains(id))
            .collect::<Vec<_>>();
        for id in stale_shaders {
            self.invalidate_shader_entry(id, buffers, pipelines, bind_groups);
        }
        self.reported_failures.retain(|id, _| live_materials.contains(id));
    }
}

impl Default for AuthoredMaterialGpuStore {
    fn default() -> Self {
        Self::new()
    }
}

/// The uniform buffer of an authored material holding `bytes`, or `None`
/// for a shader with no uniforms.
pub(crate) fn create_authored_uniform_buffer(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bytes: &[u8],
) -> Option<GpuBufferId> {
    (!bytes.is_empty()).then(|| buffers.create_init(gpu, "authored_material", bytes, acacia_rhi::BufferUsages::UNIFORM))
}

/// The group-3 bind group of `asset` in its shader's `layout`: `buffer` at
/// binding 0, then each texture of `resolved`, in the instance's texture
/// order, and the sampler each shader sampler binding takes from it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn create_authored_bind_group(
    asset: &AuthoredMaterialAsset,
    layout: GpuBindGroupLayoutId,
    buffer: Option<GpuBufferId>,
    resolved: &[crate::material::ResolvedTextureBinding],
    gpu: &GpuDevice,
    buffers: &BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &TextureStore,
    samplers: &SamplerCache,
) -> Result<GpuBindGroupId, String> {
    let mut entries = Vec::with_capacity(resolved.len() * 2 + usize::from(buffer.is_some()));
    if let Some(buffer) = buffer {
        entries.push(CachedBindGroupEntry::Buffer {
            binding: 0,
            handle: buffer,
        });
    }
    for (texture, resolved) in acacia_render::engine::material_instance_textures(&asset.instance)
        .iter()
        .zip(resolved)
    {
        entries.push(CachedBindGroupEntry::TextureView {
            binding: texture.binding,
            handle: resolved.texture,
        });
    }
    for sampler in &asset.shader.samplers {
        let resolved = acacia_render::engine::material_instance_textures(&asset.instance)
            .iter()
            .zip(resolved)
            .find_map(|(texture, resolved)| (texture.sampler_binding == sampler.binding).then_some(resolved))
            .ok_or_else(|| format!("material sampler '{}' has no resolved texture user", sampler.name))?;
        entries.push(CachedBindGroupEntry::Sampler {
            binding: sampler.binding,
            handle: resolved.sampler,
        });
    }
    entries.sort_by_key(|entry| match entry {
        CachedBindGroupEntry::Buffer { binding, .. }
        | CachedBindGroupEntry::TextureView { binding, .. }
        | CachedBindGroupEntry::Sampler { binding, .. } => *binding,
    });
    bind_groups
        .create_group(gpu, layout, &entries, buffers, textures, samplers)
        .map_err(|error| error.to_string())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_textures(
    asset: &AuthoredMaterialAsset,
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    material_textures: &mut MaterialBindGroupStore,
    samplers: &mut SamplerCache,
    white_texture: acacia_gpu::GpuTextureId,
) -> Result<Vec<crate::material::ResolvedTextureBinding>, String> {
    acacia_render::engine::material_instance_textures(&asset.instance)
        .iter()
        .zip(&asset.textures)
        .map(|(texture, handle)| {
            let sampler = asset
                .shader
                .samplers
                .iter()
                .find(|sampler| sampler.binding == texture.sampler_binding)
                .ok_or_else(|| {
                    format!(
                        "texture '{}' references missing sampler binding {}",
                        texture.name, texture.sampler_binding
                    )
                })?;
            Ok(material_textures.resolve_authored_texture(
                crate::material::AssetTextureSource {
                    asset: handle.as_ref(),
                    sampler: sampler.state,
                },
                texture.color_space,
                gpu,
                textures,
                samplers,
                white_texture,
            ))
        })
        .collect()
}

pub fn prepare_authored_material_gpu(world: &mut World) {
    let assets = world
        .get_resource::<AuthoredMaterialStore>()
        .map(|store| store.iter().map(|(id, asset)| (id, asset.clone())).collect::<Vec<_>>())
        .unwrap_or_default();
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<MaterialBindGroupStore>().is_none()
        || world.get_resource::<SamplerCache>().is_none()
        || world.get_resource::<ShaderVariantCache>().is_none()
        || world.get_resource::<ShaderModuleStore>().is_none()
        || world.get_resource::<PipelineCache>().is_none()
        || world.get_resource::<DefaultMaterialBindGroups>().is_none()
        || world.get_resource::<LitPipelineRes>().is_none()
    {
        return;
    }

    let target = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let fixed_layouts = {
        let pipeline = world.resource::<LitPipelineRes>();
        [
            pipeline.camera_bg_layout,
            pipeline.lighting.lights,
            pipeline.model_bg_layout,
        ]
    };
    let white_texture = world.resource::<DefaultMaterialBindGroups>().white_texture;

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut material_textures = world.remove_resource::<MaterialBindGroupStore>().unwrap();
    let mut samplers = world.remove_resource::<SamplerCache>().unwrap();
    let mut shader_cache = world.remove_resource::<ShaderVariantCache>().unwrap();
    let mut shader_modules = world.remove_resource::<ShaderModuleStore>().unwrap();
    let mut pipelines = world.remove_resource::<PipelineCache>().unwrap();
    let mut authored_gpu = world.remove_resource::<AuthoredMaterialGpuStore>().unwrap_or_default();
    let live_materials = assets.iter().map(|(id, _)| *id).collect::<HashSet<_>>();
    let live_shaders = assets
        .iter()
        .map(|(_, asset)| asset.shader_id())
        .collect::<HashSet<_>>();

    let mut programs = surface::FramePrograms::default();
    for (material_id, asset) in &assets {
        let prepared = authored_gpu
            .prepare(
                *material_id,
                asset,
                &gpu,
                &mut buffers,
                &mut bind_groups,
                &mut textures,
                &mut material_textures,
                &mut samplers,
                &mut shader_cache,
                &mut shader_modules,
                &mut pipelines,
                fixed_layouts,
                target,
                white_texture,
            )
            .and_then(|()| {
                authored_gpu.route_surface(
                    world,
                    &mut programs,
                    *material_id,
                    asset,
                    shader_cache.library(),
                    &bind_groups,
                )
            });
        match prepared {
            Ok(()) => {
                authored_gpu.reported_failures.remove(material_id);
            }
            Err(error) => {
                let changed = authored_gpu
                    .reported_failures
                    .get(material_id)
                    .is_none_or(|reported| reported != &error);
                if changed {
                    tracing::warn!("authored material {} is not GPU-ready: {error}", material_id.0);
                    authored_gpu.reported_failures.insert(*material_id, error);
                }
            }
        }
    }
    authored_gpu.cleanup_stale(
        &live_materials,
        &live_shaders,
        &mut buffers,
        &mut bind_groups,
        &mut pipelines,
    );

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(material_textures);
    world.insert_resource(samplers);
    world.insert_resource(shader_cache);
    world.insert_resource(shader_modules);
    world.insert_resource(pipelines);
    world.insert_resource(authored_gpu);
}
