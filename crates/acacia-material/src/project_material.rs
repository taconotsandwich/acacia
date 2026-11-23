mod gpu;
mod pipeline;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use acacia_core::{AssetId, Resource};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_render3d::MaterialId;
use acacia_shader::Shader;

use acacia_render::material::{MaterialBindingLayout, MaterialInstance, MaterialShader, material_property_key};

pub use gpu::{
    AuthoredMaterialGpu, AuthoredMaterialGpuStore, AuthoredMaterialPipelines, prepare_authored_material_gpu,
};
pub(crate) use gpu::{create_authored_bind_group, create_authored_uniform_buffer, resolve_textures};
pub(crate) use pipeline::{blend_state, cull_mode};

#[derive(Clone)]
pub struct AuthoredMaterialAsset {
    pub instance: Arc<MaterialInstance>,
    pub shader: Arc<MaterialShader>,
    pub shader_asset: Arc<Shader>,
    /// The loader handle of each instance texture, in the instance's order.
    pub textures: Vec<Option<Handle<Texture>>>,
}

/// Retains the source identity of one authored material across hot reloads.
#[derive(Clone)]
pub struct AuthoredMaterialIdentity {
    instance: Arc<MaterialInstance>,
    shader: Arc<MaterialShader>,
    shader_asset: Arc<Shader>,
}

impl std::fmt::Debug for AuthoredMaterialIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthoredMaterialIdentity").finish_non_exhaustive()
    }
}

impl PartialEq for AuthoredMaterialIdentity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.instance, &other.instance)
            && Arc::ptr_eq(&self.shader, &other.shader)
            && Arc::ptr_eq(&self.shader_asset, &other.shader_asset)
    }
}
impl Eq for AuthoredMaterialIdentity {}

impl AuthoredMaterialAsset {
    pub fn identity(&self) -> AuthoredMaterialIdentity {
        AuthoredMaterialIdentity {
            instance: self.instance.clone(),
            shader: self.shader.clone(),
            shader_asset: self.shader_asset.clone(),
        }
    }

    pub fn new(
        instance: Arc<MaterialInstance>,
        shader: Arc<MaterialShader>,
        shader_asset: Arc<Shader>,
        textures: Vec<Option<Handle<Texture>>>,
    ) -> Self {
        Self {
            instance,
            shader,
            shader_asset,
            textures,
        }
    }

    pub fn shader_id(&self) -> AssetId {
        acacia_render::engine::material_instance_shader(&self.instance).id()
    }

    pub fn binding_signature(&self) -> u64 {
        MaterialBindingLayout::from_shader(&self.shader).signature()
    }

    pub fn matches_sources(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.instance, &other.instance)
            && Arc::ptr_eq(&self.shader, &other.shader)
            && Arc::ptr_eq(&self.shader_asset, &other.shader_asset)
    }

    /// The words of the uniform property `key` within the instance's
    /// uniform words; `None` for a texture, an engine-owned system field, or
    /// a key no property names.
    pub fn uniform_range(&self, key: u64) -> Option<Range<usize>> {
        let property = self
            .shader
            .properties
            .iter()
            .find(|property| material_property_key(property.name()) == key)?;
        if let Some(fields) = self.shader.render.system_uniforms() {
            if property.shader_name().starts_with("_acacia_") {
                return None;
            }
            let bytes = property.uniform_range()?;
            for offset in [fields.alpha_cutoff_offset, fields.double_sided_offset] {
                if bytes.start < offset + 4 && offset < bytes.end {
                    return None;
                }
            }
        }
        let words = property.kind.uniform_word_count()?;
        let offset = (property.offset / 4) as usize;
        Some(offset..offset + words)
    }

    /// The index within the instance's textures of the texture property
    /// `key`; `None` for a uniform or a key no texture names.
    pub fn texture_index(&self, key: u64) -> Option<usize> {
        acacia_render::engine::material_instance_textures(&self.instance)
            .iter()
            .position(|texture| material_property_key(&texture.name) == key)
    }
}

pub struct AuthoredMaterialStore {
    entries: HashMap<MaterialId, AuthoredMaterialAsset>,
    revision: u64,
}

impl Resource for AuthoredMaterialStore {}

impl AuthoredMaterialStore {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            revision: 0,
        }
    }

    /// Monotonic revision bumped whenever stored authored materials change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn insert(&mut self, id: MaterialId, asset: AuthoredMaterialAsset) -> bool {
        if self
            .entries
            .get(&id)
            .is_some_and(|current| current.matches_sources(&asset))
        {
            return false;
        }
        self.revision = self.revision.wrapping_add(1);
        self.entries.insert(id, asset);
        true
    }

    pub fn get(&self, id: MaterialId) -> Option<&AuthoredMaterialAsset> {
        self.entries.get(&id)
    }

    pub fn get_mut(&mut self, id: MaterialId) -> Option<&mut AuthoredMaterialAsset> {
        let entry = self.entries.get_mut(&id)?;
        self.revision = self.revision.wrapping_add(1);
        Some(entry)
    }

    pub fn contains(&self, id: MaterialId) -> bool {
        self.entries.contains_key(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (MaterialId, &AuthoredMaterialAsset)> {
        self.entries.iter().map(|(id, asset)| (*id, asset))
    }

    pub fn retain(&mut self, mut retain: impl FnMut(MaterialId) -> bool) {
        let before = self.entries.len();
        self.entries.retain(|id, _| retain(*id));
        if self.entries.len() != before {
            self.revision = self.revision.wrapping_add(1);
        }
    }
}

impl Default for AuthoredMaterialStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/project_material/mod.rs"]
pub(crate) mod tests;
