//! The uniform buffer and bind group of each renderer that draws its own
//! material overrides, in place of its material's shared ones.

use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{AssetState, Entity, MaterialPipelineKind, TextureColorSpace, TextureRef};
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_render::{TextureResolveError, resolve_sampled, texture_asset_handle};
use acacia_render3d::engine::{
    MaterialBindingLayouts, MaterialOverrideEntry, MaterialOverrideIndex, MaterialOverrideValue,
    MaterialOverridesState, material_property_key_bits, world_renderer_material,
};
use acacia_render3d::{Decal, MaterialOverrides, MaterialPropertyKey};

use super::texture_resolution::pipeline_texture_color_spaces;
use super::*;
use crate::engine::builtin_fields;
use crate::material::{MaterialIdentity, MaterialTextureBindings, ResolvedTextureBinding};
use crate::project_material::{
    AuthoredMaterialAsset, AuthoredMaterialGpuStore, AuthoredMaterialIdentity, AuthoredMaterialStore,
    create_authored_bind_group, create_authored_uniform_buffer, resolve_textures,
};
use crate::{LitMaterial, PbrMaterial, StylizedMaterial, UnlitMaterial};

/// The per-object bindings of every mesh and billboard renderer with a bound,
/// non-empty override set. An entry goes when its set empties, when its
/// renderer or material goes, and when its entity dies.
#[derive(Default)]
pub struct ObjectMaterialStore {
    entries: HashMap<Entity, ObjectMaterial>,
}

impl Resource for ObjectMaterialStore {}

impl ObjectMaterialStore {
    /// The bind group `entity` draws `material` with, when it has its own.
    pub(crate) fn bind_group(&self, entity: Entity, material: MaterialId) -> Option<GpuBindGroupId> {
        let entry = self.entries.get(&entity).filter(|entry| entry.material == material)?;
        entry.gpu.as_ref().map(|gpu| gpu.bind_group)
    }

    /// What `entity` draws the authored `material` with, when it has its own
    /// bind group.
    pub(crate) fn authored_values(&self, entity: Entity, material: MaterialId) -> Option<AuthoredObjectValues<'_>> {
        let entry = self.entries.get(&entity).filter(|entry| entry.material == material)?;
        match &entry.gpu.as_ref()?.textures {
            BoundTextures::Authored(textures) => Some(AuthoredObjectValues {
                words: &entry.words,
                textures,
            }),
            BoundTextures::Builtin(_) => None,
        }
    }

    /// The loader handle and color space of every imported texture an
    /// override draws, for the texture cache's live set.
    pub(super) fn asset_textures(&self) -> impl Iterator<Item = (&Handle<Texture>, TextureColorSpace)> {
        self.entries
            .values()
            .flat_map(|entry| &entry.textures)
            .filter_map(|texture| Some((texture.handle.as_ref()?, texture.color_space)))
    }
}

/// An authored material's values with one object's overrides over them: the
/// uniform words, and the texture of each of the instance's bindings.
#[derive(Clone, Copy)]
pub(crate) struct AuthoredObjectValues<'a> {
    pub(crate) words: &'a [u32],
    pub(crate) textures: &'a [ResolvedTextureBinding],
}

/// One renderer's overrides applied to a copy of its material's values.
struct ObjectMaterial {
    material: MaterialId,
    /// The material values the entry was derived from.
    identity: Option<SourceIdentity>,
    /// The overrides the entry was derived from.
    overrides: Vec<MaterialOverrideEntry>,
    /// A built-in material's copy with the uniform overrides written into it.
    derived: Option<Box<dyn Material>>,
    /// An authored material's uniform words with the overrides over them.
    words: Vec<u32>,
    textures: Vec<ObjectTexture>,
    /// The texture overrides already reported as failing.
    reported: Vec<(MaterialPropertyKey, TextureRef)>,
    gpu: Option<ObjectGpu>,
}

#[derive(PartialEq)]
enum SourceIdentity {
    Builtin(MaterialIdentity),
    Authored(AuthoredMaterialIdentity),
}

