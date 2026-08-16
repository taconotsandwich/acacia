use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use super::host_number;

/// Coerce a host value to a 3-component vector (a list of exactly 3 numbers).
#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(crate) fn host_vec3(value: &EditorHostValue) -> Option<[f32; 3]> {
    match value {
        EditorHostValue::List(items) if items.len() == 3 => {
            let mut out = [0.0f32; 3];
            for (index, item) in items.iter().enumerate() {
                out[index] = host_number(item)? as f32;
            }
            Some(out)
        }
        _ => None,
    }
}

/// Coerce a host value to a 4-component vector (a list of exactly 4 numbers).
#[cfg(feature = "editor-package-acacia-rendering")]
#[cfg(feature = "editor-package-acacia-graph")]
pub(crate) fn host_vec4(value: &EditorHostValue) -> Option<[f32; 4]> {
    match value {
        EditorHostValue::List(items) if items.len() == 4 => {
            let mut out = [0.0f32; 4];
            for (index, item) in items.iter().enumerate() {
                out[index] = host_number(item)? as f32;
            }
            Some(out)
        }
        _ => None,
    }
}

/// Encode a 3-component vector as a host list value.
#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(crate) fn vec3_value(value: [f32; 3]) -> EditorHostValue {
    EditorHostValue::List(
        [
            EditorHostValue::F64(value[0] as f64),
            EditorHostValue::F64(value[1] as f64),
            EditorHostValue::F64(value[2] as f64),
        ]
        .into(),
    )
}

/// Parse the optional `directionalLights` argument for a lighting bake.
#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(crate) fn parse_bake_directional_lights(
    request: &EditorHostRequest,
) -> Result<Vec<acacia_light3d::BakeDirectionalLight>, EditorHostResponse> {
    let mut lights = Vec::new();
    if let Some(EditorHostValue::List(items)) = request.arguments.get("directionalLights") {
        for item in items {
            let EditorHostValue::Object(fields) = item else {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "'directionalLights' entries must be objects { color, intensity }.",
                ));
            };
            let color = fields.get("color").and_then(host_vec3).unwrap_or([1.0; 3]);
            let intensity = fields.get("intensity").and_then(host_number).unwrap_or(1.0) as f32;
            lights.push(acacia_light3d::BakeDirectionalLight { color, intensity });
        }
    }
    Ok(lights)
}

/// Parse the optional `pointLights` argument for a lighting bake.
#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(crate) fn parse_bake_point_lights(
    request: &EditorHostRequest,
) -> Result<Vec<acacia_light3d::BakePointLight>, EditorHostResponse> {
    let mut lights = Vec::new();
    if let Some(EditorHostValue::List(items)) = request.arguments.get("pointLights") {
        for item in items {
            let EditorHostValue::Object(fields) = item else {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "'pointLights' entries must be objects { position, color, intensity, range }.",
                ));
            };
            let position = fields.get("position").and_then(host_vec3).ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "each point light needs a 'position' [x, y, z].",
                )
            })?;
            let color = fields.get("color").and_then(host_vec3).unwrap_or([1.0; 3]);
            let intensity = fields.get("intensity").and_then(host_number).unwrap_or(1.0) as f32;
            let range = fields.get("range").and_then(host_number).unwrap_or(0.0) as f32;
            lights.push(acacia_light3d::BakePointLight {
                position,
                color,
                intensity,
                range,
            });
        }
    }
    Ok(lights)
}

#[cfg(feature = "editor-package-acacia-rendering")]
pub(crate) fn optional_color_arg(
    request: &EditorHostRequest,
    name: &str,
) -> Result<Option<[f32; 4]>, EditorHostResponse> {
    let Some(value) = request.arguments.get(name) else {
        return Ok(None);
    };
    let EditorHostValue::List(items) = value else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Argument '{name}' must be a list of 4 numbers (RGBA)."),
        ));
    };
    if items.len() != 4 {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Argument '{name}' must contain exactly 4 numbers (RGBA)."),
        ));
    }
    let mut color = [0.0f32; 4];
    for (index, item) in items.iter().enumerate() {
        let Some(component) = host_number(item) else {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Argument '{name}' contains a non-number component."),
            ));
        };
        color[index] = component as f32;
    }
    Ok(Some(color))
}
