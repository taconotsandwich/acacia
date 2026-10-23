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
