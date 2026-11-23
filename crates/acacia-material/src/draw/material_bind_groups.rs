use std::sync::Arc;

use acacia_core::TextureColorSpace;

use super::*;

mod graph;
mod object_materials;
mod texture_resolution;

pub(crate) use object_materials::{AuthoredObjectValues, ObjectMaterialStore, prepare_object_materials};

/// Default material bind groups created during GPU pipeline initialization.
pub struct DefaultMaterialBindGroups {
    pub empty: GpuBindGroupId,
    pub unlit: GpuBindGroupId,
    pub lit: GpuBindGroupId,
    pub pbr: GpuBindGroupId,
    pub stylized: GpuBindGroupId,
    pub camera_layout: GpuBindGroupLayoutId,
    pub media_camera_layout: GpuBindGroupLayoutId,
    pub empty_layout: GpuBindGroupLayoutId,
    pub unlit_layout: GpuBindGroupLayoutId,
    pub lit_layout: GpuBindGroupLayoutId,
    pub pbr_layout: GpuBindGroupLayoutId,
    pub stylized_layout: GpuBindGroupLayoutId,
    pub model_layout: GpuBindGroupLayoutId,
    pub white_texture: GpuTextureId,
    pub material_sampler: GpuSamplerId,
}

impl Resource for DefaultMaterialBindGroups {}

impl DefaultMaterialBindGroups {
    pub fn for_pipeline(&self, pipeline: MaterialPipelineKind) -> GpuBindGroupId {
        match pipeline {
            MaterialPipelineKind::Unlit => self.unlit,
            MaterialPipelineKind::Lit => self.lit,
            MaterialPipelineKind::Pbr => self.pbr,
            MaterialPipelineKind::Stylized => self.stylized,
        }
    }

    pub fn layout_for_pipeline(&self, pipeline: MaterialPipelineKind) -> GpuBindGroupLayoutId {
        match pipeline {
            MaterialPipelineKind::Unlit => self.unlit_layout,
            MaterialPipelineKind::Lit => self.lit_layout,
            MaterialPipelineKind::Pbr => self.pbr_layout,
            MaterialPipelineKind::Stylized => self.stylized_layout,
        }
    }

    pub fn for_passes(&self, pipeline: MaterialPipelineKind, passes: MaterialPassMask) -> MaterialPassBindGroups {
        MaterialPassBindGroups::for_passes(passes, self.for_pipeline(pipeline))
    }
}

/// The stores whose materials and objects keep imported textures uploaded.
#[derive(Clone, Copy, Default)]
pub struct TextureUsers<'a> {
    pub materials: Option<&'a MaterialStore>,
    pub authored: Option<&'a crate::project_material::AuthoredMaterialStore>,
    pub objects: Option<&'a ObjectMaterialStore>,
}

