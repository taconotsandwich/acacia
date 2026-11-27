use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use super::host_number;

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
