use super::*;
use crate::routes::api;
use acacia_core::Vector2;
use acacia_spline::{Spline2D, SplinePoint2D, SplineTangentMode};

fn request(api: &str, fields: Value) -> EditorHostRequest {
    let mut request = EditorHostRequest::new(api);
    for (name, value) in fields.as_object().unwrap() {
        request = request.with_argument(name, EditorHostValue::from_json(value.clone()));
    }
    request
}

fn value(response: EditorHostResponse) -> Value {
    assert!(response.is_success(), "{response:?}");
    serde_json::to_value(response.value.unwrap()).unwrap()
}

fn line() -> Vec<SplinePoint2D> {
    let start = SplinePoint2D {
        position: Vector2::ZERO,
        out_tangent: Vector2::UNIT_Y,
        mode: SplineTangentMode::Broken,
        ..SplinePoint2D::default()
    };
    let end = SplinePoint2D {
        position: Vector2::UNIT_X,
        ..SplinePoint2D::default()
    };
    vec![start, end]
}

fn styles() -> Vec<ShapePointStyle> {
    vec![
        ShapePointStyle::default()
            .with_height(2.0)
            .with_sprite_variant(3)
            .with_corner(false),
        ShapePointStyle::default(),
    ]
}

#[test]
fn outline_queries_flatten_as_the_runtime_at_a_clamped_detail() {
    let spline = Spline2D::default().with_points(line()).unwrap();
    for detail in [-10, 1000] {
        let query = request(
            api::EDITOR_SESSION_TERRAIN2D_COMPUTE_OUTLINE,
            json!({"points": line(), "closed": false, "detail": detail}),
        );
        let mut expected = Vec::new();
        Terrain2D::compute_outline(&spline, detail.clamp(1, 64) as u32, &mut expected);
        assert_eq!(expected.len(), 1 + detail.clamp(1, 64) as usize);
        assert_eq!(
            value(answer(Terrain2DRoute::Terrain2DComputeOutline, &query)),
            json!(expected)
        );
    }
    let closed = request(
        api::EDITOR_SESSION_TERRAIN2D_COMPUTE_OUTLINE,
        json!({"points": line(), "closed": true, "detail": 16}),
    );
    assert_eq!(
        value(answer(Terrain2DRoute::Terrain2DComputeOutline, &closed)),
        json!([])
    );
}

#[test]
fn split_style_queries_answer_the_index_and_style_of_the_new_point() {
    let query = request(
        api::EDITOR_SESSION_TERRAIN2D_SPLIT_STYLE,
        json!({"points": line(), "styles": styles(), "closed": false, "fraction": 0.5}),
    );
    assert_eq!(
        value(answer(Terrain2DRoute::Terrain2DSplitStyle, &query)),
        json!({"found": true, "index": 1, "style": {"height": 1.5, "sprite_variant": 3, "corner": true}})
    );
    let empty = request(
        api::EDITOR_SESSION_TERRAIN2D_SPLIT_STYLE,
        json!({"points": [], "styles": [], "closed": false, "fraction": 0.5}),
    );
    assert_eq!(
        value(answer(Terrain2DRoute::Terrain2DSplitStyle, &empty))["found"],
        json!(false)
    );
}

#[test]
fn terrain_queries_refuse_invalid_points_styles_and_arguments() {
    let mut negative = json!(styles());
    negative[0]["height"] = json!(-1.0);
    let mut unknown = json!(line());
    unknown[0]["mode"] = json!("Unknown");
    for (route, fields) in [
        (
            Terrain2DRoute::Terrain2DComputeOutline,
            json!({"points": unknown, "closed": false, "detail": 16}),
        ),
        (
            Terrain2DRoute::Terrain2DComputeOutline,
            json!({"points": line(), "detail": 16}),
        ),
        (
            Terrain2DRoute::Terrain2DSplitStyle,
            json!({"points": line(), "styles": negative, "closed": false, "fraction": 0.5}),
        ),
        (
            Terrain2DRoute::Terrain2DSplitStyle,
            json!({"points": line(), "styles": [styles()[0]], "closed": false, "fraction": 0.5}),
        ),
        (
            Terrain2DRoute::Terrain2DSplitStyle,
            json!({"points": line(), "styles": styles(), "closed": false, "fraction": "NaN"}),
        ),
    ] {
        let response = answer(route, &request(api::EDITOR_SESSION_TERRAIN2D_SPLIT_STYLE, fields));
        assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
    }
}
