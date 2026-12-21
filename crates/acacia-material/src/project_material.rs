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
use acacia_value::Value;

use acacia_render::material::{
    MaterialInstance, MaterialProperty, MaterialPropertyKind, MaterialPropertyValueError, MaterialShader,
    material_binding_signature, material_property_key,
};

/// Error validating, reading, or applying overrides on an [`AuthoredMaterialAsset`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthoredMaterialError {
    BindingSignatureMismatch,
    OverrideBindingSignatureMismatch,
    UnknownProperty { key: u64 },
    PropertyKeyCollision { key: u64 },
    PropertyKindMismatch { name: String, actual: MaterialPropertyKind },
    OverrideKindMismatch { name: String, actual: MaterialPropertyKind },
    Value(MaterialPropertyValueError),
    ShortUniformPayload,
    ShortTexturePayload,
    MissingTexturePayload { name: String },
}

impl std::fmt::Display for AuthoredMaterialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BindingSignatureMismatch => f.write_str("material binding signature does not match its shader"),
            Self::OverrideBindingSignatureMismatch => {
                f.write_str("material override binding signature does not match its shader")
            }
            Self::UnknownProperty { key } => write!(f, "material shader has no property with key {key:#018x}"),
            Self::PropertyKeyCollision { key } => write!(f, "material shader property-key collision for {key:#018x}"),
            Self::PropertyKindMismatch { name, actual } => write!(
                f,
                "material property '{name}' is {}, not the requested value kind",
                actual.as_str()
            ),
            Self::OverrideKindMismatch { name, actual } => write!(
                f,
                "material property '{name}' is {}, not the override value kind",
                actual.as_str()
            ),
            Self::Value(error) => error.fmt(f),
            Self::ShortUniformPayload => f.write_str("material uniform payload is shorter than its shader layout"),
            Self::ShortTexturePayload => f.write_str("material texture payload is shorter than its shader layout"),
            Self::MissingTexturePayload { name } => {
                write!(f, "material instance has no texture payload for '{name}'")
            }
        }
    }
}

impl std::error::Error for AuthoredMaterialError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Value(error) => Some(error),
            _ => None,
        }
    }
}

impl From<MaterialPropertyValueError> for AuthoredMaterialError {
    fn from(error: MaterialPropertyValueError) -> Self {
        Self::Value(error)
    }
}