/// One texture override and what it resolves to.
struct ObjectTexture {
    key: MaterialPropertyKey,
    texture: TextureRef,
    /// The material's texture slot, or the instance's texture index.
    slot: usize,
    color_space: TextureColorSpace,
    /// Keeps an imported texture resident while the override is set.
    handle: Option<Handle<Texture>>,
    /// This frame's registry texture of a runtime, render or render asset ref.
    registry_texture: Option<GpuTextureId>,
}

struct ObjectGpu {
    buffer: Option<GpuBufferId>,
    bind_group: GpuBindGroupId,
    layout: GpuBindGroupLayoutId,
    textures: BoundTextures,
    /// The uniform bytes `buffer` holds.
    uniforms: Vec<u8>,
}

#[derive(Clone, PartialEq)]
enum BoundTextures {
    Builtin(Box<MaterialTextureBindings>),
    Authored(Vec<ResolvedTextureBinding>),
}

/// The material a renderer names, from the store that holds it.
enum MaterialSource<'a> {
    Builtin(&'a dyn Material, MaterialIdentity),
    Authored(&'a AuthoredMaterialAsset),
}

impl MaterialSource<'_> {
    fn identity(&self) -> SourceIdentity {
        match self {
            Self::Builtin(_, identity) => SourceIdentity::Builtin(identity.clone()),
            Self::Authored(asset) => SourceIdentity::Authored(asset.identity()),
        }
    }

    /// The slot the texture property `key` fills and the color space that
    /// slot samples in.
    fn texture_slot(&self, key: MaterialPropertyKey) -> Option<(usize, TextureColorSpace)> {
        match self {
            Self::Builtin(material, _) => {
                let kind = material.pipeline_kind();
                let slot = builtin_fields::texture_slot(kind, key)?;
                Some((slot, *pipeline_texture_color_spaces(kind).get(slot)?))
            }
            Self::Authored(asset) => {
                let slot = asset.texture_index(material_property_key_bits(key))?;
                Some((
                    slot,
                    acacia_render::engine::material_instance_textures(&asset.instance)
                        .get(slot)?
                        .color_space,
                ))
            }
        }
    }
}

/// Copy `source` into `derived`, reusing its allocation when it already
/// holds the same kind; `None` for a material outside the built-in kinds.
fn copy_material(derived: &mut Option<Box<dyn Material>>, source: &dyn Material) -> Option<()> {
    fn copy<M: Material + Clone>(derived: &mut Option<Box<dyn Material>>, source: &dyn Material) -> Option<()> {
        let source = source.as_any().downcast_ref::<M>()?;
        match derived
            .as_mut()
            .and_then(|derived| derived.as_any_mut().downcast_mut::<M>())
        {
            Some(derived) => derived.clone_from(source),
            None => *derived = Some(Box::new(source.clone())),
        }
        Some(())
    }
    match source.pipeline_kind() {
        MaterialPipelineKind::Unlit => copy::<UnlitMaterial>(derived, source),
        MaterialPipelineKind::Lit => copy::<LitMaterial>(derived, source),
        MaterialPipelineKind::Pbr => copy::<PbrMaterial>(derived, source),
        MaterialPipelineKind::Stylized => copy::<StylizedMaterial>(derived, source),
    }
}

/// Write the uniform overrides into `derived`, a copy of `source`. They
/// change values and never routing: the lobe flags and the alpha mode are the
/// material's.
fn apply_builtin_uniforms(derived: &mut dyn Material, source: &dyn Material, overrides: &[MaterialOverrideEntry]) {
    let kind = source.pipeline_kind();
    for entry in overrides {
        if let MaterialOverrideValue::Uniform { words, .. } = entry.value()
            && let Some(field) = builtin_fields::field(kind, entry.key())
        {
            field.write(derived, words);
        }
    }
    // A material a diffusion profile cannot scatter through draws nothing, so
    // the values that would break the profile's rules stay the material's.
    if let (Some(derived), Some(source)) = (
        derived.as_any_mut().downcast_mut::<PbrMaterial>(),
        source.as_any().downcast_ref::<PbrMaterial>(),
    ) && derived.validate_subsurface().is_err()
    {
        derived.transmission = source.transmission;
        derived.clearcoat = source.clearcoat;
    }
}

