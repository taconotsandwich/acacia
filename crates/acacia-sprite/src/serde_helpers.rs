//! Shared `NodeError`-returning field accessors used by the sprite-side
//! component descriptors. Mirrors the camera_serde / mesh_renderer_serde
//! patterns in `acacia-render`.

use acacia_node::NodeError;

pub fn field_error(component: &str, name: &str, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: component.to_string(),
        message: format!("field '{name}' {}", message.into()),
    }
}

pub fn float_field(
    component: &str,
    table: &toml::map::Map<String, toml::Value>,
    name: &str,
    default: f32,
) -> Result<f32, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    value
        .as_float()
        .map(|v| v as f32)
        .or_else(|| value.as_integer().map(|i| i as f32))
        .ok_or_else(|| field_error(component, name, "must be a float"))
}

pub fn bool_field(
    component: &str,
    table: &toml::map::Map<String, toml::Value>,
    name: &str,
    default: bool,
) -> Result<bool, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    value
        .as_bool()
        .ok_or_else(|| field_error(component, name, "must be a boolean"))
}

pub fn int_field(
    component: &str,
    table: &toml::map::Map<String, toml::Value>,
    name: &str,
    default: i64,
    min: i64,
    max: i64,
) -> Result<i64, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let value = value
        .as_integer()
        .ok_or_else(|| field_error(component, name, "must be an integer"))?;
    if !(min..=max).contains(&value) {
        return Err(field_error(
            component,
            name,
            format!("must be between {min} and {max}"),
        ));
    }
    Ok(value)
}

pub fn parse_asset_id_field(
    component: &str,
    table: &toml::map::Map<String, toml::Value>,
    name: &str,
    default: acacia_core::AssetId,
) -> Result<acacia_core::AssetId, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let Some(text) = value.as_str() else {
        return Err(field_error(component, name, "must be an asset id string"));
    };
    text.parse::<acacia_core::AssetId>()
        .map_err(|err| field_error(component, name, format!("must be a valid asset id: {err}")))
}