pub use gpu::{
    AuthoredMaterialGpu, AuthoredMaterialGpuStore, AuthoredMaterialPipelines, prepare_authored_material_gpu,
};
pub use overrides::{AuthoredMaterialOverrideReservation, AuthoredMaterialOverrideSet, AuthoredMaterialOverrideStore};
pub(crate) use pipeline::{blend_state, cull_mode};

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
        let uniform_words = instance.uniform_words.clone();
        let texture_refs = instance.textures.iter().map(|texture| texture.texture).collect();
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
        material_binding_signature(&self.shader.properties)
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
        kind: MaterialPropertyKind,
    ) -> Result<(), AuthoredMaterialError> {
        if self.binding_signature() != binding_signature {
            return Err(AuthoredMaterialError::BindingSignatureMismatch);
        }
        let property = self.property(property_key)?;
        if property.kind != kind {
            return Err(AuthoredMaterialError::PropertyKindMismatch {
                name: property.name().to_owned(),
                actual: property.kind,
            });
        }
        Ok(())
    }

    pub fn uniform(
        &self,
        binding_signature: u64,
        property_key: u64,
        kind: MaterialPropertyKind,
    ) -> Result<&[u32], AuthoredMaterialError> {
        self.validate_property(binding_signature, property_key, kind)?;
        let property = self.property(property_key)?;
        let (offset, words) = uniform_layout(property).ok_or(AuthoredMaterialError::Value(
            MaterialPropertyValueError::TextureHasNoUniformPayload,
        ))?;
        self.uniform_words
            .get(offset..offset + words)
            .ok_or(AuthoredMaterialError::ShortUniformPayload)
    }

    pub fn texture(
        &self,
        binding_signature: u64,
        property_key: u64,
    ) -> Result<AssetRef<Texture>, AuthoredMaterialError> {
        self.validate_property(binding_signature, property_key, MaterialPropertyKind::Texture)?;
        let property = self.property(property_key)?;
        let index = self.texture_index(property.name())?;
        self.texture_refs
            .get(index)
            .copied()
            .ok_or(AuthoredMaterialError::ShortTexturePayload)
    }

    pub fn apply_overrides(
        &mut self,
        overrides: Option<&AuthoredMaterialOverrideSet>,
    ) -> Result<bool, AuthoredMaterialError> {
        let requested_revision = overrides.map(AuthoredMaterialOverrideSet::revision);
        if self.applied_override_revision == requested_revision {
            return Ok(false);
        }

        self.uniform_words.clone_from(&self.instance.uniform_words);
        self.texture_refs.clear();
        self.texture_refs
            .extend(self.instance.textures.iter().map(|texture| texture.texture));
        let result = self.apply_override_values(overrides);
        self.applied_override_revision = requested_revision;
        self.runtime_revision = self.runtime_revision.wrapping_add(1).max(1);
        result.map(|()| true)
    }

    fn apply_override_values(
        &mut self,
        overrides: Option<&AuthoredMaterialOverrideSet>,
    ) -> Result<(), AuthoredMaterialError> {
        let Some(overrides) = overrides else {
            return Ok(());
        };
        if overrides.binding_signature() != self.binding_signature() {
            return Err(AuthoredMaterialError::OverrideBindingSignatureMismatch);
        }
        for (key, kind, value) in overrides.values() {
            self.validate_override_value(key, kind, value)?;
        }
        for (key, kind, value) in overrides.values() {
            let property = self.property(key)?;
            match (kind, value) {
                (MaterialPropertyKind::Texture, Value::Asset(id)) => {
                    let index = self.texture_index(property.name())?;
                    *self
                        .texture_refs
                        .get_mut(index)
                        .ok_or(AuthoredMaterialError::ShortTexturePayload)? = AssetRef::new(*id);
                }
                _ => {
                    let (words, count) = kind.pack_uniform_words(value)?;
                    let (offset, layout_count) = uniform_layout(property).ok_or(AuthoredMaterialError::Value(
                        MaterialPropertyValueError::TextureHasNoUniformPayload,
                    ))?;
                    let target = self
                        .uniform_words
                        .get_mut(offset..offset + layout_count)
                        .ok_or(AuthoredMaterialError::ShortUniformPayload)?;
                    target.copy_from_slice(&words[..count]);
                }
            }
        }
        Ok(())
    }

    fn validate_override_value(
        &self,
        key: u64,
        kind: MaterialPropertyKind,
        value: &Value,
    ) -> Result<(), AuthoredMaterialError> {
        let property = self.property(key)?;
        if kind != property.kind {
            return Err(AuthoredMaterialError::OverrideKindMismatch {
                name: property.name().to_owned(),
                actual: property.kind,
            });
        }
        kind.validate_value(value)?;
        match kind {
            MaterialPropertyKind::Texture => {
                let index = self.texture_index(property.name())?;
                if self.texture_refs.get(index).is_none() {
                    return Err(AuthoredMaterialError::ShortTexturePayload);
                }
            }
            _ => {
                let (offset, count) = uniform_layout(property).ok_or(AuthoredMaterialError::Value(
                    MaterialPropertyValueError::TextureHasNoUniformPayload,
                ))?;
                if self.uniform_words.get(offset..offset + count).is_none() {
                    return Err(AuthoredMaterialError::ShortUniformPayload);
                }
            }
        }
        Ok(())
    }

    fn property(&self, key: u64) -> Result<&MaterialProperty, AuthoredMaterialError> {
        let mut matches = self
            .shader
            .properties
            .iter()
            .filter(|property| material_property_key(property.name()) == key);
        let property = matches.next().ok_or(AuthoredMaterialError::UnknownProperty { key })?;
        if matches.next().is_some() {
            return Err(AuthoredMaterialError::PropertyKeyCollision { key });
        }
        Ok(property)
    }

    fn texture_index(&self, name: &str) -> Result<usize, AuthoredMaterialError> {
        self.instance
            .textures
            .iter()
            .position(|texture| texture.name == name)
            .ok_or_else(|| AuthoredMaterialError::MissingTexturePayload { name: name.to_owned() })
    }
}

fn uniform_layout(property: &MaterialProperty) -> Option<(usize, usize)> {
    let words = property.kind.uniform_word_count()?;
    Some(((property.offset / 4) as usize, words))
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
#[path = "tests/project_material/mod.rs"]
mod tests;