/// Write the uniform overrides over `words`, a copy of the instance's.
fn apply_authored_uniforms(words: &mut [u32], asset: &AuthoredMaterialAsset, overrides: &[MaterialOverrideEntry]) {
    for entry in overrides {
        if let MaterialOverrideValue::Uniform { words: value, .. } = entry.value()
            && let Some(range) = asset.uniform_range(material_property_key_bits(entry.key()))
            && let Some(target) = words.get_mut(range)
        {
            target.copy_from_slice(&value[..target.len()]);
        }
    }
}

impl ObjectMaterial {
    fn new(material: MaterialId) -> Self {
        Self {
            material,
            identity: None,
            overrides: Vec::new(),
            derived: None,
            words: Vec::new(),
            textures: Vec::new(),
            reported: Vec::new(),
            gpu: None,
        }
    }

    /// Bring the entry to `overrides` over `source`. Unchanged inputs leave it
    /// as it is; `None` for a material outside the built-in kinds.
    fn update(
        &mut self,
        material: MaterialId,
        source: &MaterialSource<'_>,
        overrides: &[MaterialOverrideEntry],
    ) -> Option<()> {
        let identity = Some(source.identity());
        if self.material == material && self.identity == identity && self.overrides == overrides {
            return Some(());
        }
        match source {
            MaterialSource::Builtin(value, _) => {
                copy_material(&mut self.derived, *value)?;
                apply_builtin_uniforms(self.derived.as_deref_mut()?, *value, overrides);
            }
            MaterialSource::Authored(asset) => {
                self.derived = None;
                self.words.clear();
                self.words
                    .extend_from_slice(acacia_render::engine::material_instance_uniform_words(&asset.instance));
                apply_authored_uniforms(&mut self.words, asset, overrides);
            }
        }
        self.update_textures(source, overrides);
        self.material = material;
        self.identity = identity;
        self.overrides.clear();
        self.overrides.extend_from_slice(overrides);
        Some(())
    }

    /// List the texture overrides. One that is still set keeps its handle.
    fn update_textures(&mut self, source: &MaterialSource<'_>, overrides: &[MaterialOverrideEntry]) {
        let mut previous = std::mem::take(&mut self.textures);
        for entry in overrides {
            let MaterialOverrideValue::Texture(texture) = entry.value() else {
                continue;
            };
            let key = entry.key();
            let Some((slot, color_space)) = source.texture_slot(key) else {
                continue;
            };
            let kept = previous.iter().position(|old| {
                old.key == key && old.texture == texture && old.slot == slot && old.color_space == color_space
            });
            let object_texture = match kept {
                Some(index) => previous.swap_remove(index),
                None => ObjectTexture {
                    key,
                    texture,
                    slot,
                    color_space,
                    handle: None,
                    registry_texture: None,
                },
            };
            self.textures.push(object_texture);
        }
    }

    /// Report once that the override of `key` with `texture` cannot draw.
    fn report(&mut self, entity: Entity, key: MaterialPropertyKey, texture: TextureRef, error: &TextureResolveError) {
        if !self.reported.contains(&(key, texture)) {
            tracing::warn!(?entity, ?key, %error, "a texture override draws its material's own texture");
            self.reported.push((key, texture));
        }
    }

