use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use super::host_number;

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
