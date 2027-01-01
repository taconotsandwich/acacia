use super::*;
use crate::routes::api;
use acacia_core::Vector2;
use acacia_core::engine::ToScript;
use acacia_spline::SplineTangentMode;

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

fn corner() -> Vec<SplinePoint2D> {
    [Vec2::ZERO, Vec2::new(3.0, 0.0), Vec2::new(3.0, 4.0)]
        .into_iter()
        .map(|position| SplinePoint2D {
            position: position.to_script(),
            ..SplinePoint2D::default()
        })
        .collect()
}

fn runtime(points: Vec<SplinePoint2D>, closed: bool) -> Spline2D {
    Spline2D::default().with_points(points).unwrap().with_closed(closed)
}

#[test]
fn spline_queries_answer_as_the_runtime_spline() {
    let points = corner();
    let spline = runtime(points.clone(), false);

    let length = value(answer(
        Terrain2DRoute::Spline2DLength,
        &request(
            api::EDITOR_SESSION_SPLINE2D_LENGTH,
            json!({"points": points, "closed": false}),
        ),
    ));
    assert_eq!(length, json!(spline.length()));

    for (by_distance, at) in [(false, 0.75), (true, 4.0)] {
        let sample = value(answer(
            Terrain2DRoute::Spline2DSample,
            &request(
                api::EDITOR_SESSION_SPLINE2D_SAMPLE,
                json!({"points": points, "closed": false, "at": at, "byDistance": by_distance}),
            ),
        ));
        let expected = if by_distance {
            json!({
                "position": spline.position_at_distance(at),
                "tangent": spline.tangent_at_distance(at),
                "rotation": spline.rotation_at_distance(at),
            })
        } else {
            json!({
                "position": spline.position_at(at),
                "tangent": spline.tangent_at(at),
                "rotation": spline.rotation_at(at),
            })
        };
        assert_eq!(sample, expected);
    }

    let nearest = value(answer(
        Terrain2DRoute::Spline2DClosestPoint,
        &request(
            api::EDITOR_SESSION_SPLINE2D_CLOSEST_POINT,
            json!({"points": points, "closed": false, "position": [4.0, 2.0]}),
        ),
    ));
    let expected = spline.closest_point(Vector2::new(4.0, 2.0)).unwrap();
    assert_eq!(
        nearest,
        json!({
            "found": true,
            "fraction": expected.fraction,
            "position": expected.position,
            "distance": expected.distance,
        })
    );

    let split = value(answer(
        Terrain2DRoute::Spline2DSplit,
        &request(
            api::EDITOR_SESSION_SPLINE2D_SPLIT,
            json!({"points": points, "closed": true, "fraction": 0.5}),
        ),
    ));
    let expected = runtime(points.clone(), true).split(0.5).unwrap();
    assert_eq!(split, json!(expected.points()));

    let valid = answer(
        Terrain2DRoute::Spline2DValidate,
        &request(api::EDITOR_SESSION_SPLINE2D_VALIDATE, json!({"points": points})),
    );
    assert!(valid.is_success(), "{valid:?}");
    assert_eq!(valid.value, Some(EditorHostValue::from_json(Value::Null)));
}

#[test]
fn a_spline_without_segments_finds_nothing_and_cannot_split() {
    let single = vec![SplinePoint2D {
        position: Vector2::new(1.0, 2.0),
        mode: SplineTangentMode::Auto,
        ..SplinePoint2D::default()
    }];
    let nearest = value(answer(
        Terrain2DRoute::Spline2DClosestPoint,
        &request(
            api::EDITOR_SESSION_SPLINE2D_CLOSEST_POINT,
            json!({"points": single, "closed": false, "position": [0.0, 0.0]}),
        ),
    ));
    assert_eq!(
        nearest,
        json!({"found": false, "fraction": 0.0, "position": [0.0, 0.0], "distance": 0.0})
    );
    let split = value(answer(
        Terrain2DRoute::Spline2DSplit,
        &request(
            api::EDITOR_SESSION_SPLINE2D_SPLIT,
            json!({"points": single, "closed": false, "fraction": 0.5}),
        ),
    ));
    assert_eq!(split, json!([]));
}

#[test]
fn spline_queries_refuse_invalid_points_and_arguments() {
    let points = json!(corner());
    let mut unknown_mode = points.clone();
    unknown_mode[0]["mode"] = json!("Smooth");
    let mut short_position = points.clone();
    short_position[1]["position"] = json!([1.0]);
    for points in [unknown_mode, short_position] {
        let response = answer(
            Terrain2DRoute::Spline2DValidate,
            &request(api::EDITOR_SESSION_SPLINE2D_VALIDATE, json!({"points": points})),
        );
        assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
    }
    for (route, api, fields) in [
        (
            Terrain2DRoute::Spline2DLength,
            api::EDITOR_SESSION_SPLINE2D_LENGTH,
            json!({"points": points}),
        ),
        (
            Terrain2DRoute::Spline2DSample,
            api::EDITOR_SESSION_SPLINE2D_SAMPLE,
            json!({"points": points, "closed": false, "at": "far", "byDistance": false}),
        ),
        (
            Terrain2DRoute::Spline2DSplit,
            api::EDITOR_SESSION_SPLINE2D_SPLIT,
            json!({"points": points, "closed": false}),
        ),
    ] {
        let response = answer(route, &request(api, fields));
        assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
    }
    assert_eq!(
        query(Terrain2DRoute::ShapeToolGetState, &EditorHostRequest::new("unused")),
        Err("not a Spline2D query".to_owned())
    );
    assert!(is_spline(Terrain2DRoute::Spline2DSplit));
    assert!(!is_spline(Terrain2DRoute::ShapeToolGetState));
}