#[derive(Clone, Debug)]
struct MaterialTextureEntry {
    texture: GpuTextureId,
    _source: Arc<Texture>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MaterialTextureKey {
    id: AssetId,
    color_space: TextureColorSpace,
    source_identity: usize,
}

impl MaterialTextureKey {
    fn new(id: AssetId, color_space: TextureColorSpace, source: &Arc<Texture>) -> Self {
        Self {
            id,
            color_space,
            // The entry retains this Arc, so its address cannot be reused
            // while the key is cached. Several live instances of one asset
            // can coexist during hydration or reload, even in one material.
            source_identity: Arc::as_ptr(source) as usize,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
// Boxing the built-in variant would allocate per draw during cache lookups.
#[allow(clippy::large_enum_variant)]
enum MaterialBindGroupSignature {
    BuiltIn(MaterialGpuSignature),
    Reflected(graph::ReflectedMaterialSignature),
}

#[derive(Clone, Debug)]
struct MaterialBindGroupEntry {
    buffer: Option<GpuBufferId>,
    bind_group: GpuBindGroupId,
    layout: Option<GpuBindGroupLayoutId>,
    signature: MaterialBindGroupSignature,
    last_used_frame: u64,
}

pub struct MaterialBindGroupStore {
    entries: HashMap<MaterialId, MaterialBindGroupEntry>,
    reported_unsupported_static: HashSet<MaterialId>,
    reflected_layouts: Vec<(graph::ReflectedLayoutSignature, GpuBindGroupLayoutId)>,
    textures: HashMap<MaterialTextureKey, MaterialTextureEntry>,
    frame: u64,
}

impl Resource for MaterialBindGroupStore {}

impl MaterialBindGroupStore {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            reported_unsupported_static: HashSet::new(),
            reflected_layouts: Vec::new(),
            textures: HashMap::new(),
            frame: 0,
        }
    }

    pub(crate) fn get_cached(&self, id: MaterialId) -> Option<GpuBindGroupId> {
        self.entries.get(&id).map(|entry| entry.bind_group)
    }

    pub(crate) fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    pub(crate) fn report_unsupported_static_material(&mut self, id: MaterialId) -> bool {
        self.reported_unsupported_static.insert(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn get_or_update(
        &mut self,
        material_id: MaterialId,
        material: &dyn Material,
        profiles: Option<&crate::DiffusionProfileTable>,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        textures: &mut TextureStore,
        samplers: &mut SamplerCache,
        layout: GpuBindGroupLayoutId,
        white_texture: GpuTextureId,
    ) -> Option<GpuBindGroupId> {
        if material
            .as_any()
            .downcast_ref::<crate::PbrMaterial>()
            .is_some_and(|material| material.validate_subsurface().is_err())
        {
            return None;
        }
        let texture_bindings = self.resolve_pipeline_textures(material, gpu, textures, samplers, white_texture);
        let signature =
            MaterialBindGroupSignature::BuiltIn(material.gpu_signature_for_textures(&texture_bindings, profiles));

        if let Some(bind_group) = self.cached_bind_group(material_id, &signature) {
            return Some(bind_group);
        }

        if let Some(entry) = self.entries.remove(&material_id) {
            Self::destroy_entry(entry, buffers, bind_groups);
        }

        let uniforms = material.gpu_uniforms(&texture_bindings, profiles)?;
        let (buffer, bind_group) =
            uniforms.create_bind_group(gpu, buffers, bind_groups, textures, samplers, layout, texture_bindings);

        self.entries.insert(
            material_id,
            MaterialBindGroupEntry {
                buffer: Some(buffer),
                bind_group,
                layout: None,
                signature,
                last_used_frame: self.frame,
            },
        );
        Some(bind_group)
    }

    fn cached_bind_group(
        &mut self,
        material_id: MaterialId,
        signature: &MaterialBindGroupSignature,
    ) -> Option<GpuBindGroupId> {
        let frame = self.frame;
        self.entries
            .get_mut(&material_id)
            .filter(|entry| entry.signature == *signature)
            .map(|entry| {
                entry.last_used_frame = frame;
                entry.bind_group
            })
    }

    pub fn cleanup_stale(
        &mut self,
        live_materials: &HashSet<MaterialId>,
        users: TextureUsers<'_>,
        buffers: &mut BufferStore,
        bind_groups: &mut BindGroupStore,
        texture_store: &mut TextureStore,
    ) -> usize {
        let frame = self.frame;
        let stale = self
            .entries
            .iter()
            .filter_map(|(material, entry)| {
                (!live_materials.contains(material)
                    && entry.last_used_frame != frame
                    && entry.last_used_frame.wrapping_add(1) != frame)
                    .then_some(*material)
            })
            .collect::<Vec<_>>();
        let count = stale.len();
        for material in stale {
            if let Some(entry) = self.entries.remove(&material) {
                Self::destroy_entry(entry, buffers, bind_groups);
            }
        }

        if users.materials.is_some() || users.authored.is_some() {
            let live_textures = Self::collect_live_pipeline_textures(users);
            let stale_textures: Vec<MaterialTextureKey> = self
                .textures
                .keys()
                .filter_map(|key| (!live_textures.contains(key)).then_some(*key))
                .collect();
            for key in stale_textures {
                if let Some(entry) = self.textures.remove(&key) {
                    let _ = texture_store.destroy(entry.texture);
                }
            }
        }
        count
    }

    /// The cached, fully-resolved GPU texture for an albedo image asset, if it
    /// was uploaded by a prior [`Self::get_or_update`] this frame. Returns
    /// `None` when the image is not yet uploaded/ready. Used by the GPU-driven
    /// unlit batch builder to register each material's albedo into the bindless
    /// array with the exact same texture the legacy group-3 bind group samples.
    pub fn cached_base_texture(&self, albedo: &Handle<Texture>) -> Option<GpuTextureId> {
        let image = albedo.get()?;
        if !acacia_image::engine::texture_is_data_complete(&image) {
            return None;
        }
        let key = MaterialTextureKey::new(albedo.id(), TextureColorSpace::Srgb, &image);
        self.textures.get(&key).map(|entry| entry.texture)
    }

    fn destroy_entry(entry: MaterialBindGroupEntry, buffers: &mut BufferStore, bind_groups: &mut BindGroupStore) {
        if let Some(buffer) = entry.buffer {
            let _ = buffers.destroy(buffer);
        }
        let _ = bind_groups.destroy_group(entry.bind_group);
    }
}

impl Default for MaterialBindGroupStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "../tests/draw/material_bind_groups/mod.rs"]
mod tests;
