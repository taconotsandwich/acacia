use acacia_editor_protocol::routes::AuthoringRoute;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use acacia_terrain::terrain2d::{outline, ShapePoint};
use glam::Vec2;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

pub(super) fn answer(route: AuthoringRoute, request: &EditorHostRequest) -> EditorHostResponse {
    match query(route, request) {
        Ok(value) => EditorHostResponse::success(Some(EditorHostValue::from_json(value))),
        Err(message) => EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message),
    }
}

fn query(route: AuthoringRoute, request: &EditorHostRequest) -> Result<Value, String> {
    match route {
        AuthoringRoute::AuthoringShapeOutlineCompute => {
            let points = points(request)?;
            let mut result = Vec::new();
            outline::compute(
                &points,
                arg(request, "openEnded")?,
                detail(request)?,
                &mut result,
            );
            Ok(json!(result))
        }
        AuthoringRoute::AuthoringShapeOutlineEvaluate => {
            let points = points(request)?;
            let result = outline::evaluate(
                &points,
                arg(request, "openEnded")?,
                arg(request, "segment")?,
                parameter(request)?,
            )
            .ok_or("shape segment index is out of range")?;
            Ok(json!(result))
        }
        AuthoringRoute::AuthoringShapeOutlineFindNearest => {
            let points = points(request)?;
            let position: Vec2 = arg(request, "position")?;
            if !position.is_finite() {
                return Err("shape query position must be finite".into());
            }
            let nearest = outline::find_nearest(
                &points,
                arg(request, "openEnded")?,
                detail(request)?,
                position,
            );
            Ok(match nearest {
                Some(hit) => {
                    json!({"found": true, "segment": hit.segment, "t": hit.t, "distance": hit.distance})
                }
                None => json!({"found": false, "segment": -1, "t": 0.0, "distance": 0.0}),
            })
        }
        AuthoringRoute::AuthoringShapeOutlineSplit => {
            let start: ShapePoint = arg(request, "start")?;
            let end: ShapePoint = arg(request, "end")?;
            start.validate().map_err(|error| error.to_string())?;
            end.validate().map_err(|error| error.to_string())?;
            let (start, inserted, end) = outline::split(start, end, parameter(request)?);
            Ok(json!([start, inserted, end]))
        }
        AuthoringRoute::AuthoringShapeOutlineIsClockwise => {
            let vertices: Vec<Vec2> = arg(request, "outline")?;
            if vertices.iter().any(|point| !point.is_finite()) {
                return Err("shape outline coordinates must be finite".into());
            }
            Ok(json!(outline::is_clockwise(&vertices)))
        }
        _ => Err("not a shape outline query".into()),
    }
}

fn arg<T: DeserializeOwned>(request: &EditorHostRequest, name: &str) -> Result<T, String> {
    let value = request
        .arguments
        .get(name)
        .ok_or_else(|| format!("missing '{name}'"))?;
    let json = serde_json::to_value(value).map_err(|error| error.to_string())?;
    serde_json::from_value(json).map_err(|error| format!("invalid '{name}': {error}"))
}

fn points(request: &EditorHostRequest) -> Result<Vec<ShapePoint>, String> {
    let points: Vec<ShapePoint> = arg(request, "points")?;
    for point in &points {
        point.validate().map_err(|error| error.to_string())?;
    }
    Ok(points)
}

fn detail(request: &EditorHostRequest) -> Result<u32, String> {
    Ok(arg::<i32>(request, "detail")?.clamp(1, 64) as u32)
}

fn parameter(request: &EditorHostRequest) -> Result<f32, String> {
    let value: f32 = arg(request, "t")?;
    if !value.is_finite() {
        return Err("shape parameter must be finite".into());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_editor_protocol::routes::api;

    fn request(api: &str, fields: Value) -> EditorHostRequest {
        let mut request = EditorHostRequest::new(api);
        for (name, value) in fields.as_object().unwrap() {
            request = request.with_argument(name, EditorHostValue::from_json(value.clone()));
        }
        request
    }

    #[test]
    fn shape_queries_reject_invalid_points_and_segments() {
        let valid = ShapePoint::linear(Vec2::ZERO);
        for (field, value) in [
            ("height", json!(-1)),
            ("mode", json!("unknown")),
            ("position", json!([0])),
        ] {
            let mut point = json!(valid);
            point[field] = value;
            let query = request(
                api::AUTHORING_SHAPE_OUTLINE_COMPUTE,
                json!({"points": [point, valid], "openEnded": true, "detail": 16}),
            );
            let response = answer(AuthoringRoute::AuthoringShapeOutlineCompute, &query);
            assert_eq!(
                response.error.unwrap().kind,
                EditorHostErrorKind::InvalidArguments
            );
        }
        let query = request(
            api::AUTHORING_SHAPE_OUTLINE_EVALUATE,
            json!({"points": [valid, valid], "openEnded": true, "segment": 1, "t": 0.5}),
        );
        let response = answer(AuthoringRoute::AuthoringShapeOutlineEvaluate, &query);
        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }

    #[test]
    fn shape_queries_clamp_detail_and_preserve_empty_outline_semantics() {
        let start = ShapePoint::curved(
            Vec2::ZERO,
            Vec2::ZERO,
            Vec2::Y,
            acacia_terrain::terrain2d::ShapeTangentMode::Broken,
        );
        let end = ShapePoint::linear(Vec2::X);
        for detail in [-10, 1000] {
            let query = request(
                api::AUTHORING_SHAPE_OUTLINE_COMPUTE,
                json!({"points": [start, end], "openEnded": true, "detail": detail}),
            );
            let response = answer(AuthoringRoute::AuthoringShapeOutlineCompute, &query);
            assert!(response.is_success(), "{response:?}");
            let mut expected = Vec::new();
            outline::compute(
                &[start, end],
                true,
                detail.clamp(1, 64) as u32,
                &mut expected,
            );
            assert_eq!(
                response.value,
                Some(EditorHostValue::from_json(json!(expected)))
            );
        }
        let query = request(
            api::AUTHORING_SHAPE_OUTLINE_COMPUTE,
            json!({"points": [start, end], "openEnded": false, "detail": 16}),
        );
        assert_eq!(
            answer(AuthoringRoute::AuthoringShapeOutlineCompute, &query).value,
            Some(EditorHostValue::List(Vec::new()))
        );
    }
}
