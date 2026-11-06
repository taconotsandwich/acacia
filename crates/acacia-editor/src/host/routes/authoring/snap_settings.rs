use acacia_editor_protocol::viewport::SnapSettings;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use crate::session::EditorSession;

pub(super) fn dispatch(
    host: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    if request
        .arguments
        .get("id")
        .and_then(EditorHostValue::as_str)
        != Some("world")
    {
        return EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "Snap settings require the world viewport.",
        );
    }
    if let Some(value) = request.arguments.get("value") {
        let settings = serde_json::to_value(value).and_then(serde_json::from_value::<SnapSettings>);
        let settings = match settings {
            Ok(settings) => settings,
            Err(error) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!("Invalid snap settings: {error}"),
                );
            }
        };
        if [
            settings.move_step,
            settings.rotate_degrees,
            settings.scale_step,
        ]
        .iter()
        .any(|step| !step.is_finite() || *step <= 0.0)
        {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Snap steps must be finite and positive.",
            );
        }
        host.viewport_snapping = Some((
            settings.enabled,
            [
                settings.move_step,
                settings.rotate_degrees,
                settings.scale_step,
            ],
        ));
    }
    let settings = host.viewport_snapping.map_or_else(
        SnapSettings::default,
        |(enabled, [move_step, rotate_degrees, scale_step])| SnapSettings {
            enabled,
            move_step,
            rotate_degrees,
            scale_step,
        },
    );
    EditorHostResponse::success(Some(EditorHostValue::from_json(
        serde_json::to_value(settings).expect("validated finite snap settings"),
    )))
}
