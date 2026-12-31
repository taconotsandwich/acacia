use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

use super::{MaterialInstance, MaterialShader};

fn decode_material_definition<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, AssetError> {
    let value =
        acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
    acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))
}

pub struct MaterialShaderLoader;

impl AssetLoader for MaterialShaderLoader {
    type Asset = MaterialShader;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        let shader: MaterialShader = decode_material_definition(bytes)?;
        if shader.schema != super::MATERIAL_SHADER_SCHEMA {
            return Err(AssetError::Deserialize("unsupported material shader version".into()));
        }
        shader
            .validate_uniform_layout()
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        if shader.shader.is_nil() {
            return Err(AssetError::Deserialize(
                "material shader contains a nil WGSL asset reference".to_string(),
            ));
        }
        if shader.abi_digest == [0; 32] || shader.interface_digest == [0; 32] || shader.descriptor_digest == [0; 32] {
            return Err(AssetError::Deserialize(
                "material shader contains an empty build digest".to_string(),
            ));
        }

        let mut dependencies = HashSet::new();
        add_dependency_once(ctx, &mut dependencies, shader.shader.id());
        for property in &shader.properties {
            if let Some(default) = property.texture_default()
                && default != AssetId::NIL
            {
                add_dependency_once(ctx, &mut dependencies, default);
            }
        }
        Ok(shader)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

pub struct MaterialInstanceLoader;

impl AssetLoader for MaterialInstanceLoader {
    type Asset = MaterialInstance;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        let instance: MaterialInstance = decode_material_definition(bytes)?;
        if instance.schema != super::MATERIAL_INSTANCE_SCHEMA {
            return Err(AssetError::Deserialize("unsupported material instance version".into()));
        }
        if let Some(state) = instance.surface {
            state.validate().map_err(|e| AssetError::Deserialize(e.to_string()))?;
        }
        if instance.shader.is_nil() {
            return Err(AssetError::Deserialize(
                "material instance contains a nil material shader reference".to_string(),
            ));
        }
        if instance.shader_descriptor_digest == [0; 32] || instance.value_digest == [0; 32] {
            return Err(AssetError::Deserialize(
                "material instance contains an empty build digest".to_string(),
            ));
        }

        let mut dependencies = HashSet::new();
        add_dependency_once(ctx, &mut dependencies, instance.shader.id());
        for texture in &instance.textures {
            if !texture.texture.is_nil() {
                add_dependency_once(ctx, &mut dependencies, texture.texture.id());
            }
        }
        Ok(instance)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

fn add_dependency_once(ctx: &mut LoadContext, dependencies: &mut HashSet<AssetId>, id: AssetId) {
    if dependencies.insert(id) {
        ctx.add_dependency(id);
    }
}
