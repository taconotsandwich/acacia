mod loader;
mod pipeline;
mod value;

use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{Asset, AssetId, MaterialPipelineKind, Resource};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_shader::{ShaderGraphMaster, ShaderGraphReflection, ShaderGraphTexture, ShaderGraphUniform, VariantKey};
use acacia_value::Value;

use crate::engine::MaterialEngine;
use crate::material::{Material, MaterialPassInfo, MaterialPassMask};
use acacia_core::AlphaMode;

pub use loader::{SHADER_GRAPH_MATERIAL_TYPE, ShaderGraphMaterialLoader};
pub(crate) use pipeline::{GraphPipelineLayouts, prepare_graph_pipeline};
use value::encode_property;

#[derive(Clone, Debug)]
pub struct PendingShaderGraphMaterial {
    pub properties: HashMap<String, Value>,
    pub textures: HashMap<String, AssetId>,
}

#[derive(Clone, Debug)]
pub struct ShaderGraphMaterial {
    graph_asset: AssetId,
    reflection: Option<Arc<ShaderGraphReflection>>,
    uniform_blob: Vec<u8>,
    textures: HashMap<String, Handle<Texture>>,
    pub alpha_mode: AlphaMode,
    pub double_sided: bool,
    pub pending: Option<PendingShaderGraphMaterial>,
}

impl Resource for ShaderGraphMaterial {}
impl Asset for ShaderGraphMaterial {
    const TYPE_NAME: &'static str = "acacia.material.shadergraphmaterial";
}

impl ShaderGraphMaterial {
    pub fn pending(
        graph_asset: AssetId,
        alpha_mode: AlphaMode,
        double_sided: bool,
        pending: PendingShaderGraphMaterial,
    ) -> Self {
        Self {
            graph_asset,
            reflection: None,
            uniform_blob: Vec::new(),
            textures: HashMap::new(),
            alpha_mode,
            double_sided,
            pending: Some(pending),
        }
    }

    pub fn resolve(
        &self,
        reflection: Arc<ShaderGraphReflection>,
        textures: HashMap<String, Handle<Texture>>,
    ) -> Result<Self, String> {
        if reflection.master == ShaderGraphMaster::Pbr && self.alpha_mode == AlphaMode::Blend {
            return Err(
                "blended PBR shader graphs are unsupported; use an unlit master or an opaque alpha mode".to_owned(),
            );
        }
        let uniform_size = usize::try_from(reflection.uniform_size)
            .map_err(|_| "shader graph uniform size exceeds usize".to_owned())?;
        if reflection.uniform_defaults.len() != uniform_size {
            return Err(format!(
                "shader graph reflection has {} default bytes for a {} byte uniform buffer",
                reflection.uniform_defaults.len(),
                reflection.uniform_size
            ));
        }
        let effective_textures = self.effective_texture_assets(&reflection)?;
        for (name, handle) in &textures {
            if reflection.texture(name).is_none() {
                return Err(format!("shader graph has no texture property '{name}'"));
            }
            let expected = effective_textures
                .get(name)
                .ok_or_else(|| format!("shader graph texture property '{name}' has no configured asset"))?;
            if handle.id() != *expected {
                return Err(format!(
                    "shader graph texture property '{name}' requires asset '{expected}', found '{}'",
                    handle.id()
                ));
            }
        }
        for (name, expected) in &effective_textures {
            if !textures.contains_key(name) {
                return Err(format!(
                    "shader graph texture property '{name}' requires asset '{expected}'"
                ));
            }
        }

        let mut resolved = Self {
            graph_asset: self.graph_asset,
            uniform_blob: reflection.uniform_defaults.clone(),
            reflection: Some(reflection),
            textures,
            alpha_mode: self.alpha_mode,
            double_sided: self.double_sided,
            pending: None,
        };
        if let Some(pending) = &self.pending {
            for (name, value) in &pending.properties {
                resolved.set_property_value(name, value)?;
            }
        }
        Ok(resolved)
    }

    pub(crate) fn effective_texture_assets(
        &self,
        reflection: &ShaderGraphReflection,
    ) -> Result<HashMap<String, AssetId>, String> {
        if let Some(pending) = &self.pending {
            for name in pending.textures.keys() {
                if reflection.texture(name).is_none() {
                    return Err(format!("shader graph has no texture property '{name}'"));
                }
            }
        }

        let mut effective = HashMap::new();
        for texture in &reflection.textures {
            let asset = self
                .pending
                .as_ref()
                .and_then(|pending| pending.textures.get(&texture.name).copied())
                .or(texture.default_asset);
            if let Some(asset) = asset {
                if asset == AssetId::NIL {
                    return Err(format!(
                        "shader graph texture property '{}' has a nil asset id",
                        texture.name
                    ));
                }
                effective.insert(texture.name.clone(), asset);
            }
        }
        Ok(effective)
    }

    pub fn graph_asset(&self) -> AssetId {
        self.graph_asset
    }

