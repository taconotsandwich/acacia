mod gpu;
mod pipeline;

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, Resource};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_render3d::MaterialId;
use acacia_shader::Shader;

use crate::{MaterialInstance, MaterialShader};

pub use gpu::{
    prepare_authored_material_gpu, AuthoredMaterialGpu, AuthoredMaterialGpuStore,
    AuthoredMaterialPipelines,
};

#[derive(Clone)]
pub struct AuthoredMaterialAsset {
    pub instance: Arc<MaterialInstance>,
    pub shader: Arc<MaterialShader>,
    pub shader_asset: Arc<Shader>,
    pub textures: Vec<Option<Handle<Texture>>>,
}

impl AuthoredMaterialAsset {
    pub fn shader_id(&self) -> AssetId {
        self.instance.shader.id()
    }

    pub fn matches_sources(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.instance, &other.instance)
            && Arc::ptr_eq(&self.shader, &other.shader)
            && Arc::ptr_eq(&self.shader_asset, &other.shader_asset)
            && self
                .textures
                .iter()
                .map(|handle| handle.as_ref().map(Handle::id))
                .eq(other
                    .textures
                    .iter()
                    .map(|handle| handle.as_ref().map(Handle::id)))
    }
}

pub struct AuthoredMaterialStore {
    entries: HashMap<MaterialId, AuthoredMaterialAsset>,
}

impl Resource for AuthoredMaterialStore {}

impl AuthoredMaterialStore {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn insert(&mut self, id: MaterialId, asset: AuthoredMaterialAsset) -> bool {
        if self
            .entries
            .get(&id)
            .is_some_and(|current| current.matches_sources(&asset))
        {
            return false;
        }
        self.entries.insert(id, asset);
        true
    }

    pub fn get(&self, id: MaterialId) -> Option<&AuthoredMaterialAsset> {
        self.entries.get(&id)
    }

    pub fn contains(&self, id: MaterialId) -> bool {
        self.entries.contains_key(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (MaterialId, &AuthoredMaterialAsset)> {
        self.entries.iter().map(|(id, asset)| (*id, asset))
    }

    pub fn retain(&mut self, mut retain: impl FnMut(MaterialId) -> bool) {
        self.entries.retain(|id, _| retain(*id));
    }
}

impl Default for AuthoredMaterialStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use acacia_core::AssetRef;
    use acacia_gpu::ShaderStages;
    use acacia_shader::VariantKey;

    use super::*;

    fn asset() -> AuthoredMaterialAsset {
        let shader_id = AssetId::new();
        AuthoredMaterialAsset {
            instance: Arc::new(MaterialInstance {
                shader: AssetRef::new(shader_id),
                shader_descriptor_digest: [3; 32],
                value_digest: [4; 32],
                uniform_words: Vec::new(),
                textures: Vec::new(),
            }),
            shader: Arc::new(MaterialShader {
                shader: AssetRef::new(AssetId::new()),
                abi_digest: [1; 32],
                interface_digest: [2; 32],
                descriptor_digest: [3; 32],
                uniform_size: 0,
                uniform_visibility: ShaderStages::empty(),
                properties: Vec::new(),
                samplers: Vec::new(),
                passes: Vec::new(),
            }),
            shader_asset: Arc::new(Shader::new(VariantKey::new(
                "project://test",
                BTreeSet::new(),
            ))),
            textures: Vec::new(),
        }
    }

    #[test]
    fn store_updates_only_when_loaded_sources_change_and_retain_removes_stale_assets() {
        let id = MaterialId(AssetId::new());
        let first = asset();
        let mut store = AuthoredMaterialStore::new();
        assert!(store.insert(id, first.clone()));
        assert!(!store.insert(id, first));

        let replacement = asset();
        assert!(store.insert(id, replacement));
        assert!(store.contains(id));
        store.retain(|_| false);
        assert!(!store.contains(id));
    }
}
