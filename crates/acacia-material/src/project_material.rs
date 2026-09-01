mod gpu;
mod overrides;
mod pipeline;

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, AssetRef, Resource};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_render3d::MaterialId;
use acacia_shader::Shader;

use crate::{MaterialInstance, MaterialShader};

pub use gpu::{
    prepare_authored_material_gpu, AuthoredMaterialGpu, AuthoredMaterialGpuStore,
    AuthoredMaterialPipelines,
};
use overrides::AuthoredMaterialOverrideValue;
pub use overrides::{
    AuthoredMaterialOverrideSet, AuthoredMaterialOverrideStore, AuthoredMaterialPropertyKind,
};

#[derive(Clone)]
pub struct AuthoredMaterialAsset {
    pub instance: Arc<MaterialInstance>,
    pub shader: Arc<MaterialShader>,
    pub shader_asset: Arc<Shader>,
    pub uniform_words: Vec<u32>,
    pub texture_refs: Vec<AssetRef<Texture>>,
    pub textures: Vec<Option<Handle<Texture>>>,
    runtime_revision: u64,
    applied_override_revision: Option<u64>,
}

impl AuthoredMaterialAsset {
    pub fn new(
        instance: Arc<MaterialInstance>,
        shader: Arc<MaterialShader>,
        shader_asset: Arc<Shader>,
        textures: Vec<Option<Handle<Texture>>>,
    ) -> Self {
        let uniform_words = instance.uniform_words.clone();
        let texture_refs = instance
            .textures
            .iter()
            .map(|texture| texture.texture)
            .collect();
        Self {
            instance,
            shader,
            shader_asset,
            uniform_words,
            texture_refs,
            textures,
            runtime_revision: 0,
            applied_override_revision: None,
        }
    }

    pub fn shader_id(&self) -> AssetId {
        self.instance.shader.id()
    }

    pub fn binding_signature(&self) -> u64 {
        crate::material_binding_signature(&self.shader.properties)
    }

    pub fn runtime_revision(&self) -> u64 {
        self.runtime_revision
    }

    pub fn matches_sources(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.instance, &other.instance)
            && Arc::ptr_eq(&self.shader, &other.shader)
            && Arc::ptr_eq(&self.shader_asset, &other.shader_asset)
    }

    pub fn validate_property(
        &self,
        binding_signature: u64,
        property_key: u64,
        kind: AuthoredMaterialPropertyKind,
    ) -> Result<(), String> {
        if self.binding_signature() != binding_signature {
            return Err("material binding signature does not match its shader".to_string());
        }
        let property = self.property(property_key)?;
        if !kind.matches(property) {
            return Err(format!(
                "material property '{}' is {}, not the requested value kind",
                property.name(),
                property.kind_name()
            ));
        }
        Ok(())
    }

    pub fn uniform(
        &self,
        binding_signature: u64,
        property_key: u64,
        kind: AuthoredMaterialPropertyKind,
    ) -> Result<&[u32], String> {
        self.validate_property(binding_signature, property_key, kind)?;
        let property = self.property(property_key)?;
        let (offset, words) = uniform_layout(property)
            .ok_or_else(|| "texture property has no uniform payload".to_string())?;
        self.uniform_words
            .get(offset..offset + words)
            .ok_or_else(|| "material uniform payload is shorter than its shader layout".to_string())
    }

    pub fn texture(
        &self,
        binding_signature: u64,
        property_key: u64,
    ) -> Result<AssetRef<Texture>, String> {
        self.validate_property(
            binding_signature,
            property_key,
            AuthoredMaterialPropertyKind::Texture2d,
        )?;
        let property = self.property(property_key)?;
        let index = self.texture_index(property.name())?;
        self.texture_refs
            .get(index)
            .copied()
            .ok_or_else(|| "material texture payload is shorter than its shader layout".to_string())
    }

    pub fn apply_overrides(
        &mut self,
        overrides: Option<&AuthoredMaterialOverrideSet>,
    ) -> Result<bool, String> {
        let requested_revision = overrides.map(AuthoredMaterialOverrideSet::revision);
        if self.applied_override_revision == requested_revision {
            return Ok(false);
        }

        self.uniform_words.clone_from(&self.instance.uniform_words);
        self.texture_refs = self
            .instance
            .textures
            .iter()
            .map(|texture| texture.texture)
            .collect();
        let result = self.apply_override_values(overrides);
        self.applied_override_revision = requested_revision;
        self.runtime_revision = self.runtime_revision.wrapping_add(1).max(1);
        result.map(|()| true)
    }

    fn apply_override_values(
        &mut self,
        overrides: Option<&AuthoredMaterialOverrideSet>,
    ) -> Result<(), String> {
        let Some(overrides) = overrides else {
            return Ok(());
        };
        if overrides.binding_signature() != self.binding_signature() {
            return Err(
                "material override binding signature does not match its shader".to_string(),
            );
        }
        for (key, value) in overrides.values() {
            self.validate_override_value(key, value)?;
        }
        for (key, value) in overrides.values() {
            let property = self.property(key)?.clone();
            match value {
                AuthoredMaterialOverrideValue::Uniform { words, .. } => {
                    let (offset, count) = uniform_layout(&property)
                        .ok_or_else(|| "texture property has no uniform payload".to_string())?;
                    self.uniform_words
                        .get_mut(offset..offset + count)
                        .ok_or_else(|| {
                            "material uniform payload is shorter than its shader layout".to_string()
                        })?
                        .copy_from_slice(words);
                }
                AuthoredMaterialOverrideValue::Texture2d(texture) => {
                    let index = self.texture_index(property.name())?;
                    *self.texture_refs.get_mut(index).ok_or_else(|| {
                        "material texture payload is shorter than its shader layout".to_string()
                    })? = *texture;
                }
            }
        }
        Ok(())
    }

    fn validate_override_value(
        &self,
        key: u64,
        value: &AuthoredMaterialOverrideValue,
    ) -> Result<(), String> {
        let property = self.property(key)?;
        match value {
            AuthoredMaterialOverrideValue::Uniform { kind, words } => {
                if !kind.matches(property) {
                    return Err(format!(
                        "material property '{}' is {}, not the override value kind",
                        property.name(),
                        property.kind_name()
                    ));
                }
                let expected = kind.uniform_word_count().unwrap_or(0);
                if words.len() != expected {
                    return Err(format!(
                        "material property '{}' requires {expected} uniform words, got {}",
                        property.name(),
                        words.len()
                    ));
                }
                let (offset, count) = uniform_layout(property)
                    .ok_or_else(|| "texture property has no uniform payload".to_string())?;
                if self.uniform_words.get(offset..offset + count).is_none() {
                    return Err(
                        "material uniform payload is shorter than its shader layout".to_string()
                    );
                }
            }
            AuthoredMaterialOverrideValue::Texture2d(_) => {
                if !matches!(property, crate::MaterialProperty::Texture2d { .. }) {
                    return Err(format!(
                        "material property '{}' is {}, not texture2d",
                        property.name(),
                        property.kind_name()
                    ));
                }
                let index = self.texture_index(property.name())?;
                if self.texture_refs.get(index).is_none() {
                    return Err(
                        "material texture payload is shorter than its shader layout".to_string()
                    );
                }
            }
        }
        Ok(())
    }

    fn property(&self, key: u64) -> Result<&crate::MaterialProperty, String> {
        let mut matches = self
            .shader
            .properties
            .iter()
            .filter(|property| crate::material_property_key(property.name()) == key);
        let property = matches
            .next()
            .ok_or_else(|| format!("material shader has no property with key {key:#018x}"))?;
        if matches.next().is_some() {
            return Err(format!(
                "material shader property-key collision for {key:#018x}"
            ));
        }
        Ok(property)
    }

    fn texture_index(&self, name: &str) -> Result<usize, String> {
        self.instance
            .textures
            .iter()
            .position(|texture| texture.name == name)
            .ok_or_else(|| format!("material instance has no texture payload for '{name}'"))
    }
}

