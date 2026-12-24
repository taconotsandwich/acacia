//! Answers the `Terrain2D` queries: the outline a terrain on a spline draws and the
//! style a split gives its new point, from the request alone.

use crate::routes::Terrain2DRoute;
use crate::spline::{arg, finite, spline};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};
use acacia_spline::SplineData;
use acacia_terrain::terrain2d::{ShapePointStyle, Terrain2D};
use serde_json::{Value, json};

pub(crate) fn answer(route: Terrain2DRoute, request: &EditorHostRequest) -> EditorHostResponse {
    match query(route, request) {
        Ok(value) => EditorHostResponse::success(Some(EditorHostValue::from_json(value))),
        Err(message) => EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message),
    }
}

fn query(route: Terrain2DRoute, request: &EditorHostRequest) -> Result<Value, String> {
    let closed: bool = arg(request, "closed")?;
    let spline = spline(request, closed)?;
    match route {
        Terrain2DRoute::Terrain2DComputeOutline => {
            let detail = arg::<i32>(request, "detail")?.clamp(1, 64) as u32;
            let mut outline = Vec::new();
            Terrain2D::compute_outline(&spline, detail, &mut outline);
            Ok(json!(outline))
        }
        Terrain2DRoute::Terrain2DSplitStyle => {
            let styles: Vec<ShapePointStyle> = arg(request, "styles")?;
            if styles.len() != spline.points().len() {
                return Err("Terrain2D needs one point style per spline point".into());
            }
            for style in &styles {
                acacia_terrain::engine::terrain2d::validate_shape_point_style(style)
                    .map_err(|error| error.to_string())?;
            }
            let fraction = finite(request, "fraction")?;
            Ok(
                match Terrain2D::split_style(&spline, &SplineData::new(styles), fraction) {
                    Some((index, style)) => json!({"found": true, "index": index, "style": style}),
                    None => json!({"found": false, "index": 0, "style": ShapePointStyle::default()}),
                },
            )
        }
        _ => Err("not a Terrain2D query".into()),
    }
}

#[cfg(test)]
#[path = "tests/terrain.rs"]
mod tests;