    /// Resolve the texture overrides that need the world: a loader handle for
    /// each imported texture, this frame's registry texture for the rest.
    fn resolve_refs(&mut self, world: &mut World, entity: Entity) {
        for index in 0..self.textures.len() {
            let ObjectTexture {
                key,
                texture,
                color_space,
                ..
            } = self.textures[index];
            let resolved = match texture_ref_parts(texture) {
                TextureRefParts::Asset(id) => {
                    if self.textures[index].handle.is_some() {
                        continue;
                    }
                    let server = world.get_resource::<AssetServer>();
                    server
                        .ok_or(TextureResolveError::MissingResource("AssetServer"))
                        .and_then(|server| texture_asset_handle(&server, id))
                        .map(|handle| self.textures[index].handle = Some(handle))
                }
                _ => {
                    let resolved = resolve_sampled(world, texture, color_space);
                    self.textures[index].registry_texture = resolved.as_ref().ok().copied();
                    resolved.map(|_| ())
                }
            };
            if let Err(error) = resolved
                && !is_loading(&error)
            {
                self.report(entity, key, texture, &error);
            }
        }
    }

    /// The GPU texture of the texture override at `index`, or `None` where
    /// the material's own texture is drawn.
    fn gpu_texture(
        &mut self,
        entity: Entity,
        index: usize,
        resources: &mut ObjectGpuResources<'_>,
    ) -> Option<GpuTextureId> {
        let texture = &self.textures[index];
        let Some(handle) = &texture.handle else {
            return texture.registry_texture;
        };
        let (resolved, ready) = resources.materials.texture_for_asset_source(
            Some(handle),
            texture.color_space,
            resources.gpu,
            resources.textures,
            resources.defaults.white_texture,
        );
        if ready {
            return Some(resolved);
        }
        let id = handle.id();
        let error = match handle.get() {
            Some(image) if acacia_image::engine::texture_is_data_complete(&image) => {
                TextureResolveError::UnsampleableImage(id)
            }
            _ => TextureResolveError::AssetNotLoaded {
                id,
                state: handle.state(),
            },
        };
        if !is_loading(&error) {
            let (key, texture) = (texture.key, texture.texture);
            self.report(entity, key, texture, &error);
        }
        None
    }

    /// Bring the uniform buffer and bind group up to date: the uniforms are
    /// written in place, and a new bind group is made only when a resolved
    /// texture or the layout changed.
    fn prepare(&mut self, entity: Entity, resources: &mut ObjectGpuResources<'_>) {
        let overridden: Vec<_> = (0..self.textures.len())
            .filter_map(|index| Some((self.textures[index].slot, self.gpu_texture(entity, index, resources)?)))
            .collect();
        match &self.derived {
            Some(derived) => {
                let mut bindings = resources.materials.resolve_pipeline_textures(
                    derived.as_ref(),
                    resources.gpu,
                    resources.textures,
                    resources.samplers,
                    resources.defaults.white_texture,
                );
                for (slot, texture) in overridden {
                    if let Some(binding) = bindings.slot_mut(slot) {
                        binding.texture = texture;
                        binding.ready = true;
                    }
                }
                let Some(uniforms) = derived.gpu_uniforms(&bindings, resources.profiles) else {
                    return self.release(resources.buffers, resources.bind_groups);
                };
                let layout = resources.defaults.layout_for_pipeline(derived.pipeline_kind());
                let textures = BoundTextures::Builtin(Box::new(bindings));
                if self.write_in_place(layout, &textures, uniforms.bytes(), resources) {
                    return;
                }
                self.release(resources.buffers, resources.bind_groups);
                let (buffer, bind_group) = uniforms.create_bind_group(
                    resources.gpu,
                    resources.buffers,
                    resources.bind_groups,
                    resources.textures,
                    resources.samplers,
                    layout,
                    bindings,
                );
                self.gpu = Some(ObjectGpu {
                    buffer: Some(buffer),
                    bind_group,
                    layout,
                    textures,
                    uniforms: uniforms.bytes().to_vec(),
                });
            }
            None => {
                let Some(asset) = resources.authored.and_then(|store| store.get(self.material)) else {
                    return self.release(resources.buffers, resources.bind_groups);
                };
                // A material whose shader or textures the shared path cannot
                // prepare draws nothing, and that path reports why.
                let Some((layout, _)) = resources
                    .authored_gpu
                    .and_then(|store| store.shader_gpu_info(self.material))
                else {
                    return self.release(resources.buffers, resources.bind_groups);
                };
                let Ok(mut bindings) = resolve_textures(
                    asset,
                    resources.gpu,
                    resources.textures,
                    resources.materials,
                    resources.samplers,
                    resources.defaults.white_texture,
                ) else {
                    return self.release(resources.buffers, resources.bind_groups);
                };
                for (slot, texture) in overridden {
                    if let Some(binding) = bindings.get_mut(slot) {
                        binding.texture = texture;
                        binding.ready = true;
                    }
                }
                let uniforms = bytemuck::cast_slice(&asset.shader.linear_uniform_words(&self.words)).to_vec();
                let textures = BoundTextures::Authored(bindings);
                if self.write_in_place(layout, &textures, &uniforms, resources) {
                    return;
                }
                self.release(resources.buffers, resources.bind_groups);
                let BoundTextures::Authored(bindings) = &textures else {
                    return;
                };
                let buffer = create_authored_uniform_buffer(resources.gpu, resources.buffers, &uniforms);
                match create_authored_bind_group(
                    asset,
                    layout,
                    buffer,
                    bindings,
                    resources.gpu,
                    resources.buffers,
                    resources.bind_groups,
                    resources.textures,
                    resources.samplers,
                ) {
                    Ok(bind_group) => {
                        self.gpu = Some(ObjectGpu {
                            buffer,
                            bind_group,
                            layout,
                            textures,
                            uniforms,
                        });
                    }
                    Err(_) => {
                        if let Some(buffer) = buffer {
                            let _ = resources.buffers.destroy(buffer);
                        }
                    }
                }
            }
        }
    }

