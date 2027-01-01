//! Answers the `Spline2D` queries from the request alone, through the runtime's own
//! `Spline2D`, so a managed editor tool samples splines in a host that cannot reach the
//! runtime's C exports.

use acacia_core::engine::ToScript;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};
use acacia_spline::{Spline2D, SplinePoint2D};
use glam::Vec2;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::routes::Terrain2DRoute;

/// Whether `route` is a `Spline2D` query.
pub(crate) fn is_spline(route: Terrain2DRoute) -> bool {
    matches!(
        route,
        Terrain2DRoute::Spline2DValidate
            | Terrain2DRoute::Spline2DLength
            | Terrain2DRoute::Spline2DSample
            | Terrain2DRoute::Spline2DClosestPoint
            | Terrain2DRoute::Spline2DSplit
    )
}

pub(crate) fn answer(route: Terrain2DRoute, request: &EditorHostRequest) -> EditorHostResponse {
    match query(route, request) {
        Ok(value) => EditorHostResponse::success(Some(EditorHostValue::from_json(value))),
        Err(message) => EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message),
    }
}

fn query(route: Terrain2DRoute, request: &EditorHostRequest) -> Result<Value, String> {
    match route {
        Terrain2DRoute::Spline2DValidate => {
            spline(request, false)?;
            Ok(Value::Null)
        }
        Terrain2DRoute::Spline2DLength => Ok(json!(spline(request, arg(request, "closed")?)?.length())),
        Terrain2DRoute::Spline2DSample => {
            let spline = spline(request, arg(request, "closed")?)?;
            let at = finite(request, "at")?;
            let (position, tangent, rotation) = if arg(request, "byDistance")? {
                (
                    spline.position_at_distance(at),
                    spline.tangent_at_distance(at),
                    spline.rotation_at_distance(at),
                )
            } else {
                (spline.position_at(at), spline.tangent_at(at), spline.rotation_at(at))
            };
            Ok(json!({"position": position, "tangent": tangent, "rotation": rotation}))
        }
        Terrain2DRoute::Spline2DClosestPoint => {
            let spline = spline(request, arg(request, "closed")?)?;
            let position: Vec2 = arg(request, "position")?;
            if !position.is_finite() {
                return Err("spline query position must be finite".into());
            }
            Ok(match spline.closest_point(position.to_script()) {
                Some(nearest) => json!({
                    "found": true,
                    "fraction": nearest.fraction,
                    "position": nearest.position,
                    "distance": nearest.distance,
                }),
                None => json!({"found": false, "fraction": 0.0, "position": Vec2::ZERO, "distance": 0.0}),
            })
        }
        Terrain2DRoute::Spline2DSplit => {
            let spline = spline(request, arg(request, "closed")?)?;
            let split = spline.split(finite(request, "fraction")?);
            Ok(json!(split.as_ref().map_or(&[][..], Spline2D::points)))
        }
        _ => Err("not a Spline2D query".into()),
    }
}

/// The request's argument `name`, read as `T`.
pub(crate) fn arg<T: DeserializeOwned>(request: &EditorHostRequest, name: &str) -> Result<T, String> {
    let value = request.arguments.get(name).ok_or_else(|| format!("missing '{name}'"))?;
    let json = serde_json::to_value(value).map_err(|error| error.to_string())?;
    serde_json::from_value(json).map_err(|error| format!("invalid '{name}': {error}"))
}

/// The spline through the request's `points`, refused as the runtime refuses them.
pub(crate) fn spline(request: &EditorHostRequest, closed: bool) -> Result<Spline2D, String> {
    let points: Vec<SplinePoint2D> = arg(request, "points")?;
    Spline2D::default()
        .with_points(points)
        .map(|spline| spline.with_closed(closed))
        .map_err(|error| error.to_string())
}

/// The finite number the request names `name`.
pub(crate) fn finite(request: &EditorHostRequest, name: &str) -> Result<f32, String> {
    let value: f32 = arg(request, name)?;
    if !value.is_finite() {
        return Err(format!("'{name}' must be finite"));
    }
    Ok(value)
}

#[cfg(test)]
#[path = "tests/spline.rs"]
mod tests;
