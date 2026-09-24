use std::collections::HashMap;

use acacia_core::{AssetId, AssetIdParseError};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use acacia_shader::ShaderGraphReflection;
use acacia_value::Value;
use serde::Deserialize;

use super::{PendingShaderGraphMaterial, ShaderGraphMaterial};
use crate::material::AlphaMode;

pub const SHADER_GRAPH_MATERIAL_TYPE: &str = "acacia.material.shadergraphmaterial";

#[derive(Deserialize)]
struct ShaderGraphMaterialDef {
    graph_asset: String,
    #[serde(default)]
    alpha_mode: String,
    #[serde(default)]
    double_sided: bool,
    #[serde(default)]
    properties: HashMap<String, acacia_binary::Value>,
    #[serde(default)]
    textures: HashMap<String, String>,
}

pub struct ShaderGraphMaterialLoader;

impl AssetLoader for ShaderGraphMaterialLoader {
    type Asset = ShaderGraphMaterial;

    fn load(&self, bytes: &[u8], context: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        let definition: ShaderGraphMaterialDef = decode_definition(bytes)?;
        let graph_asset = parse_asset_id(&definition.graph_asset)?;
        let reflection_id = AssetId::subasset(graph_asset, ShaderGraphReflection::SUBASSET_FRAGMENT);
        let textures = definition
            .textures
            .into_iter()
            .map(|(name, value)| {
                let id = parse_asset_id(&value)?;
                Ok((name, id))
            })
            .collect::<Result<HashMap<_, _>, AssetError>>()?;
        let alpha_mode = parse_alpha_mode(&definition.alpha_mode)?;

        let properties = definition
            .properties
            .into_iter()
            .map(|(name, value)| {
                let value = parse_property(value).ok_or_else(|| {
                    AssetError::Deserialize(format!(
                        "shader graph property '{name}' requires a number or numeric array"
                    ))
                })?;
                Ok((name, value))
            })
            .collect::<Result<HashMap<_, _>, AssetError>>()?;

        context.add_dependency(reflection_id);
        for texture in textures.values().copied() {
            context.add_dependency(texture);
        }

        Ok(ShaderGraphMaterial::pending(
            graph_asset,
            alpha_mode,
            definition.double_sided,
            PendingShaderGraphMaterial { properties, textures },
        ))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

fn decode_definition<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, AssetError> {
    let value =
        acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
    acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))
}

fn parse_property(value: acacia_binary::Value) -> Option<Value> {
    match value {
        acacia_binary::Value::Integer(value) => Some(Value::Int(value)),
        acacia_binary::Value::Float(value) => Some(Value::Float(value)),
        acacia_binary::Value::Array(values) => values
            .into_iter()
            .map(parse_property)
            .collect::<Option<Vec<_>>>()
            .map(Value::List),
        _ => None,
    }
}

fn parse_asset_id(value: &str) -> Result<AssetId, AssetError> {
    let id = value
        .parse()
        .map_err(|error: AssetIdParseError| AssetError::Deserialize(error.to_string()))?;
    if id == AssetId::NIL {
        return Err(AssetError::Deserialize("asset id cannot be nil".to_owned()));
    }
    Ok(id)
}

fn parse_alpha_mode(value: &str) -> Result<AlphaMode, AssetError> {
    match value {
        "" | "opaque" => Ok(AlphaMode::Opaque),
        "blend" => Ok(AlphaMode::Blend),
        value => {
            let Some(value) = value.strip_prefix("cutoff:") else {
                return Err(AssetError::Deserialize(format!("unknown alpha_mode: {value}")));
            };
            let cutoff = value
                .parse::<f32>()
                .map_err(|error: std::num::ParseFloatError| AssetError::Deserialize(error.to_string()))?;
            if !cutoff.is_finite() {
                return Err(AssetError::Deserialize("alpha cutoff must be finite".to_owned()));
            }
            Ok(AlphaMode::Cutoff(cutoff))
        }
    }
}

#[cfg(test)]
#[path = "../tests/shader_graph/loader/mod.rs"]
mod tests;