    /// Whether the current bind group still binds `layout` and `textures`;
    /// its buffer then holds `uniforms`.
    fn write_in_place(
        &mut self,
        layout: GpuBindGroupLayoutId,
        textures: &BoundTextures,
        uniforms: &[u8],
        resources: &ObjectGpuResources<'_>,
    ) -> bool {
        let Some(gpu) = self
            .gpu
            .as_mut()
            .filter(|gpu| gpu.layout == layout && gpu.textures == *textures && gpu.uniforms.len() == uniforms.len())
        else {
            return false;
        };
        if gpu.uniforms == uniforms {
            return true;
        }
        let Some(buffer) = gpu.buffer else {
            return false;
        };
        if resources.buffers.write(resources.gpu, buffer, 0, uniforms).is_err() {
            return false;
        }
        gpu.uniforms.copy_from_slice(uniforms);
        true
    }

    fn release(&mut self, buffers: &mut BufferStore, bind_groups: &mut BindGroupStore) {
        if let Some(gpu) = self.gpu.take() {
            let _ = bind_groups.destroy_group(gpu.bind_group);
            if let Some(buffer) = gpu.buffer {
                let _ = buffers.destroy(buffer);
            }
        }
    }
}

/// An asset that is still on its way is no failure, and neither is one whose
/// levels are still streaming in.
fn is_loading(error: &TextureResolveError) -> bool {
    matches!(
        error,
        TextureResolveError::AssetNotLoaded {
            state: AssetState::NotLoaded | AssetState::Loading | AssetState::Loaded,
            ..
        }
    )
}

struct ObjectGpuResources<'a> {
    gpu: &'a GpuDevice,
    buffers: &'a mut BufferStore,
    bind_groups: &'a mut BindGroupStore,
    textures: &'a mut TextureStore,
    samplers: &'a mut SamplerCache,
    materials: &'a mut MaterialBindGroupStore,
    defaults: &'a DefaultMaterialBindGroups,
    profiles: Option<&'a crate::DiffusionProfileTable>,
    authored: Option<&'a AuthoredMaterialStore>,
    authored_gpu: Option<&'a AuthoredMaterialGpuStore>,
}