fn uniform_layout(property: &crate::MaterialProperty) -> Option<(usize, usize)> {
    let (offset, words) = match property {
        crate::MaterialProperty::Float { offset, .. }
        | crate::MaterialProperty::Sint { offset, .. }
        | crate::MaterialProperty::Uint { offset, .. }
        | crate::MaterialProperty::Bool { offset, .. } => (*offset, 1),
        crate::MaterialProperty::Vec2 { offset, .. } => (*offset, 2),
        crate::MaterialProperty::Vec3 { offset, .. } => (*offset, 3),
        crate::MaterialProperty::Vec4 { offset, .. }
        | crate::MaterialProperty::Color { offset, .. } => (*offset, 4),
        crate::MaterialProperty::Texture2d { .. } => return None,
    };
    Some(((offset / 4) as usize, words))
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

    pub fn get_mut(&mut self, id: MaterialId) -> Option<&mut AuthoredMaterialAsset> {
        self.entries.get_mut(&id)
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
    use crate::{MaterialInstanceTexture, MaterialProperty, MaterialTextureColorSpace};

    fn asset() -> AuthoredMaterialAsset {
        let shader_id = AssetId::new();
        AuthoredMaterialAsset::new(
            Arc::new(MaterialInstance {
                shader: AssetRef::new(shader_id),
                shader_descriptor_digest: [3; 32],
                value_digest: [4; 32],
                uniform_words: Vec::new(),
                textures: Vec::new(),
            }),
            Arc::new(MaterialShader {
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
            Arc::new(Shader::new(VariantKey::new(
                "project://test",
                BTreeSet::new(),
            ))),
            Vec::new(),
        )
    }

    fn override_asset() -> (AuthoredMaterialAsset, AssetRef<Texture>, AssetRef<Texture>) {
        let shader_id = AssetId::new();
        let original_texture = AssetRef::new(AssetId::new());
        let replacement_texture = AssetRef::new(AssetId::new());
        let properties = vec![
            MaterialProperty::Float {
                name: "roughness".to_string(),
                offset: 0,
                default: 0.25,
            },
            MaterialProperty::Texture2d {
                name: "surface_texture".to_string(),
                binding: 2,
                sampler_binding: 3,
                visibility: ShaderStages::FRAGMENT,
                color_space: MaterialTextureColorSpace::Srgb,
                default: original_texture,
            },
        ];
        let asset = AuthoredMaterialAsset::new(
            Arc::new(MaterialInstance {
                shader: AssetRef::new(shader_id),
                shader_descriptor_digest: [3; 32],
                value_digest: [4; 32],
                uniform_words: vec![0.25f32.to_bits()],
                textures: vec![MaterialInstanceTexture {
                    name: "surface_texture".to_string(),
                    binding: 2,
                    sampler_binding: 3,
                    color_space: MaterialTextureColorSpace::Srgb,
                    texture: original_texture,
                }],
            }),
            Arc::new(MaterialShader {
                shader: AssetRef::new(AssetId::new()),
                abi_digest: [1; 32],
                interface_digest: [2; 32],
                descriptor_digest: [3; 32],
                uniform_size: 4,
                uniform_visibility: ShaderStages::FRAGMENT,
                properties,
                samplers: Vec::new(),
                passes: Vec::new(),
            }),
            Arc::new(Shader::new(VariantKey::new(
                "project://override-test",
                BTreeSet::new(),
            ))),
            vec![None],
        );
        (asset, original_texture, replacement_texture)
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

    #[test]
    fn typed_overrides_apply_and_clear_back_to_baked_values() {
        let (mut asset, original_texture, replacement_texture) = override_asset();
        let material = MaterialId(AssetId::new());
        let signature = asset.binding_signature();
        let roughness = crate::material_property_key("roughness");
        let surface_texture = crate::material_property_key("surface_texture");
        let mut overrides = AuthoredMaterialOverrideStore::new();

        overrides
            .set_uniform(
                material,
                signature,
                roughness,
                AuthoredMaterialPropertyKind::Float,
                &[0.75f32.to_bits()],
            )
            .unwrap();
        overrides
            .set_texture(material, signature, surface_texture, replacement_texture)
            .unwrap();

        assert!(asset.apply_overrides(overrides.get(material)).unwrap());
        assert_eq!(
            asset
                .uniform(signature, roughness, AuthoredMaterialPropertyKind::Float)
                .unwrap(),
            &[0.75f32.to_bits()]
        );
        assert_eq!(
            asset.texture(signature, surface_texture).unwrap(),
            replacement_texture
        );
        assert!(!asset.apply_overrides(overrides.get(material)).unwrap());

        assert!(overrides.clear(material, signature).unwrap());
        assert!(asset.apply_overrides(overrides.get(material)).unwrap());
        assert_eq!(
            asset
                .uniform(signature, roughness, AuthoredMaterialPropertyKind::Float)
                .unwrap(),
            &[0.25f32.to_bits()]
        );
        assert_eq!(
            asset.texture(signature, surface_texture).unwrap(),
            original_texture
        );
    }

    #[test]
    fn override_validation_rejects_wrong_kind_and_short_baked_payload() {
        let (mut asset, _, _) = override_asset();
        let material = MaterialId(AssetId::new());
        let signature = asset.binding_signature();
        let roughness = crate::material_property_key("roughness");
        let mut overrides = AuthoredMaterialOverrideStore::new();

        overrides
            .set_uniform(
                material,
                signature,
                roughness,
                AuthoredMaterialPropertyKind::Vec2,
                &[0, 0],
            )
            .unwrap();
        assert!(asset
            .apply_overrides(overrides.get(material))
            .unwrap_err()
            .contains("not the override value kind"));

        let (mut asset, _, _) = override_asset();
        Arc::make_mut(&mut asset.instance).uniform_words.clear();
        asset.uniform_words.clear();
        let mut overrides = AuthoredMaterialOverrideStore::new();
        overrides
            .set_uniform(
                material,
                signature,
                roughness,
                AuthoredMaterialPropertyKind::Float,
                &[0.5f32.to_bits()],
            )
            .unwrap();
        assert!(asset
            .apply_overrides(overrides.get(material))
            .unwrap_err()
            .contains("uniform payload is shorter"));
    }

    #[test]
    fn pending_override_replaces_a_stale_shader_schema() {
        let material = MaterialId(AssetId::new());
        let property = crate::material_property_key("roughness");
        let mut overrides = AuthoredMaterialOverrideStore::new();

        overrides
            .set_uniform(
                material,
                1,
                property,
                AuthoredMaterialPropertyKind::Float,
                &[0.25f32.to_bits()],
            )
            .unwrap();
        overrides
            .set_uniform(
                material,
                2,
                property,
                AuthoredMaterialPropertyKind::Float,
                &[0.75f32.to_bits()],
            )
            .unwrap();

        let current = overrides.get(material).unwrap();
        assert_eq!(current.binding_signature(), 2);
        assert_eq!(
            current
                .uniform(property, AuthoredMaterialPropertyKind::Float)
                .unwrap(),
            &[0.75f32.to_bits()]
        );
    }
}
