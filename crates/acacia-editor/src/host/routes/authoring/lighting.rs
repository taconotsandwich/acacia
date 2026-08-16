use crate::host::{
    host_vec3, object, parse_bake_directional_lights, parse_bake_point_lights, vec3_value,
};
use crate::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

impl EditorSession {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub(super) fn lighting_bake_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let probes = match request.arguments.get("probes") {
            Some(EditorHostValue::List(items)) => {
                let mut probes = Vec::with_capacity(items.len());
                for item in items {
                    match host_vec3(item) {
                        Some(probe) => probes.push(probe),
                        None => {
                            return EditorHostResponse::error(
                                EditorHostErrorKind::InvalidArguments,
                                "each 'probes' entry must be a [x, y, z] position.",
                            )
                        }
                    }
                }
                probes
            }
            _ => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "Lighting.BakeProbes requires a 'probes' list of [x, y, z] positions.",
                )
            }
        };
        let ambient = request
            .arguments
            .get("ambient")
            .and_then(host_vec3)
            .unwrap_or([0.0; 3]);
        let directionals = match parse_bake_directional_lights(request) {
            Ok(lights) => lights,
            Err(response) => return response,
        };
        let points = match parse_bake_point_lights(request) {
            Ok(lights) => lights,
            Err(response) => return response,
        };
        let samples = acacia_light3d::bake_light_probes(ambient, &directionals, &points, &probes);
        let list = samples
            .into_iter()
            .map(|sample| {
                object([
                    ("position", vec3_value(sample.position)),
                    ("irradiance", vec3_value(sample.irradiance)),
                ])
            })
            .collect::<Vec<_>>();
        EditorHostResponse::success(Some(EditorHostValue::List(list)))
    }
}
