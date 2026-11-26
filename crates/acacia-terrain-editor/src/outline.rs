use crate::routes::Terrain2DRoute;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use acacia_terrain::terrain2d::{ShapePoint, outline};
use glam::Vec2;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub(crate) fn answer(route: Terrain2DRoute, request: &EditorHostRequest) -> EditorHostResponse {
    match query(route, request) {
        Ok(value) => EditorHostResponse::success(Some(EditorHostValue::from_json(value))),
        Err(message) => EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message),
    }
}

fn query(route: Terrain2DRoute, request: &EditorHostRequest) -> Result<Value, String> {
    match route {
        Terrain2DRoute::ShapeOutlineCompute => {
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
        Terrain2DRoute::ShapeOutlineEvaluate => {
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
        Terrain2DRoute::ShapeOutlineFindNearest => {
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
        Terrain2DRoute::ShapeOutlineSplit => {
            let start: ShapePoint = arg(request, "start")?;
            let end: ShapePoint = arg(request, "end")?;
            start.validate().map_err(|error| error.to_string())?;
            end.validate().map_err(|error| error.to_string())?;
            let (start, inserted, end) = outline::split(start, end, parameter(request)?);
            Ok(json!([start, inserted, end]))
        }
        Terrain2DRoute::ShapeOutlineIsClockwise => {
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
#[path = "tests/outline.rs"]
mod tests;