/// PreRender system, after `prepare_authored_material_gpu` and
/// `bind_material_overrides` and before draw lists are collected: give every
/// mesh and billboard renderer that draws overrides its own uniform buffer and
/// bind group. Decals take their overrides where they pack their uniforms.
pub(crate) fn prepare_object_materials(world: &mut World) {
    // An entry outlives its overrides until this has released its bindings.
    let overridden = world
        .get_resource::<MaterialOverrideIndex>()
        .is_some_and(|index| !index.entities().is_empty());
    let held = world
        .get_resource::<ObjectMaterialStore>()
        .is_some_and(|store| !store.entries.is_empty());
    if !overridden && !held {
        return;
    }
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<SamplerCache>().is_none()
        || world.get_resource::<MaterialBindGroupStore>().is_none()
        || world.get_resource::<DefaultMaterialBindGroups>().is_none()
    {
        return;
    }
    let Some(mut store) = world.remove_resource::<ObjectMaterialStore>() else {
        return;
    };
    let live = update_objects(world, &mut store);
    for (entity, object) in &mut store.entries {
        if live.contains(entity) {
            object.resolve_refs(world, *entity);
        }
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut samplers = world.remove_resource::<SamplerCache>().unwrap();
    let mut materials = world.remove_resource::<MaterialBindGroupStore>().unwrap();
    store.entries.retain(|entity, object| {
        let keep = live.contains(entity);
        if !keep {
            object.release(&mut buffers, &mut bind_groups);
        }
        keep
    });
    {
        let defaults = world.resource::<DefaultMaterialBindGroups>();
        let profiles = world.get_resource::<crate::DiffusionProfileTable>();
        let authored = world.get_resource::<AuthoredMaterialStore>();
        let authored_gpu = world.get_resource::<AuthoredMaterialGpuStore>();
        let mut resources = ObjectGpuResources {
            gpu: &gpu,
            buffers: &mut buffers,
            bind_groups: &mut bind_groups,
            textures: &mut textures,
            samplers: &mut samplers,
            materials: &mut materials,
            defaults: &defaults,
            profiles: profiles.as_deref(),
            authored: authored.as_deref(),
            authored_gpu: authored_gpu.as_deref(),
        };
        for (entity, object) in &mut store.entries {
            object.prepare(*entity, &mut resources);
        }
    }
    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    world.insert_resource(textures);
    world.insert_resource(samplers);
    world.insert_resource(materials);
    world.insert_resource(store);
}

/// Bring the entry of every renderer that draws overrides up to date, and
/// return those renderers.
fn update_objects(world: &World, store: &mut ObjectMaterialStore) -> HashSet<Entity> {
    let mut live = HashSet::new();
    let (Some(index), Some(layouts)) = (
        world.get_resource::<MaterialOverrideIndex>(),
        world.get_resource::<MaterialBindingLayouts>(),
    ) else {
        return live;
    };
    let materials = world.get_resource::<MaterialStore>();
    let authored = world.get_resource::<AuthoredMaterialStore>();
    for &entity in index.entities() {
        if world.get_component::<Decal>(entity).is_some() {
            continue;
        }
        let Ok(material) = world_renderer_material(world, entity) else {
            continue;
        };
        let (Some(layout), Some(overrides)) = (
            layouts.layout(material),
            world.get_component::<MaterialOverrides>(entity),
        ) else {
            continue;
        };
        let overrides = MaterialOverridesState::of(&overrides).drawn_entries(layout.signature());
        if overrides.is_empty() {
            continue;
        }
        let source = if let Some(asset) = authored.as_deref().and_then(|store| store.get(material)) {
            MaterialSource::Authored(asset)
        } else if let Some(materials) = materials.as_deref()
            && let (Some(value), Some(identity)) = (materials.material(material), materials.identity(material))
        {
            MaterialSource::Builtin(value, identity)
        } else {
            continue;
        };
        let object = store
            .entries
            .entry(entity)
            .or_insert_with(|| ObjectMaterial::new(material));
        if object.update(material, &source, overrides).is_some() {
            live.insert(entity);
        }
    }
    live
}

#[cfg(test)]
#[path = "../../tests/draw/material_bind_groups/object_materials.rs"]
mod tests;