    pub fn shader_key(&self) -> VariantKey {
        VariantKey::new(format!("project://{}", self.graph_asset), Default::default())
    }

    pub fn reflection_id(&self) -> AssetId {
        AssetId::subasset(self.graph_asset, ShaderGraphReflection::SUBASSET_FRAGMENT)
    }

    pub fn reflection(&self) -> Option<&ShaderGraphReflection> {
        self.reflection.as_deref()
    }

    pub fn is_ready(&self) -> bool {
        self.reflection.is_some() && self.pending.is_none()
    }

    pub fn uniform_bytes(&self) -> &[u8] {
        &self.uniform_blob
    }

    pub fn uniform(&self, name: &str) -> Option<&ShaderGraphUniform> {
        self.reflection()?.uniform(name)
    }

    pub fn texture(&self, name: &str) -> Option<&ShaderGraphTexture> {
        self.reflection()?.texture(name)
    }

    pub fn texture_handle(&self, name: &str) -> Option<&Handle<Texture>> {
        self.textures.get(name)
    }

    pub fn textures(&self) -> &HashMap<String, Handle<Texture>> {
        &self.textures
    }

    pub fn set_texture(&mut self, name: &str, handle: Handle<Texture>) -> Result<(), String> {
        if self.texture(name).is_none() {
            return Err(format!("shader graph has no texture property '{name}'"));
        }
        self.textures.insert(name.to_owned(), handle);
        Ok(())
    }

    pub fn set_property_value(&mut self, name: &str, value: &Value) -> Result<(), String> {
        let reflection = self
            .reflection()
            .ok_or_else(|| "shader graph material is not resolved".to_owned())?;
        let property_type = if let Some(field) = reflection.uniform(name) {
            field.property_type
        } else if let Some(texture) = reflection.texture(name) {
            texture.property_type
        } else {
            return Err(format!("shader graph has no property '{name}'"));
        };
        let bytes = encode_property(value, name, property_type)?;
        self.set_uniform_bytes(name, &bytes)
    }

    pub fn set_uniform_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let field = self
            .uniform(name)
            .ok_or_else(|| format!("shader graph has no uniform property '{name}'"))?;
        if bytes.len() != field.size as usize {
            return Err(format!(
                "shader graph property '{name}' is {} bytes, but the value is {} bytes",
                field.size,
                bytes.len()
            ));
        }
        let start = field.offset as usize;
        let end = start
            .checked_add(bytes.len())
            .filter(|end| *end <= self.uniform_blob.len())
            .ok_or_else(|| format!("shader graph property '{name}' exceeds its uniform buffer"))?;
        self.uniform_blob[start..end].copy_from_slice(bytes);
        Ok(())
    }

    pub fn get_uniform_bytes(&self, name: &str) -> Result<&[u8], String> {
        let field = self
            .uniform(name)
            .ok_or_else(|| format!("shader graph has no uniform property '{name}'"))?;
        let start = field.offset as usize;
        let end = start
            .checked_add(field.size as usize)
            .filter(|end| *end <= self.uniform_blob.len())
            .ok_or_else(|| format!("shader graph property '{name}' exceeds its uniform buffer"))?;
        Ok(&self.uniform_blob[start..end])
    }

    pub fn uses_blend_pipeline(&self) -> bool {
        self.alpha_mode == AlphaMode::Blend
            && self
                .reflection()
                .is_some_and(|reflection| reflection.master == ShaderGraphMaster::Unlit)
    }
}

impl MaterialEngine for ShaderGraphMaterial {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn pipeline_kind(&self) -> MaterialPipelineKind {
        match self.reflection().map(|reflection| reflection.master) {
            Some(ShaderGraphMaster::Pbr) => MaterialPipelineKind::Pbr,
            Some(ShaderGraphMaster::Unlit) | None => MaterialPipelineKind::Unlit,
        }
    }

    fn pass_info(&self) -> MaterialPassInfo {
        let (pipeline, passes) = match self.reflection().map(|reflection| reflection.master) {
            Some(ShaderGraphMaster::Pbr) if self.alpha_mode != AlphaMode::Blend => {
                (MaterialPipelineKind::Pbr, MaterialPassMask::GBUFFER)
            }
            Some(ShaderGraphMaster::Unlit) if self.alpha_mode == AlphaMode::Blend => (
                MaterialPipelineKind::Unlit,
                MaterialPassMask::FORWARD.union(MaterialPassMask::TRANSPARENT),
            ),
            Some(ShaderGraphMaster::Unlit) => (MaterialPipelineKind::Unlit, MaterialPassMask::FORWARD),
            Some(ShaderGraphMaster::Pbr) | None => (MaterialPipelineKind::Unlit, MaterialPassMask::NONE),
        };
        MaterialPassInfo {
            pipeline,
            alpha_mode: self.alpha_mode,
            passes,
        }
    }
}

impl Material for ShaderGraphMaterial {
    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    fn double_sided(&self) -> bool {
        self.double_sided
    }
}

#[cfg(test)]
#[path = "tests/shader_graph/mod.rs"]
mod tests;
